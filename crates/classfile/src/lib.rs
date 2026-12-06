pub mod attributes;
pub mod constant_pool;
pub mod descriptor;
pub mod error;
pub mod jar;
pub mod manifest;

use attributes::{AttributeInfo, CodeAttribute, ExceptionTableEntry, LineNumberEntry};
use constant_pool::{Constant, ConstantPool, decode_mutf8};
use error::{ClassFileError, Result};

pub const CLASS_MAGIC: u32 = 0xCAFE_BABE;

pub mod access_flags {
    pub const ACC_PUBLIC: u16 = 0x0001;
    pub const ACC_PRIVATE: u16 = 0x0002;
    pub const ACC_PROTECTED: u16 = 0x0004;
    pub const ACC_STATIC: u16 = 0x0008;
    pub const ACC_FINAL: u16 = 0x0010;
    pub const ACC_SYNCHRONIZED: u16 = 0x0020;
    pub const ACC_SUPER: u16 = 0x0020;
    pub const ACC_VOLATILE: u16 = 0x0040;
    pub const ACC_TRANSIENT: u16 = 0x0080;
    pub const ACC_NATIVE: u16 = 0x0100;
    pub const ACC_INTERFACE: u16 = 0x0200;
    pub const ACC_ABSTRACT: u16 = 0x0400;
}

#[derive(Debug, Clone)]
pub struct FieldInfo {
    pub access_flags: u16,
    pub name: String,
    pub descriptor: String,
    pub attributes: Vec<AttributeInfo>,
}

impl FieldInfo {
    pub fn is_static(&self) -> bool {
        self.access_flags & access_flags::ACC_STATIC != 0
    }

