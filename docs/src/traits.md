# Traits

Declare a trait at file scope with `Name :: [ ... ]`. A method signature ending in
`;` is required. A method with a body provides a default.

Use `Struct + Trait [ ... ]` to implement a trait for a struct. Each pair can have
one implementation. It must define every required method and can override any
default. The receiver marker, parameter types, and return type must match the trait.

```text
{{#include ../../examples/traits.on}}
```

An instance method starts its parameter list with `.`, the read-only receiver.
Implementations can read its fields with `.field`. An instance default can read
fields declared by its trait and call its other instance methods, such as
`.health()`.

Call an instance method with `value.method()`. Static methods omit the receiver
marker and are called on a concrete type, as in `Player.max_health()`.
If multiple traits implemented by the struct provide a method of the same name
and kind, the call is ambiguous. Function parameters and return types use
concrete value types.

## Composed fields

A trait can declare stored fields, such as `armor: Int;`. Each composition
contributes its own fields to the struct. Initialize those fields in the struct
literal and use a mutable binding to update them.

An unnamed composition exposes its members directly, as in `player.armor`.
Use `Monster + machine: Machine [ ... ]` to give a composition a name. Initialize
its fields with `machine.armor: 10` and access them with `monster.machine.armor`
or `.machine.armor` inside an instance method. The same qualifier works for
method calls. A trait default can use `.armor` with either form because it
refers to that trait's own storage.

The example's `machine.armor` and `shell.armor` occupy independent fields.
Copying the monster copies both as values.
