#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::{BROKEN, OWN, RULES, SENTENCES, SIGNED, known};

/// Literals in the same places that are no reasons.
const OTHER: &[&str] = &[
    "answer",
    "as",
    "base64url",
    "by",
    "bytes",
    "columns",
    "decision",
    "file",
    "formats",
    "give",
    "journal",
    "key",
    "left_key",
    "links",
    "lock",
    "map",
    "max",
    "notes",
    "numbers",
    "private_hosts",
    "prompt",
    "question",
    "reason",
    "rejected",
    "result",
    "right_key",
    "role",
    "root_digest",
    "roots",
    "rows",
    "sheets",
    "size",
    "styles",
    "texts",
];
/// What only the tools for a model say, in words of their own.
const TOOLS: &[&str] = &[
    "arguments",
    "missing_file",
    "not_text",
    "outside_folder",
    "parameters",
    "samples",
    "trailer",
];
/// Why one row or cell is put aside, which `mandate_files::Reason` says.
const CELLS: &[&str] = &[
    "date_form",
    "date_has_time",
    "month_has_day",
    "number_too_long",
    "number_unclear",
];

fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            sources(&path, out);
        } else if name.ends_with(".rs") && !name.contains("tests") {
            out.push(path);
        }
    }
}

/// Whether the code before and after a text gives it as a reason.
fn is_reason(before: &str, after: &str, path: &Path) -> bool {
    let before = before.trim_end();
    let after = after.trim_start();
    let called = [
        "refuse(",
        "refused(",
        "Refused(",
        "Refused::new(",
        "::named(",
        " named(",
        "fault(",
        "Fault::new(",
        "Fail::new(",
        "Host(",
        "Err(",
        "ok_or(",
        "attention(",
    ];
    let last = after.trim_start_matches(',').trim_start().starts_with(")?");
    called.iter().any(|one| before.ends_with(one))
        || (before.ends_with(',') && last)
        || (before.ends_with("name:") && after.starts_with(".to_owned()"))
        || (path.ends_with("error.rs") && before.ends_with("=>"))
        || (path.ends_with("mandate-runtime/src/fault.rs") && before.ends_with('='))
}

fn reasons() -> BTreeMap<String, PathBuf> {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![own.join("../mandate-runtime/src/fault.rs")];
    for part in ["engine", "ledger", "host", "files", "app"] {
        sources(&own.join(format!("../mandate-{part}/src")), &mut files);
    }
    let mut found = BTreeMap::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
        let mut at = 0;
        while let Some(open) = text.get(at..).and_then(|rest| rest.find('"')) {
            let start = at + open + 1;
            let name = text.get(start..).unwrap();
            let size = name
                .bytes()
                .take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
                .count();
            let after = name.get(size..).unwrap();
            at = start;
            if size > 0
                && let Some(after) = after.strip_prefix('"')
                && is_reason(text.get(..start - 1).unwrap(), after, &path)
            {
                found.insert(name.get(..size).unwrap().to_owned(), path.clone());
            }
        }
    }
    let drive = std::fs::read_to_string(own.join("../mandate-engine/src/drive.rs")).unwrap();
    for list in ["REFUSALS", "UNASKED", "UNREPEATED", "UNANSWERED"] {
        let names = drive.split(&format!("const {list}")).nth(1).unwrap();
        let names = names.split("];").next().unwrap().split('"');
        for name in names.skip(1).step_by(2) {
            found.insert(name.to_owned(), PathBuf::from(list));
        }
    }
    found
}

#[test]
fn every_reason_has_a_sentence_with_a_next_step() {
    let found = reasons();
    assert!(found.len() > 200, "the search finds only {}", found.len());
    for name in [
        "declined",
        "answer_expired",
        "storage_error",
        "no_space",
        "model_key",
        "model_refused",
        "row_too_large",
    ] {
        assert!(found.contains_key(name), "the search misses {name}");
    }
    let left: Vec<_> = found
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            let other = [OTHER, TOOLS, CELLS].concat();
            !other.contains(&name) && known(name).is_none()
        })
        .collect();
    assert!(left.is_empty(), "no sentence: {left:#?}");
}

#[test]
fn a_reason_has_one_sentence_and_the_list_is_in_order() {
    let names = SENTENCES.iter().map(|(name, _)| *name);
    let names: Vec<&str> = names.chain([RULES, SIGNED, OWN, BROKEN].concat()).collect();
    let all: BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(all.len(), names.len());
    assert!(SENTENCES.is_sorted());
    for (name, sentence) in SENTENCES {
        assert!(sentence.ends_with('.'), "{name}");
    }
}

#[test]
fn every_fault_of_the_key_store_has_a_sentence_of_its_own() {
    use mandate_vault::Fault;
    let faults = [
        Fault::Unavailable,
        Fault::Locked,
        Fault::EntryLocked,
        Fault::Denied,
        Fault::BusRefused,
        Fault::Name,
        Fault::Value,
        Fault::Twice,
    ];
    let names = faults.iter().map(|fault| fault.name());
    let left: Vec<&str> = names.filter(|name| known(name).is_none()).collect();
    assert!(left.is_empty(), "no sentence: {left:?}");
    let all: BTreeSet<_> = faults.iter().map(|fault| known(fault.name())).collect();
    assert_eq!(all.len(), faults.len());
}
