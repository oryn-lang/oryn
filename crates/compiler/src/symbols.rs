use std::{collections::HashMap, ops::Range};

use crate::ast::{Parameter, Statement, StructDecl};

/// Source locations and hover text for struct names and fields.
#[derive(Default)]
pub struct StructSymbols {
    declarations: HashMap<Range<usize>, String>,
    uses: HashMap<Range<usize>, Range<usize>>,
    layouts: Vec<(Range<usize>, Vec<Range<usize>>)>,
}

impl StructSymbols {
    pub fn symbol_at(&self, span: &Range<usize>) -> Option<(&Range<usize>, &str)> {
        let definition = self.uses.get(span).unwrap_or(span);
        let (span, detail) = self.declarations.get_key_value(definition)?;

        Some((span, detail))
    }

    pub fn references<'a>(
        &'a self,
        definition: &'a Range<usize>,
    ) -> impl Iterator<Item = &'a Range<usize>> {
        self.uses
            .iter()
            .filter_map(move |(usage, target)| (target == definition).then_some(usage))
    }

    pub(super) fn collect(&mut self, declarations: &[StructDecl], remaining: &[Statement]) {
        let mut types = HashMap::new();

        for declaration in declarations {
            types.insert(declaration.name.as_str(), declaration.span.clone());
            let mut fields = Vec::new();
            let mut labels = Vec::new();

            for field in &declaration.fields {
                let label = format!("{}: {}", field.name, field.kind.name);
                self.declarations.insert(field.span.clone(), label.clone());
                fields.push(field.span.clone());
                labels.push(label);
            }

            self.declarations.insert(
                declaration.span.clone(),
                format!("{} :: {{ {} }}", declaration.name, labels.join(", ")),
            );
            self.layouts.push((declaration.span.clone(), fields));
        }

        let annotations = declarations
            .iter()
            .flat_map(|declaration| declaration.fields.iter().map(|field| &field.kind))
            .chain(
                remaining
                    .iter()
                    .filter_map(|statement| match statement {
                        Statement::Function(declaration) => Some(declaration),
                        _ => None,
                    })
                    .flat_map(|function| {
                        function
                            .parameters
                            .iter()
                            .map(|parameter| &parameter.kind)
                            .chain(std::iter::once(&function.result))
                    }),
            );

        for name in annotations {
            if let Some(definition) = types.get(name.name.as_str()) {
                self.uses.insert(name.span.clone(), definition.clone());
            }
        }
    }

    pub(super) fn declare_trait_field(&mut self, field: &Parameter) {
        self.declarations.insert(
            field.span.clone(),
            format!("{}: {}", field.name, field.kind.name),
        );
    }

    pub(super) fn add_composed_field(&mut self, layout: usize, declaration: &Range<usize>) {
        self.layouts[layout].1.push(declaration.clone());
    }

    pub(super) fn record(&mut self, span: Range<usize>, layout: usize, slot: Option<usize>) {
        let (name, fields) = &self.layouts[layout];
        let definition = slot.map_or(name, |slot| &fields[slot]);

        self.uses.insert(span, definition.clone());
    }
}
