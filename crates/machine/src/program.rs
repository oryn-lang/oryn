use crate::{Instruction, ValueKind};

/// A file's top-level bytecode and its separately callable functions.
#[derive(Debug)]
pub struct Program {
    pub entry: Vec<Instruction>,
    pub functions: Vec<Function>,
    pub structs: Vec<StructLayout>,
}

impl From<Vec<Instruction>> for Program {
    fn from(entry: Vec<Instruction>) -> Self {
        Self {
            entry,
            functions: Vec::new(),
            structs: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub parameters: Vec<Type>,
    pub result: Type,
    pub instructions: Vec<Instruction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Int,
    Bool,
    String,
    Struct(usize),
    ManagedStruct(usize),
}

impl Type {
    pub fn kind(self) -> ValueKind {
        match self {
            Self::Int => ValueKind::Int,
            Self::Bool => ValueKind::Bool,
            Self::String => ValueKind::String,
            Self::Struct(_) => ValueKind::Struct,
            Self::ManagedStruct(_) => ValueKind::ManagedStruct,
        }
    }

    pub fn struct_layout(self) -> Option<usize> {
        match self {
            Self::Struct(layout) | Self::ManagedStruct(layout) => Some(layout),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct StructLayout {
    pub name: String,
    pub fields: Vec<StructField>,
}

#[derive(Debug)]
pub struct StructField {
    pub name: String,
    pub kind: Type,
}
