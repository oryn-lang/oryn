use std::path::Path;

use assert_cmd::cargo::cargo_bin_cmd;

#[test]
fn run_executes_recursive_typed_functions() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fibonacci.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("832040\n");
}

#[test]
fn run_prints_a_string_binding() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/strings.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("hello, 世界\n");
}

#[test]
fn run_short_circuits_boolean_operators_and_respects_precedence() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/boolean.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("false\ntrue\ntrue\ntrue\n");
}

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
fn run_prints_only_explicit_output() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/arithmetic.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("8\n");
}
