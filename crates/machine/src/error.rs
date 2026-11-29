use thiserror::Error;

#[derive(Debug, Error)]
pub enum MachineError {
    #[error("operand stack underflow")]
    StackUnderflow,
    #[error("invalid local slot {0}")]
    InvalidLocalSlot(usize),
    #[error("cannot drop {0} locals")]
    InvalidLocalDrop(usize),
    #[error("invalid jump target {0}")]
    InvalidJumpTarget(usize),
    #[error("expected a boolean condition")]
    InvalidConditionType,
    #[error("integer overflow")]
    IntegerOverflow,
    #[error("invalid arithmetic type")]
    InvalidArithmeticType,
    #[error("division by zero")]
    DivisionByZero,
    #[error("execution reached the end of the bytecode without a return or halt instruction")]
    MissingReturn,
}
