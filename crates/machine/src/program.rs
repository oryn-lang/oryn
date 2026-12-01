use crate::{Instruction, ValueKind};

/// A file's top-level bytecode and its separately callable functions.
#[derive(Debug)]
pub struct Program {
    pub entry: Vec<Instruction>,
    pub functions: Vec<Function>,
}

impl From<Vec<Instruction>> for Program {
    fn from(entry: Vec<Instruction>) -> Self {
        Self {
            entry,
            functions: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub parameters: Vec<ValueKind>,
    pub result: ValueKind,
    pub instructions: Vec<Instruction>,
}
