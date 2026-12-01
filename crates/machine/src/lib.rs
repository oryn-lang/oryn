mod error;
mod instruction;
mod machine;
mod native;
mod program;
mod value;

pub use error::{MachineError, NativeSetupError};
pub use instruction::{
    Instruction, IntArithmetic, IntArithmeticOp, IntComparison, IntComparisonOp, IntOperand,
};
pub use machine::Machine;
pub use native::{NativeFunctions, NativeParameter};
pub use program::{Function, Program, StructField, StructLayout, Type};
pub use value::{Value, ValueKind};
