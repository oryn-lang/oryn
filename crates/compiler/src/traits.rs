use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
};

use oryn_machine::{StructField, Type};

use crate::{
    StructSymbols, SyntaxError,
    ast::{Block, MethodDecl, TraitDecl, TraitImpl},
    types::{BUILTIN_TYPES, StructTypes},
};

#[derive(Clone, Copy)]
pub(super) struct Receiver<'a> {
    pub(super) interface: &'a str,
    pub(super) layout: Option<usize>,
}

pub(super) enum MethodReceiver<'a> {
    Static(usize),
    Instance(usize),
    Qualified {
        layout: usize,
        interface: &'a str,
        has_receiver: bool,
    },
    WithinTrait(Receiver<'a>),
}

#[derive(PartialEq, Eq)]
pub(super) struct MethodSignature {
    pub(super) has_receiver: bool,
    pub(super) parameters: Vec<Type>,
    pub(super) result: Type,
}

impl MethodSignature {
    fn resolve(method: &MethodDecl, structs: &StructTypes) -> Result<Self, SyntaxError> {
        let mut names = HashSet::new();
        let mut parameters = Vec::new();

        for parameter in &method.parameters {
            if !names.insert(&parameter.name) {
                return Err(SyntaxError {
                    span: parameter.span.clone(),
                    message: format!("duplicate parameter `{}`", parameter.name),
                });
            }
            parameters.push(structs.resolve(&parameter.kind)?);
        }

        Ok(Self {
            has_receiver: method.has_receiver,
            parameters,
            result: structs.resolve(&method.result)?,
        })
    }
}

pub(super) struct Method<'a> {
    pub(super) interface: &'a str,
    pub(super) layout: usize,
    pub(super) declaration: &'a MethodDecl,
    pub(super) body: &'a Block,
    pub(super) signature: &'a MethodSignature,
}

pub(super) struct Traits<'a> {
    contracts: HashMap<&'a str, HashMap<&'a str, MethodSignature>>,
    by_receiver: HashMap<usize, HashMap<&'a str, Vec<usize>>>,
    methods: Vec<Implementation<'a>>,
    first_index: usize,
    fields: HashMap<&'a str, HashMap<&'a str, Type>>,
    field_slots: HashMap<usize, HashMap<&'a str, HashMap<&'a str, usize>>>,
    aliases: HashMap<usize, HashMap<&'a str, &'a str>>,
}

struct Implementation<'a> {
    interface: &'a str,
    layout: usize,
    declaration: &'a MethodDecl,
    body: &'a Block,
    named: bool,
}

impl<'a> Traits<'a> {
    pub(super) fn collect(
        declarations: &'a [TraitDecl],
        implementations: &'a [TraitImpl],
        structs: &mut StructTypes,
        first_index: usize,
        symbols: Option<&RefCell<StructSymbols>>,
    ) -> Result<Self, SyntaxError> {
        let mut contracts = HashMap::new();
        let mut traits = HashMap::new();
        let mut fields = HashMap::new();

        for declaration in declarations {
            let name = declaration.name.as_str();
            if structs.index(name).is_some()
                || BUILTIN_TYPES.iter().any(|(builtin, _)| *builtin == name)
                || traits.insert(name, declaration).is_some()
            {
                return Err(SyntaxError {
                    span: declaration.span.clone(),
                    message: format!("duplicate type `{name}`"),
                });
            }

            let mut methods = HashMap::new();
            for method in &declaration.methods {
                let name = method.name.as_str();
                if methods.contains_key(name) {
                    return Err(SyntaxError {
                        span: method.span.clone(),
                        message: format!("duplicate trait method `{name}`"),
                    });
                }
                methods.insert(name, MethodSignature::resolve(method, structs)?);
            }
            contracts.insert(name, methods);
            let mut field_types = HashMap::new();
            for field in &declaration.fields {
                let kind = structs.resolve(&field.kind)?;
                if field_types.insert(field.name.as_str(), kind).is_some() {
                    return Err(SyntaxError {
                        span: field.span.clone(),
                        message: format!("duplicate trait field `{}`", field.name),
                    });
                }
                if let Some(symbols) = symbols {
                    symbols.borrow_mut().declare_trait_field(field);
                }
            }
            fields.insert(name, field_types);
        }

        let mut table = Self {
            contracts,
            by_receiver: HashMap::new(),
            methods: Vec::new(),
            first_index,
            fields,
            field_slots: HashMap::new(),
            aliases: HashMap::new(),
        };
        let mut pairs = HashSet::new();

        for implementation in implementations {
            let target = implementation.target.name.as_str();
            let interface = implementation.interface.name.as_str();
            let layout = structs.index(target).ok_or_else(|| SyntaxError {
                span: implementation.target.span.clone(),
                message: format!("expected a struct, found `{target}`"),
            })?;
            let declaration = traits.get(interface).ok_or_else(|| SyntaxError {
                span: implementation.interface.span.clone(),
                message: format!("unknown trait `{interface}`"),
            })?;
            if !pairs.insert((layout, interface)) {
                return Err(SyntaxError {
                    span: implementation.interface.span.clone(),
                    message: format!("duplicate implementation of `{interface}` for `{target}`"),
                });
            }

            table.add_fields(implementation, declaration, structs, layout, symbols)?;
            table.add_implementation(implementation, declaration, structs, layout)?;
        }

        Ok(table)
    }

