use std::{
    fmt::{self, Display, Formatter},
    ops::Range,
};

use logos::Logos;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Logos)]
#[logos(skip r"\p{White_Space}+")]
pub enum Token<'src> {
    #[regex(r"//[^\r\n]*", allow_greedy = true)]
    Comment(&'src str),
    #[regex("0|[1-9][0-9]*")]
    Int(&'src str),
    #[regex(r#""[^"\\\r\n\x0B\x0C\u{0085}\u{2028}\u{2029}]*""#)]
    String(&'src str),
    #[token("true")]
    True,
    #[token("false")]
    False,
    #[token("!")]
    Bang,
    #[token("&&")]
    AndAnd,
    #[token("||")]
    OrOr,
    #[regex("[a-zA-Z_][a-zA-Z_0-9]*")]
    Identifier(&'src str),
    #[token("if")]
    If,
    #[token(".")]
    Dot,
    #[token("$")]
    Dollar,
    #[token("while")]
    While,
    #[token("else")]
    Else,
    #[token("{")]
    LeftBrace,
    #[token("}")]
    RightBrace,
    #[token("[")]
    LeftBracket,
    #[token("]")]
    RightBracket,
    #[token("<-")]
    Return,
    #[token(":=")]
    Bind,
    #[token(":~")]
    BindMut,
    #[token("::")]
    DeclareType,
    #[token("=")]
    Assign,
    #[token(":")]
    Colon,
    #[token("->")]
    Arrow,
    #[token(";")]
    Semicolon,
    #[token(",")]
    Comma,
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("/")]
    Slash,
    #[token(">")]
    GreaterThan,
    #[token(">=")]
    GreaterEqual,
    #[token("<")]
    LessThan,
    #[token("<=")]
    LessEqual,
    #[token("==")]
    EqualEqual,
    #[token("!=")]
    NotEqual,
    #[token("(")]
    LeftParen,
    #[token(")")]
    RightParen,
    Invalid(&'src str),
}

pub fn lex(source: &str) -> impl Iterator<Item = (Token<'_>, Range<usize>)> {
    lex_with_comments(source).filter(|(token, _)| !matches!(token, Token::Comment(_)))
}

/// Returns all non-whitespace tokens, including line comments.
pub fn lex_with_comments(source: &str) -> impl Iterator<Item = (Token<'_>, Range<usize>)> {
    Token::lexer(source).spanned().map(|(token, span)| {
        let token = token.unwrap_or_else(|_| Token::Invalid(&source[span.clone()]));
        (token, span)
    })
}

impl Token<'static> {
    /// Fixed syntax worth suggesting in editor completion.
    pub const COMPLETABLE_SYNTAX: &[Self] = &[
        Self::If,
        Self::Else,
        Self::While,
        Self::True,
        Self::False,
        Self::Return,
        Self::Bind,
        Self::BindMut,
        Self::DeclareType,
    ];
}

impl Display for Token<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Comment(text) => f.write_str(text),
            Self::Int(digits) => f.write_str(digits),
            Self::String(text) => write!(f, "{}", text.escape_debug()),
            Self::True => f.write_str("true"),
            Self::False => f.write_str("false"),
            Self::Bang => f.write_str("!"),
            Self::AndAnd => f.write_str("&&"),
            Self::OrOr => f.write_str("||"),
            Self::Identifier(name) => f.write_str(name),
            Self::If => f.write_str("if"),
            Self::Dot => f.write_str("."),
            Self::Dollar => f.write_str("$"),
            Self::While => f.write_str("while"),
            Self::Else => f.write_str("else"),
            Self::LeftBrace => f.write_str("{"),
            Self::RightBrace => f.write_str("}"),
            Self::LeftBracket => f.write_str("["),
            Self::RightBracket => f.write_str("]"),
            Self::Return => f.write_str("<-"),
            Self::Bind => f.write_str(":="),
            Self::BindMut => f.write_str(":~"),
            Self::DeclareType => f.write_str("::"),
            Self::Assign => f.write_str("="),
            Self::Colon => f.write_str(":"),
            Self::Arrow => f.write_str("->"),
            Self::Semicolon => f.write_str(";"),
            Self::Comma => f.write_str(","),
            Self::Plus => f.write_str("+"),
            Self::Minus => f.write_str("-"),
            Self::Star => f.write_str("*"),
            Self::Slash => f.write_str("/"),
            Self::GreaterThan => f.write_str(">"),
            Self::GreaterEqual => f.write_str(">="),
            Self::LessThan => f.write_str("<"),
            Self::LessEqual => f.write_str("<="),
            Self::EqualEqual => f.write_str("=="),
            Self::NotEqual => f.write_str("!="),
            Self::LeftParen => f.write_str("("),
            Self::RightParen => f.write_str(")"),
            Self::Invalid(text) => write!(f, "{}", text.escape_debug()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_return_and_less_than_and_tracks_unicode_byte_spans() {
        let tokens: Vec<_> = Token::lexer("<- \"é//\" < 1;").spanned().collect();

        assert_eq!(
            tokens,
            [
                (Ok(Token::Return), 0..2),
                (Ok(Token::String("\"é//\"")), 3..9),
                (Ok(Token::LessThan), 10..11),
                (Ok(Token::Int("1")), 12..13),
                (Ok(Token::Semicolon), 13..14),
            ],
        );
    }
}
