# Control flow

## Conditionals

`if condition { ... }` runs its block when the condition evaluates to
`true`. If the condition is `false`, Oryn runs the optional `else` block
or continues after the statement. The condition must be a boolean.

```text
{{#include ../../examples/conditional.on}}
```

This file prints `Passed`. At file scope, a return inside a block exits the
file. Bindings declared inside the block are visible only within that block
and its nested blocks. A binding name must be distinct from any name already
in scope.
