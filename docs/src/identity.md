# Identity

Use `$Player { ... }` to create a managed object. Its type is `$Player`,
which can be used in function signatures and struct fields. Assigning or
passing a handle shares the same garbage-collected object. Each construction
creates a separate object.

```oryn
Player :: {
    health: Int,
}

damage(player: $Player, amount: Int) -> $Player {
    player.health = player.health - amount;
    <- player;
}

player := $Player { health: 100 };
alias := player;
damage(alias, 20);
print(player.health);
```

A `:=` binding keeps its current handle. You can still write through the handle,
and its aliases see the update. Use `:~` if you also want to replace the handle
in the binding. The same rule applies when a handle is stored in a struct value.

Managed handles stay inside the VM. You can pass individual ordinary fields,
such as `player.health`, to a host function.
