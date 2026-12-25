//! `verify-journal <export.ndjson> --trust <trust.json>`
//!
//! Prints the report of `spec/v1/journal.md` as one line of JSON. Exit code:
//! 0 verified, 1 broken, 2 nothing could be checked.

use std::io::Write as _;
use std::process::ExitCode;

use verify_journal::{exit_code, read, verify};

const USAGE: &str = "usage: verify-journal <export.ndjson> --trust <trust.json>";

fn run(arguments: &[String]) -> Result<(String, u8), String> {
    let (export, trust) = match arguments {
        [help] if help == "--help" || help == "-h" => return Ok((USAGE.to_owned(), 0)),
        [export, option, trust] if option == "--trust" => (export, trust),
        [option, trust, export] if option == "--trust" => (export, trust),
        _ => return Err(USAGE.to_owned()),
    };
    let load = |path: &String| std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"));
    let trust = read(&load(trust)?).map_err(|reason| format!("the trust document: {reason}"))?;
    let report = verify(&load(export)?, &trust);
    Ok((report.to_string(), exit_code(&report)))
}

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1);
    let arguments: Vec<String> = arguments
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    match run(&arguments) {
        Ok((text, code)) => {
            let written = writeln!(std::io::stdout(), "{text}");
            ExitCode::from(if written.is_ok() { code } else { 2 })
        }
        Err(why) => {
            let _ = writeln!(std::io::stderr(), "verify-journal: {why}");
            ExitCode::from(2)
        }
    }
}
