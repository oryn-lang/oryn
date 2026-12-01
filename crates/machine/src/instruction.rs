/// An operation in our bytecode.
#[derive(Debug)]
pub enum Instruction {
    PushInt(i64),
    PushString(String),
    PushBool(bool),
    BindLocal,
    LoadLocal(usize),
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    IntGt,
    IntGe,
    IntLt,
    IntLe,
    IntEq,
    IntNe,
    NotBool,
    CheckBool,
    ShortCircuit {
        when: bool,
        target: usize,
    },
    Jump(usize),
    JumpIfFalse(usize),
    /// Compares integer operands directly and branches without using the operand stack.
    JumpIfCompareFalse {
        // Keep the two operands out of the instruction enum's inline storage.
        comparison: Box<IntComparison>,
        target: usize,
    },
    DropLocals(usize),
    CallNative {
        name: String,
        argc: usize,
    },
    Call {
        function: usize,
        argc: usize,
    },
    Pop,
    Return,
    Halt,
}

#[derive(Debug)]
pub struct IntComparison {
    pub op: IntComparisonOp,
    pub left: IntOperand,
    pub right: IntOperand,
}

#[derive(Debug)]
pub enum IntComparisonOp {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
    Ne,
}

#[derive(Debug)]
pub enum IntOperand {
    Constant(i64),
    Local(usize),
}
