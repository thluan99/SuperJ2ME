use std::any::Any;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::thread;
use superj2me_classfile::constant_pool::decode_mutf8;
use superj2me_vm::Vm;
use superj2me_vm::error::{VmError, VmResult};
use superj2me_vm::heap::{ArrayData, NativePayload};
use superj2me_vm::value::{ObjectId, Value};

#[derive(Default)]
pub struct SocketReadBuffer {
    pub buf: VecDeque<u8>,
    pub closed: bool,
}

#[derive(Clone)]
pub struct AsyncSocket {
    pub writer: Arc<Mutex<TcpStream>>,
    pub reader: Arc<Mutex<SocketReadBuffer>>,
}

impl AsyncSocket {
    pub fn from_stream(stream: TcpStream) -> std::io::Result<Self> {
        let mut reader_stream = stream.try_clone()?;
        let _ = reader_stream.set_read_timeout(None);
        let reader = Arc::new(Mutex::new(SocketReadBuffer::default()));
        let reader_bg = Arc::clone(&reader);

        thread::spawn(move || {
            let mut tmp = [0u8; 4096];
            loop {
                match reader_stream.read(&mut tmp) {
                    Ok(0) | Err(_) => {
                        if let Ok(mut rb) = reader_bg.lock() {
                            rb.closed = true;
                        }
                        break;
                    }
                    Ok(n) => {
                        if let Ok(mut rb) = reader_bg.lock() {
                            rb.buf.extend(&tmp[..n]);
                        }
                    }
                }
            }
        });

        Ok(Self {
            writer: Arc::new(Mutex::new(stream)),
            reader,
        })
    }

    pub fn close(&self) {
        if let Ok(s) = self.writer.lock() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        if let Ok(mut rb) = self.reader.lock() {
            rb.closed = true;
        }
    }
}

/// Native backing buffer for `ByteArrayInputStream`, `DataInputStream`, JAR resource streams, and async TCP sockets.
pub struct InputStreamPayload {
    pub data: Vec<u8>,
    pub pos: usize,
    pub mark: usize,
    pub socket: Option<Arc<Mutex<SocketReadBuffer>>>,
}

impl InputStreamPayload {
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            pos: 0,
            mark: 0,
            socket: None,
        }
    }

    pub fn from_socket(reader: Arc<Mutex<SocketReadBuffer>>) -> Self {
        Self {
            data: Vec::new(),
            pos: 0,
            mark: 0,
            socket: Some(reader),
        }
    }

    pub fn remaining(&self) -> usize {
        if let Some(sock) = &self.socket {
            return sock.lock().map(|rb| rb.buf.len()).unwrap_or(0);
        }
        self.data.len().saturating_sub(self.pos)
    }

    pub fn read_u8(&mut self) -> VmResult<Option<u8>> {
        if let Some(sock) = &self.socket {
            let mut rb = sock
                .lock()
                .map_err(|_| VmError::Internal("IOException: socket lock poisoned".into()))?;
            if let Some(b) = rb.buf.pop_front() {
                return Ok(Some(b));
            }
            if rb.closed {
                return Ok(None);
            }
            return Err(VmError::YieldIo);
        }
        if self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            Ok(Some(b))
        } else {
            Ok(None)
        }
    }

    pub fn read_exact(&mut self, n: usize) -> VmResult<Vec<u8>> {
        if let Some(sock) = &self.socket {
            let mut rb = sock
                .lock()
                .map_err(|_| VmError::Internal("IOException: socket lock poisoned".into()))?;
            if rb.buf.len() >= n {
                let mut out = Vec::with_capacity(n);
                for _ in 0..n {
                    out.push(rb.buf.pop_front().unwrap());
                }
                return Ok(out);
            }
            if rb.closed {
                return Err(VmError::Internal("EOFException".into()));
            }
            return Err(VmError::YieldIo);
        }
        if self.pos + n > self.data.len() {
            return Err(VmError::Internal("EOFException".into()));
        }
        let slice = self.data[self.pos..self.pos + n].to_vec();
        self.pos += n;
        Ok(slice)
    }

    /// Atomic `DataInputStream.readUTF()` that yields without consuming the 2-byte header until the full payload arrives.
    pub fn read_utf_atomic(&mut self) -> VmResult<String> {
        if let Some(sock) = &self.socket {
            let mut rb = sock
                .lock()
                .map_err(|_| VmError::Internal("IOException: socket lock poisoned".into()))?;
            if rb.buf.len() < 2 {
                if rb.closed {
                    return Err(VmError::Internal("EOFException".into()));
                }
                return Err(VmError::YieldIo);
            }
            let len = u16::from_be_bytes([rb.buf[0], rb.buf[1]]) as usize;
            if rb.buf.len() < 2 + len {
                if rb.closed {
                    return Err(VmError::Internal("EOFException".into()));
                }
                return Err(VmError::YieldIo);
            }
            rb.buf.pop_front();
            rb.buf.pop_front();
            let mut raw = Vec::with_capacity(len);
            for _ in 0..len {
                raw.push(rb.buf.pop_front().unwrap());
            }
            return Ok(decode_mutf8(&raw)?);
        }
        let len_bytes = self.read_exact(2)?;
        let utf_len = u16::from_be_bytes([len_bytes[0], len_bytes[1]]) as usize;
        let raw = self.read_exact(utf_len)?;
        Ok(decode_mutf8(&raw)?)
    }
}

