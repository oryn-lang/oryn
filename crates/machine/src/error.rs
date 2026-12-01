use thiserror::Error;

use crate::ValueKind;

#[derive(Debug, Error)]
pub enum NativeSetupError {
    #[error("native function `{0}` is already registered")]
    DuplicateNativeFunction(String),
}

#[derive(Debug, Error)]
pub enum MachineError {
    #[error("operand stack underflow")]
    StackUnderflow,
    #[error("invalid local slot {0}")]
    InvalidLocalSlot(usize),
    #[error("invalid struct layout {0}")]
    InvalidStructLayout(usize),
    #[error("invalid field slot {0}")]
    InvalidFieldSlot(usize),
    #[error("invalid field order for struct layout {0}")]
    InvalidStructFields(usize),
    #[error("expected struct layout {expected}, found layout {actual}")]
    StructTypeMismatch { expected: usize, actual: usize },
    #[error("managed objects cannot cross the host boundary")]
    ManagedValueEscape,
    #[error("cannot drop {0} locals")]
    InvalidLocalDrop(usize),
    #[error("invalid jump target {0}")]
    InvalidJumpTarget(usize),
    #[error("integer overflow")]
    IntegerOverflow,
    #[error("expected {expected}, found {actual}")]
    TypeMismatch {
        expected: ValueKind,
        actual: ValueKind,
    },
    #[error("division by zero")]
    DivisionByZero,
    #[error("unknown native function `{0}`")]
    UnknownNativeFunction(String),
    #[error("invalid function index {0}")]
    InvalidFunction(usize),
    #[error("function `{name}` expects {expected} arguments, found {actual}")]
    FunctionArity {
        name: String,
        expected: usize,
        actual: usize,
    },
    #[error("halt instruction inside a function")]
    HaltInFunction,
    #[error("native function `{name}` expects {expected} arguments, found {actual}")]
    NativeArity {
        name: String,
        expected: usize,
        actual: usize,
    },
    #[error("native function `{name}` failed: {source}")]
    NativeCallFailed {
        name: String,
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("execution reached the end of the bytecode without a return or halt instruction")]
    MissingReturn,
}