    fn add_fields(
        &mut self,
        implementation: &'a TraitImpl,
        declaration: &'a TraitDecl,
        structs: &mut StructTypes,
        layout: usize,
        symbols: Option<&RefCell<StructSymbols>>,
    ) -> Result<(), SyntaxError> {
        let target = &mut structs.layouts[layout];
        let interface = declaration.name.as_str();
        let aliases = self.aliases.entry(layout).or_default();
        if let Some(alias) = &implementation.alias
            && (target.fields.iter().any(|field| field.name == alias.name)
                || aliases.insert(&alias.name, interface).is_some())
        {
            return Err(SyntaxError {
                span: alias.span.clone(),
                message: format!(
                    "composition name `{}` conflicts on `{}`",
                    alias.name, target.name
                ),
            });
        }
        let mut slots = HashMap::new();
        for field in &declaration.fields {
            let name = match &implementation.alias {
                Some(alias) => format!("{}.{}", alias.name, field.name),
                None => field.name.clone(),
            };
            if target.fields.iter().any(|field| field.name == name)
                || aliases.contains_key(name.as_str())
            {
                return Err(SyntaxError {
                    span: implementation.interface.span.clone(),
                    message: format!("composed field `{name}` conflicts on `{}`", target.name),
                });
            }
            slots.insert(field.name.as_str(), target.fields.len());
            target.fields.push(StructField {
                name,
                kind: self.fields[interface][field.name.as_str()],
            });
            if let Some(symbols) = symbols {
                symbols.borrow_mut().add_composed_field(layout, &field.span);
            }
        }
        self.field_slots
            .entry(layout)
            .or_default()
            .insert(interface, slots);

        Ok(())
    }

