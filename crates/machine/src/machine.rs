use std::{
    io::{self, Write},
    ops::ControlFlow,
};

use gc_arena::{Arena, Collect, Gc, Mutation, Rootable};

use crate::{Instruction, MachineError, NativeFunctions, Value, ValueKind, value::RuntimeValue};

const INSTRUCTIONS_PER_BATCH: usize = 64;

#[derive(Default, Collect)]
#[collect(no_drop)]
struct ExecutionState<'gc> {
    stack: Vec<RuntimeValue<'gc>>,
    locals: Vec<RuntimeValue<'gc>>,
    next_instruction: usize,
}

type RuntimeArena = Arena<Rootable![ExecutionState<'_>]>;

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
        let mut arena = RuntimeArena::new(|_| ExecutionState::default());

        loop {
            let batch =
                arena.mutate_root(|gc, state| self.execute_batch(gc, state, natives, output))?;
            if let ControlFlow::Break(result) = batch {
                return Ok(result);
            }

            arena.collect_debt();
        }
    }

    fn execute_batch<'gc>(
        &self,
        gc: &Mutation<'gc>,
        state: &mut ExecutionState<'gc>,
        natives: &mut NativeFunctions<'_>,
        output: &mut dyn Write,
    ) -> Result<ControlFlow<Option<Value>>, MachineError> {
        let ExecutionState {
            stack,
            locals,
            next_instruction,
        } = state;

        for _ in 0..INSTRUCTIONS_PER_BATCH {
            let instruction = self
                .instructions
                .get(*next_instruction)
                .ok_or(MachineError::MissingReturn)?;
            *next_instruction += 1;

            match instruction {
                Instruction::PushInt(value) => stack.push(RuntimeValue::Int(*value)),
                Instruction::PushString(value) => {
                    stack.push(RuntimeValue::String(Gc::new_static(gc, value.clone())));
                }
                Instruction::PushBool(value) => stack.push(RuntimeValue::Bool(*value)),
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
                    let (left, right) = pop_int_operands(stack)?;
                    let sum = left
                        .checked_add(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(sum));
                }
                Instruction::SubInt => {
                    let (left, right) = pop_int_operands(stack)?;
                    let difference = left
                        .checked_sub(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(difference));
                }
                Instruction::MulInt => {
                    let (left, right) = pop_int_operands(stack)?;
                    let product = left
                        .checked_mul(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(product));
                }
                Instruction::DivInt => {
                    let (left, right) = pop_int_operands(stack)?;

                    if right == 0 {
                        return Err(MachineError::DivisionByZero);
                    }

                    let quotient = left
                        .checked_div(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(quotient));
                }
                Instruction::IntGt => {
                    let (left, right) = pop_int_operands(stack)?;

                    stack.push(RuntimeValue::Bool(left > right));
                }
                Instruction::IntGe => {
                    let (left, right) = pop_int_operands(stack)?;

                    stack.push(RuntimeValue::Bool(left >= right));
                }
                Instruction::IntLt => {
                    let (left, right) = pop_int_operands(stack)?;

                    stack.push(RuntimeValue::Bool(left < right));
                }
                Instruction::IntLe => {
                    let (left, right) = pop_int_operands(stack)?;

                    stack.push(RuntimeValue::Bool(left <= right));
                }
                Instruction::IntEq => {
                    let (left, right) = pop_int_operands(stack)?;

                    stack.push(RuntimeValue::Bool(left == right));
                }
                Instruction::IntNe => {
                    let (left, right) = pop_int_operands(stack)?;

                    stack.push(RuntimeValue::Bool(left != right));
                }
                Instruction::NotBool => {
                    let value = pop_bool(stack)?;

                    stack.push(RuntimeValue::Bool(!value));
                }
                Instruction::CheckBool => {
                    let value = pop_bool(stack)?;

                    stack.push(RuntimeValue::Bool(value));
                }
                Instruction::ShortCircuit { when, target } => {
                    let value = pop_bool(stack)?;

                    if value == *when {
                        if *target >= self.instructions.len() {
                            return Err(MachineError::InvalidJumpTarget(*target));
                        }

                        stack.push(RuntimeValue::Bool(value));
                        *next_instruction = *target;
                    }
                }
                Instruction::Jump(target) => {
                    if *target >= self.instructions.len() {
                        return Err(MachineError::InvalidJumpTarget(*target));
                    }

                    *next_instruction = *target;
                }
                Instruction::JumpIfFalse(target) => {
                    let condition = pop_bool(stack)?;

                    if !condition {
                        if *target >= self.instructions.len() {
                            return Err(MachineError::InvalidJumpTarget(*target));
                        }

                        *next_instruction = *target;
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

                    let args: Vec<_> = stack[start..]
                        .iter()
                        .copied()
                        .map(RuntimeValue::into_owned)
                        .collect();
                    natives.call(name, &args, output)?;

                    stack.truncate(start);
                }
                Instruction::Return => {
                    let value = stack.pop().ok_or(MachineError::StackUnderflow)?;

                    return Ok(ControlFlow::Break(Some(value.into_owned())));
                }
                Instruction::Halt => return Ok(ControlFlow::Break(None)),
            }
        }

        Ok(ControlFlow::Continue(()))
    }
}

fn pop_int_operands(stack: &mut Vec<RuntimeValue<'_>>) -> Result<(i64, i64), MachineError> {
    let right = stack.pop().ok_or(MachineError::StackUnderflow)?;
    let left = stack.pop().ok_or(MachineError::StackUnderflow)?;

    let actual = match (left, right) {
        (RuntimeValue::Int(left), RuntimeValue::Int(right)) => return Ok((left, right)),
        (RuntimeValue::Int(_), actual) => actual,
        (actual, _) => actual,
    };

    Err(MachineError::TypeMismatch {
        expected: ValueKind::Int,
        actual: actual.kind(),
    })
}

fn pop_bool(stack: &mut Vec<RuntimeValue<'_>>) -> Result<bool, MachineError> {
    let value = stack.pop().ok_or(MachineError::StackUnderflow)?;
    match value {
        RuntimeValue::Bool(value) => Ok(value),
        actual => Err(MachineError::TypeMismatch {
            expected: ValueKind::Bool,
            actual: actual.kind(),
        }),
    }
}
