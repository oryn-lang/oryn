use oryn_compiler::{SyntaxError, compile};
use oryn_machine::NativeFunctions;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity};

use super::source::Document;

pub(super) fn diagnostics(document: &Document) -> Vec<Diagnostic> {
    let natives = NativeFunctions::with_defaults();

    match compile(&document.text, Some(&natives)) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .iter()
            .map(|error| diagnostic(error, document))
            .collect(),
    }
}

fn diagnostic(error: &SyntaxError, document: &Document) -> Diagnostic {
    Diagnostic::new(
        document.range(&error.span()),
        Some(DiagnosticSeverity::ERROR),
        None,
        Some("oryn".into()),
        error.message().into(),
        None,
        None,
    )
}
