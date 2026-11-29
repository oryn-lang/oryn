use thiserror::Error;

#[derive(Debug, Error)]
pub enum MachineError {
    #[error("operand stack underflow")]
    StackUnderflow,
    #[error("invalid local slot {0}")]
    InvalidLocalSlot(usize),
    #[error("integer overflow")]
    IntegerOverflow,
    #[error("invalid arithmetic type")]
    InvalidArithmeticType,
    #[error("division by zero")]
    DivisionByZero,
    #[error("execution reached the end of the bytecode without a return or halt instruction")]
    MissingReturn,
}
