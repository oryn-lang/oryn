use std::{collections::HashSet, ops::Range};

use oryn_compiler::{BUILTIN_TYPES, Token, lex};
use oryn_machine::{NativeFunctions, NativeParameter, ValueKind};
use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, Hover, HoverContents, Location, MarkupContent, MarkupKind,
    Position, Url,
};

use super::source::{Document, function_bounds};

type LexedToken<'src> = (Token<'src>, Range<usize>);

struct Symbol {
    name: String,
    span: Range<usize>,
    kind: SymbolKind,
    detail: String,
    scope: Range<usize>,
    function: Option<usize>,
}

#[derive(Clone, Copy)]
enum SymbolKind {
    Binding,
    Function,
    Parameter,
}

fn brace_ends(tokens: &[LexedToken<'_>], eof: usize) -> Vec<usize> {
    let mut ends = vec![eof; tokens.len()];
    let mut openings = Vec::new();

    for (index, (token, span)) in tokens.iter().enumerate() {
        match token {
            Token::LeftBrace | Token::LeftBracket => openings.push(index),
            Token::RightBrace | Token::RightBracket => {
                if let Some(open) = openings.pop() {
                    ends[open] = span.start;
                }
            }
            _ => {}
        }
    }

    ends
}

fn symbols(tokens: &[LexedToken<'_>], eof: usize) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    let ends = brace_ends(tokens, eof);
    let mut scopes = vec![(eof, None)];
    let mut function_body = None;

    for (index, (token, span)) in tokens.iter().enumerate() {
        let (scope_end, function) = *scopes.last().unwrap();
        let name = match token {
            Token::LeftBrace | Token::LeftBracket => {
                let owner = if function_body == Some(index) {
                    Some(span.end)
                } else {
                    function
                };
                scopes.push((ends[index], owner));
                continue;
            }
            Token::RightBrace | Token::RightBracket if scopes.len() > 1 => {
                scopes.pop();
                continue;
            }
            Token::Identifier(name) => *name,
            _ => continue,
        };

        if scopes.len() == 1
            && let Some((open, close)) = function_bounds(tokens, index)
        {
            let Some((result, body)) = type_name(tokens, close + 2) else {
                continue;
            };
            let scope = match tokens.get(body) {
                Some((Token::LeftBrace, body_span)) => {
                    function_body = Some(body);
                    body_span.end..ends[body]
                }
                _ => span.end..span.end,
            };

            let mut parameters = Vec::new();

            for (parameter, (token, parameter_span)) in
                tokens.iter().enumerate().take(close).skip(open + 1)
            {
                let Token::Identifier(parameter_name) = token else {
                    continue;
                };

                if !matches!(
                    tokens.get(parameter + 1).map(|entry| &entry.0),
                    Some(Token::Colon)
                ) {
                    continue;
                }
                let Some((kind, _)) = type_name(tokens, parameter + 2) else {
                    continue;
                };

                parameters.push(format!("{parameter_name}: {kind}"));
                symbols.push(Symbol {
                    name: (*parameter_name).to_owned(),
                    span: parameter_span.clone(),
                    kind: SymbolKind::Parameter,
                    detail: kind,
                    scope: scope.clone(),
                    function: Some(scope.start),
                });
            }

            symbols.push(Symbol {
                name: name.to_owned(),
                span: span.clone(),
                kind: SymbolKind::Function,
                detail: format!("{}({}) -> {}", name, parameters.join(", "), result),
                scope,
                function: None,
            });
        } else if matches!(
            tokens.get(index + 1).map(|entry| &entry.0),
            Some(Token::Bind | Token::BindMut)
        ) {
            let kind = if matches!(tokens.get(index + 2), Some((Token::Dollar, _))) {
                type_name(tokens, index + 2).map(|(name, _)| name)
            } else {
                tokens
                    .get(index + 2)
                    .and_then(|entry| inferred_type(&entry.0, &symbols, span.start, function))
            }
            .unwrap_or_else(|| "unknown".into());
            let visible_from = tokens[index + 2..]
                .iter()
                .find(|(token, _)| {
                    matches!(
                        token,
                        Token::Semicolon | Token::LeftBrace | Token::RightBrace
                    )
                })
                .map_or(scope_end, |(token, end)| {
                    if matches!(token, Token::Semicolon) {
                        end.end
                    } else {
                        end.start
                    }
                });

            symbols.push(Symbol {
                name: name.to_owned(),
                span: span.clone(),
                kind: SymbolKind::Binding,
                detail: kind,
                scope: visible_from..scope_end,
                function,
            });
        }
    }

    symbols
}

fn type_name(tokens: &[LexedToken<'_>], index: usize) -> Option<(String, usize)> {
    let (prefix, index) = if matches!(tokens.get(index), Some((Token::Dollar, _))) {
        ("$", index + 1)
    } else {
        ("", index)
    };
    let (Token::Identifier(name), _) = tokens.get(index)? else {
        return None;
    };

    Some((format!("{prefix}{name}"), index + 1))
}

fn builtin_type_name(kind: ValueKind) -> Option<&'static str> {
    BUILTIN_TYPES
        .iter()
        .find_map(|&(name, candidate)| (candidate == kind).then_some(name))
}

fn inferred_type(
    token: &Token<'_>,
    symbols: &[Symbol],
    offset: usize,
    function: Option<usize>,
) -> Option<String> {
    let kind = match token {
        Token::Int(_) => ValueKind::Int,
        Token::True | Token::False => ValueKind::Bool,
        Token::String(_) => ValueKind::String,
        Token::Identifier(name) => {
            return visible_binding(symbols, name, offset, function)
                .map(|symbol| symbol.detail.clone());
        }
        _ => return None,
    };

    builtin_type_name(kind).map(str::to_owned)
}

fn containing_function(symbols: &[Symbol], offset: usize) -> Option<usize> {
    symbols.iter().find_map(|symbol| {
        (matches!(symbol.kind, SymbolKind::Function) && symbol.scope.contains(&offset))
            .then_some(symbol.scope.start)
    })
}

fn visible_binding<'a>(
    symbols: &'a [Symbol],
    name: &str,
    offset: usize,
    function: Option<usize>,
) -> Option<&'a Symbol> {
    symbols.iter().rev().find(|symbol| {
        symbol.name == name
            && !matches!(symbol.kind, SymbolKind::Function)
            && symbol.function == function
            && symbol.scope.contains(&offset)
    })
}