impl NativePayload for InputStreamPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Native backing buffer for `ByteArrayOutputStream`, `DataOutputStream`, and TCP socket output.
pub struct OutputStreamPayload {
    pub data: Vec<u8>,
    /// Optional underlying stream `ObjectId` (e.g. `DataOutputStream` wrapping `ByteArrayOutputStream`).
    pub wrapped: Option<ObjectId>,
    pub socket: Option<Arc<Mutex<TcpStream>>>,
}

impl OutputStreamPayload {
    pub fn new(wrapped: Option<ObjectId>) -> Self {
        Self {
            data: Vec::new(),
            wrapped,
            socket: None,
        }
    }

    pub fn from_socket(stream: Arc<Mutex<TcpStream>>) -> Self {
        Self {
            data: Vec::new(),
            wrapped: None,
            socket: Some(stream),
        }
    }
}

impl NativePayload for OutputStreamPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn trace(&self, out: &mut Vec<ObjectId>) {
        if let Some(id) = self.wrapped {
            out.push(id);
        }
    }
}

/// Wrapper payload for `DataInputStream` holding the underlying `InputStream` `ObjectId`.
pub struct DataInputPayload {
    pub inner: ObjectId,
}

impl NativePayload for DataInputPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn trace(&self, out: &mut Vec<ObjectId>) {
        out.push(self.inner);
    }
}

fn resolve_input_stream_id(vm: &Vm, id: ObjectId) -> ObjectId {
    if let Some(dip) = vm.heap.get_native::<DataInputPayload>(id) {
        dip.inner
    } else {
        id
    }
}

fn resolve_output_stream_id(vm: &Vm, id: ObjectId) -> ObjectId {
    if let Some(osp) = vm.heap.get_native::<OutputStreamPayload>(id) {
        if let Some(inner) = osp.wrapped {
            return inner;
        }
    }
    id
}

