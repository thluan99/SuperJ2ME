#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionTableEntry {
    pub start_pc: u16,
    pub end_pc: u16,
    pub handler_pc: u16,
    /// Constant pool index of `CONSTANT_Class_info`, or `0` for `finally`/catch-all.
    pub catch_type: u16,
}

#[derive(Debug, Clone)]
pub struct CodeAttribute {
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    pub exception_table: Vec<ExceptionTableEntry>,
    pub attributes: Vec<AttributeInfo>,
}

#[derive(Debug, Clone)]
pub struct LineNumberEntry {
    pub start_pc: u16,
    pub line_number: u16,
}

#[derive(Debug, Clone)]
pub enum AttributeInfo {
    ConstantValue(u16),
    Code(CodeAttribute),
    SourceFile(u16),
    LineNumberTable(Vec<LineNumberEntry>),
    Unknown { name: String, info: Vec<u8> },
}