    pub fn constant_value_index(&self) -> Option<u16> {
        self.attributes.iter().find_map(|a| match a {
            AttributeInfo::ConstantValue(idx) => Some(*idx),
            _ => None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct MethodInfo {
    pub access_flags: u16,
    pub name: String,
    pub descriptor: String,
    pub attributes: Vec<AttributeInfo>,
}

impl MethodInfo {
    pub fn is_static(&self) -> bool {
        self.access_flags & access_flags::ACC_STATIC != 0
    }

    pub fn is_native(&self) -> bool {
        self.access_flags & access_flags::ACC_NATIVE != 0
    }

    pub fn is_abstract(&self) -> bool {
        self.access_flags & access_flags::ACC_ABSTRACT != 0
    }

    pub fn is_synchronized(&self) -> bool {
        self.access_flags & access_flags::ACC_SYNCHRONIZED != 0
    }

    pub fn code(&self) -> Option<&CodeAttribute> {
        self.attributes.iter().find_map(|a| match a {
            AttributeInfo::Code(c) => Some(c),
            _ => None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ClassFile {
    pub minor_version: u16,
    pub major_version: u16,
    pub constant_pool: ConstantPool,
    pub access_flags: u16,
    pub this_class: String,
    pub super_class: Option<String>,
    pub interfaces: Vec<String>,
    pub fields: Vec<FieldInfo>,
    pub methods: Vec<MethodInfo>,
    pub attributes: Vec<AttributeInfo>,
}

impl ClassFile {
    pub fn is_interface(&self) -> bool {
        self.access_flags & access_flags::ACC_INTERFACE != 0
    }

    pub fn find_method(&self, name: &str, descriptor: &str) -> Option<&MethodInfo> {
        self.methods
            .iter()
            .find(|m| m.name == name && m.descriptor == descriptor)
    }

    pub fn find_field(&self, name: &str, descriptor: &str) -> Option<&FieldInfo> {
        self.fields
            .iter()
            .find(|f| f.name == name && f.descriptor == descriptor)
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(len).ok_or(ClassFileError::UnexpectedEof)?;
        if end > self.data.len() {
            return Err(ClassFileError::UnexpectedEof);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Result<i32> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i64(&mut self) -> Result<i64> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

pub fn parse_class(bytes: &[u8]) -> Result<ClassFile> {
    let mut r = Reader::new(bytes);

    let magic = r.read_u32()?;
    if magic != CLASS_MAGIC {
        return Err(ClassFileError::InvalidMagic(magic));
    }

    let minor_version = r.read_u16()?;
    let major_version = r.read_u16()?;

    let cp_count = r.read_u16()? as usize;
    let mut cp_entries = Vec::with_capacity(cp_count);
    cp_entries.push(Constant::Placeholder); // index 0 unused

    let mut i = 1;
    while i < cp_count {
        let tag = r.read_u8()?;
        let entry = match tag {
            1 => {
                let len = r.read_u16()? as usize;
                let raw = r.read_bytes(len)?;
                Constant::Utf8(decode_mutf8(raw)?)
            }
            3 => Constant::Integer(r.read_i32()?),
            4 => Constant::Float(f32::from_bits(r.read_u32()?)),
            5 => {
                let val = r.read_i64()?;
                cp_entries.push(Constant::Long(val));
                cp_entries.push(Constant::Placeholder);
                i += 2;
                continue;
            }
            6 => {
                let val = f64::from_bits(r.read_i64()? as u64);
                cp_entries.push(Constant::Double(val));
                cp_entries.push(Constant::Placeholder);
                i += 2;
                continue;
            }
            7 => Constant::Class {
                name_index: r.read_u16()?,
            },
            8 => Constant::String {
                string_index: r.read_u16()?,
            },
            9 => Constant::Fieldref {
                class_index: r.read_u16()?,
                name_and_type_index: r.read_u16()?,
            },
            10 => Constant::Methodref {
                class_index: r.read_u16()?,
                name_and_type_index: r.read_u16()?,
            },
            11 => Constant::InterfaceMethodref {
                class_index: r.read_u16()?,
                name_and_type_index: r.read_u16()?,
            },
            12 => Constant::NameAndType {
                name_index: r.read_u16()?,
                descriptor_index: r.read_u16()?,
            },
            15 => Constant::MethodHandle {
                reference_kind: r.read_u8()?,
                reference_index: r.read_u16()?,
            },
            16 => Constant::MethodType {
                descriptor_index: r.read_u16()?,
            },
            18 => Constant::InvokeDynamic {
                bootstrap_method_attr_index: r.read_u16()?,
                name_and_type_index: r.read_u16()?,
            },
            other => return Err(ClassFileError::InvalidConstantTag(other)),
        };
        cp_entries.push(entry);
        i += 1;
    }

    let constant_pool = ConstantPool::new(cp_entries);

    let access_flags = r.read_u16()?;
    let this_class_idx = r.read_u16()?;
    let super_class_idx = r.read_u16()?;

    let this_class = constant_pool.get_class_name(this_class_idx)?.to_string();
    let super_class = if super_class_idx == 0 {
        None
    } else {
        Some(constant_pool.get_class_name(super_class_idx)?.to_string())
    };

    let interfaces_count = r.read_u16()? as usize;
    let mut interfaces = Vec::with_capacity(interfaces_count);
    for _ in 0..interfaces_count {
        let idx = r.read_u16()?;
        interfaces.push(constant_pool.get_class_name(idx)?.to_string());
    }

    let fields_count = r.read_u16()? as usize;
    let mut fields = Vec::with_capacity(fields_count);
    for _ in 0..fields_count {
        let f_flags = r.read_u16()?;
        let name_idx = r.read_u16()?;
        let desc_idx = r.read_u16()?;
        let attrs = read_attributes(&mut r, &constant_pool)?;
        fields.push(FieldInfo {
            access_flags: f_flags,
            name: constant_pool.get_utf8(name_idx)?.to_string(),
            descriptor: constant_pool.get_utf8(desc_idx)?.to_string(),
            attributes: attrs,
        });
    }

    let methods_count = r.read_u16()? as usize;
    let mut methods = Vec::with_capacity(methods_count);
    for _ in 0..methods_count {
        let m_flags = r.read_u16()?;
        let name_idx = r.read_u16()?;
        let desc_idx = r.read_u16()?;
        let attrs = read_attributes(&mut r, &constant_pool)?;
        methods.push(MethodInfo {
            access_flags: m_flags,
            name: constant_pool.get_utf8(name_idx)?.to_string(),
            descriptor: constant_pool.get_utf8(desc_idx)?.to_string(),
            attributes: attrs,
        });
    }

    let attributes = read_attributes(&mut r, &constant_pool)?;

    Ok(ClassFile {
        minor_version,
        major_version,
        constant_pool,
        access_flags,
        this_class,
        super_class,
        interfaces,
        fields,
        methods,
        attributes,
    })
}

fn read_attributes(r: &mut Reader<'_>, cp: &ConstantPool) -> Result<Vec<AttributeInfo>> {
    let count = r.read_u16()? as usize;
    let mut attrs = Vec::with_capacity(count);
    for _ in 0..count {
        let name_idx = r.read_u16()?;
        let len = r.read_u32()? as usize;
        let name = cp.get_utf8(name_idx)?;
        let raw = r.read_bytes(len)?;
        let attr = match name {
            "ConstantValue" => {
                let mut ar = Reader::new(raw);
                AttributeInfo::ConstantValue(ar.read_u16()?)
            }
            "SourceFile" => {
                let mut ar = Reader::new(raw);
                AttributeInfo::SourceFile(ar.read_u16()?)
            }
            "Code" => {
                let mut ar = Reader::new(raw);
                let max_stack = ar.read_u16()?;
                let max_locals = ar.read_u16()?;
                let code_len = ar.read_u32()? as usize;
                let code = ar.read_bytes(code_len)?.to_vec();
                let exc_len = ar.read_u16()? as usize;
                let mut exception_table = Vec::with_capacity(exc_len);
                for _ in 0..exc_len {
                    exception_table.push(ExceptionTableEntry {
                        start_pc: ar.read_u16()?,
                        end_pc: ar.read_u16()?,
                        handler_pc: ar.read_u16()?,
                        catch_type: ar.read_u16()?,
                    });
                }
                let sub_attrs = read_attributes(&mut ar, cp)?;
                AttributeInfo::Code(CodeAttribute {
                    max_stack,
                    max_locals,
                    code,
                    exception_table,
                    attributes: sub_attrs,
                })
            }
            "LineNumberTable" => {
                let mut ar = Reader::new(raw);
                let n = ar.read_u16()? as usize;
                let mut entries = Vec::with_capacity(n);
                for _ in 0..n {
                    entries.push(LineNumberEntry {
                        start_pc: ar.read_u16()?,
                        line_number: ar.read_u16()?,
                    });
                }
                AttributeInfo::LineNumberTable(entries)
            }
            other => AttributeInfo::Unknown {
                name: other.to_string(),
                info: raw.to_vec(),
            },
        };
        attrs.push(attr);
    }
    Ok(attrs)
}

#[cfg(test)]
mod tests {
    use crate::descriptor::{FieldType, MethodDescriptor};
    use crate::manifest::Manifest;

    #[test]
    fn parse_method_descriptor() {
        let md = MethodDescriptor::parse("(IJLjava/lang/String;[B)D").unwrap();
        assert_eq!(md.params.len(), 4);
        assert_eq!(md.param_slots(), 5); // I(1) + J(2) + String(1) + [B(1)
        assert_eq!(md.return_type, Some(FieldType::Double));
    }

    #[test]
    fn parse_manifest_midlets() {
        let text = "Manifest-Version: 1.0\r\nMIDlet-Name: Super Game\r\nMIDlet-1: Super Game, /icon.png, com.example.Main\r\n MIDlet\r\n";
        let m = Manifest::parse(text);
        assert_eq!(m.get("MIDlet-Name"), Some("Super Game"));
        let midlets = m.midlets();
        assert_eq!(midlets.len(), 1);
        assert_eq!(midlets[0].class_name, "com/example/MainMIDlet");
    }
}
