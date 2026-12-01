use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use oryn_machine::Machine;

use super::with_program;

pub(crate) fn execute(file: &Path) -> ExitCode {
    with_program(file, |program, natives| {
        let mut stdout = io::stdout().lock();
        Machine::new(program).execute_with(natives, &mut stdout)?;
        stdout.flush()?;

        Ok(())
    })
}
