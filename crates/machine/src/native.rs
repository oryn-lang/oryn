use std::{
    collections::{HashMap, hash_map::Entry},
    error::Error,
    io::Write,
};

use crate::{MachineError, NativeSetupError, Value};

type Callback<'host> =
    dyn FnMut(&[Value], &mut dyn Write) -> Result<(), Box<dyn Error + Send + Sync>> + 'host;

struct NativeFunction<'host> {
    arity: usize,
    callback: Box<Callback<'host>>,
}

/// Host callbacks and their argument counts, shared by compilation and execution.
#[derive(Default)]
pub struct NativeFunctions<'host> {
    functions: HashMap<String, NativeFunction<'host>>,
}

impl<'host> NativeFunctions<'host> {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a registry with Oryn's default native functions.
    pub fn with_defaults() -> Self {
        let mut functions = Self::new();

        functions
            .register("print", 1, |args, output| {
                writeln!(output, "{}", args[0])?;

                Ok(())
            })
            .expect("the registry is empty");

        functions
    }

    /// Registers a callback with a fixed number of arguments.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        arity: usize,
        callback: impl FnMut(&[Value], &mut dyn Write) -> Result<(), Box<dyn Error + Send + Sync>>
        + 'host,
    ) -> Result<(), NativeSetupError> {
        match self.functions.entry(name.into()) {
            Entry::Occupied(entry) => Err(NativeSetupError::DuplicateNativeFunction(
                entry.key().clone(),
            )),
            Entry::Vacant(entry) => {
                entry.insert(NativeFunction {
                    arity,
                    callback: Box::new(callback),
                });

                Ok(())
            }
        }
    }

    pub fn arity(&self, name: &str) -> Option<usize> {
        self.functions.get(name).map(|function| function.arity)
    }

    pub(crate) fn call(
        &mut self,
        name: &str,
        args: &[Value],
        output: &mut dyn Write,
    ) -> Result<(), MachineError> {
        let function = self
            .functions
            .get_mut(name)
            .ok_or_else(|| MachineError::UnknownNativeFunction(name.to_owned()))?;

        if args.len() != function.arity {
            return Err(MachineError::NativeArity {
                name: name.to_owned(),
                expected: function.arity,
                actual: args.len(),
            });
        }

        (function.callback)(args, output).map_err(|source| MachineError::NativeCallFailed {
            name: name.to_owned(),
            source,
        })
    }
}
