//! The command: its output and its exit codes.

#![allow(clippy::expect_used)]

use std::process::{Command, Output};

const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vectors/v1/journal/");

fn run(arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_verify-journal"));
    command.args(arguments).output().expect("the command runs")
}

#[test]
fn the_exit_code_says_what_the_report_says() {
    let trust = format!("{VECTORS}trust.json");
    for (file, code, result) in [
        ("full.ndjson", 0, "verified"),
        ("changed-byte.ndjson", 1, "broken"),
        ("white-space.ndjson", 2, "unreadable"),
    ] {
        let output = run(&[&format!("{VECTORS}{file}"), "--trust", &trust]);
        assert_eq!(output.status.code(), Some(code), "{file}");
        let text = String::from_utf8(output.stdout).expect("text");
        assert!(text.contains(&format!(r#""result":"{result}""#)), "{text}");
        assert!(text.ends_with("}\n"));
    }
}

#[test]
fn without_its_files_the_command_says_why() {
    for arguments in [&[][..], &["nowhere", "--trust", "nowhere"], &["one"]] {
        let output = run(arguments);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
}