fn resolve(document: &Document, cursor: Position) -> Option<(Range<usize>, Range<usize>, String)> {
    let offset = document.cursor_offset(cursor);
    let tokens: Vec<_> = lex(&document.text).collect();
    let index = identifier_at(&tokens, offset)?;
    let usage = tokens[index].1.clone();
    if let Some((declaration, detail)) = document.struct_symbols().symbol_at(&usage) {
        return Some((
            declaration.clone(),
            usage,
            format!("```oryn\n{detail}\n```"),
        ));
    }

    let symbols = symbols(&tokens, document.text.len() + 1);
    let symbol = declaration_at(&tokens, &symbols, index)?;
    let detail = match symbol.kind {
        SymbolKind::Function => format!("```oryn\n{}\n```", symbol.detail),
        SymbolKind::Parameter | SymbolKind::Binding => {
            format!("`{}: {}`", symbol.name, symbol.detail)
        }
    };

    Some((symbol.span.clone(), usage, detail))
}

fn identifier_at(tokens: &[LexedToken<'_>], offset: usize) -> Option<usize> {
    tokens.iter().position(|(token, span)| {
        matches!(token, Token::Identifier(_)) && span.start <= offset && offset <= span.end
    })
}

fn declaration_at<'a>(
    tokens: &[LexedToken<'_>],
    symbols: &'a [Symbol],
    index: usize,
) -> Option<&'a Symbol> {
    let (Token::Identifier(name), span) = &tokens[index] else {
        return None;
    };

    symbols
        .iter()
        .find(|symbol| symbol.span == *span)
        .or_else(|| {
            if matches!(
                index.checked_sub(1).and_then(|index| tokens.get(index)),
                Some((Token::Dot | Token::Colon | Token::Arrow | Token::Dollar, _))
            ) || matches!(
                tokens.get(index + 1),
                Some((Token::Colon | Token::DeclareType, _))
            ) {
                return None;
            }

            if matches!(tokens.get(index + 1), Some((Token::LeftParen, _))) {
                symbols.iter().find(|symbol| {
                    matches!(symbol.kind, SymbolKind::Function) && symbol.name == *name
                })
            } else {
                visible_binding(
                    symbols,
                    name,
                    span.start,
                    containing_function(symbols, span.start),
                )
            }
        })
}

