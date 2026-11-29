use crate::{Instruction, MachineError, Value};

/// Holds a sequence of instructions for execution.
pub struct Machine {
    instructions: Vec<Instruction>,
}

impl Machine {
    /// Creates a [`Machine`] from a sequence of instructions.
    pub fn new(instructions: Vec<Instruction>) -> Self {
        Self { instructions }
    }

    /// Executes the instructions with a fresh operand stack and returns the value popped by `Return`.
    pub fn execute(&self) -> Result<Option<Value>, MachineError> {
        let mut stack = Vec::new();

        for instruction in &self.instructions {
            match instruction {
                Instruction::PushInt(value) => stack.push(*value),
                Instruction::AddInt => {
                    let right = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let left = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let sum = left
                        .checked_add(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(sum);
                }
                Instruction::SubInt => {
                    let right = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let left = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let diff = left
                        .checked_sub(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(diff);
                }
                Instruction::MulInt => {
                    let right = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let left = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let product = left
                        .checked_mul(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(product);
                }
                Instruction::DivInt => {
                    let right = stack.pop().ok_or(MachineError::StackUnderflow)?;
                    let left = stack.pop().ok_or(MachineError::StackUnderflow)?;

                    if right == 0 {
                        return Err(MachineError::DivisionByZero);
                    }

                    let quotient = left
                        .checked_div(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(quotient);
                }
                Instruction::Return => {
                    let value = stack.pop().ok_or(MachineError::StackUnderflow)?;

                    return Ok(Some(Value::Int(value)));
                }
            }
        }

        Err(MachineError::MissingReturn)
    }
}
