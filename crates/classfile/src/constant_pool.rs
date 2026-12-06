use crate::error::{ClassFileError, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    /// Placeholder for index 0 and the second slot after Long/Double.
    Placeholder,
    Utf8(String),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class { name_index: u16 },
    String { string_index: u16 },
    Fieldref { class_index: u16, name_and_type_index: u16 },
    Methodref { class_index: u16, name_and_type_index: u16 },
    InterfaceMethodref { class_index: u16, name_and_type_index: u16 },
    NameAndType { name_index: u16, descriptor_index: u16 },
    MethodHandle { reference_kind: u8, reference_index: u16 },
    MethodType { descriptor_index: u16 },
    InvokeDynamic { bootstrap_method_attr_index: u16, name_and_type_index: u16 },
}

#[derive(Debug, Clone, Default)]
pub struct ConstantPool {
    entries: Vec<Constant>,
}

impl ConstantPool {
    pub fn new(entries: Vec<Constant>) -> Self {
        Self { entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, index: u16) -> Result<&Constant> {
        self.entries
            .get(index as usize)
            .filter(|c| !matches!(c, Constant::Placeholder))
            .ok_or(ClassFileError::InvalidConstantIndex(index))
    }

    pub fn get_utf8(&self, index: u16) -> Result<&str> {
        match self.get(index)? {
            Constant::Utf8(s) => Ok(s.as_str()),
            _ => Err(ClassFileError::InvalidConstantIndex(index)),
        }
    }

    pub fn get_class_name(&self, index: u16) -> Result<&str> {
        match self.get(index)? {
            Constant::Class { name_index } => self.get_utf8(*name_index),
            _ => Err(ClassFileError::InvalidConstantIndex(index)),
        }
    }

    pub fn get_name_and_type(&self, index: u16) -> Result<(&str, &str)> {
        match self.get(index)? {
            Constant::NameAndType {
                name_index,
                descriptor_index,
            } => Ok((self.get_utf8(*name_index)?, self.get_utf8(*descriptor_index)?)),
            _ => Err(ClassFileError::InvalidConstantIndex(index)),
        }
    }

    pub fn get_member_ref(&self, index: u16) -> Result<(&str, &str, &str)> {
        let (class_idx, nat_idx) = match self.get(index)? {
            Constant::Fieldref {
                class_index,
                name_and_type_index,
            }
            | Constant::Methodref {
                class_index,
                name_and_type_index,
            }
            | Constant::InterfaceMethodref {
                class_index,
                name_and_type_index,
            } => (*class_index, *name_and_type_index),
            _ => return Err(ClassFileError::InvalidConstantIndex(index)),
        };
        let class_name = self.get_class_name(class_idx)?;
        let (name, desc) = self.get_name_and_type(nat_idx)?;
        Ok((class_name, name, desc))
    }
}

/// Decode JVM Modified UTF-8 (MUTF-8) into a Rust `String`.
/// Handles 2-byte NUL (`0xC0 0x80`) and 3-byte CESU-8 surrogate pairs.
pub fn decode_mutf8(bytes: &[u8]) -> Result<String> {
    // Fast path: pure ASCII without NUL
    if bytes.iter().all(|&b| b > 0 && b < 0x80) {
        return Ok(String::from_utf8(bytes.to_vec()).map_err(|_| ClassFileError::InvalidUtf8)?);
    }

    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 & 0x80 == 0 {
            units.push(b0 as u16);
            i += 1;
        } else if b0 & 0xE0 == 0xC0 {
            if i + 1 >= bytes.len() {
                return Err(ClassFileError::InvalidUtf8);
            }
            let b1 = bytes[i + 1];
            let code_unit = (((b0 & 0x1F) as u16) << 6) | ((b1 & 0x3F) as u16);
            units.push(code_unit);
            i += 2;
        } else if b0 & 0xF0 == 0xE0 {
            if i + 2 >= bytes.len() {
                return Err(ClassFileError::InvalidUtf8);
            }
            let b1 = bytes[i + 1];
            let b2 = bytes[i + 2];
            let code_unit = (((b0 & 0x0F) as u16) << 12)
                | (((b1 & 0x3F) as u16) << 6)
                | ((b2 & 0x3F) as u16);
            units.push(code_unit);
            i += 3;
        } else {
            // Fallback: replacement char for malformed sequences in obfuscated JARs
            units.push(0xFFFD);
            i += 1;
        }
    }

    Ok(String::from_utf16_lossy(&units))
}
