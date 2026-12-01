# Source files

## Statements

End a binding or return statement with a semicolon (`;`). The closing brace
ends an `if` statement. Newlines are whitespace, so a statement can span
multiple lines, and a line can contain multiple statements.

A file can end with `<- expression;` to return the expression's value. A file
without a return statement finishes without a value. `oryn run` prints output
only when the file returns a value. You can declare [local bindings](bindings.md)
before the return statement.

## Conditionals

`if condition { ... }` runs its block when the condition evaluates to
`true`. If the condition is `false`, Oryn runs the optional `else` block
or continues after the statement. The condition must be a boolean.

The boolean literals are `true` and `false`. You can bind them to names or
use them directly as conditions.

```text
score := 42;
if score > 40 {
    <- 1;
} else {
    <- 0;
}
```

This file returns `1`. A return inside a block exits the file. Bindings
declared inside the block are visible only within that block and its nested
blocks. A binding name must be distinct from any name already in scope.

## Comments

A line comment starts with `//` and runs to the end of the line or file.
It can appear on its own line or after code.
