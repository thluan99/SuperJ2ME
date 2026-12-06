use crate::error::{VmError, VmResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObjectId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Ref(Option<ObjectId>),
    ReturnAddress(usize),
}

impl Value {
    pub const NULL: Value = Value::Ref(None);

    pub fn default_for_descriptor(desc: &str) -> Self {
        match desc.as_bytes().first() {
            Some(b'B' | b'C' | b'I' | b'S' | b'Z') => Value::Int(0),
            Some(b'J') => Value::Long(0),
            Some(b'F') => Value::Float(0.0),
            Some(b'D') => Value::Double(0.0),
            _ => Value::NULL,
        }
    }

    pub fn is_category2(&self) -> bool {
        matches!(self, Value::Long(_) | Value::Double(_))
    }

    pub fn as_int(self) -> VmResult<i32> {
        match self {
            Value::Int(v) => Ok(v),
            _ => Err(VmError::TypeMismatch("expected int")),
        }
    }

    pub fn as_long(self) -> VmResult<i64> {
        match self {
            Value::Long(v) => Ok(v),
            _ => Err(VmError::TypeMismatch("expected long")),
        }
    }

    pub fn as_float(self) -> VmResult<f32> {
        match self {
            Value::Float(v) => Ok(v),
            _ => Err(VmError::TypeMismatch("expected float")),
        }
    }

    pub fn as_double(self) -> VmResult<f64> {
        match self {
            Value::Double(v) => Ok(v),
            _ => Err(VmError::TypeMismatch("expected double")),
        }
    }

    pub fn as_ref(self) -> VmResult<Option<ObjectId>> {
        match self {
            Value::Ref(id) => Ok(id),
            _ => Err(VmError::TypeMismatch("expected reference")),
        }
    }

    pub fn as_non_null_ref(self) -> VmResult<ObjectId> {
        self.as_ref()?.ok_or(VmError::NullPointerException)
    }
}
