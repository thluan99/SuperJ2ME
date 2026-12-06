use std::fmt;
use superj2me_classfile::error::ClassFileError;

#[derive(Debug, Clone)]
pub enum VmError {
    ClassFile(ClassFileError),
    ClassNotFound(String),
    MethodNotFound {
        class: String,
        name: String,
        descriptor: String,
    },
    FieldNotFound {
        class: String,
        name: String,
        descriptor: String,
    },
    StackUnderflow,
    InvalidLocalIndex(usize),
    TypeMismatch(&'static str),
    NullPointerException,
    ArrayIndexOutOfBounds {
        index: i32,
        length: usize,
    },
    NegativeArraySize(i32),
    ArithmeticException(&'static str),
    ClassCastException {
        from: String,
        to: String,
    },
    UnsupportedOpcode(u8),
    YieldIo,
    UncaughtException {
        class: String,
        message: Option<String>,
    },
    Internal(String),
}

impl From<ClassFileError> for VmError {
    fn from(err: ClassFileError) -> Self {
        Self::ClassFile(err)
    }
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClassFile(e) => write!(f, "classfile error: {e}"),
            Self::ClassNotFound(c) => write!(f, "ClassNotFoundException: {c}"),
            Self::MethodNotFound {
                class,
                name,
                descriptor,
            } => write!(f, "NoSuchMethodError: {class}.{name}{descriptor}"),
            Self::FieldNotFound {
                class,
                name,
                descriptor,
            } => write!(f, "NoSuchFieldError: {class}.{name}:{descriptor}"),
            Self::StackUnderflow => write!(f, "operand stack underflow"),
            Self::InvalidLocalIndex(i) => write!(f, "invalid local variable index: {i}"),
            Self::TypeMismatch(msg) => write!(f, "type mismatch: {msg}"),
            Self::NullPointerException => write!(f, "NullPointerException"),
            Self::ArrayIndexOutOfBounds { index, length } => {
                write!(f, "ArrayIndexOutOfBoundsException: index {index}, len {length}")
            }
            Self::NegativeArraySize(n) => write!(f, "NegativeArraySizeException: {n}"),
            Self::ArithmeticException(msg) => write!(f, "ArithmeticException: {msg}"),
            Self::ClassCastException { from, to } => {
                write!(f, "ClassCastException: {from} cannot be cast to {to}")
            }
            Self::UnsupportedOpcode(op) => write!(f, "unsupported opcode: 0x{op:02X}"),
            Self::YieldIo => write!(f, "yield for async I/O"),
            Self::UncaughtException { class, message } => match message {
                Some(m) => write!(f, "Uncaught {class}: {m}"),
                None => write!(f, "Uncaught {class}"),
            },
            Self::Internal(s) => write!(f, "VM internal error: {s}"),
        }
    }
}

impl std::error::Error for VmError {}

pub type VmResult<T> = std::result::Result<T, VmError>;
