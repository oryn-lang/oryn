# Source files

## Statements

End each statement with a semicolon (`;`). Newlines are whitespace, so a
statement can span multiple lines, and a line can contain multiple statements.

A file can end with `<- expression;` to return the expression's value. A file
without a return statement finishes without a value. `oryn run` prints output
only when the file returns a value. You can declare [local bindings](bindings.md)
before the return statement.

## Comments

A line comment starts with `//` and runs to the end of the line or file.
It can appear on its own line or after code.
