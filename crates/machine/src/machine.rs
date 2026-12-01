use std::io::{self, Write};

use crate::{Instruction, MachineError, NativeFunctions, Value, ValueKind};

/// Holds a sequence of instructions for execution.
pub struct Machine {
    instructions: Vec<Instruction>,
}

impl Machine {
    /// Creates a [`Machine`] from a sequence of instructions.
    pub fn new(instructions: Vec<Instruction>) -> Self {
        Self { instructions }
    }

    /// Executes without native functions.
    pub fn execute(&self) -> Result<Option<Value>, MachineError> {
        self.execute_with(&mut NativeFunctions::new(), &mut io::sink())
    }

    /// Executes with host callbacks and an output sink, returning the file's optional value.
    pub fn execute_with(
        &self,
        natives: &mut NativeFunctions<'_>,
        output: &mut dyn Write,
    ) -> Result<Option<Value>, MachineError> {
        let mut stack = Vec::new();
        let mut locals = Vec::new();
        let mut next_instruction = 0;

        while let Some(instruction) = self.instructions.get(next_instruction) {
            next_instruction += 1;

            match instruction {
                Instruction::PushInt(value) => stack.push(Value::Int(*value)),
                Instruction::PushBool(value) => stack.push(Value::Bool(*value)),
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
                Instruction::IntGe => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left >= right));
                }
                Instruction::IntLt => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left < right));
                }
                Instruction::IntLe => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left <= right));
                }
                Instruction::IntEq => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left == right));
                }
                Instruction::IntNe => {
                    let (left, right) = pop_int_operands(&mut stack)?;

                    stack.push(Value::Bool(left != right));
                }
                Instruction::NotBool => {
                    let value = pop_bool(&mut stack)?;

                    stack.push(Value::Bool(!value));
                }
                Instruction::CheckBool => {
                    let value = pop_bool(&mut stack)?;

                    stack.push(Value::Bool(value));
                }
                Instruction::ShortCircuit { when, target } => {
                    let value = pop_bool(&mut stack)?;

                    if value == *when {
                        if *target >= self.instructions.len() {
                            return Err(MachineError::InvalidJumpTarget(*target));
                        }

                        stack.push(Value::Bool(value));
                        next_instruction = *target;
                    }
                }
                Instruction::Jump(target) => {
                    if *target >= self.instructions.len() {
                        return Err(MachineError::InvalidJumpTarget(*target));
                    }

                    next_instruction = *target;
                }
                Instruction::JumpIfFalse(target) => {
                    let condition = pop_bool(&mut stack)?;

                    if !condition {
                        if *target >= self.instructions.len() {
                            return Err(MachineError::InvalidJumpTarget(*target));
                        }

                        next_instruction = *target;
                    }
                }
                Instruction::DropLocals(count) => {
                    let remaining = locals
                        .len()
                        .checked_sub(*count)
                        .ok_or(MachineError::InvalidLocalDrop(*count))?;

                    locals.truncate(remaining);
                }
                Instruction::CallNative { name, argc } => {
                    let start = stack
                        .len()
                        .checked_sub(*argc)
                        .ok_or(MachineError::StackUnderflow)?;

                    natives.call(name, &stack[start..], output)?;

                    stack.truncate(start);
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

    let actual = match (left, right) {
        (Value::Int(left), Value::Int(right)) => return Ok((left, right)),
        (Value::Int(_), actual) => actual,
        (actual, _) => actual,
    };

    Err(MachineError::TypeMismatch {
        expected: ValueKind::Int,
        actual: actual.kind(),
    })
}

fn pop_bool(stack: &mut Vec<Value>) -> Result<bool, MachineError> {
    let value = stack.pop().ok_or(MachineError::StackUnderflow)?;
    match value {
        Value::Bool(value) => Ok(value),
        actual => Err(MachineError::TypeMismatch {
            expected: ValueKind::Bool,
            actual: actual.kind(),
        }),
    }
}
