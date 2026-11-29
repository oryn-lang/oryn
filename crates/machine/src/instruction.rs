/// An operation in our bytecode.
#[derive(Debug)]
pub enum Instruction {
    PushInt(i64),
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    Return,
}
