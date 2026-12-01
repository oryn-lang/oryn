use std::{path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};

mod commands;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Print the bytecode for an Oryn source file")]
    Bytecode { file: PathBuf },
    #[command(about = "Run an Oryn source file")]
    Run { file: PathBuf },
    #[command(about = "Serve the Oryn language server over standard input and output")]
    Lsp,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Bytecode { file } => commands::bytecode::execute(&file),
        Command::Run { file } => commands::run::execute(&file),
        Command::Lsp => commands::lsp::execute(),
    }
}
