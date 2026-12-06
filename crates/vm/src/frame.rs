use std::sync::Arc;
use superj2me_classfile::ClassFile;
use superj2me_classfile::attributes::CodeAttribute;
use crate::error::{VmError, VmResult};
use crate::value::Value;

#[derive(Debug, Clone)]
pub struct Frame {
    pub class: Arc<ClassFile>,
    pub method_idx: usize,
    pub locals: Vec<Value>,
    pub stack: Vec<Value>,
    pub pc: usize,
}

impl Frame {
    pub fn new(class: Arc<ClassFile>, method_idx: usize, args: &[Value]) -> VmResult<Self> {
        let method = &class.methods[method_idx];
        let code = method.code().ok_or_else(|| {
            VmError::Internal(format!(
                "method {}.{}{} has no Code attribute",
                class.this_class, method.name, method.descriptor
            ))
        })?;

        let max_stack = code.max_stack as usize;
        let max_locals = code.max_locals as usize;

        let mut locals = vec![Value::Int(0); max_locals];
        let mut slot = 0usize;
        for &arg in args {
            if slot >= locals.len() {
                locals.resize(slot + 2, Value::Int(0));
            }
            locals[slot] = arg;
            slot += if arg.is_category2() { 2 } else { 1 };
        }

        Ok(Self {
            class,
            method_idx,
            locals,
            stack: Vec::with_capacity(max_stack),
            pc: 0,
        })
    }

    pub fn code(&self) -> &CodeAttribute {
        self.class.methods[self.method_idx]
            .code()
            .expect("frame always has Code attribute")
    }

    pub fn bytecode(&self) -> &[u8] {
        &self.code().code
    }

    #[inline]
    pub fn push(&mut self, val: Value) {
        self.stack.push(val);
    }

    #[inline]
    pub fn pop(&mut self) -> VmResult<Value> {
        self.stack.pop().ok_or(VmError::StackUnderflow)
    }

    #[inline]
    pub fn get_local(&self, idx: usize) -> VmResult<Value> {
        self.locals
            .get(idx)
            .copied()
            .ok_or(VmError::InvalidLocalIndex(idx))
    }

    #[inline]
    pub fn set_local(&mut self, idx: usize, val: Value) -> VmResult<()> {
        if idx >= self.locals.len() {
            return Err(VmError::InvalidLocalIndex(idx));
        }
        self.locals[idx] = val;
        Ok(())
    }

    #[inline]
    pub fn read_u8(&mut self) -> VmResult<u8> {
        let code = self.bytecode();
        if self.pc >= code.len() {
            return Err(VmError::Internal("bytecode PC out of bounds".into()));
        }
        let b = code[self.pc];
        self.pc += 1;
        Ok(b)
    }

    #[inline]
    pub fn read_i8(&mut self) -> VmResult<i8> {
        Ok(self.read_u8()? as i8)
    }

    #[inline]
    pub fn read_u16(&mut self) -> VmResult<u16> {
        let hi = self.read_u8()? as u16;
        let lo = self.read_u8()? as u16;
        Ok((hi << 8) | lo)
    }

    #[inline]
    pub fn read_i16(&mut self) -> VmResult<i16> {
        Ok(self.read_u16()? as i16)
    }

    #[inline]
    pub fn read_i32(&mut self) -> VmResult<i32> {
        let b0 = self.read_u8()?;
        let b1 = self.read_u8()?;
        let b2 = self.read_u8()?;
        let b3 = self.read_u8()?;
        Ok(i32::from_be_bytes([b0, b1, b2, b3]))
    }
}
