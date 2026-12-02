set shell := ["bash", "-c"]

check:
    cargo check --workspace
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

bench:
    cargo build --release --locked -p oryn-cli --target-dir target
    result=$(target/release/oryn run benchmarks/fibonacci.on) && test "$result" = 832040
    result=$(lua benchmarks/fibonacci.lua) && test "$result" = 832040
    hyperfine --shell=none --warmup 5 --runs 20 \
        --command-name Oryn 'target/release/oryn run benchmarks/fibonacci.on' \
        --command-name Lua 'lua benchmarks/fibonacci.lua'
