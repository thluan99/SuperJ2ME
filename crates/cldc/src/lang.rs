use std::any::Any;
use std::time::{SystemTime, UNIX_EPOCH};
use superj2me_vm::Vm;
use superj2me_vm::error::{VmError, VmResult};
use superj2me_vm::heap::{ArrayData, HeapObject, NativePayload};
use superj2me_vm::scheduler::ThreadState;
use superj2me_vm::value::{ObjectId, Value};
use crate::io::InputStreamPayload;

pub struct StringBufferPayload {
    pub buf: String,
}

impl NativePayload for StringBufferPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub fn register_lang(vm: &mut Vm) {
    // Initialize `System.out` and `System.err` static fields
    let out_id = vm.heap.alloc_instance("java/io/PrintStream");
    let err_id = vm.heap.alloc_instance("java/io/PrintStream");
    vm.set_native_static_field("java/lang/System", "out", Value::Ref(Some(out_id)));
    vm.set_native_static_field("java/lang/System", "err", Value::Ref(Some(err_id)));

    let n = &mut vm.natives;

    // --- Object ---
    n.register("java/lang/Object", "<init>", "()V", |_vm, _args| Ok(None));
    n.register("java/lang/Object", "hashCode", "()I", |_vm, args| {
        let this = args[0].as_non_null_ref()?;
        Ok(Some(Value::Int(this.0 as i32)))
    });
    n.register(
        "java/lang/Object",
        "equals",
        "(Ljava/lang/Object;)Z",
        |_vm, args| {
            Ok(Some(Value::Int(i32::from(args[0].as_ref()? == args[1].as_ref()?))))
        },
    );
    n.register(
        "java/lang/Object",
        "getClass",
        "()Ljava/lang/Class;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let cname = vm.heap.get(this)?.class_name();
            let cls_obj = vm.heap.alloc_instance("java/lang/Class");
            let name_id = vm.heap.intern_string(&cname);
            vm.heap
                .get_instance_mut(cls_obj)?
                .fields
                .insert("name".into(), Value::Ref(Some(name_id)));
            Ok(Some(Value::Ref(Some(cls_obj))))
        },
    );
    n.register(
        "java/lang/Object",
        "toString",
        "()Ljava/lang/String;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let s = match vm.heap.get(this)? {
                HeapObject::StringObj(s) => s.clone(),
                other => format!("{}@{:x}", other.class_name().replace('/', "."), this.0),
            };
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("java/lang/Object", "wait", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.monitor_wait(this, None);
        Ok(None)
    });
    n.register("java/lang/Object", "wait", "(J)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let ms = args[1].as_long()?.max(0) as u64;
        vm.monitor_wait(this, Some(ms));
        Ok(None)
    });
    n.register("java/lang/Object", "notify", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.monitor_notify(this, false);
        Ok(None)
    });
    n.register("java/lang/Object", "notifyAll", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.monitor_notify(this, true);
        Ok(None)
    });

    // --- Class ---
    n.register(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        |vm, args| {
            let s_id = args[0].as_non_null_ref()?;
            let internal = vm.heap.get_string(s_id)?.replace('.', "/");
            vm.ensure_initialized(&internal)?;
            let cls_obj = vm.heap.alloc_instance("java/lang/Class");
            let name_id = vm.heap.intern_string(&internal);
            vm.heap
                .get_instance_mut(cls_obj)?
                .fields
                .insert("name".into(), Value::Ref(Some(name_id)));
            Ok(Some(Value::Ref(Some(cls_obj))))
        },
    );
    n.register(
        "java/lang/Class",
        "getName",
        "()Ljava/lang/String;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let name_id = vm
                .heap
                .get_instance(this)?
                .fields
                .get("name")
                .copied()
                .unwrap_or(Value::NULL);
            let s = match name_id.as_ref()? {
                Some(id) => vm.heap.get_string(id)?.replace('/', "."),
                None => String::new(),
            };
            let out = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(out))))
        },
    );
    n.register(
        "java/lang/Class",
        "getResourceAsStream",
        "(Ljava/lang/String;)Ljava/io/InputStream;",
        |vm, args| {
            let path_id = args[1].as_non_null_ref()?;
            let path = vm.heap.get_string(path_id)?.to_string();
            if let Some(bytes) = vm.get_resource(&path) {
                let data = bytes.to_vec();
                let stream_id = vm
                    .heap
                    .alloc_native("java/io/ByteArrayInputStream", InputStreamPayload::new(data));
                Ok(Some(Value::Ref(Some(stream_id))))
            } else {
                Ok(Some(Value::NULL))
            }
        },
    );

    // --- String ---
    n.register("java/lang/String", "<init>", "()V", |_vm, _args| Ok(None));
    n.register(
        "java/lang/String",
        "<init>",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let src = vm.heap.get_string(args[1].as_non_null_ref()?)?.to_string();
            if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
                *s = src;
            }
            Ok(None)
        },
    );
    n.register("java/lang/String", "<init>", "([B)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let arr = args[1].as_non_null_ref()?;
        let text = bytes_array_to_string(vm, arr, 0, usize::MAX)?;
        if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
            *s = text;
        }
        Ok(None)
    });
    n.register("java/lang/String", "<init>", "([BII)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let arr = args[1].as_non_null_ref()?;
        let off = args[2].as_int()?.max(0) as usize;
        let len = args[3].as_int()?.max(0) as usize;
        let text = bytes_array_to_string(vm, arr, off, len)?;
        if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
            *s = text;
        }
        Ok(None)
    });
    n.register(
        "java/lang/String",
        "<init>",
        "([BLjava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let arr = args[1].as_non_null_ref()?;
            let text = bytes_array_to_string(vm, arr, 0, usize::MAX)?;
            if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
                *s = text;
            }
            Ok(None)
        },
    );
    n.register(
        "java/lang/String",
        "<init>",
        "([BIILjava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let arr = args[1].as_non_null_ref()?;
            let off = args[2].as_int()?.max(0) as usize;
            let len = args[3].as_int()?.max(0) as usize;
            let text = bytes_array_to_string(vm, arr, off, len)?;
            if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
                *s = text;
            }
            Ok(None)
        },
    );
    n.register("java/lang/String", "<init>", "([C)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let arr = args[1].as_non_null_ref()?;
        let text = chars_array_to_string(vm, arr, 0, usize::MAX)?;
        if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
            *s = text;
        }
        Ok(None)
    });
    n.register("java/lang/String", "<init>", "([CII)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let arr = args[1].as_non_null_ref()?;
        let off = args[2].as_int()?.max(0) as usize;
        let len = args[3].as_int()?.max(0) as usize;
        let text = chars_array_to_string(vm, arr, off, len)?;
        if let HeapObject::StringObj(s) = vm.heap.get_mut(this)? {
            *s = text;
        }
        Ok(None)
    });
    n.register("java/lang/String", "length", "()I", |vm, args| {
        let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
        Ok(Some(Value::Int(s.encode_utf16().count() as i32)))
    });
    n.register("java/lang/String", "charAt", "(I)C", |vm, args| {
        let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
        let idx = args[1].as_int()?;
        let units: Vec<u16> = s.encode_utf16().collect();
        if idx < 0 || (idx as usize) >= units.len() {
            return Err(VmError::ArrayIndexOutOfBounds {
                index: idx,
                length: units.len(),
            });
        }
        Ok(Some(Value::Int(units[idx as usize] as i32)))
    });
    n.register(
        "java/lang/String",
        "substring",
        "(I)Ljava/lang/String;",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let units: Vec<u16> = s.encode_utf16().collect();
            let start = (args[1].as_int()?.max(0) as usize).min(units.len());
            let sub = String::from_utf16_lossy(&units[start..]);
            let id = vm.heap.alloc_string(sub);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "substring",
        "(II)Ljava/lang/String;",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let units: Vec<u16> = s.encode_utf16().collect();
            let start = (args[1].as_int()?.max(0) as usize).min(units.len());
            let end = (args[2].as_int()?.max(0) as usize).clamp(start, units.len());
            let sub = String::from_utf16_lossy(&units[start..end]);
            let id = vm.heap.alloc_string(sub);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "equals",
        "(Ljava/lang/Object;)Z",
        |vm, args| {
            let a = args[0].as_non_null_ref()?;
            let Some(b) = args[1].as_ref()? else {
                return Ok(Some(Value::Int(0)));
            };
            let eq = match (vm.heap.get(a), vm.heap.get(b)) {
                (Ok(HeapObject::StringObj(sa)), Ok(HeapObject::StringObj(sb))) => sa == sb,
                _ => false,
            };
            Ok(Some(Value::Int(i32::from(eq))))
        },
    );
    n.register(
        "java/lang/String",
        "equalsIgnoreCase",
        "(Ljava/lang/String;)Z",
        |vm, args| {
            let a = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let Some(b_id) = args[1].as_ref()? else {
                return Ok(Some(Value::Int(0)));
            };
            let b = vm.heap.get_string(b_id)?;
            Ok(Some(Value::Int(i32::from(a.eq_ignore_ascii_case(b)))))
        },
    );
    n.register(
        "java/lang/String",
        "compareTo",
        "(Ljava/lang/String;)I",
        |vm, args| {
            let a = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let b = vm.heap.get_string(args[1].as_non_null_ref()?)?;
            Ok(Some(Value::Int(a.cmp(b) as i32)))
        },
    );
    n.register(
        "java/lang/String",
        "startsWith",
        "(Ljava/lang/String;)Z",
        |vm, args| {
            let a = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let b = vm.heap.get_string(args[1].as_non_null_ref()?)?;
            Ok(Some(Value::Int(i32::from(a.starts_with(b)))))
        },
    );
    n.register(
        "java/lang/String",
        "endsWith",
        "(Ljava/lang/String;)Z",
        |vm, args| {
            let a = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let b = vm.heap.get_string(args[1].as_non_null_ref()?)?;
            Ok(Some(Value::Int(i32::from(a.ends_with(b)))))
        },
    );
    n.register("java/lang/String", "indexOf", "(I)I", |vm, args| {
        let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
        let target = args[1].as_int()? as u16;
        let idx = s
            .encode_utf16()
            .position(|c| c == target)
            .map(|i| i as i32)
            .unwrap_or(-1);
        Ok(Some(Value::Int(idx)))
    });
    n.register("java/lang/String", "indexOf", "(II)I", |vm, args| {
        let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
        let target = args[1].as_int()? as u16;
        let from = args[2].as_int()?.max(0) as usize;
        let idx = s
            .encode_utf16()
            .enumerate()
            .skip(from)
            .find(|&(_, c)| c == target)
            .map(|(i, _)| i as i32)
            .unwrap_or(-1);
        Ok(Some(Value::Int(idx)))
    });
    n.register(
        "java/lang/String",
        "indexOf",
        "(Ljava/lang/String;)I",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let pat = vm.heap.get_string(args[1].as_non_null_ref()?)?;
            let idx = s
                .find(pat)
                .map(|b_idx| s[..b_idx].encode_utf16().count() as i32)
                .unwrap_or(-1);
            Ok(Some(Value::Int(idx)))
        },
    );
    n.register(
        "java/lang/String",
        "trim",
        "()Ljava/lang/String;",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim().to_string();
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "toLowerCase",
        "()Ljava/lang/String;",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.to_lowercase();
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "toUpperCase",
        "()Ljava/lang/String;",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.to_uppercase();
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "concat",
        "(Ljava/lang/String;)Ljava/lang/String;",
        |vm, args| {
            let a = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let b = vm.heap.get_string(args[1].as_non_null_ref()?)?;
            let out = format!("{a}{b}");
            let id = vm.heap.alloc_string(out);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("java/lang/String", "getBytes", "()[B", |vm, args| {
        let bytes: Vec<i8> = vm
            .heap
            .get_string(args[0].as_non_null_ref()?)?
            .as_bytes()
            .iter()
            .map(|&b| b as i8)
            .collect();
        let id = vm.heap.alloc_array(ArrayData::Byte(bytes));
        Ok(Some(Value::Ref(Some(id))))
    });
    n.register(
        "java/lang/String",
        "getBytes",
        "(Ljava/lang/String;)[B",
        |vm, args| {
            let bytes: Vec<i8> = vm
                .heap
                .get_string(args[0].as_non_null_ref()?)?
                .as_bytes()
                .iter()
                .map(|&b| b as i8)
                .collect();
            let id = vm.heap.alloc_array(ArrayData::Byte(bytes));
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("java/lang/String", "toCharArray", "()[C", |vm, args| {
        let chars: Vec<u16> = vm
            .heap
            .get_string(args[0].as_non_null_ref()?)?
            .encode_utf16()
            .collect();
        let id = vm.heap.alloc_array(ArrayData::Char(chars));
        Ok(Some(Value::Ref(Some(id))))
    });
    n.register(
        "java/lang/String",
        "valueOf",
        "(I)Ljava/lang/String;",
        |vm, args| {
            let id = vm.heap.alloc_string(args[0].as_int()?.to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "valueOf",
        "(J)Ljava/lang/String;",
        |vm, args| {
            let id = vm.heap.alloc_string(args[0].as_long()?.to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "valueOf",
        "(Z)Ljava/lang/String;",
        |vm, args| {
            let id = vm.heap.alloc_string((args[0].as_int()? != 0).to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "valueOf",
        "(C)Ljava/lang/String;",
        |vm, args| {
            let ch = char::from_u32(args[0].as_int()? as u32).unwrap_or('\u{FFFD}');
            let id = vm.heap.alloc_string(ch.to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "toString",
        "()Ljava/lang/String;",
        |_vm, args| Ok(Some(args[0])),
    );
    n.register(
        "java/lang/String",
        "valueOf",
        "(F)Ljava/lang/String;",
        |vm, args| {
            let id = vm.heap.alloc_string(args[0].as_float()?.to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/String",
        "valueOf",
        "(Ljava/lang/Object;)Ljava/lang/String;",
        |vm, args| {
            let s = value_to_display_string(vm, args[0])?;
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    // --- StringBuffer ---
    n.register("java/lang/StringBuffer", "<init>", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap
            .set_native(this, StringBufferPayload { buf: String::new() });
        Ok(None)
    });
    n.register("java/lang/StringBuffer", "<init>", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let cap = args[1].as_int()?.max(0) as usize;
        vm.heap.set_native(
            this,
            StringBufferPayload {
                buf: String::with_capacity(cap),
            },
        );
        Ok(None)
    });
    n.register(
        "java/lang/StringBuffer",
        "<init>",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let init = match args[1].as_ref()? {
                Some(id) => vm.heap.get_string(id)?.to_string(),
                None => "null".to_string(),
            };
            vm.heap.set_native(this, StringBufferPayload { buf: init });
            Ok(None)
        },
    );
    for desc in [
        "(Ljava/lang/String;)Ljava/lang/StringBuffer;",
        "(Ljava/lang/Object;)Ljava/lang/StringBuffer;",
        "(I)Ljava/lang/StringBuffer;",
        "(J)Ljava/lang/StringBuffer;",
        "(F)Ljava/lang/StringBuffer;",
        "(D)Ljava/lang/StringBuffer;",
    ] {
        n.register("java/lang/StringBuffer", "append", desc, |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let piece = value_to_display_string(vm, args[1])?;
            append_sb(vm, this, &piece);
            Ok(Some(Value::Ref(Some(this))))
        });
    }
    n.register(
        "java/lang/StringBuffer",
        "append",
        "(C)Ljava/lang/StringBuffer;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let ch = char::from_u32(args[1].as_int()? as u32).unwrap_or('\u{FFFD}');
            append_sb(vm, this, &ch.to_string());
            Ok(Some(Value::Ref(Some(this))))
        },
    );
    n.register(
        "java/lang/StringBuffer",
        "append",
        "(Z)Ljava/lang/StringBuffer;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let s = if args[1].as_int()? != 0 { "true" } else { "false" };
            append_sb(vm, this, s);
            Ok(Some(Value::Ref(Some(this))))
        },
    );
    n.register(
        "java/lang/StringBuffer",
        "toString",
        "()Ljava/lang/String;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let s = vm
                .heap
                .get_native::<StringBufferPayload>(this)
                .map(|sb| sb.buf.clone())
                .unwrap_or_default();
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("java/lang/StringBuffer", "length", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let len = vm
            .heap
            .get_native::<StringBufferPayload>(this)
            .map(|sb| sb.buf.encode_utf16().count() as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(len)))
    });
    n.register("java/lang/StringBuffer", "setLength", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let new_len = args[1].as_int()?.max(0) as usize;
        if let Some(sb) = vm.heap.get_native_mut::<StringBufferPayload>(this) {
            let mut units: Vec<u16> = sb.buf.encode_utf16().collect();
            units.resize(new_len, 0);
            sb.buf = String::from_utf16_lossy(&units);
        }
        Ok(None)
    });

    // --- System ---
    n.register("java/lang/System", "currentTimeMillis", "()J", |_vm, _| {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Ok(Some(Value::Long(ms)))
    });
    n.register("java/lang/System", "gc", "()V", |vm, _| {
        vm.gc_collect();
        Ok(None)
    });
    n.register(
        "java/lang/System",
        "identityHashCode",
        "(Ljava/lang/Object;)I",
        |_vm, args| {
            let code = args[0].as_ref()?.map(|id| id.0 as i32).unwrap_or(0);
            Ok(Some(Value::Int(code)))
        },
    );
    n.register(
        "java/lang/System",
        "getProperty",
        "(Ljava/lang/String;)Ljava/lang/String;",
        |vm, args| {
            let key = vm.heap.get_string(args[0].as_non_null_ref()?)?;
            let val: Option<&str> = match key {
                "microedition.platform" => Some("SuperJ2ME-NokiaS40"),
                "microedition.encoding" => Some("UTF-8"),
                "microedition.configuration" => Some("CLDC-1.1"),
                "microedition.profiles" => Some("MIDP-2.0"),
                "microedition.locale" => Some("vi-VN"),
                _ => None,
            };
            Ok(Some(match val {
                Some(v) => Value::Ref(Some(vm.heap.alloc_string(v))),
                None => Value::NULL,
            }))
        },
    );
    n.register(
        "java/lang/System",
        "arraycopy",
        "(Ljava/lang/Object;ILjava/lang/Object;II)V",
        |vm, args| {
            let src_id = args[0].as_non_null_ref()?;
            let src_pos = args[1].as_int()?.max(0) as usize;
            let dst_id = args[2].as_non_null_ref()?;
            let dst_pos = args[3].as_int()?.max(0) as usize;
            let len = args[4].as_int()?.max(0) as usize;
            if len == 0 {
                return Ok(None);
            }
            let src_clone = vm.heap.get_array(src_id)?.clone();
            let dst = vm.heap.get_array_mut(dst_id)?;
            match (src_clone, dst) {
                (ArrayData::Byte(s), ArrayData::Byte(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Boolean(s), ArrayData::Boolean(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Char(s), ArrayData::Char(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Short(s), ArrayData::Short(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Int(s), ArrayData::Int(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Long(s), ArrayData::Long(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Float(s), ArrayData::Float(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Double(s), ArrayData::Double(d)) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                (ArrayData::Ref { data: s, .. }, ArrayData::Ref { data: d, .. }) => {
                    d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
                }
                _ => return Err(VmError::TypeMismatch("arraycopy array type mismatch")),
            }
            Ok(None)
        },
    );

    // --- Runtime ---
    n.register(
        "java/lang/Runtime",
        "getRuntime",
        "()Ljava/lang/Runtime;",
        |vm, _| {
            let id = vm.heap.alloc_instance("java/lang/Runtime");
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("java/lang/Runtime", "gc", "()V", |vm, _| {
        vm.gc_collect();
        Ok(None)
    });
    n.register("java/lang/Runtime", "freeMemory", "()J", |_vm, _| {
        Ok(Some(Value::Long(16 * 1024 * 1024)))
    });
    n.register("java/lang/Runtime", "totalMemory", "()J", |_vm, _| {
        Ok(Some(Value::Long(32 * 1024 * 1024)))
    });

    // --- Math ---
    n.register("java/lang/Math", "abs", "(I)I", |_vm, args| {
        Ok(Some(Value::Int(args[0].as_int()?.wrapping_abs())))
    });
    n.register("java/lang/Math", "abs", "(J)J", |_vm, args| {
        Ok(Some(Value::Long(args[0].as_long()?.wrapping_abs())))
    });
    n.register("java/lang/Math", "abs", "(F)F", |_vm, args| {
        Ok(Some(Value::Float(args[0].as_float()?.abs())))
    });
    n.register("java/lang/Math", "abs", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.abs())))
    });
    n.register("java/lang/Math", "min", "(II)I", |_vm, args| {
        Ok(Some(Value::Int(args[0].as_int()?.min(args[1].as_int()?))))
    });
    n.register("java/lang/Math", "max", "(II)I", |_vm, args| {
        Ok(Some(Value::Int(args[0].as_int()?.max(args[1].as_int()?))))
    });
    n.register("java/lang/Math", "sin", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.sin())))
    });
    n.register("java/lang/Math", "cos", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.cos())))
    });
    n.register("java/lang/Math", "tan", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.tan())))
    });
    n.register("java/lang/Math", "sqrt", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.sqrt())))
    });
    n.register("java/lang/Math", "floor", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.floor())))
    });
    n.register("java/lang/Math", "ceil", "(D)D", |_vm, args| {
        Ok(Some(Value::Double(args[0].as_double()?.ceil())))
    });

    // --- Integer & Long ---
    n.register("java/lang/Integer", "<init>", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("value".into(), args[1]);
        Ok(None)
    });
    n.register("java/lang/Integer", "intValue", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let v = vm
            .heap
            .get_instance(this)?
            .fields
            .get("value")
            .copied()
            .unwrap_or(Value::Int(0));
        Ok(Some(v))
    });
    n.register(
        "java/lang/Integer",
        "parseInt",
        "(Ljava/lang/String;)I",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim();
            let v = s
                .parse::<i32>()
                .map_err(|_| VmError::Internal(format!("NumberFormatException: {s}")))?;
            Ok(Some(Value::Int(v)))
        },
    );
    n.register(
        "java/lang/Integer",
        "parseInt",
        "(Ljava/lang/String;I)I",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim();
            let radix = args[1].as_int()? as u32;
            let v = i32::from_str_radix(s, radix)
                .map_err(|_| VmError::Internal(format!("NumberFormatException: {s}")))?;
            Ok(Some(Value::Int(v)))
        },
    );
    n.register(
        "java/lang/Integer",
        "toString",
        "(I)Ljava/lang/String;",
        |vm, args| {
            let id = vm.heap.alloc_string(args[0].as_int()?.to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/Integer",
        "valueOf",
        "(Ljava/lang/String;)Ljava/lang/Integer;",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim();
            let v = s
                .parse::<i32>()
                .map_err(|_| VmError::Internal(format!("NumberFormatException: {s}")))?;
            let id = vm.heap.alloc_instance("java/lang/Integer");
            vm.heap
                .get_instance_mut(id)?
                .fields
                .insert("value".into(), Value::Int(v));
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/lang/Byte",
        "parseByte",
        "(Ljava/lang/String;)B",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim();
            let v = s
                .parse::<i8>()
                .map_err(|_| VmError::Internal(format!("NumberFormatException: {s}")))?;
            Ok(Some(Value::Int(v as i32)))
        },
    );
    n.register("java/lang/Short", "<init>", "(S)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("value".into(), args[1]);
        Ok(None)
    });
    n.register("java/lang/Short", "shortValue", "()S", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let v = vm
            .heap
            .get_instance(this)?
            .fields
            .get("value")
            .copied()
            .unwrap_or(Value::Int(0));
        Ok(Some(v))
    });
    n.register(
        "java/lang/Short",
        "parseShort",
        "(Ljava/lang/String;)S",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim();
            let v = s
                .parse::<i16>()
                .map_err(|_| VmError::Internal(format!("NumberFormatException: {s}")))?;
            Ok(Some(Value::Int(v as i32)))
        },
    );
    n.register("java/lang/Character", "toLowerCase", "(C)C", |_vm, args| {
        let c = char::from_u32(args[0].as_int()? as u32)
            .and_then(|ch| ch.to_lowercase().next())
            .unwrap_or('\0');
        Ok(Some(Value::Int(c as i32)))
    });
    n.register("java/lang/Character", "toUpperCase", "(C)C", |_vm, args| {
        let c = char::from_u32(args[0].as_int()? as u32)
            .and_then(|ch| ch.to_uppercase().next())
            .unwrap_or('\0');
        Ok(Some(Value::Int(c as i32)))
    });
    n.register(
        "java/lang/Long",
        "parseLong",
        "(Ljava/lang/String;)J",
        |vm, args| {
            let s = vm.heap.get_string(args[0].as_non_null_ref()?)?.trim();
            let v = s
                .parse::<i64>()
                .map_err(|_| VmError::Internal(format!("NumberFormatException: {s}")))?;
            Ok(Some(Value::Long(v)))
        },
    );
    n.register(
        "java/lang/Long",
        "toString",
        "(J)Ljava/lang/String;",
        |vm, args| {
            let id = vm.heap.alloc_string(args[0].as_long()?.to_string());
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    // --- Thread ---
    n.register("java/lang/Thread", "<init>", "()V", |_vm, _args| Ok(None));
    n.register(
        "java/lang/Thread",
        "<init>",
        "(Ljava/lang/Runnable;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            vm.heap
                .get_instance_mut(this)?
                .fields
                .insert("target".into(), args[1]);
            Ok(None)
        },
    );
    n.register(
        "java/lang/Thread",
        "<init>",
        "(Ljava/lang/Runnable;Ljava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inst = vm.heap.get_instance_mut(this)?;
            inst.fields.insert("target".into(), args[1]);
            inst.fields.insert("name".into(), args[2]);
            Ok(None)
        },
    );
    n.register("java/lang/Thread", "start", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let target = vm
            .heap
            .get_instance(this)?
            .fields
            .get("target")
            .and_then(|v| v.as_ref().ok().flatten())
            .unwrap_or(this);
        let target_class = vm.heap.get(target)?.class_name();
        let tid = vm.spawn_thread(
            format!("Thread-{}", this.0),
            Some(this),
            &target_class,
            "run",
            "()V",
            &[Value::Ref(Some(target))],
        )?;
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("tid".into(), Value::Int(tid.0 as i32));
        Ok(None)
    });
    n.register("java/lang/Thread", "sleep", "(J)V", |vm, args| {
        let ms = args[0].as_long()?.max(0) as u64;
        vm.sleep_current_thread(ms);
        Ok(None)
    });
    n.register("java/lang/Thread", "yield", "()V", |_vm, _| Ok(None));
    n.register("java/lang/Thread", "setPriority", "(I)V", |_vm, _| Ok(None));
    n.register("java/lang/Thread", "isAlive", "()Z", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let alive = vm
            .threads
            .iter()
            .any(|t| t.java_obj == Some(this) && t.state != ThreadState::Finished);
        Ok(Some(Value::Int(i32::from(alive))))
    });
    n.register(
        "java/lang/Thread",
        "currentThread",
        "()Ljava/lang/Thread;",
        |vm, _| {
            if let Some(obj) = vm.current_thread().java_obj {
                return Ok(Some(Value::Ref(Some(obj))));
            }
            let obj = vm.heap.alloc_instance("java/lang/Thread");
            vm.current_thread_mut().java_obj = Some(obj);
            Ok(Some(Value::Ref(Some(obj))))
        },
    );

    // --- Throwable / Exception ---
    for cls in [
        "java/lang/Throwable",
        "java/lang/Exception",
        "java/lang/RuntimeException",
        "java/io/IOException",
        "java/lang/IllegalArgumentException",
        "java/lang/NullPointerException",
    ] {
        n.register(cls, "<init>", "()V", |_vm, _args| Ok(None));
        n.register(cls, "<init>", "(Ljava/lang/String;)V", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            vm.heap
                .get_instance_mut(this)?
                .fields
                .insert("detailMessage".into(), args[1]);
            Ok(None)
        });
        n.register(cls, "getMessage", "()Ljava/lang/String;", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let msg = vm
                .heap
                .get_instance(this)?
                .fields
                .get("detailMessage")
                .copied()
                .unwrap_or(Value::NULL);
            Ok(Some(msg))
        });
        n.register(cls, "toString", "()Ljava/lang/String;", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let cname = vm.heap.get(this)?.class_name().replace('/', ".");
            let msg = vm
                .heap
                .get_instance(this)?
                .fields
                .get("detailMessage")
                .copied()
                .and_then(|v| v.as_ref().ok().flatten())
                .and_then(|id| vm.heap.get_string(id).ok().map(str::to_string));
            let s = match msg {
                Some(m) => format!("{cname}: {m}"),
                None => cname,
            };
            let id = vm.heap.alloc_string(s);
            Ok(Some(Value::Ref(Some(id))))
        });
        n.register(cls, "printStackTrace", "()V", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let cname = vm.heap.get(this)?.class_name();
            let trace = vm
                .heap
                .get_instance(this)?
                .fields
                .get("stackTrace")
                .and_then(|v| v.as_ref().ok().flatten())
                .and_then(|id| vm.heap.get_string(id).ok())
                .map(str::to_string)
                .unwrap_or_default();
            vm.stdout.push(format!("[Exception] {cname}\n{trace}"));
            Ok(None)
        });
    }
}

