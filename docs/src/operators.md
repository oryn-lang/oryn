# Operators

## Arithmetic

### Addition (`+`)

`left + right` adds two integers and produces their sum.

### Subtraction (`-`)

`left - right` subtracts the right integer from the left integer and produces
their difference.

### Multiplication (`*`)

`left * right` multiplies two integers and produces their product.

### Grouping

Multiplication binds more tightly than addition and subtraction, so
`1 + 2 * 3` groups as `1 + (2 * 3)`. Operators at the same precedence
group from left to right, so `8 - 3 + 2` groups as `(8 - 3) + 2`.
Parentheses can change the grouping.

```text
{{#include ../../crates/cli/tests/fixtures/arithmetic.on}}
```

This expression evaluates to `4`.

### Overflow

If any sum, difference, or product falls outside the signed 64-bit integer range,
evaluation fails with an integer overflow error.
