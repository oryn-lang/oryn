# Operators

## Arithmetic

### Addition (`+`)

`left + right` adds two integers and produces their sum.

### Subtraction (`-`)

`left - right` subtracts the right integer from the left integer and produces
their difference.

### Grouping

Addition and subtraction have the same precedence and group from left to
right. For example, `8 - 3 + 2` groups as `(8 - 3) + 2`. Parentheses can
change the grouping.

```text
{{#include ../../crates/cli/tests/fixtures/arithmetic.on}}
```

This expression evaluates to `-2`.

### Overflow

If any sum or difference falls outside the signed 64-bit integer range,
evaluation fails with an integer overflow error.
