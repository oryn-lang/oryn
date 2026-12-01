use std::collections::{HashMap, HashSet};

use oryn_machine::{StructField, StructLayout, Type, ValueKind};

use crate::{
    SyntaxError,
    ast::{StructDecl, TypeName},
};

/// Source spellings of the built-in value types.
pub const BUILTIN_TYPES: &[(&str, ValueKind)] = &[
    ("Int", ValueKind::Int),
    ("Bool", ValueKind::Bool),
    ("Str", ValueKind::String),
];

#[derive(Default)]
pub(super) struct StructTypes {
    indices: HashMap<String, usize>,
    pub(super) layouts: Vec<StructLayout>,
}

impl StructTypes {
    pub(super) fn collect(declarations: Vec<StructDecl>) -> Result<Self, SyntaxError> {
        let mut types = Self::default();
        for (index, declaration) in declarations.iter().enumerate() {
            if BUILTIN_TYPES
                .iter()
                .any(|(name, _)| *name == declaration.name)
                || types
                    .indices
                    .insert(declaration.name.clone(), index)
                    .is_some()
            {
                return Err(SyntaxError {
                    span: declaration.span.clone(),
                    message: format!("duplicate type `{}`", declaration.name),
                });
            }
        }

        for declaration in declarations {
            let mut names = HashSet::new();
            let mut fields = Vec::with_capacity(declaration.fields.len());
            for field in declaration.fields {
                if !names.insert(field.name.clone()) {
                    return Err(SyntaxError {
                        span: field.span,
                        message: format!("duplicate field `{}`", field.name),
                    });
                }

                fields.push(StructField {
                    name: field.name,
                    kind: types.resolve(&field.kind)?,
                });
            }
            types.layouts.push(StructLayout {
                name: declaration.name,
                fields,
            });
        }

        Ok(types)
    }

    pub(super) fn index(&self, name: &str) -> Option<usize> {
        self.indices.get(name).copied()
    }

    pub(super) fn resolve(&self, name: &TypeName) -> Result<Type, SyntaxError> {
        if let Some(index) = self.index(&name.name) {
            return Ok(if name.managed {
                Type::ManagedStruct(index)
            } else {
                Type::Struct(index)
            });
        }
        if name.managed {
            return Err(SyntaxError {
                span: name.span.clone(),
                message: format!(
                    "managed type `${}` requires a struct declaration",
                    name.name
                ),
            });
        }

        let builtin = BUILTIN_TYPES
            .iter()
            .find_map(|&(spelling, kind)| (spelling == name.name).then_some(kind));
        match builtin {
            Some(ValueKind::Int) => Ok(Type::Int),
            Some(ValueKind::Bool) => Ok(Type::Bool),
            Some(ValueKind::String) => Ok(Type::String),
            _ => Err(SyntaxError {
                span: name.span.clone(),
                message: format!("unknown type `{}`", name.name),
            }),
        }
    }

    pub(super) fn name(&self, kind: Type) -> String {
        match kind {
            Type::Struct(index) => self.layouts[index].name.clone(),
            Type::ManagedStruct(index) => format!("${}", self.layouts[index].name),
            _ => kind.kind().to_string(),
        }
    }
}
