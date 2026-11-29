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

    /// Executes with a fresh operand stack. `Return` yields a value and `Halt` yields none.
    pub fn execute(&self) -> Result<Option<Value>, MachineError> {
        let mut stack = Vec::new();
        let mut locals = Vec::new();

        for instruction in &self.instructions {
            match instruction {
                Instruction::PushInt(value) => stack.push(Value::Int(*value)),
                Instruction::BindLocal => {
                    locals.push(stack.pop().ok_or(MachineError::StackUnderflow)?);
                }
                Instruction::LoadLocal(slot) => {
                    let value = locals
                        .get(*slot)
                        .ok_or(MachineError::InvalidLocalSlot(*slot))?;

                    stack.push(*value);
                }
                Instruction::AddInt => {
                    let (left, right) = pop_int_operands(&mut stack)?;
                    let sum = left
                        .checked_add(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(Value::Int(sum));
                }
                Instruction::SubInt => {
                    let (left, right) = pop_int_operands(&mut stack)?;
                    let difference = left
                        .checked_sub(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(Value::Int(difference));
                }
                Instruction::MulInt => {
                    let (left, right) = pop_int_operands(&mut stack)?;
                    let product = left
                        .checked_mul(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(Value::Int(product));
                }
                Instruction::DivInt => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    if right == 0 {
                        return Err(MachineError::DivisionByZero);
                    }

                    let quotient = left
                        .checked_div(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(Value::Int(quotient));
                }
                Instruction::IntGt => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left > right));
                }
                Instruction::IntLt => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left < right));
                }
                Instruction::IntEq => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left == right));
                }
                Instruction::Return => {
                    let value = stack.pop().ok_or(MachineError::StackUnderflow)?;

                    return Ok(Some(value));
                }
                Instruction::Halt => return Ok(None),
            }
        }

        Err(MachineError::MissingReturn)
    }
}

fn pop_int_operands(stack: &mut Vec<Value>) -> Result<(i64, i64), MachineError> {
    let right = stack.pop().ok_or(MachineError::StackUnderflow)?;
    let left = stack.pop().ok_or(MachineError::StackUnderflow)?;

    match (left, right) {
        (Value::Int(left), Value::Int(right)) => Ok((left, right)),
        _ => Err(MachineError::InvalidArithmeticType),
    }
}