pub fn register_io(vm: &mut Vm) {
    let n = &mut vm.natives;

    // --- PrintStream (System.out / System.err) ---
    n.register("java/io/PrintStream", "println", "()V", |vm, _| {
        vm.stdout.push(String::new());
        Ok(None)
    });
    n.register(
        "java/io/PrintStream",
        "println",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let s = match args[1].as_ref()? {
                Some(id) => vm.heap.get_string(id)?.to_string(),
                None => "null".to_string(),
            };
            vm.stdout.push(s);
            Ok(None)
        },
    );
    n.register("java/io/PrintStream", "println", "(I)V", |vm, args| {
        vm.stdout.push(args[1].as_int()?.to_string());
        Ok(None)
    });
    n.register("java/io/PrintStream", "println", "(J)V", |vm, args| {
        vm.stdout.push(args[1].as_long()?.to_string());
        Ok(None)
    });
    n.register("java/io/PrintStream", "println", "(Z)V", |vm, args| {
        vm.stdout.push((args[1].as_int()? != 0).to_string());
        Ok(None)
    });
    n.register(
        "java/io/PrintStream",
        "print",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let s = match args[1].as_ref()? {
                Some(id) => vm.heap.get_string(id)?.to_string(),
                None => "null".to_string(),
            };
            if let Some(last) = vm.stdout.last_mut() {
                last.push_str(&s);
            } else {
                vm.stdout.push(s);
            }
            Ok(None)
        },
    );

    // --- ByteArrayInputStream ---
    n.register("java/io/ByteArrayInputStream", "<init>", "([B)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let arr_id = args[1].as_non_null_ref()?;
        let bytes = match vm.heap.get_array(arr_id)? {
            ArrayData::Byte(v) => v.iter().map(|&b| b as u8).collect(),
            _ => return Err(VmError::TypeMismatch("expected byte[]")),
        };
        vm.heap.set_native(this, InputStreamPayload::new(bytes));
        Ok(None)
    });
    n.register(
        "java/io/ByteArrayInputStream",
        "<init>",
        "([BII)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let arr_id = args[1].as_non_null_ref()?;
            let off = args[2].as_int()?.max(0) as usize;
            let len = args[3].as_int()?.max(0) as usize;
            let bytes = match vm.heap.get_array(arr_id)? {
                ArrayData::Byte(v) => {
                    let end = (off + len).min(v.len());
                    v[off.min(v.len())..end].iter().map(|&b| b as u8).collect()
                }
                _ => return Err(VmError::TypeMismatch("expected byte[]")),
            };
            vm.heap.set_native(this, InputStreamPayload::new(bytes));
            Ok(None)
        },
    );

    // --- InputStream & ByteArrayInputStream & DataInputStream common read methods ---
    for cls in [
        "java/io/InputStream",
        "java/io/ByteArrayInputStream",
        "java/io/DataInputStream",
    ] {
        n.register(cls, "read", "()I", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let res = match vm.heap.get_native_mut::<InputStreamPayload>(id) {
                Some(s) => s.read_u8()?.map(|b| b as i32).unwrap_or(-1),
                None => -1,
            };
            Ok(Some(Value::Int(res)))
        });
        n.register(cls, "read", "([B)I", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let arr_id = args[1].as_non_null_ref()?;
            let arr_len = vm.heap.get_array(arr_id)?.len();
            read_into_byte_array(vm, id, arr_id, 0, arr_len)
        });
        n.register(cls, "read", "([BII)I", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let arr_id = args[1].as_non_null_ref()?;
            let off = args[2].as_int()?.max(0) as usize;
            let len = args[3].as_int()?.max(0) as usize;
            read_into_byte_array(vm, id, arr_id, off, len)
        });
        n.register(cls, "available", "()I", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let rem = vm
                .heap
                .get_native::<InputStreamPayload>(id)
                .map(|s| s.remaining() as i32)
                .unwrap_or(0);
            Ok(Some(Value::Int(rem)))
        });
        n.register(cls, "skip", "(J)J", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let n_skip = args[1].as_long()?.max(0) as usize;
            let skipped = if let Some(s) = vm.heap.get_native_mut::<InputStreamPayload>(id) {
                let actual = n_skip.min(s.remaining());
                s.pos += actual;
                actual as i64
            } else {
                0
            };
            Ok(Some(Value::Long(skipped)))
        });
        n.register(cls, "mark", "(I)V", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            if let Some(s) = vm.heap.get_native_mut::<InputStreamPayload>(id) {
                s.mark = s.pos;
            }
            Ok(None)
        });
        n.register(cls, "reset", "()V", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            if let Some(s) = vm.heap.get_native_mut::<InputStreamPayload>(id) {
                s.pos = s.mark;
            }
            Ok(None)
        });
        n.register(cls, "close", "()V", |_vm, _args| Ok(None));
    }

    // --- InputStreamReader ---
    n.register(
        "java/io/InputStreamReader",
        "<init>",
        "(Ljava/io/InputStream;Ljava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inner = args[1].as_non_null_ref()?;
            vm.heap.set_native(this, DataInputPayload { inner });
            Ok(None)
        },
    );
    n.register(
        "java/io/InputStreamReader",
        "<init>",
        "(Ljava/io/InputStream;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inner = args[1].as_non_null_ref()?;
            vm.heap.set_native(this, DataInputPayload { inner });
            Ok(None)
        },
    );
    n.register("java/io/InputStreamReader", "read", "()I", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let res = match vm.heap.get_native_mut::<InputStreamPayload>(id) {
            Some(s) => s.read_u8()?.map(|b| b as i32).unwrap_or(-1),
            None => -1,
        };
        Ok(Some(Value::Int(res)))
    });
    n.register("java/io/InputStreamReader", "close", "()V", |_vm, _| Ok(None));

    // --- DataInputStream ---
    n.register(
        "java/io/DataInputStream",
        "<init>",
        "(Ljava/io/InputStream;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inner = args[1].as_non_null_ref()?;
            vm.heap.set_native(this, DataInputPayload { inner });
            Ok(None)
        },
    );
    n.register("java/io/DataInputStream", "readBoolean", "()Z", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 1)?[0];
        Ok(Some(Value::Int(i32::from(b != 0))))
    });
    n.register("java/io/DataInputStream", "readByte", "()B", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 1)?[0] as i8;
        Ok(Some(Value::Int(b as i32)))
    });
    n.register(
        "java/io/DataInputStream",
        "readUnsignedByte",
        "()I",
        |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let b = read_exact_bytes(vm, id, 1)?[0];
            Ok(Some(Value::Int(b as i32)))
        },
    );
    n.register("java/io/DataInputStream", "readShort", "()S", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 2)?;
        Ok(Some(Value::Int(i16::from_be_bytes([b[0], b[1]]) as i32)))
    });
    n.register(
        "java/io/DataInputStream",
        "readUnsignedShort",
        "()I",
        |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let b = read_exact_bytes(vm, id, 2)?;
            Ok(Some(Value::Int(u16::from_be_bytes([b[0], b[1]]) as i32)))
        },
    );
    n.register("java/io/DataInputStream", "readChar", "()C", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 2)?;
        Ok(Some(Value::Int(u16::from_be_bytes([b[0], b[1]]) as i32)))
    });
    n.register("java/io/DataInputStream", "readInt", "()I", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 4)?;
        Ok(Some(Value::Int(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))))
    });
    n.register("java/io/DataInputStream", "readLong", "()J", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 8)?;
        Ok(Some(Value::Long(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))))
    });
    n.register("java/io/DataInputStream", "readFloat", "()F", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 4)?;
        Ok(Some(Value::Float(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))))
    });
    n.register("java/io/DataInputStream", "readDouble", "()D", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let b = read_exact_bytes(vm, id, 8)?;
        Ok(Some(Value::Double(f64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))))
    });
    n.register(
        "java/io/DataInputStream",
        "readUTF",
        "()Ljava/lang/String;",
        |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let stream = vm
                .heap
                .get_native_mut::<InputStreamPayload>(id)
                .ok_or_else(|| VmError::Internal("invalid InputStream payload".into()))?;
            let s = stream.read_utf_atomic()?;
            let str_id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(str_id))))
        },
    );
    n.register("java/io/DataInputStream", "readFully", "([B)V", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let arr_id = args[1].as_non_null_ref()?;
        let len = vm.heap.get_array(arr_id)?.len();
        let raw = read_exact_bytes(vm, id, len)?;
        if let ArrayData::Byte(v) = vm.heap.get_array_mut(arr_id)? {
            for (dst, &src) in v.iter_mut().zip(raw.iter()) {
                *dst = src as i8;
            }
        }
        Ok(None)
    });
    n.register(
        "java/io/DataInputStream",
        "readFully",
        "([BII)V",
        |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            let arr_id = args[1].as_non_null_ref()?;
            let off = args[2].as_int()?.max(0) as usize;
            let len = args[3].as_int()?.max(0) as usize;
            let raw = read_exact_bytes(vm, id, len)?;
            if let ArrayData::Byte(v) = vm.heap.get_array_mut(arr_id)? {
                for (i, &src) in raw.iter().enumerate() {
                    if off + i < v.len() {
                        v[off + i] = src as i8;
                    }
                }
            }
            Ok(None)
        },
    );

    // --- ByteArrayOutputStream ---
    n.register("java/io/ByteArrayOutputStream", "<init>", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap.set_native(this, OutputStreamPayload::new(None));
        Ok(None)
    });
    n.register("java/io/ByteArrayOutputStream", "<init>", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap.set_native(this, OutputStreamPayload::new(None));
        Ok(None)
    });
    n.register(
        "java/io/ByteArrayOutputStream",
        "toByteArray",
        "()[B",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let bytes: Vec<i8> = vm
                .heap
                .get_native::<OutputStreamPayload>(this)
                .map(|s| s.data.iter().map(|&b| b as i8).collect())
                .unwrap_or_default();
            let id = vm.heap.alloc_array(ArrayData::Byte(bytes));
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("java/io/ByteArrayOutputStream", "size", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let sz = vm
            .heap
            .get_native::<OutputStreamPayload>(this)
            .map(|s| s.data.len() as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(sz)))
    });
    n.register("java/io/ByteArrayOutputStream", "reset", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        if let Some(s) = vm.heap.get_native_mut::<OutputStreamPayload>(this) {
            s.data.clear();
        }
        Ok(None)
    });

    // --- OutputStream / ByteArrayOutputStream / DataOutputStream common write methods ---
    for cls in [
        "java/io/OutputStream",
        "java/io/ByteArrayOutputStream",
        "java/io/DataOutputStream",
    ] {
        n.register(cls, "write", "(I)V", |vm, args| {
            let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
            let b = args[1].as_int()? as u8;
            write_bytes(vm, id, &[b])
        });
        n.register(cls, "write", "([B)V", |vm, args| {
            let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
            let arr_id = args[1].as_non_null_ref()?;
            let bytes: Vec<u8> = match vm.heap.get_array(arr_id)? {
                ArrayData::Byte(v) => v.iter().map(|&b| b as u8).collect(),
                _ => return Err(VmError::TypeMismatch("expected byte[]")),
            };
            write_bytes(vm, id, &bytes)
        });
        n.register(cls, "write", "([BII)V", |vm, args| {
            let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
            let arr_id = args[1].as_non_null_ref()?;
            let off = args[2].as_int()?.max(0) as usize;
            let len = args[3].as_int()?.max(0) as usize;
            let bytes: Vec<u8> = match vm.heap.get_array(arr_id)? {
                ArrayData::Byte(v) => {
                    let end = (off + len).min(v.len());
                    v[off.min(v.len())..end].iter().map(|&b| b as u8).collect()
                }
                _ => return Err(VmError::TypeMismatch("expected byte[]")),
            };
            write_bytes(vm, id, &bytes)
        });
        n.register(cls, "flush", "()V", |_vm, _args| Ok(None));
        n.register(cls, "mark", "(I)V", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            if let Some(s) = vm.heap.get_native_mut::<InputStreamPayload>(id) {
                s.mark = s.pos;
            }
            Ok(None)
        });
        n.register(cls, "reset", "()V", |vm, args| {
            let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
            if let Some(s) = vm.heap.get_native_mut::<InputStreamPayload>(id) {
                s.pos = s.mark;
            }
            Ok(None)
        });
        n.register(cls, "close", "()V", |_vm, _args| Ok(None));
    }

    // --- InputStreamReader ---
    n.register(
        "java/io/InputStreamReader",
        "<init>",
        "(Ljava/io/InputStream;Ljava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inner = args[1].as_non_null_ref()?;
            vm.heap.set_native(this, DataInputPayload { inner });
            Ok(None)
        },
    );
    n.register(
        "java/io/InputStreamReader",
        "<init>",
        "(Ljava/io/InputStream;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inner = args[1].as_non_null_ref()?;
            vm.heap.set_native(this, DataInputPayload { inner });
            Ok(None)
        },
    );
    n.register("java/io/InputStreamReader", "read", "()I", |vm, args| {
        let id = resolve_input_stream_id(vm, args[0].as_non_null_ref()?);
        let res = match vm.heap.get_native_mut::<InputStreamPayload>(id) {
            Some(s) => s.read_u8()?.map(|b| b as i32).unwrap_or(-1),
            None => -1,
        };
        Ok(Some(Value::Int(res)))
    });
    n.register("java/io/InputStreamReader", "close", "()V", |_vm, _| Ok(None));

    // --- DataOutputStream ---
    n.register(
        "java/io/DataOutputStream",
        "<init>",
        "(Ljava/io/OutputStream;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inner = args[1].as_non_null_ref()?;
            vm.heap
                .set_native(this, OutputStreamPayload::new(Some(inner)));
            Ok(None)
        },
    );
    n.register("java/io/DataOutputStream", "writeBoolean", "(Z)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        let b = u8::from(args[1].as_int()? != 0);
        write_bytes(vm, id, &[b])
    });
    n.register("java/io/DataOutputStream", "writeByte", "(I)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &[args[1].as_int()? as u8])
    });
    n.register("java/io/DataOutputStream", "writeShort", "(I)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &(args[1].as_int()? as i16).to_be_bytes())
    });
    n.register("java/io/DataOutputStream", "writeChar", "(I)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &(args[1].as_int()? as u16).to_be_bytes())
    });
    n.register("java/io/DataOutputStream", "writeInt", "(I)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &args[1].as_int()?.to_be_bytes())
    });
    n.register("java/io/DataOutputStream", "writeLong", "(J)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &args[1].as_long()?.to_be_bytes())
    });
    n.register("java/io/DataOutputStream", "writeFloat", "(F)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &args[1].as_float()?.to_be_bytes())
    });
    n.register("java/io/DataOutputStream", "writeDouble", "(D)V", |vm, args| {
        let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
        write_bytes(vm, id, &args[1].as_double()?.to_be_bytes())
    });
    n.register(
        "java/io/DataOutputStream",
        "writeUTF",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let id = resolve_output_stream_id(vm, args[0].as_non_null_ref()?);
            let s_id = args[1].as_non_null_ref()?;
            let s = vm.heap.get_string(s_id)?.to_string();
            let raw = s.as_bytes();
            let len = raw.len() as u16;
            write_bytes(vm, id, &len.to_be_bytes())?;
            write_bytes(vm, id, raw)
        },
    );
}

