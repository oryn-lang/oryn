use std::ops::Range;

use oryn_compiler::{Token, lex_with_comments};
use tower_lsp::lsp_types::{SemanticToken, SemanticTokenType};

use super::source::{Document, function_bounds};

// The discriminants below index this legend.
pub(super) const TOKEN_TYPES: &[SemanticTokenType] = &[
    SemanticTokenType::new("keyword"),
    SemanticTokenType::new("boolean"),
    SemanticTokenType::new("number"),
    SemanticTokenType::new("string"),
    SemanticTokenType::new("variable"),
    SemanticTokenType::new("function"),
    SemanticTokenType::new("parameter"),
    SemanticTokenType::new("operator"),
    SemanticTokenType::new("punctuation"),
    SemanticTokenType::TYPE,
    SemanticTokenType::PROPERTY,
    SemanticTokenType::COMMENT,
];

#[repr(u32)]
enum Kind {
    Keyword,
    Boolean,
    Number,
    String,
    Variable,
    Function,
    Parameter,
    Operator,
    Punctuation,
    Type,
    Property,
    Comment,
}

pub(super) fn highlight(document: &Document) -> Vec<SemanticToken> {
    let lexed: Vec<_> = lex_with_comments(&document.text).collect();
    // Lookahead for signatures and type declarations only considers code tokens.
    let code: Vec<_> = lexed
        .iter()
        .filter(|(token, _)| !matches!(token, Token::Comment(_)))
        .cloned()
        .collect();
    let mut code_index = 0;
    let mut tokens = Vec::new();
    let mut previous_line = 0;
    let mut previous_start = 0;
    let mut parameter_end = 0;
    let mut declaration_bodies = Vec::new();

    for (token, span) in lexed {
        let kind = if matches!(token, Token::Comment(_)) {
            Some(Kind::Comment)
        } else {
            let index = code_index;
            code_index += 1;

            match token {
                Token::LeftBrace | Token::LeftBracket => {
                    let declaration = index > 0 && code[index - 1].0 == Token::DeclareType;
                    declaration_bodies.push(declaration);
                }
                Token::RightBrace | Token::RightBracket => {
                    declaration_bodies.pop();
                }
                _ => {}
            }

            let in_type_declaration = declaration_bodies.last().copied().unwrap_or_default();
            classify(&code, index, &mut parameter_end, in_type_declaration)
        };
        let Some(kind) = kind else {
            continue;
        };

        let start = document.position(span.start);
        let end = document.position(span.end);

        if start.line != end.line {
            continue;
        }

        tokens.push(SemanticToken {
            delta_line: start.line - previous_line,
            delta_start: if start.line == previous_line {
                start.character - previous_start
            } else {
                start.character
            },
            length: end.character - start.character,
            token_type: kind as u32,
            token_modifiers_bitset: 0,
        });

        previous_line = start.line;
        previous_start = start.character;
    }

    tokens
}

fn classify(
    tokens: &[(Token<'_>, Range<usize>)],
    index: usize,
    parameter_end: &mut usize,
    in_type_declaration: bool,
) -> Option<Kind> {
    let token = &tokens[index].0;

    let kind = match token {
        Token::If | Token::While | Token::Else | Token::Return | Token::Bind | Token::BindMut => {
            Kind::Keyword
        }
        Token::True | Token::False => Kind::Boolean,
        Token::Int(_) => Kind::Number,
        Token::String(_) => Kind::String,
        Token::Identifier(_) => {
            let previous = index.checked_sub(1).map(|index| &tokens[index].0);
            let next = tokens.get(index + 1).map(|(token, _)| token);
            let in_parameters = index < *parameter_end;

            if matches!(previous, Some(Token::Dot)) {
                if matches!(next, Some(Token::LeftParen)) {
                    Kind::Function
                } else {
                    Kind::Property
                }
            } else if matches!(next, Some(Token::DeclareType))
                || matches!(previous, Some(Token::Arrow | Token::Dollar))
                || (matches!(previous, Some(Token::Plus | Token::Colon))
                    && matches!(next, Some(Token::LeftBracket)))
                || matches!(
                    &tokens[index + 1..],
                    [
                        (Token::Plus, _),
                        (Token::Identifier(_), _),
                        (Token::LeftBracket, _),
                        ..
                    ] | [
                        (Token::Plus, _),
                        (Token::Identifier(_), _),
                        (Token::Colon, _),
                        (Token::Identifier(_), _),
                        (Token::LeftBracket, _),
                        ..
                    ]
                )
                || ((in_parameters || in_type_declaration)
                    && matches!(previous, Some(Token::Colon)))
                || matches!(
                    &tokens[index + 1..],
                    [
                        (Token::LeftBrace, _),
                        (Token::Identifier(_), _),
                        (Token::Colon, _),
                        ..
                    ] | [
                        (Token::LeftBrace, _),
                        (Token::Identifier(_), _),
                        (Token::Dot, _),
                        (Token::Identifier(_), _),
                        (Token::Colon, _),
                        ..
                    ]
                )
            {
                Kind::Type
            } else if matches!(next, Some(Token::Colon)) {
                if in_parameters {
                    Kind::Parameter
                } else {
                    Kind::Property
                }
            } else if let Some((_, close)) = function_bounds(tokens, index) {
                *parameter_end = close;
                Kind::Function
            } else if matches!(next, Some(Token::LeftParen)) {
                Kind::Function
            } else {
                Kind::Variable
            }
        }
        Token::Bang
        | Token::AndAnd
        | Token::OrOr
        | Token::Dollar
        | Token::DeclareType
        | Token::Assign
        | Token::Plus
        | Token::Minus
        | Token::Star
        | Token::Slash
        | Token::GreaterThan
        | Token::GreaterEqual
        | Token::LessThan
        | Token::LessEqual
        | Token::EqualEqual
        | Token::NotEqual => Kind::Operator,
        Token::LeftBrace
        | Token::RightBrace
        | Token::LeftBracket
        | Token::RightBracket
        | Token::Colon
        | Token::Arrow
        | Token::Dot
        | Token::Semicolon
        | Token::Comma
        | Token::LeftParen
        | Token::RightParen => Kind::Punctuation,
        Token::Comment(_) | Token::Invalid(_) => return None,
    };

    Some(kind)
}
