/// An operation in our bytecode.
#[derive(Debug)]
pub enum Instruction {
    PushInt(i64),
    PushBool(bool),
    BindLocal,
    LoadLocal(usize),
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    IntGt,
    IntLt,
    IntEq,
    NotBool,
    Jump(usize),
    JumpIfFalse(usize),
    DropLocals(usize),
    CallNative { name: String, argc: usize },
    Return,
    Halt,
}