fn read_exact_bytes(vm: &mut Vm, id: ObjectId, n: usize) -> VmResult<Vec<u8>> {
    let stream = vm
        .heap
        .get_native_mut::<InputStreamPayload>(id)
        .ok_or_else(|| VmError::Internal("invalid InputStream payload".into()))?;
    stream.read_exact(n)
}

fn read_into_byte_array(
    vm: &mut Vm,
    stream_id: ObjectId,
    arr_id: ObjectId,
    off: usize,
    len: usize,
) -> VmResult<Option<Value>> {
    if len == 0 {
        return Ok(Some(Value::Int(0)));
    }
    let chunk: Vec<u8> = {
        let Some(stream) = vm.heap.get_native_mut::<InputStreamPayload>(stream_id) else {
            return Ok(Some(Value::Int(-1)));
        };
        if let Some(sock) = &stream.socket {
            let mut rb = sock
                .lock()
                .map_err(|_| VmError::Internal("IOException: socket lock poisoned".into()))?;
            if rb.buf.is_empty() {
                if rb.closed {
                    return Ok(Some(Value::Int(-1)));
                }
                return Err(VmError::YieldIo);
            }
            let take = len.min(rb.buf.len());
            let mut out = Vec::with_capacity(take);
            for _ in 0..take {
                out.push(rb.buf.pop_front().unwrap());
            }
            out
        } else {
            let avail = stream.remaining();
            if avail == 0 {
                return Ok(Some(Value::Int(-1)));
            }
            let take = len.min(avail);
            let slice = stream.data[stream.pos..stream.pos + take].to_vec();
            stream.pos += take;
            slice
        }
    };
    let count = chunk.len();
    if let ArrayData::Byte(v) = vm.heap.get_array_mut(arr_id)? {
        for (i, &b) in chunk.iter().enumerate() {
            if off + i < v.len() {
                v[off + i] = b as i8;
            }
        }
    }
    Ok(Some(Value::Int(count as i32)))
}

fn write_bytes(vm: &mut Vm, id: ObjectId, bytes: &[u8]) -> VmResult<Option<Value>> {
    if let Some(s) = vm.heap.get_native_mut::<OutputStreamPayload>(id) {
        if let Some(sock) = &s.socket {
            if let Ok(mut tcp) = sock.lock() {
                let _ = tcp.write_all(bytes);
            }
        } else {
            s.data.extend_from_slice(bytes);
        }
    }
    Ok(None)
}
