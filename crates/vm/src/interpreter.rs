use superj2me_classfile::constant_pool::Constant;
use superj2me_classfile::descriptor::MethodDescriptor;
use crate::error::{VmError, VmResult};
use crate::frame::Frame;
use crate::heap::{ArrayData, HeapObject};
use crate::scheduler::ThreadState;
use crate::value::{ObjectId, Value};
use crate::Vm;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepOutcome {
    Continue,
    Yielded,
    Finished(Option<Value>),
}

impl Vm {
    pub fn step_one(&mut self) -> VmResult<StepOutcome> {
        let Some(frame) = self.current_frames().last() else {
            return Ok(StepOutcome::Finished(None));
        };
        let op_pc = frame.pc;
        match self.step_one_inner(op_pc) {
            Ok(outcome) => Ok(outcome),
            Err(VmError::NullPointerException) => {
                let exc = self.heap.alloc_instance("java/lang/NullPointerException");
                self.throw_exception(exc, op_pc)?;
                Ok(StepOutcome::Continue)
            }
            Err(VmError::ArrayIndexOutOfBounds { .. }) => {
                let exc = self.heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                self.throw_exception(exc, op_pc)?;
                Ok(StepOutcome::Continue)
            }
            Err(VmError::ArithmeticException(_)) => {
                let exc = self.heap.alloc_instance("java/lang/ArithmeticException");
                self.throw_exception(exc, op_pc)?;
                Ok(StepOutcome::Continue)
            }
            Err(VmError::ClassCastException { .. }) => {
                let exc = self.heap.alloc_instance("java/lang/ClassCastException");
                self.throw_exception(exc, op_pc)?;
                Ok(StepOutcome::Continue)
            }
            Err(VmError::Internal(msg)) if msg.contains("Exception") => {
                let exc_cls = if msg.starts_with("IOException") || msg.starts_with("EOFException") {
                    "java/io/IOException"
                } else if msg.starts_with("RecordStore") {
                    "javax/microedition/rms/RecordStoreException"
                } else if msg.starts_with("NumberFormatException") {
                    "java/lang/NumberFormatException"
                } else {
                    "java/lang/Exception"
                };
                let exc = self.heap.alloc_instance(exc_cls);
                let msg_id = self.heap.alloc_string(msg);
                let _ = self
                    .heap
                    .get_instance_mut(exc)
                    .map(|i| i.fields.insert("detailMessage".into(), Value::Ref(Some(msg_id))));
                self.throw_exception(exc, op_pc)?;
                Ok(StepOutcome::Continue)
            }
            Err(e) => Err(e),
        }
    }

