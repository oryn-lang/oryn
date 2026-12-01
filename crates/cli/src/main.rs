use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
};

use anyhow::Result;
use clap::{Parser, Subcommand};
use oryn_compiler::compile;
use oryn_machine::{Machine, NativeFunctions};

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Compile an Oryn source file and print its bytecode")]
    Compile { file: PathBuf },
    #[command(about = "Run an Oryn source file")]
    Run { file: PathBuf },
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let (Command::Compile { file } | Command::Run { file }) = &command;

    match execute(&command) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{}: {error}", file.display());

            ExitCode::FAILURE
        }
    }
}

fn execute(command: &Command) -> Result<ExitCode> {
    let (Command::Compile { file } | Command::Run { file }) = command;
    let source = fs::read_to_string(file)?;

    let mut natives = NativeFunctions::with_defaults();
    match compile(&source, Some(&natives)) {
        Ok(program) => {
            let mut stdout = io::stdout().lock();

            match command {
                Command::Compile { .. } => {
                    for instruction in program.entry {
                        writeln!(stdout, "{instruction:?}")?;
                    }

                    for (index, function) in program.functions.into_iter().enumerate() {
                        writeln!(stdout, "\nfunction {index} ({}):", function.name)?;

                        for instruction in function.instructions {
                            writeln!(stdout, "  {instruction:?}")?;
                        }
                    }
                }
                Command::Run { .. } => {
                    Machine::new(program).execute_with(&mut natives, &mut stdout)?;
                    stdout.flush()?;
                }
            }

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
