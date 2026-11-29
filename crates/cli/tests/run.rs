use std::path::Path;

use assert_cmd::cargo::cargo_bin_cmd;

#[test]
fn run_prints_the_result_of_an_arithmetic_expression() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/arithmetic.on");

    cargo_bin_cmd!("oryn")
        .arg("run")
        .arg(source)
        .assert()
        .success()
        .stdout("-2\n");
}
