use std::{ops::Range, sync::OnceLock};

use oryn_compiler::{StructSymbols, Token, struct_symbols};
use oryn_machine::NativeFunctions;
use tower_lsp::lsp_types::{Position, Range as LspRange};

pub(super) struct Document {
    pub(super) text: String,
    pub(super) version: i32,
    line_starts: Vec<usize>,
    struct_symbols: OnceLock<StructSymbols>,
}

impl Document {
    pub(super) fn new(text: String, version: i32) -> Self {
        let mut line_starts = vec![0];
        let bytes = text.as_bytes();

        for (index, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' || (byte == b'\r' && bytes.get(index + 1) != Some(&b'\n')) {
                line_starts.push(index + 1);
            }
        }

        Self {
            text,
            version,
            line_starts,
            struct_symbols: OnceLock::new(),
        }
    }

    pub(super) fn struct_symbols(&self) -> &StructSymbols {
        self.struct_symbols
            .get_or_init(|| struct_symbols(&self.text, Some(&NativeFunctions::with_defaults())))
    }

    pub(super) fn range(&self, span: &Range<usize>) -> LspRange {
        LspRange {
            start: self.position(span.start),
            end: self.position(span.end),
        }
    }

    pub(super) fn position(&self, byte: usize) -> Position {
        let line = self.line_starts.partition_point(|start| *start <= byte) - 1;
        let character = self.text[self.line_starts[line]..byte]
            .encode_utf16()
            .count();

        Position::new(line as u32, character as u32)
    }

    pub(super) fn cursor_offset(&self, position: Position) -> usize {
        let line = position.line as usize;
        let Some(&start) = self.line_starts.get(line) else {
            return self.text.len();
        };
        let end = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let line = &self.text[start..end];
        let text = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix(['\r', '\n']))
            .unwrap_or(line);
        let mut utf16 = 0;

        for (index, character) in text.char_indices() {
            utf16 += character.len_utf16() as u32;
            if utf16 > position.character {
                return start + index;
            }
        }

        start + text.len()
    }
}

pub(super) fn function_bounds(
    tokens: &[(Token<'_>, Range<usize>)],
    index: usize,
) -> Option<(usize, usize)> {
    if !matches!(
        tokens.get(index + 1).map(|entry| &entry.0),
        Some(Token::LeftParen)
    ) {
        return None;
    }

    let mut depth = 0;

    for (cursor, (token, _)) in tokens.iter().enumerate().skip(index + 1) {
        match token {
            Token::LeftParen => depth += 1,
            Token::RightParen => {
                depth -= 1;

                if depth == 0 {
                    return matches!(tokens.get(cursor + 1), Some((Token::Arrow, _)))
                        .then_some((index + 1, cursor));
                }
            }
            _ => {}
        }
    }

    None
}
