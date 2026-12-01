/// An operation in our bytecode.
#[derive(Debug)]
pub enum Instruction {
    PushInt(i64),
    PushString(String),
    PushBool(bool),
    BindLocal,
    LoadLocal(usize),
    StoreLocal(usize),
    StoreLocalField {
        local: usize,
        /// Field slots from the local struct to the field being replaced.
        path: Box<[usize]>,
    },
    MakeStruct {
        layout: usize,
        /// Maps declared field slots to the corresponding stack argument offsets.
        field_order: Box<[usize]>,
    },
    MakeManagedStruct {
        layout: usize,
        field_order: Box<[usize]>,
    },
    LoadField(usize),
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    IntArithmetic(Box<IntArithmetic>),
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
    JumpIfCompareFalse {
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
pub struct IntArithmetic {
    pub op: IntArithmeticOp,
    pub left: IntOperand,
    pub right: IntOperand,
}

#[derive(Debug, Clone, Copy)]
pub enum IntArithmeticOp {
    Add,
    Sub,
    Mul,
    Div,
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