pub(super) fn hover(document: &Document, cursor: Position) -> Option<Hover> {
    let (_, usage, detail) = resolve(document, cursor)?;

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: detail,
        }),
        range: Some(document.range(&usage)),
    })
}

pub(super) fn definition(document: &Document, uri: &Url, cursor: Position) -> Option<Location> {
    let (declaration, _, _) = resolve(document, cursor)?;

    Some(Location::new(uri.clone(), document.range(&declaration)))
}

pub(super) fn references(
    document: &Document,
    uri: &Url,
    cursor: Position,
    include_declaration: bool,
) -> Option<Vec<Location>> {
    let tokens: Vec<_> = lex(&document.text).collect();
    let index = identifier_at(&tokens, document.cursor_offset(cursor))?;
    if let Some((declaration, _)) = document.struct_symbols().symbol_at(&tokens[index].1) {
        let mut spans: Vec<_> = document.struct_symbols().references(declaration).collect();

        if include_declaration {
            spans.push(declaration);
        }

        spans.sort_unstable_by_key(|span| span.start);

        return Some(
            spans
                .into_iter()
                .map(|span| Location::new(uri.clone(), document.range(span)))
                .collect(),
        );
    }

    let symbols = symbols(&tokens, document.text.len() + 1);
    let declaration = declaration_at(&tokens, &symbols, index)?;

    let locations = tokens
        .iter()
        .enumerate()
        .filter(|(_, (token, span))| {
            matches!(token, Token::Identifier(name) if *name == declaration.name)
                && (include_declaration || *span != declaration.span)
        })
        .filter(|(index, _)| {
            document
                .struct_symbols()
                .symbol_at(&tokens[*index].1)
                .is_none()
                && declaration_at(&tokens, &symbols, *index)
                    .is_some_and(|symbol| symbol.span == declaration.span)
        })
        .map(|(_, (_, span))| Location::new(uri.clone(), document.range(span)))
        .collect();

    Some(locations)
}

pub(super) fn completions(
    document: &Document,
    position: Position,
    natives: &NativeFunctions<'_>,
) -> Vec<CompletionItem> {
    let offset = document.cursor_offset(position);

    let mut items = Token::COMPLETABLE_SYNTAX
        .iter()
        .map(ToString::to_string)
        .chain(BUILTIN_TYPES.iter().map(|(name, _)| (*name).to_owned()))
        .map(|label| CompletionItem {
            label,
            kind: Some(CompletionItemKind::KEYWORD),
            ..CompletionItem::default()
        })
        .collect::<Vec<_>>();
    let mut signatures: Vec<_> = natives.signatures().collect();
    signatures.sort_unstable_by_key(|(name, _)| *name);

    for (name, parameters) in signatures {
        let parameters = parameters
            .iter()
            .map(|parameter| match parameter {
                NativeParameter::Any => "value".to_owned(),
                NativeParameter::Exact(kind) => builtin_type_name(*kind)
                    .map(str::to_owned)
                    .unwrap_or_else(|| kind.to_string()),
            })
            .collect::<Vec<_>>()
            .join(", ");

        items.push(CompletionItem {
            label: name.into(),
            detail: Some(format!("{name}({parameters})")),
            kind: Some(CompletionItemKind::FUNCTION),
            ..CompletionItem::default()
        });
    }
    let mut seen = HashSet::new();
    let tokens: Vec<_> = lex(&document.text).collect();
    let symbols = symbols(&tokens, document.text.len() + 1);
    let function = containing_function(&symbols, offset);

    for symbol in symbols.into_iter().filter(|symbol| {
        matches!(symbol.kind, SymbolKind::Function)
            || (symbol.function == function && symbol.scope.contains(&offset))
    }) {
        if !seen.insert(symbol.name.clone()) {
            continue;
        }

        items.push(CompletionItem {
            label: symbol.name,
            detail: Some(symbol.detail),
            kind: Some(match symbol.kind {
                SymbolKind::Function => CompletionItemKind::FUNCTION,
                SymbolKind::Binding | SymbolKind::Parameter => CompletionItemKind::VARIABLE,
            }),
            ..CompletionItem::default()
        });
    }

    items
}
