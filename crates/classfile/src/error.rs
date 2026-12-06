use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassFileError {
    UnexpectedEof,
    InvalidMagic(u32),
    InvalidConstantTag(u8),
    InvalidConstantIndex(u16),
    InvalidUtf8,
    InvalidDescriptor(String),
}

impl fmt::Display for ClassFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected end of class file"),
            Self::InvalidMagic(m) => write!(f, "invalid class file magic: 0x{m:08X}"),
            Self::InvalidConstantTag(t) => write!(f, "invalid constant pool tag: {t}"),
            Self::InvalidConstantIndex(idx) => write!(f, "invalid constant pool index: {idx}"),
            Self::InvalidUtf8 => write!(f, "invalid modified UTF-8 string"),
            Self::InvalidDescriptor(s) => write!(f, "invalid descriptor: {s}"),
        }
    }
}

impl std::error::Error for ClassFileError {}

pub type Result<T> = std::result::Result<T, ClassFileError>;
