//! The version flag of the binary.

use std::process::Command;

const VERSION_LINE: &str = concat!("mothtrap ", env!("CARGO_PKG_VERSION"), "\n");

fn mothtrap(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mothtrap"))
        .args(args)
        .output()
        .expect("the binary starts")
}

#[test]
fn long_version_flag_prints_the_version_and_exits_0() {
    let output = mothtrap(&["--version"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), VERSION_LINE);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

#[test]
fn short_version_flag_prints_the_version_and_exits_0() {
    let output = mothtrap(&["-V"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), VERSION_LINE);
}

#[test]
fn unknown_flag_is_a_usage_error() {
    let output = mothtrap(&["--no-such-flag"]);

    assert_eq!(output.status.code(), Some(2));
    // stdout is a pipe, so the error is in the JSON envelope.
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).expect("a JSON envelope");
    assert_eq!(envelope["errors"][0]["code"], "unknown_flag");
}
