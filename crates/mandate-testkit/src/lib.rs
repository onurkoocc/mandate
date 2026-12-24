//! What the tests of the Rust Mandate crates share, so that none of them
//! writes it again: the repository and its files ([`repo`], [`read_text`],
//! [`read_json`], [`subdirectories`], [`files`]), the cases of
//! `conformance/` ([`conformance_cases`]), digests ([`sha256`]), the golden
//! digests of the TypeScript compiler's outputs ([`Golden`]), the
//! stored results of its checks ([`stored_cases`], [`stored_programs`]), the
//! comparison of texts ([`compare_text`], [`compare_digest`]), the
//! pending-list rule of a gate test ([`run_gate`]), the table of which
//! stage of the compiler raises each diagnostic code, by which the gates
//! name their items ([`codes`]: [`item_name`], [`FAMILIES`], [`check_pending`]),
//! the compiled corpus of the TypeScript compiler's calls to its front
//! doors ([`corpus`]), and the tests of a crate's table of JSON doors
//! ([`json_doors`]: the references of its inputs to files, the comparison
//! with the TypeScript's answers, the malformed inputs).
//!
//! Language 0.6 is read by the Rust compiler alone. Two modules are about
//! that: [`rust_only`], the one rule by which a result of the Rust is
//! compared with a stored result of the TypeScript because the Rust knows
//! 0.6 (an E0103's list of versions, and the tables of versions), with the
//! number of stored results each gate needs it for; and [`rust_vectors`],
//! the files the Rust writes about 0.6 itself (its golden file and its
//! diagnostic vectors), compared on every run and written again only with
//! `MANDATE_UPDATE_0_6=1`. Language 0.7 is the Rust's alone too: the same
//! two modules hold it, its files written again only with
//! `MANDATE_UPDATE_0_7=1`.
//!
//! It is a dev-dependency only, and it may read files and the environment;
//! the library crates may not. Every function returns its failures as text
//! instead of panicking: under `scripts/wasi-test.mjs` a panic aborts the
//! whole test executable, so a test collects what failed and fails once.
//!
//! Its types are for integration tests (a crate's `tests/`). A unit test
//! inside a crate's `src` that used them would see two copies of
//! `mandate-ir`, the one the crate under test is and the one this crate
//! links, whose types do not match.

#![forbid(unsafe_code)]

pub mod codes;
pub mod corpus;
mod diagnostic_vectors;
mod gate;
mod golden;
pub mod json_doors;
pub mod rust_only;
pub mod rust_vectors;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mandate_ir::{Value, parse_bytes};
use sha2::{Digest, Sha256};

pub use codes::{FAMILIES, Family, check_pending, code_set, family_of, item_name};
pub use diagnostic_vectors::{
    DIAGNOSTICS, StoredCase, StoredProgram, repo_path, result_codes, stored_cases, stored_programs,
};
pub use gate::{Miss, omission, run_gate, run_held_gate};
pub use golden::{GOLDEN, Golden, GoldenOutput};

/// The repository root: the environment variable `MANDATE_REPO` when it is
/// set (`scripts/wasi-test.mjs` sets it to `/repo`, since the compile-time
/// path does not exist under WASI), else the path from this crate's
/// directory.
#[must_use]
pub fn repo() -> PathBuf {
    match std::env::var_os("MANDATE_REPO") {
        Some(root) => PathBuf::from(root),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
    }
}

/// The path of `rel`, a path relative to the repository root such as
/// `vectors/hash.json`.
#[must_use]
pub fn path(rel: &str) -> PathBuf {
    repo().join(rel)
}

/// The bytes of the repository file `rel`.
///
/// # Errors
///
/// When it cannot be read; the message names the file.
pub fn read_bytes(rel: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path(rel)).map_err(|e| format!("{rel}: {e}"))
}

/// The text of the repository file `rel`, which must be UTF-8.
///
/// # Errors
///
/// When it cannot be read or is not UTF-8.
pub fn read_text(rel: &str) -> Result<String, String> {
    String::from_utf8(read_bytes(rel)?).map_err(|e| format!("{rel}: not UTF-8: {e}"))
}

/// A library's directory `dir` as a caller hands it to the compiler: the
/// text of its `mandate.library.json`, and each file its `modules` lists
/// (read as JSON loosely, only to find the list: the compiler reads the
/// manifest itself), by that path, with its text. A listed file that is not
/// there is left out, so that the compiler says so.
///
/// # Errors
///
/// When the manifest cannot be read.
pub fn library_files(dir: &str) -> Result<(String, Vec<(String, String)>), String> {
    let manifest = read_text(&format!("{dir}/mandate.library.json"))?;
    let listed: Vec<String> = parse_json(manifest.as_bytes())
        .ok()
        .and_then(|v| {
            v.get("modules").and_then(Value::as_array).map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
        })
        .unwrap_or_default();
    let files = listed
        .into_iter()
        .filter_map(|f| read_text(&format!("{dir}/{f}")).ok().map(|t| (f, t)))
        .collect();
    Ok((manifest, files))
}

