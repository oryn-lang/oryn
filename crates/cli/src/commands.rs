use std::{
    fs,
    io::{self, IsTerminal},
    path::Path,
    process::ExitCode,
};

use anyhow::Result;
use oryn_compiler::compile;
use oryn_machine::{NativeFunctions, Program};

pub(super) mod bytecode;
pub(super) mod lsp;
pub(super) mod run;

fn with_program(
    file: &Path,
    action: impl FnOnce(Program, &mut NativeFunctions<'_>) -> Result<()>,
) -> ExitCode {
    match try_with_program(file, action) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{}: {error}", file.display());

            ExitCode::FAILURE
        }
    }
}

fn try_with_program(
    file: &Path,
    action: impl FnOnce(Program, &mut NativeFunctions<'_>) -> Result<()>,
) -> Result<ExitCode> {
    let source = fs::read_to_string(file)?;
    let mut natives = NativeFunctions::with_defaults();

    match compile(&source, Some(&natives)) {
        Ok(program) => {
            action(program, &mut natives)?;

            Ok(ExitCode::SUCCESS)
        }
        Err(errors) => {
            let source_name = file.to_string_lossy();
            let mut stderr = io::stderr().lock();
            let color = stderr.is_terminal();

            for error in errors {
                error.write(&source_name, &source, color, &mut stderr)?;
            }

            Ok(ExitCode::FAILURE)
        }
    }
}
