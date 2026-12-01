use std::ops::Range;

use oryn_compiler::{Token, lex};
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
}

pub(super) fn highlight(document: &Document) -> Vec<SemanticToken> {
    let lexed: Vec<_> = lex(&document.text).collect();
    let mut tokens = Vec::new();
    let mut previous_line = 0;
    let mut previous_start = 0;
    let mut parameter_end = 0;

    for (index, (_, span)) in lexed.iter().enumerate() {
        let Some(kind) = classify(&lexed, index, &mut parameter_end) else {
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
            if let Some((_, close)) = function_bounds(tokens, index) {
                *parameter_end = close;
                Kind::Function
            } else if index < *parameter_end {
                Kind::Parameter
            } else if matches!(tokens.get(index + 1), Some((Token::LeftParen, _))) {
                Kind::Function
            } else {
                Kind::Variable
            }
        }
        Token::Bang
        | Token::AndAnd
        | Token::OrOr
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
        | Token::Colon
        | Token::Arrow
        | Token::Semicolon
        | Token::Comma
        | Token::LeftParen
        | Token::RightParen => Kind::Punctuation,
        Token::Invalid(_) => return None,
    };

    Some(kind)
}