/// The repository file `rel` read with `mandate-ir`'s strict reader, as the
/// vectors and cases are.
///
/// # Errors
///
/// When it cannot be read or the reader refuses it.
pub fn read_json(rel: &str) -> Result<Value, String> {
    parse_json(&read_bytes(rel)?).map_err(|e| format!("{rel}: {e}"))
}

/// `bytes` read with `mandate-ir`'s strict reader.
///
/// # Errors
///
/// The reader's diagnostics, one a line.
pub fn parse_json(bytes: &[u8]) -> Result<Value, String> {
    parse_bytes(bytes).map(|p| p.value).map_err(|diags| {
        diags
            .iter()
            .map(|d| mandate_ir::format_diagnostic(d, None))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn entries(rel: &str, dirs: bool) -> Result<Vec<String>, String> {
    let read = std::fs::read_dir(path(rel)).map_err(|e| format!("{rel}: {e}"))?;
    let mut names = Vec::new();
    for entry in read {
        let entry = entry.map_err(|e| format!("{rel}: {e}"))?;
        if entry.path().is_dir() == dirs {
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| format!("{rel}: a name that is not UTF-8"))?;
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// The names of the directories in the repository directory `rel`, sorted.
///
/// # Errors
///
/// When it cannot be listed.
pub fn subdirectories(rel: &str) -> Result<Vec<String>, String> {
    entries(rel, true)
}

/// The names of the files in the repository directory `rel`, sorted.
///
/// # Errors
///
/// When it cannot be listed.
pub fn files(rel: &str) -> Result<Vec<String>, String> {
    entries(rel, false)
}

/// The one directory directly under `conformance/` that is no case: it holds
/// the cases of the runtime, in a format of their own (`conformance/README.md`,
/// "Layout").
const RUNTIME_CASES: &str = "run";

/// Every case of `conformance/`: its directory's name and its `case.json`,
/// read as [`read_json`] reads, sorted by name. Every test that walks the
/// folder takes its cases from here, so that they agree on what a case is:
/// each directory directly under `conformance/` but `run`.
///
/// # Errors
///
/// When the folder cannot be listed or has no case, and each case whose
/// `case.json` is not there or does not read, one a line: a directory that
/// is not a case is a mistake to report, not one to pass over.
pub fn conformance_cases() -> Result<Vec<(String, Value)>, String> {
    cases_among(subdirectories("conformance")?, |id| {
        read_json(&format!("conformance/{id}/case.json"))
    })
}

/// Where the cases stand as they were before language 0.8 took the place of
/// 0.1 to 0.7 in `conformance/`: a copy of the folder, beside the
/// `fixtures/` its cases name. The gates that hold how the compiler reads
/// 0.1 to 0.7 take their cases from here, since the case of a name is a
/// program of 0.8 in `conformance/`.
const CONFORMANCE_BEFORE_0_8: &str = "history/pre-0.8/conformance";

/// The cases of text that does not read, which are of no version: the copy
/// does not hold them (`history/pre-0.8/README.md`), and they stand in
/// `conformance/` unchanged.
const OF_NO_VERSION: [&str; 3] = ["E0108", "S02b", "S11j"];

/// Every case as it was before language 0.8 took the place of 0.1 to 0.7 in
/// `conformance/`, as [`conformance_cases`] gives those of today. The files
/// of each stand where [`before_0_8`] says.
///
/// # Errors
///
/// As [`conformance_cases`].
pub fn cases_before_0_8() -> Result<Vec<(String, Value)>, String> {
    let mut ids = subdirectories(CONFORMANCE_BEFORE_0_8)?;
    ids.extend(OF_NO_VERSION.map(str::to_owned));
    ids.sort();
    cases_among(ids, |id| {
        read_json(&before_0_8(&format!("conformance/{id}/case.json")))
    })
}

/// Where the repository file `rel` stands for a gate that holds how the
/// compiler reads 0.1 to 0.7: a file of `conformance/` in the copy of it as
/// it was, any other where it is.
#[must_use]
pub fn before_0_8(rel: &str) -> String {
    match rel.strip_prefix("conformance/") {
        Some(rest) if !OF_NO_VERSION.contains(&rest.split('/').next().unwrap_or(rest)) => {
            format!("{CONFORMANCE_BEFORE_0_8}/{rest}")
        }
        _ => rel.to_owned(),
    }
}

/// [`conformance_cases`], of the directories `names`, each case read by `read`.
fn cases_among(
    mut names: Vec<String>,
    read: impl Fn(&str) -> Result<Value, String>,
) -> Result<Vec<(String, Value)>, String> {
    names.retain(|name| name != RUNTIME_CASES);
    names.sort();
    let mut cases = Vec::new();
    let mut problems = Vec::new();
    for id in names {
        match read(&id) {
            Ok(case) => cases.push((id, case)),
            Err(problem) => problems.push(problem),
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    if cases.is_empty() {
        return Err("conformance: no case".to_owned());
    }
    Ok(cases)
}

/// `sha256:` and the lowercase hex SHA-256 of the UTF-8 bytes of `text`,
/// as the golden file writes a digest.
#[must_use]
pub fn sha256(text: &str) -> String {
    let mut out = String::from("sha256:");
    for byte in Sha256::digest(text.as_bytes()).iter() {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// A line for a report, quoted and cut to 200 characters.
fn shown(line: Option<&str>) -> String {
    match line {
        None => "(end of text)".to_owned(),
        Some(l) if l.chars().count() > 200 => {
            let head: String = l.chars().take(200).collect();
            format!("{head:?}...")
        }
        Some(l) => format!("{l:?}"),
    }
}

/// Where two texts first differ, by line, or `None` when they are equal.
#[must_use]
pub fn first_difference(expected: &str, actual: &str) -> Option<String> {
    if expected == actual {
        return None;
    }
    let (mut e, mut a) = (expected.split('\n'), actual.split('\n'));
    let mut line: usize = 1;
    loop {
        match (e.next(), a.next()) {
            (Some(x), Some(y)) if x == y => line = line.saturating_add(1),
            (x, y) => {
                return Some(format!(
                    "first difference at line {line}\n    expected: {}\n    actual:   {}",
                    shown(x),
                    shown(y)
                ));
            }
        }
    }
}

/// `Ok` when `actual` is `expected`, else where they first differ.
///
/// # Errors
///
/// The first differing line of each.
pub fn compare_text(expected: &str, actual: &str) -> Result<(), String> {
    first_difference(expected, actual).map_or(Ok(()), Err)
}

/// `Ok` when `actual` has the digest `expected` (`sha256:<hex>`). The
/// expected text is not known, so a mismatch shows the digests and the
/// first lines of the actual text.
///
/// # Errors
///
/// The two digests and the start of `actual`.
pub fn compare_digest(expected: &str, actual: &str) -> Result<(), String> {
    let got = sha256(actual);
    if got == expected {
        return Ok(());
    }
    let start: Vec<String> = actual.split('\n').take(3).map(|l| shown(Some(l))).collect();
    Err(format!(
        "expected {expected}, got {got}; the text begins\n    {}",
        start.join("\n    ")
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    /// The ids `cases_among` gives of `dirs`, where a directory whose name
    /// starts with `broken` has no `case.json` that reads.
    fn ids_among(dirs: &[&str]) -> Result<Vec<String>, String> {
        let read = |id: &str| {
            if id.starts_with("broken") {
                Err(format!("{id}: made up"))
            } else {
                Ok(Value::Null)
            }
        };
        cases_among(names(dirs), read).map(|cases| cases.into_iter().map(|(id, _)| id).collect())
    }

    #[test]
    fn every_directory_but_run_is_a_case_in_the_order_of_the_names() {
        let sorted = names(&["A01", "RUN", "Run", "V03", "run-1", "runs"]);
        for dirs in [
            ["V03", "run", "runs", "A01", "Run", "run-1", "RUN"],
            ["run", "RUN", "run-1", "Run", "A01", "runs", "V03"],
        ] {
            assert_eq!(ids_among(&dirs), Ok(sorted.clone()));
        }
    }

    #[test]
    fn a_directory_whose_case_does_not_read_is_an_error() {
        assert_eq!(
            ids_among(&["broken-2", "A01", "run", "broken-1"]),
            Err("broken-1: made up\nbroken-2: made up".to_owned())
        );
    }

    #[test]
    fn no_case_is_an_error() {
        assert!(ids_among(&[]).is_err());
        assert!(ids_among(&["run"]).is_err());
    }

    #[test]
    fn the_cases_of_the_repository_are_its_directories_but_run() {
        let mut dirs = subdirectories("conformance").unwrap();
        dirs.retain(|d| d != "run");
        let ids: Vec<String> = conformance_cases()
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        println!("conformance cases: {}", ids.len());
        assert_eq!(ids, dirs);
    }
}
