# ✦ Oryn

**A tiny, embeddable language.**

Oryn aims to occupy a similar space to Lua, but with static typing
and a modern (?) design. It’s still *very early*, but you can check
[the book](https://oryn-lang.github.io/oryn/) for what’s currently here.

### Planned features

- **Immutable by default** — mutation is always explicit, with minimal syntax and few keywords.
- **Value-oriented semantics** — values by default, with explicit, garbage-collected references when identity matters.
- **Composable traits** — structs define data, traits define behavior. Composition over inheritance, with first-class runtime polymorphism.
- **Type-safe optionality and errors** — algebraic data types, exhaustive pattern matching, and ergonomic `Option` and `Result` types. No nulls or exceptions for recoverable errors.
- **Colorless concurrency** — lightweight tasks, channels, and structured concurrency without `async` or `await`.

### An example (that doesn't work yet)

```rust
trait Living(health: Int) {
    alive(.) -> Bool {
        <- .health > 0;
    }

    damage(~., amount: Int) {
        .health -= amount;
    }
}

struct Player: Living {
    name: Str,
    health: Int,
    title: Str?,
}

player :~ Player {
    name: "Alice",
    health: 100,
    title: Option.None,
};

player.damage(20);

match player.title {
    Option.Some(title) -> print(title),
    Option.None -> print(player.name),
}
```

## → Development

Oryn uses [devenv](https://devenv.sh) for reproducible development environments.
Get that installed, and then:

```sh
devenv shell # Activate the development environment.
```

If you're using Neovim, check out [the plugin](https://github.com/oryn-lang/oryn.nvim).

