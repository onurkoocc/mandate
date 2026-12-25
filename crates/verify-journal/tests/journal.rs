//! Every stored export of `vectors/v1/journal/`, and one export damaged in
//! many ways.

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use verify_journal::{Value, exit_code, read, verify};

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vectors/v1")
}

fn bytes(file: &str) -> Vec<u8> {
    std::fs::read(folder().join(file)).expect(file)
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).text().unwrap_or_default()
}

fn trust() -> Value {
    read(&bytes("journal/trust.json")).expect("trust.json")
}

#[test]
fn every_journal_vector_gets_its_answer() {
    let index = read(&bytes("journal/index.json")).expect("index.json");
    let trust = trust();
    let cases = index.get("cases").items();
    let mut differences = Vec::new();
    for case in cases {
        let file = text(case, "file");
        let report = verify(&bytes(&format!("journal/{file}")), &trust);
        let Value::Object(expect) = case.get("expect") else {
            panic!("{file} expects nothing");
        };
        for (name, wanted) in expect.iter() {
            let found = report.get(name);
            if found != wanted {
                differences.push(format!("{file}: {name} {found}, not {wanted}"));
            }
        }
    }
    let stored = std::fs::read_dir(folder().join("journal")).expect("the folder");
    let stored = stored.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let exports = stored.filter(|name| name.ends_with(".ndjson")).count();
    assert!(exports > 100 && cases.len() == exports);
    assert!(differences.is_empty(), "\n{}\n", differences.join("\n"));
}

#[test]
fn a_line_that_is_not_canonical_json_is_unreadable() {
    let export = String::from_utf8(full()).expect("text");
    for (from, to, reason) in [
        (
            "\"counts\":{",
            "\"counts\":{\"anchors\":1.5,",
            "not_canonical",
        ),
        (
            "\"counts\":{",
            "\"counts\":{\"anchors\":-0,",
            "not_canonical",
        ),
        (
            "\"counts\":{",
            "\"counts\":{\"\\ud800\":1,",
            "not_canonical",
        ),
        ("\"counts\":{", "\"counts\":{\"events\":1,", "not_canonical"),
        ("{", "\u{feff}{", "syntax"),
        ("{", "[", "syntax"),
    ] {
        let report = verify(export.replacen(from, to, 1).as_bytes(), &trust());
        assert_eq!(text(&report, "result"), "unreadable", "{to}");
        assert_eq!(text(&report, "reason"), reason, "{to}");
        assert_eq!(report.get("line").int(), Some(1), "{to}");
    }
}

#[test]
fn a_line_over_16_mib_is_unreadable() {
    let mut export = vec![b' '; 16 * 1024 * 1024 + 1];
    export.push(b'\n');
    let report = verify(&export, &trust());
    assert_eq!(text(&report, "result"), "unreadable");
    assert_eq!(text(&report, "reason"), "too_large");
}

#[test]
fn the_verifier_shares_no_code_with_the_compiler_or_the_runtime() {
    let manifest = include_str!("../Cargo.toml");
    let (_, needs) = manifest.split_once("[dependencies]").expect("a table");
    let (needs, _) = needs.split_once("[lints]").expect("a table");
    assert!(needs.contains("sha2"));
    assert!(!needs.contains("mandate") && !needs.contains("path"));
}

fn full() -> Vec<u8> {
    bytes("journal/full.ndjson")
}

fn any_changed_byte_is_found(stride: usize) {
    let (export, trust) = (full(), trust());
    assert_eq!(text(&verify(&export, &trust), "result"), "verified");
    let mut reasons = BTreeMap::<String, usize>::new();
    for at in (0..export.len()).step_by(stride) {
        let mut changed = export.clone();
        changed[at] ^= 1;
        let report = verify(&changed, &trust);
        assert_ne!(text(&report, "result"), "verified", "byte {at}");
        *reasons
            .entry(text(&report, "reason").to_owned())
            .or_default() += 1;
    }
    println!("{reasons:?}");
}

#[test]
fn a_changed_byte_is_found() {
    any_changed_byte_is_found(211);
}

#[test]
#[ignore = "takes minutes; run it with --release"]
fn every_changed_byte_is_found() {
    any_changed_byte_is_found(1);
}

#[test]
fn a_dropped_a_repeated_and_a_swapped_line_is_found() {
    let (export, trust) = (full(), trust());
    let lines: Vec<&[u8]> = export.split_inclusive(|b| *b == b'\n').collect();
    let bad = |lines: &[&[u8]], what: &str| {
        let report = verify(&lines.concat(), &trust);
        assert_ne!(text(&report, "result"), "verified", "{what}");
    };
    for at in 0..lines.len() {
        let mut changed = lines.clone();
        changed.remove(at);
        bad(&changed, &format!("without line {at}"));
        changed.insert(at, lines[at]);
        changed.insert(at, lines[at]);
        bad(&changed, &format!("line {at} twice"));
        if at > 0 {
            let mut changed = lines.clone();
            changed.swap(at - 1, at);
            bad(&changed, &format!("line {at} swapped"));
        }
        bad(&lines[..at], &format!("cut at line {at}"));
    }
}

#[test]
fn a_trust_document_that_does_not_fit_is_refused() {
    let read = |text: &str| read(text.as_bytes()).expect("a document");
    for (trust, reason) in [
        (Value::Null, "shape"),
        (
            read(r#"{"format":"mandate/trust/2.0"}"#),
            "unsupported_format",
        ),
        (read(r#"{"format":"mandate/trust/1.0"}"#), "missing_field"),
    ] {
        let report = verify(&full(), &trust);
        assert_eq!(text(&report, "reason"), reason);
        assert_eq!(exit_code(&report), 2);
    }
}
