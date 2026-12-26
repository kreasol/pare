use std::process::Command;

#[test]
fn binary_runs_and_prints_status() {
    let output = Command::new(env!("CARGO_BIN_EXE_pare"))
        .output()
        .expect("could not start the pare binary");

    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("output is not UTF-8");
    assert_eq!(stdout, "pare 0.1.0: no features yet\n");
}
