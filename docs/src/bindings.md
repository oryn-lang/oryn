# Local bindings

Use `name := expression;` to give a value a name. Each binding ends with a
semicolon. The final expression has no semicolon and produces the file's
result.

```text
{{#include ../../crates/cli/tests/fixtures/locals.on}}
```

This file evaluates to `46`.

A binding is available after its initializer, so an initializer can refer to
earlier bindings. Referencing an undefined name or declaring the same name
twice is an error. Bindings are immutable.

Names start with an ASCII letter or underscore and may also contain digits
after the first character. Newlines are whitespace, so a binding initializer
or the final expression can span multiple lines.
