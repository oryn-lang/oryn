use std::{
    io::{self, Write},
    ops::ControlFlow,
};

use gc_arena::{Arena, Collect, Gc, Mutation, Rootable};

use crate::{
    Instruction, MachineError, NativeFunctions, Program, Value, ValueKind, value::RuntimeValue,
};

const INSTRUCTIONS_PER_BATCH: usize = 64;

#[derive(Collect)]
#[collect(no_drop)]
struct ExecutionState<'gc> {
    stack: Vec<RuntimeValue<'gc>>,
    frames: Vec<Frame<'gc>>,
}

#[derive(Default, Collect)]
#[collect(no_drop)]
struct Frame<'gc> {
    function: Option<usize>,
    stack_base: usize,
    locals: Vec<RuntimeValue<'gc>>,
    next_instruction: usize,
}

type RuntimeArena = Arena<Rootable![ExecutionState<'_>]>;

/// Holds a sequence of instructions for execution.
pub struct Machine {
    program: Program,
}

impl Machine {
    /// Creates a [`Machine`] from a sequence of instructions.
    pub fn new(program: impl Into<Program>) -> Self {
        Self {
            program: program.into(),
        }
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
        let mut arena = RuntimeArena::new(|_| ExecutionState {
            stack: Vec::new(),
            frames: vec![Frame::default()],
        });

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
        let ExecutionState { stack, frames } = state;

        for _ in 0..INSTRUCTIONS_PER_BATCH {
            let frame = frames.last_mut().expect("execution has an active frame");
            let function = frame.function.map(|index| &self.program.functions[index]);
            let instructions = function.map_or(self.program.entry.as_slice(), |function| {
                function.instructions.as_slice()
            });
            let stack_base = frame.stack_base;
            let locals = &mut frame.locals;
            let next_instruction = &mut frame.next_instruction;
            let instruction = instructions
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
                    locals.push(pop_value(stack, stack_base)?);
                }
                Instruction::LoadLocal(slot) => {
                    let value = locals
                        .get(*slot)
                        .ok_or(MachineError::InvalidLocalSlot(*slot))?;

                    stack.push(*value);
                }
                Instruction::AddInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;
                    let sum = left
                        .checked_add(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(sum));
                }
                Instruction::SubInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;
                    let difference = left
                        .checked_sub(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(difference));
                }
                Instruction::MulInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;
                    let product = left
                        .checked_mul(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(product));
                }
                Instruction::DivInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    if right == 0 {
                        return Err(MachineError::DivisionByZero);
                    }

                    let quotient = left
                        .checked_div(right)
                        .ok_or(MachineError::IntegerOverflow)?;

                    stack.push(RuntimeValue::Int(quotient));
                }
                Instruction::IntGt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(left > right));
                }
                Instruction::IntGe => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(left >= right));
                }
                Instruction::IntLt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(left < right));
                }
                Instruction::IntLe => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(left <= right));
                }
                Instruction::IntEq => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(left == right));
                }
                Instruction::IntNe => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(left != right));
                }
                Instruction::NotBool => {
                    let value = pop_bool(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(!value));
                }
                Instruction::CheckBool => {
                    let value = pop_bool(stack, stack_base)?;

                    stack.push(RuntimeValue::Bool(value));
                }
                Instruction::ShortCircuit { when, target } => {
                    let value = pop_bool(stack, stack_base)?;

                    if value == *when {
                        if *target >= instructions.len() {
                            return Err(MachineError::InvalidJumpTarget(*target));
                        }

                        stack.push(RuntimeValue::Bool(value));
                        *next_instruction = *target;
                    }
                }
                Instruction::Jump(target) => {
                    if *target >= instructions.len() {
                        return Err(MachineError::InvalidJumpTarget(*target));
                    }

                    *next_instruction = *target;
                }
                Instruction::JumpIfFalse(target) => {
                    let condition = pop_bool(stack, stack_base)?;

                    if !condition {
                        if *target >= instructions.len() {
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
                    let start = argument_start(stack.len(), stack_base, *argc)?;

                    let args: Vec<_> = stack[start..]
                        .iter()
                        .copied()
                        .map(RuntimeValue::into_owned)
                        .collect();
                    natives.call(name, &args, output)?;

                    stack.truncate(start);
                }
                Instruction::Call { function, argc } => {
                    let callee = self
                        .program
                        .functions
                        .get(*function)
                        .ok_or(MachineError::InvalidFunction(*function))?;
                    let expected = callee.parameters.len();
                    if expected != *argc {
                        return Err(MachineError::FunctionArity {
                            name: callee.name.clone(),
                            expected,
                            actual: *argc,
                        });
                    }
                    let start = argument_start(stack.len(), stack_base, *argc)?;
                    for (argument, expected) in stack[start..].iter().zip(&callee.parameters) {
                        check_type(*expected, argument.kind())?;
                    }

                    frames.push(Frame {
                        function: Some(*function),
                        stack_base: start,
                        locals: stack.split_off(start),
                        next_instruction: 0,
                    });
                }
                Instruction::Pop => {
                    pop_value(stack, stack_base)?;
                }
                Instruction::Return => {
                    let value = pop_value(stack, stack_base)?;

                    if let Some(function) = function {
                        check_type(function.result, value.kind())?;
                        frames.pop();
                        stack.truncate(stack_base);
                        stack.push(value);
                    } else {
                        return Ok(ControlFlow::Break(Some(value.into_owned())));
                    }
                }
                Instruction::Halt => {
                    if function.is_some() {
                        return Err(MachineError::HaltInFunction);
                    }

                    return Ok(ControlFlow::Break(None));
                }
            }
        }

        Ok(ControlFlow::Continue(()))
    }
}

fn check_type(expected: ValueKind, actual: ValueKind) -> Result<(), MachineError> {
    if expected != actual {
        return Err(MachineError::TypeMismatch { expected, actual });
    }
    Ok(())
}

fn argument_start(len: usize, stack_base: usize, argc: usize) -> Result<usize, MachineError> {
    len.checked_sub(argc)
        .filter(|start| *start >= stack_base)
        .ok_or(MachineError::StackUnderflow)
}

fn pop_value<'gc>(
    stack: &mut Vec<RuntimeValue<'gc>>,
    stack_base: usize,
) -> Result<RuntimeValue<'gc>, MachineError> {
    if stack.len() <= stack_base {
        return Err(MachineError::StackUnderflow);
    }
    stack.pop().ok_or(MachineError::StackUnderflow)
}

fn pop_int_operands(
    stack: &mut Vec<RuntimeValue<'_>>,
    stack_base: usize,
) -> Result<(i64, i64), MachineError> {
    let right = pop_value(stack, stack_base)?;
    let left = pop_value(stack, stack_base)?;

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

fn pop_bool(stack: &mut Vec<RuntimeValue<'_>>, stack_base: usize) -> Result<bool, MachineError> {
    let value = pop_value(stack, stack_base)?;
    match value {
        RuntimeValue::Bool(value) => Ok(value),
        actual => Err(MachineError::TypeMismatch {
            expected: ValueKind::Bool,
            actual: actual.kind(),
        }),
    }
}
