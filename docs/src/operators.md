# Operators

## Arithmetic

### Addition (`+`)

`left + right` adds two integers and produces their sum. If the sum falls
outside the signed 64-bit integer range, evaluation fails with an integer
overflow error.

Addition groups from left to right. The expression `1 + 2 + 3` is equivalent
to `(1 + 2) + 3`. Parentheses can change the grouping.

```text
{{#include ../../crates/cli/tests/fixtures/addition.on}}
```

This expression evaluates to `10`.
