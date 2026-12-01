use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use super::with_program;

pub(crate) fn execute(file: &Path) -> ExitCode {
    with_program(file, |program, _| {
        let mut stdout = io::stdout().lock();

        for instruction in program.entry {
            writeln!(stdout, "{instruction:?}")?;
        }

        for (index, function) in program.functions.into_iter().enumerate() {
            writeln!(stdout, "\nfunction {index} ({}):", function.name)?;

            for instruction in function.instructions {
                writeln!(stdout, "  {instruction:?}")?;
            }
        }

        for (index, layout) in program.structs.iter().enumerate() {
            writeln!(stdout, "\nstruct {index} ({}):", layout.name)?;

            for (slot, field) in layout.fields.iter().enumerate() {
                writeln!(stdout, "  {slot}: {}", field.name)?;
            }
        }

        Ok(())
    })
}