    fn step_one_inner(&mut self, op_pc: usize) -> VmResult<StepOutcome> {
        let Some(frame) = self.current_frames_mut().last_mut() else {
            return Ok(StepOutcome::Finished(None));
        };

        let opcode = frame.read_u8()?;

        match opcode {
            // --- Constants ---
            0x00 => {} // nop
            0x01 => frame.push(Value::NULL), // aconst_null
            0x02 => frame.push(Value::Int(-1)), // iconst_m1
            0x03 => frame.push(Value::Int(0)),  // iconst_0
            0x04 => frame.push(Value::Int(1)),  // iconst_1
            0x05 => frame.push(Value::Int(2)),  // iconst_2
            0x06 => frame.push(Value::Int(3)),  // iconst_3
            0x07 => frame.push(Value::Int(4)),  // iconst_4
            0x08 => frame.push(Value::Int(5)),  // iconst_5
            0x09 => frame.push(Value::Long(0)), // lconst_0
            0x0A => frame.push(Value::Long(1)), // lconst_1
            0x0B => frame.push(Value::Float(0.0)), // fconst_0
            0x0C => frame.push(Value::Float(1.0)), // fconst_1
            0x0D => frame.push(Value::Float(2.0)), // fconst_2
            0x0E => frame.push(Value::Double(0.0)), // dconst_0
            0x0F => frame.push(Value::Double(1.0)), // dconst_1
            0x10 => {
                let b = frame.read_i8()?;
                frame.push(Value::Int(b as i32));
            } // bipush
            0x11 => {
                let s = frame.read_i16()?;
                frame.push(Value::Int(s as i32));
            } // sipush
            0x12 => {
                let idx = frame.read_u8()? as u16;
                self.op_ldc(idx)?;
            } // ldc
            0x13 => {
                let idx = frame.read_u16()?;
                self.op_ldc(idx)?;
            } // ldc_w
            0x14 => {
                let idx = frame.read_u16()?;
                self.op_ldc2(idx)?;
            } // ldc2_w

            // --- Loads ---
            0x15 | 0x16 | 0x17 | 0x18 | 0x19 => {
                let idx = frame.read_u8()? as usize;
                let v = frame.get_local(idx)?;
                frame.push(v);
            }
            0x1A..=0x1D => {
                let v = frame.get_local((opcode - 0x1A) as usize)?;
                frame.push(v);
            } // iload_0..3
            0x1E..=0x21 => {
                let v = frame.get_local((opcode - 0x1E) as usize)?;
                frame.push(v);
            } // lload_0..3
            0x22..=0x25 => {
                let v = frame.get_local((opcode - 0x22) as usize)?;
                frame.push(v);
            } // fload_0..3
            0x26..=0x29 => {
                let v = frame.get_local((opcode - 0x26) as usize)?;
                frame.push(v);
            } // dload_0..3
            0x2A..=0x2D => {
                let v = frame.get_local((opcode - 0x2A) as usize)?;
                frame.push(v);
            } // aload_0..3

            // --- Array loads ---
            0x2E..=0x35 => {
                let idx = frame.pop()?.as_int()?;
                let arr_id = frame.pop()?.as_non_null_ref()?;
                let val = self.array_load(arr_id, idx, opcode)?;
                self.current_frame_mut()?.push(val);
            }

            // --- Stores ---
            0x36 | 0x37 | 0x38 | 0x39 | 0x3A => {
                let idx = frame.read_u8()? as usize;
                let v = frame.pop()?;
                frame.set_local(idx, v)?;
            }
            0x3B..=0x3E => {
                let v = frame.pop()?;
                frame.set_local((opcode - 0x3B) as usize, v)?;
            } // istore_0..3
            0x3F..=0x42 => {
                let v = frame.pop()?;
                frame.set_local((opcode - 0x3F) as usize, v)?;
            } // lstore_0..3
            0x43..=0x46 => {
                let v = frame.pop()?;
                frame.set_local((opcode - 0x43) as usize, v)?;
            } // fstore_0..3
            0x47..=0x4A => {
                let v = frame.pop()?;
                frame.set_local((opcode - 0x47) as usize, v)?;
            } // dstore_0..3
            0x4B..=0x4E => {
                let v = frame.pop()?;
                frame.set_local((opcode - 0x4B) as usize, v)?;
            } // astore_0..3

            // --- Array stores ---
            0x4F..=0x56 => {
                let val = frame.pop()?;
                let idx = frame.pop()?.as_int()?;
                let arr_id = frame.pop()?.as_non_null_ref()?;
                self.array_store(arr_id, idx, val, opcode)?;
            }

            // --- Stack ---
            0x57 => {
                frame.pop()?;
            } // pop
            0x58 => {
                let v1 = frame.pop()?;
                if !v1.is_category2() {
                    frame.pop()?;
                }
            } // pop2
            0x59 => {
                let v = frame.pop()?;
                frame.push(v);
                frame.push(v);
            } // dup
            0x5A => {
                let v1 = frame.pop()?;
                let v2 = frame.pop()?;
                frame.push(v1);
                frame.push(v2);
                frame.push(v1);
            } // dup_x1
            0x5B => {
                let v1 = frame.pop()?;
                let v2 = frame.pop()?;
                if v2.is_category2() {
                    frame.push(v1);
                    frame.push(v2);
                    frame.push(v1);
                } else {
                    let v3 = frame.pop()?;
                    frame.push(v1);
                    frame.push(v3);
                    frame.push(v2);
                    frame.push(v1);
                }
            } // dup_x2
            0x5C => {
                let v1 = frame.pop()?;
                if v1.is_category2() {
                    frame.push(v1);
                    frame.push(v1);
                } else {
                    let v2 = frame.pop()?;
                    frame.push(v2);
                    frame.push(v1);
                    frame.push(v2);
                    frame.push(v1);
                }
            } // dup2
            0x5D => {
                let v1 = frame.pop()?;
                if v1.is_category2() {
                    let v2 = frame.pop()?;
                    frame.push(v1);
                    frame.push(v2);
                    frame.push(v1);
                } else {
                    let v2 = frame.pop()?;
                    let v3 = frame.pop()?;
                    frame.push(v2);
                    frame.push(v1);
                    frame.push(v3);
                    frame.push(v2);
                    frame.push(v1);
                }
            } // dup2_x1
            0x5E => {
                let v1 = frame.pop()?;
                if v1.is_category2() {
                    let v2 = frame.pop()?;
                    if v2.is_category2() {
                        frame.push(v1);
                        frame.push(v2);
                        frame.push(v1);
                    } else {
                        let v3 = frame.pop()?;
                        frame.push(v1);
                        frame.push(v3);
                        frame.push(v2);
                        frame.push(v1);
                    }
                } else {
                    let v2 = frame.pop()?;
                    let v3 = frame.pop()?;
                    if v3.is_category2() {
                        frame.push(v2);
                        frame.push(v1);
                        frame.push(v3);
                        frame.push(v2);
                        frame.push(v1);
                    } else {
                        let v4 = frame.pop()?;
                        frame.push(v2);
                        frame.push(v1);
                        frame.push(v4);
                        frame.push(v3);
                        frame.push(v2);
                        frame.push(v1);
                    }
                }
            } // dup2_x2
            0x5F => {
                let v1 = frame.pop()?;
                let v2 = frame.pop()?;
                frame.push(v1);
                frame.push(v2);
            } // swap

            // --- Arithmetic ---
            0x60 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a.wrapping_add(b))); }
            0x61 => { let b = frame.pop()?.as_long()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a.wrapping_add(b))); }
            0x62 => { let b = frame.pop()?.as_float()?; let a = frame.pop()?.as_float()?; frame.push(Value::Float(a + b)); }
            0x63 => { let b = frame.pop()?.as_double()?; let a = frame.pop()?.as_double()?; frame.push(Value::Double(a + b)); }
            0x64 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a.wrapping_sub(b))); }
            0x65 => { let b = frame.pop()?.as_long()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a.wrapping_sub(b))); }
            0x66 => { let b = frame.pop()?.as_float()?; let a = frame.pop()?.as_float()?; frame.push(Value::Float(a - b)); }
            0x67 => { let b = frame.pop()?.as_double()?; let a = frame.pop()?.as_double()?; frame.push(Value::Double(a - b)); }
            0x68 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a.wrapping_mul(b))); }
            0x69 => { let b = frame.pop()?.as_long()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a.wrapping_mul(b))); }
            0x6A => { let b = frame.pop()?.as_float()?; let a = frame.pop()?.as_float()?; frame.push(Value::Float(a * b)); }
            0x6B => { let b = frame.pop()?.as_double()?; let a = frame.pop()?.as_double()?; frame.push(Value::Double(a * b)); }
            0x6C => {
                let b = frame.pop()?.as_int()?;
                let a = frame.pop()?.as_int()?;
                if b == 0 {
                    return Err(VmError::ArithmeticException("/ by zero"));
                }
                frame.push(Value::Int(a.wrapping_div(b)));
            }
            0x6D => {
                let b = frame.pop()?.as_long()?;
                let a = frame.pop()?.as_long()?;
                if b == 0 {
                    return Err(VmError::ArithmeticException("/ by zero"));
                }
                frame.push(Value::Long(a.wrapping_div(b)));
            }
            0x6E => { let b = frame.pop()?.as_float()?; let a = frame.pop()?.as_float()?; frame.push(Value::Float(a / b)); }
            0x6F => { let b = frame.pop()?.as_double()?; let a = frame.pop()?.as_double()?; frame.push(Value::Double(a / b)); }
            0x70 => {
                let b = frame.pop()?.as_int()?;
                let a = frame.pop()?.as_int()?;
                if b == 0 {
                    return Err(VmError::ArithmeticException("/ by zero"));
                }
                frame.push(Value::Int(a.wrapping_rem(b)));
            }
            0x71 => {
                let b = frame.pop()?.as_long()?;
                let a = frame.pop()?.as_long()?;
                if b == 0 {
                    return Err(VmError::ArithmeticException("/ by zero"));
                }
                frame.push(Value::Long(a.wrapping_rem(b)));
            }
            0x72 => { let b = frame.pop()?.as_float()?; let a = frame.pop()?.as_float()?; frame.push(Value::Float(a % b)); }
            0x73 => { let b = frame.pop()?.as_double()?; let a = frame.pop()?.as_double()?; frame.push(Value::Double(a % b)); }
            0x74 => { let a = frame.pop()?.as_int()?; frame.push(Value::Int(a.wrapping_neg())); }
            0x75 => { let a = frame.pop()?.as_long()?; frame.push(Value::Long(a.wrapping_neg())); }
            0x76 => { let a = frame.pop()?.as_float()?; frame.push(Value::Float(-a)); }
            0x77 => { let a = frame.pop()?.as_double()?; frame.push(Value::Double(-a)); }

            // --- Bitwise & Shifts ---
            0x78 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a.wrapping_shl((b & 0x1F) as u32))); }
            0x79 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a.wrapping_shl((b & 0x3F) as u32))); }
            0x7A => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a.wrapping_shr((b & 0x1F) as u32))); }
            0x7B => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a.wrapping_shr((b & 0x3F) as u32))); }
            0x7C => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(((a as u32).wrapping_shr((b & 0x1F) as u32)) as i32)); }
            0x7D => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(((a as u64).wrapping_shr((b & 0x3F) as u32)) as i64)); }
            0x7E => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a & b)); }
            0x7F => { let b = frame.pop()?.as_long()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a & b)); }
            0x80 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a | b)); }
            0x81 => { let b = frame.pop()?.as_long()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a | b)); }
            0x82 => { let b = frame.pop()?.as_int()?; let a = frame.pop()?.as_int()?; frame.push(Value::Int(a ^ b)); }
            0x83 => { let b = frame.pop()?.as_long()?; let a = frame.pop()?.as_long()?; frame.push(Value::Long(a ^ b)); }
            0x84 => {
                let idx = frame.read_u8()? as usize;
                let inc = frame.read_i8()? as i32;
                let v = frame.get_local(idx)?.as_int()?;
                frame.set_local(idx, Value::Int(v.wrapping_add(inc)))?;
            }

            // --- Conversions ---
            0x85 => { let v = frame.pop()?.as_int()?; frame.push(Value::Long(v as i64)); }
            0x86 => { let v = frame.pop()?.as_int()?; frame.push(Value::Float(v as f32)); }
            0x87 => { let v = frame.pop()?.as_int()?; frame.push(Value::Double(v as f64)); }
            0x88 => { let v = frame.pop()?.as_long()?; frame.push(Value::Int(v as i32)); }
            0x89 => { let v = frame.pop()?.as_long()?; frame.push(Value::Float(v as f32)); }
            0x8A => { let v = frame.pop()?.as_long()?; frame.push(Value::Double(v as f64)); }
            0x8B => { let v = frame.pop()?.as_float()?; frame.push(Value::Int(v as i32)); }
            0x8C => { let v = frame.pop()?.as_float()?; frame.push(Value::Long(v as i64)); }
            0x8D => { let v = frame.pop()?.as_float()?; frame.push(Value::Double(v as f64)); }
            0x8E => { let v = frame.pop()?.as_double()?; frame.push(Value::Int(v as i32)); }
            0x8F => { let v = frame.pop()?.as_double()?; frame.push(Value::Long(v as i64)); }
            0x90 => { let v = frame.pop()?.as_double()?; frame.push(Value::Float(v as f32)); }
            0x91 => { let v = frame.pop()?.as_int()?; frame.push(Value::Int((v as i8) as i32)); }
            0x92 => { let v = frame.pop()?.as_int()?; frame.push(Value::Int((v as u16) as i32)); }
            0x93 => { let v = frame.pop()?.as_int()?; frame.push(Value::Int((v as i16) as i32)); }

            // --- Comparisons ---
            0x94 => {
                let b = frame.pop()?.as_long()?;
                let a = frame.pop()?.as_long()?;
                frame.push(Value::Int(a.cmp(&b) as i32));
            }
            0x95 | 0x96 => {
                let b = frame.pop()?.as_float()?;
                let a = frame.pop()?.as_float()?;
                let res = if a.is_nan() || b.is_nan() {
                    if opcode == 0x95 { -1 } else { 1 }
                } else if a > b {
                    1
                } else if a < b {
                    -1
                } else {
                    0
                };
                frame.push(Value::Int(res));
            }
            0x97 | 0x98 => {
                let b = frame.pop()?.as_double()?;
                let a = frame.pop()?.as_double()?;
                let res = if a.is_nan() || b.is_nan() {
                    if opcode == 0x97 { -1 } else { 1 }
                } else if a > b {
                    1
                } else if a < b {
                    -1
                } else {
                    0
                };
                frame.push(Value::Int(res));
            }

            // --- Conditional branches ---
            0x99..=0x9E => {
                let offset = frame.read_i16()? as isize;
                let v = frame.pop()?.as_int()?;
                let cond = match opcode {
                    0x99 => v == 0,
                    0x9A => v != 0,
                    0x9B => v < 0,
                    0x9C => v >= 0,
                    0x9D => v > 0,
                    0x9E => v <= 0,
                    _ => unreachable!(),
                };
                if cond {
                    frame.pc = (op_pc as isize + offset) as usize;
                }
            }
            0x9F..=0xA4 => {
                let offset = frame.read_i16()? as isize;
                let b = frame.pop()?.as_int()?;
                let a = frame.pop()?.as_int()?;
                let cond = match opcode {
                    0x9F => a == b,
                    0xA0 => a != b,
                    0xA1 => a < b,
                    0xA2 => a >= b,
                    0xA3 => a > b,
                    0xA4 => a <= b,
                    _ => unreachable!(),
                };
                if cond {
                    frame.pc = (op_pc as isize + offset) as usize;
                }
            }
            0xA5 | 0xA6 => {
                let offset = frame.read_i16()? as isize;
                let b = frame.pop()?.as_ref()?;
                let a = frame.pop()?.as_ref()?;
                let cond = if opcode == 0xA5 { a == b } else { a != b };
                if cond {
                    frame.pc = (op_pc as isize + offset) as usize;
                }
            }
            0xA7 => {
                let offset = frame.read_i16()? as isize;
                frame.pc = (op_pc as isize + offset) as usize;
            }
            0xA8 => {
                let offset = frame.read_i16()? as isize;
                let ret_addr = frame.pc;
                frame.push(Value::ReturnAddress(ret_addr));
                frame.pc = (op_pc as isize + offset) as usize;
            }
            0xA9 => {
                let idx = frame.read_u8()? as usize;
                if let Value::ReturnAddress(target) = frame.get_local(idx)? {
                    frame.pc = target;
                } else {
                    return Err(VmError::TypeMismatch("expected returnAddress"));
                }
            }
            0xAA => {
                let pad = (4 - (frame.pc % 4)) % 4;
                frame.pc += pad;
                let default_off = frame.read_i32()? as isize;
                let low = frame.read_i32()?;
                let high = frame.read_i32()?;
                let key = frame.pop()?.as_int()?;
                let count = (high - low + 1) as usize;
                let mut target_off = default_off;
                for i in 0..count {
                    let off = frame.read_i32()? as isize;
                    if key == low + i as i32 {
                        target_off = off;
                    }
                }
                frame.pc = (op_pc as isize + target_off) as usize;
            }
            0xAB => {
                let pad = (4 - (frame.pc % 4)) % 4;
                frame.pc += pad;
                let default_off = frame.read_i32()? as isize;
                let npairs = frame.read_i32()? as usize;
                let key = frame.pop()?.as_int()?;
                let mut target_off = default_off;
                for _ in 0..npairs {
                    let m = frame.read_i32()?;
                    let off = frame.read_i32()? as isize;
                    if key == m {
                        target_off = off;
                    }
                }
                frame.pc = (op_pc as isize + target_off) as usize;
            }

            // --- Returns ---
            0xAC..=0xB0 => {
                let ret_val = frame.pop()?;
                self.current_frames_mut().pop();
                if let Some(caller) = self.current_frames_mut().last_mut() {
                    caller.push(ret_val);
                } else {
                    self.current_thread_mut().state = ThreadState::Finished;
                    return Ok(StepOutcome::Finished(Some(ret_val)));
                }
            }
            0xB1 => {
                self.current_frames_mut().pop();
                if self.current_frames().is_empty() {
                    self.current_thread_mut().state = ThreadState::Finished;
                    return Ok(StepOutcome::Finished(None));
                }
            }

            // --- Fields ---
            0xB2 => {
                let idx = frame.read_u16()?;
                let (cname, fname, fdesc) = self.member_ref(idx)?;
                self.ensure_initialized(&cname)?;
                let fkey = format!("{fname}:{fdesc}");
                let val = self
                    .class_loader
                    .get_loaded(&cname)
                    .and_then(|lc| lc.static_fields.get(&fkey).copied())
                    .or_else(|| self.get_native_static_field(&cname, &fname))
                    .unwrap_or_else(|| Value::default_for_descriptor(&fdesc));
                self.current_frame_mut()?.push(val);
            }
            0xB3 => {
                let idx = frame.read_u16()?;
                let val = frame.pop()?;
                let (cname, fname, fdesc) = self.member_ref(idx)?;
                self.ensure_initialized(&cname)?;
                let fkey = format!("{fname}:{fdesc}");
                if let Some(lc) = self.class_loader.get_loaded_mut(&cname) {
                    lc.static_fields.insert(fkey, val);
                } else {
                    self.set_native_static_field(&cname, &fname, val);
                }
            }
            0xB4 => {
                let idx = frame.read_u16()?;
                let obj_id = frame.pop()?.as_non_null_ref()?;
                let (_, fname, fdesc) = self.member_ref(idx)?;
                let fkey = format!("{fname}:{fdesc}");
                let val = match self.heap.get(obj_id)? {
                    HeapObject::Instance(inst) => inst
                        .fields
                        .get(&fkey)
                        .copied()
                        .unwrap_or_else(|| Value::default_for_descriptor(&fdesc)),
                    _ => return Err(VmError::TypeMismatch("getfield on non-instance")),
                };
                self.current_frame_mut()?.push(val);
            }
            0xB5 => {
                let idx = frame.read_u16()?;
                let val = frame.pop()?;
                let obj_id = frame.pop()?.as_non_null_ref()?;
                let (_, fname, fdesc) = self.member_ref(idx)?;
                let fkey = format!("{fname}:{fdesc}");
                let inst = self.heap.get_instance_mut(obj_id)?;
                inst.fields.insert(fkey, val);
            }

            // --- Invokes ---
            0xB6 => {
                let idx = frame.read_u16()?;
                let (cname, mname, mdesc) = self.member_ref(idx)?;
                self.invoke_method(&cname, &mname, &mdesc, InvokeKind::Virtual, op_pc)?;
                if self.current_thread().state != ThreadState::Runnable {
                    return Ok(StepOutcome::Yielded);
                }
            }
            0xB7 => {
                let idx = frame.read_u16()?;
                let (cname, mname, mdesc) = self.member_ref(idx)?;
                self.invoke_method(&cname, &mname, &mdesc, InvokeKind::Special, op_pc)?;
                if self.current_thread().state != ThreadState::Runnable {
                    return Ok(StepOutcome::Yielded);
                }
            }
            0xB8 => {
                let idx = frame.read_u16()?;
                let (cname, mname, mdesc) = self.member_ref(idx)?;
                self.invoke_method(&cname, &mname, &mdesc, InvokeKind::Static, op_pc)?;
                if self.current_thread().state != ThreadState::Runnable {
                    return Ok(StepOutcome::Yielded);
                }
            }
            0xB9 => {
                let idx = frame.read_u16()?;
                let _count = frame.read_u8()?;
                let _zero = frame.read_u8()?;
                let (cname, mname, mdesc) = self.member_ref(idx)?;
                self.invoke_method(&cname, &mname, &mdesc, InvokeKind::Virtual, op_pc)?;
                if self.current_thread().state != ThreadState::Runnable {
                    return Ok(StepOutcome::Yielded);
                }
            }

            // --- Objects & Arrays ---
            0xBB => {
                let idx = frame.read_u16()?;
                let cname = self.class_ref(idx)?;
                self.ensure_initialized(&cname)?;
                let id = if cname == "java/lang/String" {
                    self.heap.alloc_string(String::new())
                } else {
                    self.heap.alloc_instance(cname)
                };
                self.current_frame_mut()?.push(Value::Ref(Some(id)));
            }
            0xBC => {
                let atype = frame.read_u8()?;
                let count = frame.pop()?.as_int()?;
                if count < 0 {
                    return Err(VmError::NegativeArraySize(count));
                }
                let n = count as usize;
                let data = match atype {
                    4 => ArrayData::Boolean(vec![0; n]),
                    5 => ArrayData::Char(vec![0; n]),
                    6 => ArrayData::Float(vec![0.0; n]),
                    7 => ArrayData::Double(vec![0.0; n]),
                    8 => ArrayData::Byte(vec![0; n]),
                    9 => ArrayData::Short(vec![0; n]),
                    10 => ArrayData::Int(vec![0; n]),
                    11 => ArrayData::Long(vec![0; n]),
                    _ => return Err(VmError::Internal(format!("invalid newarray atype {atype}"))),
                };
                let id = self.heap.alloc_array(data);
                self.current_frame_mut()?.push(Value::Ref(Some(id)));
            }
            0xBD => {
                let idx = frame.read_u16()?;
                let count = frame.pop()?.as_int()?;
                if count < 0 {
                    return Err(VmError::NegativeArraySize(count));
                }
                let elem_type = self.class_ref(idx)?;
                let id = self.heap.alloc_array(ArrayData::Ref {
                    elem_type,
                    data: vec![None; count as usize],
                });
                self.current_frame_mut()?.push(Value::Ref(Some(id)));
            }
            0xBE => {
                let arr_id = frame.pop()?.as_non_null_ref()?;
                let len = self.heap.get_array(arr_id)?.len() as i32;
                self.current_frame_mut()?.push(Value::Int(len));
            }
            0xBF => {
                let exc_id = frame.pop()?.as_non_null_ref()?;
                self.throw_exception(exc_id, op_pc)?;
            }
            0xC0 => {
                let idx = frame.read_u16()?;
                let target = self.class_ref(idx)?;
                let val = *self
                    .current_frame_mut()?
                    .stack
                    .last()
                    .ok_or(VmError::StackUnderflow)?;
                if let Some(obj_id) = val.as_ref()? {
                    let obj_class = self.heap.get(obj_id)?.class_name();
                    if !self.class_loader.is_assignable_from(&obj_class, &target) {
                        return Err(VmError::ClassCastException {
                            from: obj_class,
                            to: target,
                        });
                    }
                }
            }
            0xC1 => {
                let idx = frame.read_u16()?;
                let target = self.class_ref(idx)?;
                let val = self.current_frame_mut()?.pop()?;
                let res = if let Some(obj_id) = val.as_ref()? {
                    let obj_class = self.heap.get(obj_id)?.class_name();
                    i32::from(self.class_loader.is_assignable_from(&obj_class, &target))
                } else {
                    0
                };
                self.current_frame_mut()?.push(Value::Int(res));
            }
            0xC2 => {
                // monitorenter
                let obj = frame.pop()?.as_non_null_ref()?;
                if !self.monitor_enter(obj) {
                    // Rewind PC and re-push obj so when unblocked, monitorenter retries cleanly
                    let f = self.current_frame_mut()?;
                    f.pc = op_pc;
                    f.push(Value::Ref(Some(obj)));
                    self.current_thread_mut().state = ThreadState::WaitingMonitor(obj);
                    return Ok(StepOutcome::Yielded);
                }
            }
            0xC3 => {
                // monitorexit
                let obj = frame.pop()?.as_non_null_ref()?;
                self.monitor_exit(obj);
            }
            0xC4 => {
                let sub_op = frame.read_u8()?;
                let idx = frame.read_u16()? as usize;
                match sub_op {
                    0x15..=0x19 => {
                        let v = frame.get_local(idx)?;
                        frame.push(v);
                    }
                    0x36..=0x3A => {
                        let v = frame.pop()?;
                        frame.set_local(idx, v)?;
                    }
                    0x84 => {
                        let inc = frame.read_i16()? as i32;
                        let v = frame.get_local(idx)?.as_int()?;
                        frame.set_local(idx, Value::Int(v.wrapping_add(inc)))?;
                    }
                    other => return Err(VmError::UnsupportedOpcode(other)),
                }
            }
            0xC5 => {
                let idx = frame.read_u16()?;
                let dims = frame.read_u8()? as usize;
                let desc = self.class_ref(idx)?;
                let mut counts = vec![0i32; dims];
                for i in (0..dims).rev() {
                    counts[i] = self.current_frame_mut()?.pop()?.as_int()?;
                    if counts[i] < 0 {
                        return Err(VmError::NegativeArraySize(counts[i]));
                    }
                }
                let id = self.alloc_multi_array(&desc, &counts)?;
                self.current_frame_mut()?.push(Value::Ref(Some(id)));
            }
            0xC6 | 0xC7 => {
                let offset = frame.read_i16()? as isize;
                let v = frame.pop()?.as_ref()?;
                let cond = if opcode == 0xC6 { v.is_none() } else { v.is_some() };
                if cond {
                    frame.pc = (op_pc as isize + offset) as usize;
                }
            }
            0xC8 => {
                let offset = frame.read_i32()? as isize;
                frame.pc = (op_pc as isize + offset) as usize;
            }
            other => return Err(VmError::UnsupportedOpcode(other)),
        }

        Ok(StepOutcome::Continue)
    }

    pub(crate) fn current_frame_mut(&mut self) -> VmResult<&mut Frame> {
        self.current_frames_mut()
            .last_mut()
            .ok_or_else(|| VmError::Internal("empty call stack".into()))
    }

    fn member_ref(&self, idx: u16) -> VmResult<(String, String, String)> {
        let frame = self
            .current_frames()
            .last()
            .ok_or_else(|| VmError::Internal("empty call stack".into()))?;
        let (c, n, d) = frame.class.constant_pool.get_member_ref(idx)?;
        Ok((c.to_string(), n.to_string(), d.to_string()))
    }

    fn class_ref(&self, idx: u16) -> VmResult<String> {
        let frame = self
            .current_frames()
            .last()
            .ok_or_else(|| VmError::Internal("empty call stack".into()))?;
        Ok(frame.class.constant_pool.get_class_name(idx)?.to_string())
    }

    fn op_ldc(&mut self, idx: u16) -> VmResult<()> {
        let cp = &self.current_frames().last().unwrap().class.constant_pool;
        let val = match cp.get(idx)? {
            Constant::Integer(v) => Value::Int(*v),
            Constant::Float(v) => Value::Float(*v),
            Constant::String { string_index } => {
                let s = cp.get_utf8(*string_index)?.to_string();
                Value::Ref(Some(self.heap.intern_string(&s)))
            }
            Constant::Class { name_index } => {
                let s = cp.get_utf8(*name_index)?.to_string();
                let id = self.heap.alloc_instance("java/lang/Class");
                let name_id = self.heap.intern_string(&s);
                self.heap
                    .get_instance_mut(id)?
                    .fields
                    .insert("name".into(), Value::Ref(Some(name_id)));
                Value::Ref(Some(id))
            }
            _ => return Err(VmError::Internal(format!("unsupported ldc constant at {idx}"))),
        };
        self.current_frame_mut()?.push(val);
        Ok(())
    }

    fn op_ldc2(&mut self, idx: u16) -> VmResult<()> {
        let cp = &self.current_frames().last().unwrap().class.constant_pool;
        let val = match cp.get(idx)? {
            Constant::Long(v) => Value::Long(*v),
            Constant::Double(v) => Value::Double(*v),
            _ => return Err(VmError::Internal(format!("unsupported ldc2_w constant at {idx}"))),
        };
        self.current_frame_mut()?.push(val);
        Ok(())
    }

    fn array_load(&self, arr_id: ObjectId, idx: i32, opcode: u8) -> VmResult<Value> {
        let arr = self.heap.get_array(arr_id)?;
        let len = arr.len();
        if idx < 0 || (idx as usize) >= len {
            return Err(VmError::ArrayIndexOutOfBounds {
                index: idx,
                length: len,
            });
        }
        let i = idx as usize;
        match (opcode, arr) {
            (0x2E, ArrayData::Int(v)) => Ok(Value::Int(v[i])),
            (0x2F, ArrayData::Long(v)) => Ok(Value::Long(v[i])),
            (0x30, ArrayData::Float(v)) => Ok(Value::Float(v[i])),
            (0x31, ArrayData::Double(v)) => Ok(Value::Double(v[i])),
            (0x32, ArrayData::Ref { data, .. }) => Ok(Value::Ref(data[i])),
            (0x33, ArrayData::Byte(v)) => Ok(Value::Int(v[i] as i32)),
            (0x33, ArrayData::Boolean(v)) => Ok(Value::Int(v[i] as i32)),
            (0x34, ArrayData::Char(v)) => Ok(Value::Int(v[i] as i32)),
            (0x35, ArrayData::Short(v)) => Ok(Value::Int(v[i] as i32)),
            _ => Err(VmError::TypeMismatch("array load type mismatch")),
        }
    }

    fn array_store(&mut self, arr_id: ObjectId, idx: i32, val: Value, opcode: u8) -> VmResult<()> {
        let arr = self.heap.get_array_mut(arr_id)?;
        let len = arr.len();
        if idx < 0 || (idx as usize) >= len {
            return Err(VmError::ArrayIndexOutOfBounds {
                index: idx,
                length: len,
            });
        }
        let i = idx as usize;
        match (opcode, arr) {
            (0x4F, ArrayData::Int(v)) => v[i] = val.as_int()?,
            (0x50, ArrayData::Long(v)) => v[i] = val.as_long()?,
            (0x51, ArrayData::Float(v)) => v[i] = val.as_float()?,
            (0x52, ArrayData::Double(v)) => v[i] = val.as_double()?,
            (0x53, ArrayData::Ref { data, .. }) => data[i] = val.as_ref()?,
            (0x54, ArrayData::Byte(v)) => v[i] = val.as_int()? as i8,
            (0x54, ArrayData::Boolean(v)) => v[i] = (val.as_int()? & 1) as u8,
            (0x55, ArrayData::Char(v)) => v[i] = val.as_int()? as u16,
            (0x56, ArrayData::Short(v)) => v[i] = val.as_int()? as i16,
            _ => return Err(VmError::TypeMismatch("array store type mismatch")),
        }
        Ok(())
    }

    fn alloc_multi_array(&mut self, desc: &str, counts: &[i32]) -> VmResult<ObjectId> {
        let len = counts[0] as usize;
        let inner_desc = desc.strip_prefix('[').unwrap_or(desc);
        if counts.len() == 1 {
            let data = match inner_desc {
                "Z" => ArrayData::Boolean(vec![0; len]),
                "B" => ArrayData::Byte(vec![0; len]),
                "C" => ArrayData::Char(vec![0; len]),
                "S" => ArrayData::Short(vec![0; len]),
                "I" => ArrayData::Int(vec![0; len]),
                "J" => ArrayData::Long(vec![0; len]),
                "F" => ArrayData::Float(vec![0.0; len]),
                "D" => ArrayData::Double(vec![0.0; len]),
                other => ArrayData::Ref {
                    elem_type: other
                        .strip_prefix('L')
                        .and_then(|s| s.strip_suffix(';'))
                        .unwrap_or(other)
                        .to_string(),
                    data: vec![None; len],
                },
            };
            return Ok(self.heap.alloc_array(data));
        }
        let mut children = Vec::with_capacity(len);
        for _ in 0..len {
            let sub = self.alloc_multi_array(inner_desc, &counts[1..])?;
            children.push(Some(sub));
        }
        Ok(self.heap.alloc_array(ArrayData::Ref {
            elem_type: inner_desc.to_string(),
            data: children,
        }))
    }

    fn invoke_method(
        &mut self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        kind: InvokeKind,
        op_pc: usize,
    ) -> VmResult<()> {
        let md = MethodDescriptor::parse(descriptor)?;
        let arg_count = md.params.len() + usize::from(kind != InvokeKind::Static);

        let mut args = vec![Value::Int(0); arg_count];
        for i in (0..arg_count).rev() {
            args[i] = self.current_frame_mut()?.pop()?;
        }

        let target_class = if kind == InvokeKind::Virtual {
            let receiver = args[0].as_non_null_ref()?;
            self.heap.get(receiver)?.class_name()
        } else {
            class_name.to_string()
        };

        if kind == InvokeKind::Static {
            let _ = self.ensure_initialized(class_name);
        }

        // Walk up the class hierarchy one level at a time:
        // at each class `c`, prefer its own non-native bytecode method BEFORE falling back to a native hook on `c` or its superclass!
        let mut cur = Some(target_class.clone());
        while let Some(cname) = cur {
            if let Ok(cf) = self.class_loader.load_class(&cname, &mut self.heap) {
                if let Some((midx, m)) = cf
                    .methods
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.name == method_name && m.descriptor == descriptor)
                {
                    if !m.is_native() && !m.is_abstract() {
                        let new_frame = Frame::new(cf, midx, &args)?;
                        self.current_frames_mut().push(new_frame);
                        return Ok(());
                    }
                }
                if let Some(native_fn) = self.natives.get(&cname, method_name, descriptor) {
                    match native_fn(self, &args) {
                        Ok(ret) => {
                            if let Some(v) = ret {
                                self.current_frame_mut()?.push(v);
                            }
                            return Ok(());
                        }
                        Err(VmError::YieldIo) => {
                            let f = self.current_frame_mut()?;
                            for &a in &args {
                                f.push(a);
                            }
                            f.pc = op_pc;
                            self.sleep_current_thread(5);
                            return Ok(());
                        }
                        Err(e) => return Err(e),
                    }
                }
                cur = cf.super_class.clone();
            } else {
                // Native-only class (no `.class` file in JAR)
                if let Some(native_fn) = self.natives.get(&cname, method_name, descriptor) {
                    match native_fn(self, &args) {
                        Ok(ret) => {
                            if let Some(v) = ret {
                                self.current_frame_mut()?.push(v);
                            }
                            return Ok(());
                        }
                        Err(VmError::YieldIo) => {
                            let f = self.current_frame_mut()?;
                            for &a in &args {
                                f.push(a);
                            }
                            f.pc = op_pc;
                            self.sleep_current_thread(5);
                            return Ok(());
                        }
                        Err(e) => return Err(e),
                    }
                }
                break;
            }
        }

        // Fallback: check declared interface/class native hook (e.g. InputConnection / OutputConnection / DirectGraphics)
        if let Some(native_fn) = self.natives.get(class_name, method_name, descriptor) {
            match native_fn(self, &args) {
                Ok(ret) => {
                    if let Some(v) = ret {
                        self.current_frame_mut()?.push(v);
                    }
                    return Ok(());
                }
                Err(VmError::YieldIo) => {
                    let f = self.current_frame_mut()?;
                    for &a in &args {
                        f.push(a);
                    }
                    f.pc = op_pc;
                    self.sleep_current_thread(5);
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }

        // Default no-op for `java/lang/Object.<init>()V`
        if method_name == "<init>" && descriptor == "()V" && class_name == "java/lang/Object" {
            return Ok(());
        }

        Err(VmError::MethodNotFound {
            class: target_class,
            name: method_name.to_string(),
            descriptor: descriptor.to_string(),
        })
    }

    fn throw_exception(&mut self, exc_id: ObjectId, throw_pc: usize) -> VmResult<()> {
        let exc_class = self.heap.get(exc_id)?.class_name();
        let saved_trace = self.stack_trace();
        let trace_id = self.heap.alloc_string(saved_trace.clone());
        if let Ok(inst) = self.heap.get_instance_mut(exc_id) {
            inst.fields
                .insert("stackTrace".into(), Value::Ref(Some(trace_id)));
        }
        let mut current_pc = throw_pc;

        let tidx = self.current_thread_idx;
        while let Some(frame) = self.threads[tidx].frames.last_mut() {
            let mut matched_handler = None;
            let code = frame.code();
            for entry in &code.exception_table {
                if current_pc >= entry.start_pc as usize && current_pc < entry.end_pc as usize {
                    if entry.catch_type == 0 {
                        matched_handler = Some(entry.handler_pc as usize);
                        break;
                    }
                    if let Ok(catch_name) = frame.class.constant_pool.get_class_name(entry.catch_type)
                    {
                        if self.class_loader.is_assignable_from(&exc_class, catch_name) {
                            matched_handler = Some(entry.handler_pc as usize);
                            break;
                        }
                    }
                }
            }

            if let Some(handler_pc) = matched_handler {
                if self.debug_exceptions {
                    let m = &frame.class.methods[frame.method_idx];
                    let key = format!("{exc_class}@{}.{}{}#{current_pc}", frame.class.this_class, m.name, m.descriptor);
                    if self.logged_exceptions.insert(key.clone()) {
                        self.stdout.push(format!("[CaughtExc] {key} -> handler {handler_pc}\n{saved_trace}"));
                    }
                }
                frame.stack.clear();
                frame.push(Value::Ref(Some(exc_id)));
                frame.pc = handler_pc;
                return Ok(());
            }

            self.threads[tidx].frames.pop();
            if let Some(parent) = self.threads[tidx].frames.last() {
                current_pc = parent.pc.saturating_sub(1);
            }
        }

        Err(VmError::UncaughtException {
            class: exc_class,
            message: Some(saved_trace),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InvokeKind {
    Virtual,
    Special,
    Static,
}
