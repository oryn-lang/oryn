use std::{
    collections::{HashMap, hash_map::Entry},
    error::Error,
    io::Write,
};

use crate::{MachineError, NativeSetupError, Value, ValueKind};

type Callback<'host> =
    dyn FnMut(&[Value], &mut dyn Write) -> Result<(), Box<dyn Error + Send + Sync>> + 'host;

struct NativeFunction<'host> {
    parameters: Vec<NativeParameter>,
    callback: Box<Callback<'host>>,
}

/// The values a native parameter accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeParameter {
    Exact(ValueKind),
    Any,
}

/// Host callbacks and their signatures, shared by compilation and execution.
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
            .register("print", [NativeParameter::Any], |args, output| {
                writeln!(output, "{}", args[0])?;

                Ok(())
            })
            .expect("the registry is empty");

        functions
    }

    /// Registers a callback with a fixed parameter signature.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        parameters: impl Into<Vec<NativeParameter>>,
        callback: impl FnMut(&[Value], &mut dyn Write) -> Result<(), Box<dyn Error + Send + Sync>>
        + 'host,
    ) -> Result<(), NativeSetupError> {
        match self.functions.entry(name.into()) {
            Entry::Occupied(entry) => Err(NativeSetupError::DuplicateNativeFunction(
                entry.key().clone(),
            )),
            Entry::Vacant(entry) => {
                entry.insert(NativeFunction {
                    parameters: parameters.into(),
                    callback: Box::new(callback),
                });

                Ok(())
            }
        }
    }

    pub fn parameters(&self, name: &str) -> Option<&[NativeParameter]> {
        self.functions
            .get(name)
            .map(|function| function.parameters.as_slice())
    }

    /// Lists registered function names and parameter signatures in unspecified order.
    pub fn signatures(&self) -> impl Iterator<Item = (&str, &[NativeParameter])> {
        self.functions
            .iter()
            .map(|(name, function)| (name.as_str(), function.parameters.as_slice()))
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

        if args.len() != function.parameters.len() {
            return Err(MachineError::NativeArity {
                name: name.to_owned(),
                expected: function.parameters.len(),
                actual: args.len(),
            });
        }

        for (parameter, argument) in function.parameters.iter().zip(args) {
            if let NativeParameter::Exact(expected) = *parameter {
                let actual = argument.kind();
                if actual != expected {
                    return Err(MachineError::TypeMismatch { expected, actual });
                }
            }
        }

        (function.callback)(args, output).map_err(|source| MachineError::NativeCallFailed {
            name: name.to_owned(),
            source,
        })
    }
}