    pub(super) fn composition(&self, layout: usize, alias: &str) -> Option<&'a str> {
        self.aliases.get(&layout)?.get(alias).copied()
    }

    pub(super) fn receiver_field(
        &self,
        receiver: Receiver<'_>,
        name: &str,
    ) -> Option<(Type, Option<usize>)> {
        let kind = *self.fields[receiver.interface].get(name)?;
        let slot = receiver
            .layout
            .map(|layout| self.field_slots[&layout][receiver.interface][name]);

        Some((kind, slot))
    }

    fn add_implementation(
        &mut self,
        implementation: &'a TraitImpl,
        declaration: &'a TraitDecl,
        structs: &StructTypes,
        layout: usize,
    ) -> Result<(), SyntaxError> {
        let interface = declaration.name.as_str();
        let mut supplied = HashMap::new();

        for method in &implementation.methods {
            let name = method.name.as_str();
            let error = |message| SyntaxError {
                span: method.span.clone(),
                message,
            };
            let expected = self.contracts[interface]
                .get(name)
                .ok_or_else(|| error(format!("trait `{interface}` has no method `{name}`")))?;
            let body = method
                .body
                .as_ref()
                .ok_or_else(|| error(format!("implementation of `{name}` requires a body")))?;
            if supplied.insert(name, (method, body)).is_some() {
                return Err(error(format!(
                    "duplicate implementation of method `{name}`"
                )));
            }
            if &MethodSignature::resolve(method, structs)? != expected {
                return Err(error(format!(
                    "signature of `{name}` does not match trait `{interface}`"
                )));
            }
        }

        for method in &declaration.methods {
            let name = method.name.as_str();
            let (method, body) = supplied
                .remove(name)
                .or_else(|| method.body.as_ref().map(|body| (method, body)))
                .ok_or_else(|| SyntaxError {
                    span: implementation.interface.span.clone(),
                    message: format!("missing required method `{name}` of trait `{interface}`"),
                })?;
            let index = self.methods.len();
            self.methods.push(Implementation {
                interface,
                layout,
                declaration: method,
                body,
                named: implementation.alias.is_some(),
            });
            self.by_receiver
                .entry(layout)
                .or_default()
                .entry(name)
                .or_default()
                .push(index);
        }

        Ok(())
    }

    pub(super) fn signature(&self, interface: &str, name: &str) -> &MethodSignature {
        &self.contracts[interface][name]
    }

    pub(super) fn methods(&self) -> impl Iterator<Item = Method<'_>> {
        self.methods.iter().map(|method| Method {
            interface: method.interface,
            layout: method.layout,
            declaration: method.declaration,
            body: method.body,
            signature: self.signature(method.interface, &method.declaration.name),
        })
    }

    pub(super) fn resolve(
        &self,
        receiver: MethodReceiver<'_>,
        name: &str,
        span: Range<usize>,
        structs: &StructTypes,
    ) -> Result<(&MethodSignature, Option<usize>), SyntaxError> {
        let (layout, interface, has_receiver) = match receiver {
            MethodReceiver::Static(layout) => (layout, None, false),
            MethodReceiver::Instance(layout) => (layout, None, true),
            MethodReceiver::Qualified {
                layout,
                interface,
                has_receiver,
            } => (layout, Some(interface), has_receiver),
            MethodReceiver::WithinTrait(receiver) => {
                let interface = receiver.interface;
                let signature = self.contracts[interface]
                    .get(name)
                    .ok_or_else(|| SyntaxError {
                        span: span.clone(),
                        message: format!("trait `{interface}` has no method `{name}`"),
                    })?;
                if !signature.has_receiver {
                    return Err(SyntaxError {
                        span,
                        message: format!("static method `{name}` requires a type name"),
                    });
                }
                let Some(layout) = receiver.layout else {
                    return Ok((signature, None));
                };

                (layout, Some(interface), true)
            }
        };
        let target = &structs.layouts[layout].name;
        let candidates = self
            .by_receiver
            .get(&layout)
            .and_then(|methods| methods.get(name))
            .into_iter()
            .flatten()
            .copied()
            .filter(|&index| {
                let method = &self.methods[index];
                interface.map_or(!method.named, |interface| method.interface == interface)
                    && self.signature(method.interface, name).has_receiver == has_receiver
            });
        let mut candidates = candidates;
        let index = candidates.next().ok_or_else(|| SyntaxError {
            span: span.clone(),
            message: format!(
                "type `{target}` has no {} method `{name}`",
                if has_receiver { "instance" } else { "static" },
            ),
        })?;
        if candidates.next().is_some() {
            return Err(SyntaxError {
                span,
                message: format!("ambiguous method `{name}` on `{target}`"),
            });
        }
        let method = &self.methods[index];

        Ok((
            self.signature(method.interface, name),
            Some(self.first_index + index),
        ))
    }
}
