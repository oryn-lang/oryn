use std::path::Path;

use assert_cmd::cargo::cargo_bin_cmd;

#[test]
fn run_executes_only_the_matching_conditional_blocks() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/conditional.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("42\n");
}

#[test]
fn run_resolves_immutable_local_bindings() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/locals.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("46\n");
}

#[test]
fn run_prints_the_result_of_an_arithmetic_expression() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/arithmetic.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("8\n");
}