fn append_sb(vm: &mut Vm, this: ObjectId, piece: &str) {
    if let Some(sb) = vm.heap.get_native_mut::<StringBufferPayload>(this) {
        sb.buf.push_str(piece);
    } else {
        vm.heap.set_native(
            this,
            StringBufferPayload {
                buf: piece.to_string(),
            },
        );
    }
}

fn bytes_array_to_string(vm: &Vm, arr_id: ObjectId, off: usize, len: usize) -> VmResult<String> {
    match vm.heap.get_array(arr_id)? {
        ArrayData::Byte(v) => {
            let start = off.min(v.len());
            let end = start.saturating_add(len).min(v.len());
            let raw: Vec<u8> = v[start..end].iter().map(|&b| b as u8).collect();
            Ok(String::from_utf8_lossy(&raw).into_owned())
        }
        _ => Err(VmError::TypeMismatch("expected byte[]")),
    }
}

fn chars_array_to_string(vm: &Vm, arr_id: ObjectId, off: usize, len: usize) -> VmResult<String> {
    match vm.heap.get_array(arr_id)? {
        ArrayData::Char(v) => {
            let start = off.min(v.len());
            let end = start.saturating_add(len).min(v.len());
            Ok(String::from_utf16_lossy(&v[start..end]))
        }
        _ => Err(VmError::TypeMismatch("expected char[]")),
    }
}

fn value_to_display_string(vm: &Vm, val: Value) -> VmResult<String> {
    Ok(match val {
        Value::Int(v) => v.to_string(),
        Value::Long(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Double(v) => v.to_string(),
        Value::ReturnAddress(a) => format!("ret@{a}"),
        Value::Ref(None) => "null".to_string(),
        Value::Ref(Some(id)) => match vm.heap.get(id)? {
            HeapObject::StringObj(s) => s.clone(),
            other => format!("{}@{:x}", other.class_name().replace('/', "."), id.0),
        },
    })
}
