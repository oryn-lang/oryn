use thiserror::Error;

#[derive(Debug, Error)]
pub enum MachineError {
    #[error("operand stack underflow")]
    StackUnderflow,
    #[error("integer overflow")]
    IntegerOverflow,
    #[error("division by zero")]
    DivisionByZero,
    #[error("execution reached the end of the bytecode without a return instruction")]
    MissingReturn,
}
