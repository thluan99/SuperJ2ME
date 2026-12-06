use crate::error::{ClassFileError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    Byte,
    Char,
    Double,
    Float,
    Int,
    Long,
    Short,
    Boolean,
    Object(String),
    Array(Box<FieldType>),
}

impl FieldType {
    /// Number of JVM operand stack / local variable slots occupied (2 for Long/Double, 1 otherwise).
    pub fn slot_size(&self) -> usize {
        match self {
            Self::Long | Self::Double => 2,
            _ => 1,
        }
    }

    pub fn parse(desc: &str) -> Result<Self> {
        let (ty, rest) = parse_field_type(desc)?;
        if !rest.is_empty() {
            return Err(ClassFileError::InvalidDescriptor(desc.to_string()));
        }
        Ok(ty)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodDescriptor {
    pub params: Vec<FieldType>,
    pub return_type: Option<FieldType>,
}

impl MethodDescriptor {
    pub fn parse(desc: &str) -> Result<Self> {
        let mut s = desc
            .strip_prefix('(')
            .ok_or_else(|| ClassFileError::InvalidDescriptor(desc.to_string()))?;
        let mut params = Vec::new();
        while !s.starts_with(')') {
            let (ty, rest) = parse_field_type(s)?;
            params.push(ty);
            s = rest;
        }
        let s = &s[1..]; // skip ')'
        let return_type = if s == "V" {
            None
        } else {
            let (ty, rest) = parse_field_type(s)?;
            if !rest.is_empty() {
                return Err(ClassFileError::InvalidDescriptor(desc.to_string()));
            }
            Some(ty)
        };
        Ok(Self {
            params,
            return_type,
        })
    }

    /// Total JVM local-variable slots required for parameters (excluding `this`).
    pub fn param_slots(&self) -> usize {
        self.params.iter().map(FieldType::slot_size).sum()
    }
}

fn parse_field_type(s: &str) -> Result<(FieldType, &str)> {
    let mut chars = s.chars();
    let first = chars
        .next()
        .ok_or_else(|| ClassFileError::InvalidDescriptor(s.to_string()))?;
    let rest = chars.as_str();
    match first {
        'B' => Ok((FieldType::Byte, rest)),
        'C' => Ok((FieldType::Char, rest)),
        'D' => Ok((FieldType::Double, rest)),
        'F' => Ok((FieldType::Float, rest)),
        'I' => Ok((FieldType::Int, rest)),
        'J' => Ok((FieldType::Long, rest)),
        'S' => Ok((FieldType::Short, rest)),
        'Z' => Ok((FieldType::Boolean, rest)),
        'L' => {
            let semi = rest
                .find(';')
                .ok_or_else(|| ClassFileError::InvalidDescriptor(s.to_string()))?;
            let name = rest[..semi].to_string();
            Ok((FieldType::Object(name), &rest[semi + 1..]))
        }
        '[' => {
            let (elem, tail) = parse_field_type(rest)?;
            Ok((FieldType::Array(Box::new(elem)), tail))
        }
        _ => Err(ClassFileError::InvalidDescriptor(s.to_string())),
    }
}
