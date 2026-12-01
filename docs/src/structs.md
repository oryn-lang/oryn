# Structs

Declare a struct at file scope with `Name :: { ... }` and one or more named,
typed fields.
Use its name and a set of field initializers to construct a value, and
use `value.field` to read a field.

```text
{{#include ../../examples/structs.on}}
```

Assign to a field of a struct value through a mutable binding declared with
`:~`. This also works for nested fields, as in `copy.leader.health = 60`.
[Managed handles](managed-identity.md) also allow writes through an immutable
binding.

Structs are values. Copying a struct or passing it to a function gives you an
independent value. The example prints `100` and `80` for the original and
injured players, then `100` and `60` for the original and copied parties.

Each field must be initialized exactly once with a value of its declared
type. Initializers run in the order written. Structs can hold other structs,
and their names can appear in function parameter and return types. Two
different struct names represent different types even when their fields match.
