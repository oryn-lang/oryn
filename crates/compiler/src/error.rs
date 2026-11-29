use std::{io, ops::Range};

use ariadne::{Color, Config, IndexType, Label, Report, ReportKind, Source};
use thiserror::Error;

/// A parse error with the byte range of the offending input.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct SyntaxError {
    pub span: Range<usize>,
    pub message: String,
}

impl SyntaxError {
    /// Returns the byte range in the original source.
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    /// Returns the diagnostic message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Writes a labeled source excerpt using the original source and its display name.
    pub fn write(
        &self,
        source_name: &str,
        source: &str,
        color: bool,
        writer: impl io::Write,
    ) -> io::Result<()> {
        let location = (source_name, self.span());

        Report::build(ReportKind::Error, location.clone())
            .with_config(
                Config::new()
                    .with_index_type(IndexType::Byte)
                    .with_color(color),
            )
            .with_message("invalid expression")
            .with_label(
                Label::new(location)
                    .with_message(self.message())
                    .with_color(Color::Red),
            )
            .finish()
            .write((source_name, Source::from(source)), writer)
    }
}
