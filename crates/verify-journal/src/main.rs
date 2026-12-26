//! `verify-journal <export.ndjson> --trust <trust.json>`
//!
//! Prints the report of `spec/v1/journal.md` as one line of JSON. Exit code:
//! 0 verified, 1 broken, 2 nothing could be checked. What that means for a
//! person goes to the standard error.

use std::io::Write as _;
use std::process::ExitCode;

use verify_journal::{Value, exit_code, read, verify};

const USAGE: &str = "usage: verify-journal <export.ndjson> --trust <trust.json>";

const ANOTHER: &str = "Do not rely on this file. Ask whoever gave it to you for a new one.";

/// The report in plain words.
fn told(report: &Value) -> String {
    let reason = report.get("reason").text().unwrap_or_default();
    match report.get("result").text() {
        Some("verified") => {
            "Verified: nothing in the file was changed after the ledger signed it, and its signatures fit the keys of the trust document.".to_owned()
        }
        Some("broken") => format!(
            "Broken: the file does not hold what the ledger signed, or the trust document belongs to another ledger. {ANOTHER} `mandate explain {reason}` names the rule."
        ),
        Some("unsupported") => {
            "Nothing could be checked: the file was made by another version. Use the verify-journal of that version.".to_owned()
        }
        _ => format!(
            "Nothing could be checked: the file or the trust document is cut, damaged or something else. {ANOTHER}"
        ),
    }
}

fn run(arguments: &[String]) -> Result<(String, String, u8), String> {
    let (export, trust) = match arguments {
        [help] if help == "--help" || help == "-h" => {
            return Ok((USAGE.to_owned(), String::new(), 0));
        }
        [export, option, trust] if option == "--trust" => (export, trust),
        [option, trust, export] if option == "--trust" => (export, trust),
        _ => return Err(USAGE.to_owned()),
    };
    let load = |path: &String| std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"));
    let trust = read(&load(trust)?).map_err(|reason| format!("the trust document: {reason}"))?;
    let report = verify(&load(export)?, &trust);
    Ok((report.to_string(), told(&report), exit_code(&report)))
}

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1);
    let arguments: Vec<String> = arguments
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    match run(&arguments) {
        Ok((text, told, code)) => {
            let written = writeln!(std::io::stdout(), "{text}");
            if !told.is_empty() {
                let _ = writeln!(std::io::stderr(), "{told}");
            }
            ExitCode::from(if written.is_ok() { code } else { 2 })
        }
        Err(why) => {
            let _ = writeln!(std::io::stderr(), "verify-journal: {why}");
            ExitCode::from(2)
        }
    }
}
