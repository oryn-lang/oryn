use gc_arena::Collect;

use crate::{Function, MachineError, Program, StructLayout, Type, Value, value::RuntimeValue};

#[derive(Collect)]
#[collect(no_drop)]
pub(super) struct ExecutionState<'gc> {
    pub(super) stack: Vec<RuntimeValue<'gc>>,
    pub(super) locals: Vec<RuntimeValue<'gc>>,
    pub(super) frames: Vec<Frame>,
}

#[derive(Default, Collect)]
#[collect(no_drop)]
pub(super) struct Frame {
    pub(super) function: Option<usize>,
    pub(super) stack_base: usize,
    pub(super) locals_base: usize,
    pub(super) next_instruction: usize,
}

impl ExecutionState<'_> {
    pub(super) fn new() -> Self {
        Self {
            stack: Vec::new(),
            locals: Vec::new(),
            frames: vec![Frame::default()],
        }
    }

    pub(super) fn call(
        &mut self,
        program: &Program,
        stack_base: usize,
        function: usize,
        argc: usize,
    ) -> Result<(), MachineError> {
        let callee = program
            .functions
            .get(function)
            .ok_or(MachineError::InvalidFunction(function))?;
        let expected = callee.parameters.len();

        if expected != argc {
            return Err(MachineError::FunctionArity {
                name: callee.name.clone(),
                expected,
                actual: argc,
            });
        }

        let start = argument_start(self.stack.len(), stack_base, argc)?;
        for (argument, expected) in self.stack[start..].iter().zip(&callee.parameters) {
            check_type(*expected, argument.value_type())?;
        }

        let locals_base = self.locals.len();
        self.locals.extend_from_slice(&self.stack[start..]);
        self.stack.truncate(start);

        self.frames.push(Frame {
            function: Some(function),
            stack_base: start,
            locals_base,
            next_instruction: 0,
        });

        Ok(())
    }

    pub(super) fn return_from(
        &mut self,
        stack_base: usize,
        function: Option<&Function>,
        layouts: &[StructLayout],
    ) -> Result<Option<Value>, MachineError> {
        let value = pop_value(&mut self.stack, stack_base)?;

        if let Some(function) = function {
            check_type(function.result, value.value_type())?;
            let frame = self.frames.pop().expect("execution has an active frame");

            self.locals.truncate(frame.locals_base);
            self.stack.truncate(stack_base);
            self.stack.push(value);

            Ok(None)
        } else {
            Ok(Some(value.into_owned(layouts)?))
        }
    }
}

pub(super) fn check_type(expected: Type, actual: Type) -> Result<(), MachineError> {
    if expected != actual {
        return Err(match (expected, actual) {
            (Type::Struct(expected), Type::Struct(actual))
            | (Type::ManagedStruct(expected), Type::ManagedStruct(actual)) => {
                MachineError::StructTypeMismatch { expected, actual }
            }
            _ => MachineError::TypeMismatch {
                expected: expected.kind(),
                actual: actual.kind(),
            },
        });
    }

    Ok(())
}

pub(super) fn argument_start(
    len: usize,
    stack_base: usize,
    argc: usize,
) -> Result<usize, MachineError> {
    len.checked_sub(argc)
        .filter(|start| *start >= stack_base)
        .ok_or(MachineError::StackUnderflow)
}

pub(super) fn pop_value<'gc>(
    stack: &mut Vec<RuntimeValue<'gc>>,
    stack_base: usize,
) -> Result<RuntimeValue<'gc>, MachineError> {
    if stack.len() <= stack_base {
        return Err(MachineError::StackUnderflow);
    }

    stack.pop().ok_or(MachineError::StackUnderflow)
}
