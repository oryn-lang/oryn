use std::{
    io::{self, Write},
    ops::ControlFlow,
};

use gc_arena::{Arena, Gc, Mutation, Rootable};

use crate::{
    Instruction, IntArithmeticOp, IntComparisonOp, IntOperand, MachineError, NativeFunctions,
    Program, Value, ValueKind, value::RuntimeValue,
};

mod frame;

use frame::{ExecutionState, argument_start, check_type, pop_value};

const INSTRUCTIONS_PER_BATCH: usize = 64;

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
        let mut arena = RuntimeArena::new(|_| ExecutionState::new());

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
        for _ in 0..INSTRUCTIONS_PER_BATCH {
            let ExecutionState {
                stack,
                locals,
                frames,
            } = &mut *state;
            let frame = frames.last_mut().expect("execution has an active frame");
            let function = frame.function.map(|index| &self.program.functions[index]);
            let instructions = function.map_or(self.program.entry.as_slice(), |function| {
                function.instructions.as_slice()
            });
            let stack_base = frame.stack_base;
            let locals_base = frame.locals_base;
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
                    stack.push(load_local(locals, locals_base, *slot)?);
                }
                Instruction::StoreLocal(slot) => {
                    let index = local_index(locals.len(), locals_base, *slot)?;
                    let value = pop_value(stack, stack_base)?;
                    check_type(locals[index].kind(), value.kind())?;

                    locals[index] = value;
                }
                Instruction::AddInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;
                    let sum = checked_arithmetic(IntArithmeticOp::Add, left, right)?;

                    stack.push(RuntimeValue::Int(sum));
                }
                Instruction::SubInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;
                    let difference = checked_arithmetic(IntArithmeticOp::Sub, left, right)?;

                    stack.push(RuntimeValue::Int(difference));
                }
                Instruction::MulInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;
                    let product = checked_arithmetic(IntArithmeticOp::Mul, left, right)?;

                    stack.push(RuntimeValue::Int(product));
                }
                Instruction::DivInt => {
                    let (left, right) = pop_int_operands(stack, stack_base)?;

                    let quotient = checked_arithmetic(IntArithmeticOp::Div, left, right)?;

                    stack.push(RuntimeValue::Int(quotient));
                }
                Instruction::IntArithmetic(arithmetic) => {
                    let left = read_int_operand(&arithmetic.left, locals, locals_base)?;
                    let right = read_int_operand(&arithmetic.right, locals, locals_base)?;
                    let result = checked_arithmetic(arithmetic.op, left, right)?;

                    stack.push(RuntimeValue::Int(result));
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
                Instruction::JumpIfCompareFalse { comparison, target } => {
                    let left = read_int_operand(&comparison.left, locals, locals_base)?;
                    let right = read_int_operand(&comparison.right, locals, locals_base)?;
                    let condition = match comparison.op {
                        IntComparisonOp::Gt => left > right,
                        IntComparisonOp::Ge => left >= right,
                        IntComparisonOp::Lt => left < right,
                        IntComparisonOp::Le => left <= right,
                        IntComparisonOp::Eq => left == right,
                        IntComparisonOp::Ne => left != right,
                    };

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
                        .filter(|remaining| *remaining >= locals_base)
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
                    state.call(&self.program, stack_base, *function, *argc)?;
                }
                Instruction::Pop => {
                    pop_value(stack, stack_base)?;
                }
                Instruction::Return => {
                    if let Some(value) = state.return_from(stack_base, function)? {
                        return Ok(ControlFlow::Break(Some(value)));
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

fn checked_arithmetic(op: IntArithmeticOp, left: i64, right: i64) -> Result<i64, MachineError> {
    let result = match op {
        IntArithmeticOp::Add => left.checked_add(right),
        IntArithmeticOp::Sub => left.checked_sub(right),
        IntArithmeticOp::Mul => left.checked_mul(right),
        IntArithmeticOp::Div if right == 0 => return Err(MachineError::DivisionByZero),
        IntArithmeticOp::Div => left.checked_div(right),
    };

    result.ok_or(MachineError::IntegerOverflow)
}

fn load_local<'gc>(
    locals: &[RuntimeValue<'gc>],
    locals_base: usize,
    slot: usize,
) -> Result<RuntimeValue<'gc>, MachineError> {
    Ok(locals[local_index(locals.len(), locals_base, slot)?])
}

fn local_index(len: usize, locals_base: usize, slot: usize) -> Result<usize, MachineError> {
    locals_base
        .checked_add(slot)
        .filter(|index| *index < len)
        .ok_or(MachineError::InvalidLocalSlot(slot))
}

fn read_int_operand(
    operand: &IntOperand,
    locals: &[RuntimeValue<'_>],
    locals_base: usize,
) -> Result<i64, MachineError> {
    match *operand {
        IntOperand::Constant(value) => Ok(value),
        IntOperand::Local(slot) => match load_local(locals, locals_base, slot)? {
            RuntimeValue::Int(value) => Ok(value),
            actual => Err(MachineError::TypeMismatch {
                expected: ValueKind::Int,
                actual: actual.kind(),
            }),
        },
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Function;

    #[test]
    fn callee_cannot_consume_the_callers_stack_values() {
        let machine = Machine::new(Program {
            entry: vec![
                Instruction::PushInt(42),
                Instruction::Call {
                    function: 0,
                    argc: 0,
                },
                Instruction::Return,
            ],
            functions: vec![Function {
                name: "invalid".into(),
                parameters: vec![],
                result: ValueKind::Int,
                instructions: vec![Instruction::Return],
            }],
        });

        assert!(matches!(
            machine.execute(),
            Err(MachineError::StackUnderflow)
        ));
    }

    #[test]
    fn callee_cannot_drop_the_callers_locals() {
        let machine = Machine::new(Program {
            entry: vec![
                Instruction::PushInt(42),
                Instruction::BindLocal,
                Instruction::Call {
                    function: 0,
                    argc: 0,
                },
                Instruction::Return,
            ],
            functions: vec![Function {
                name: "invalid".into(),
                parameters: vec![],
                result: ValueKind::Int,
                instructions: vec![Instruction::DropLocals(1)],
            }],
        });

        assert!(matches!(
            machine.execute(),
            Err(MachineError::InvalidLocalDrop(1))
        ));
    }

    #[test]
    fn collection_keeps_strings_in_suspended_frames_alive() {
        let message = "still live";
        let mut callee = Vec::new();

        // Use the rest of the first batch without allocating or returning.
        callee.extend((1..=INSTRUCTIONS_PER_BATCH - 3).map(Instruction::Jump));
        callee.extend([Instruction::PushInt(0), Instruction::Return]);

        let machine = Machine::new(Program {
            entry: vec![
                Instruction::PushString(message.into()),
                Instruction::BindLocal,
                Instruction::Call {
                    function: 0,
                    argc: 0,
                },
                Instruction::Pop,
                Instruction::LoadLocal(0),
                Instruction::Return,
            ],
            functions: vec![Function {
                name: "callee".into(),
                parameters: vec![],
                result: ValueKind::Int,
                instructions: callee,
            }],
        });
        let mut arena = RuntimeArena::new(|_| ExecutionState::new());
        let mut natives = NativeFunctions::new();
        let mut output = io::sink();

        arena.mutate_root(|gc, state| {
            let batch = machine
                .execute_batch(gc, state, &mut natives, &mut output)
                .unwrap();

            assert!(matches!(batch, ControlFlow::Continue(())));
            assert_eq!(state.frames.len(), 2);
            assert!(state.stack.is_empty());
            assert_eq!(state.frames[1].locals_base, state.locals.len());
            assert_eq!(state.locals.len(), 1);
        });
        arena.finish_cycle();
        let result = arena
            .mutate_root(|gc, state| machine.execute_batch(gc, state, &mut natives, &mut output))
            .unwrap();

        assert!(
            matches!(result, ControlFlow::Break(Some(Value::String(value))) if value == message)
        );
    }
}
