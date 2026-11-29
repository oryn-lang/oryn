# Local bindings

Use `name := expression;` to give a value a name. A file ends with
`return expression;`, which evaluates the expression and returns its value.

```text
{{#include ../../crates/cli/tests/fixtures/locals.on}}
```

This file evaluates to `46`.

A binding is available after its initializer, so an initializer can refer to
earlier bindings. Referencing an undefined name or declaring the same name
twice is an error. Bindings are immutable.

Names start with an ASCII letter or underscore and may also contain digits
after the first character. `return` is a reserved keyword. Newlines are
whitespace, so an expression can span multiple lines.
