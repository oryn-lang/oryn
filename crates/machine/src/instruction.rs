/// An operation in our bytecode.
#[derive(Debug)]
pub enum Instruction {
    PushInt(i64),
    BindLocal,
    LoadLocal(usize),
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    IntGt,
    IntLt,
    IntEq,
    Return,
    Halt,
}
