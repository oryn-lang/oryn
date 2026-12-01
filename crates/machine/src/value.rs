use std::fmt::{self, Display, Formatter};

use gc_arena::{Collect, Gc, lock::RefLock};

use crate::{MachineError, StructLayout, Type};

/// An owned value that can outlive a VM execution.
#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Bool(bool),
    String(String),
    Struct {
        name: String,
        fields: Vec<(String, Value)>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Int,
    Bool,
    String,
    Struct,
    ManagedStruct,
}

impl Display for ValueKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Int => "integer",
            Self::Bool => "boolean",
            Self::String => "string",
            Self::Struct => "struct",
            Self::ManagedStruct => "managed struct",
        })
    }
}

impl Value {
    pub fn kind(&self) -> ValueKind {
        match self {
            Self::Int(_) => ValueKind::Int,
            Self::Bool(_) => ValueKind::Bool,
            Self::String(_) => ValueKind::String,
            Self::Struct { .. } => ValueKind::Struct,
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(value) => write!(f, "{value}"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::String(value) => f.write_str(value),
            Self::Struct { name, fields } => {
                write!(f, "{name} {{ ")?;
                for (index, (field, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{field}: {value}")?;
                }
                f.write_str(" }")
            }
        }
    }
}

#[derive(Clone, Copy, Collect)]
#[collect(no_drop)]
pub(crate) enum RuntimeValue<'gc> {
    Int(i64),
    Bool(bool),
    String(Gc<'gc, String>),
    Struct(Gc<'gc, RuntimeStruct<'gc>>),
    ManagedStruct(Gc<'gc, ManagedStruct<'gc>>),
}

#[derive(Collect)]
#[collect(no_drop)]
pub(crate) struct RuntimeStruct<'gc> {
    pub(crate) layout: usize,
    pub(crate) fields: Vec<RuntimeValue<'gc>>,
}

#[derive(Collect)]
#[collect(no_drop)]
pub(crate) struct ManagedStruct<'gc> {
    pub(crate) layout: usize,
    pub(crate) fields: RefLock<Vec<RuntimeValue<'gc>>>,
}

impl RuntimeValue<'_> {
    pub(crate) fn kind(self) -> ValueKind {
        self.value_type().kind()
    }

    pub(crate) fn value_type(self) -> Type {
        match self {
            Self::Int(_) => Type::Int,
            Self::Bool(_) => Type::Bool,
            Self::String(_) => Type::String,
            Self::Struct(record) => Type::Struct(record.layout),
            Self::ManagedStruct(record) => Type::ManagedStruct(record.layout),
        }
    }

    pub(crate) fn into_owned(self, layouts: &[StructLayout]) -> Result<Value, MachineError> {
        Ok(match self {
            Self::Int(value) => Value::Int(value),
            Self::Bool(value) => Value::Bool(value),
            Self::String(value) => Value::String((*value).clone()),
            Self::Struct(record) => {
                let layout = &layouts[record.layout];
                let fields = layout
                    .fields
                    .iter()
                    .zip(&record.fields)
                    .map(|(field, value)| Ok((field.name.clone(), value.into_owned(layouts)?)))
                    .collect::<Result<_, MachineError>>()?;

                Value::Struct {
                    name: layout.name.clone(),
                    fields,
                }
            }
            Self::ManagedStruct(_) => return Err(MachineError::ManagedValueEscape),
        })
    }
}
