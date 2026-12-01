//! The conformance gate: every compile case of `conformance/` whose front
//! door is `check` or `check_patched` goes through `mandate_check::check`
//! with its modules and its lock (a `check_patched` case: its input loaded,
//! the case's RFC 6902 `patch` applied to the IR as the TypeScript runner
//! applies it, `common::apply_json_patch`, and the patched IR checked as
//! `JSON.stringify` text; an `apply_ops` case, a patch with a `base`:
//! `mandate_check::apply_ops`, whose refusal (E0130, E0131) is the result, else
//! the patched IR checked the same way), and the result must meet the case's `expect` under the rule of
//! `conformance/README.md` ("How a result is compared"): `ok`; the
//! diagnostics in order, one to one, by code and path (a diagnostic without
//! a path is at `""`); `facts` as a subset, each deeply equal; `hashes`
//! exactly, when given. Messages and spans are not compared here (the
//! diagnostics gate compares them).
//!
//! An item is named `<door> @ conformance/<id> [codes]`, the codes being
//! those the case expects (see `mandate_testkit::codes`). The cases of the
//! other doors (a `subprogram`, an `amendment`) are items too, run through
//! `check_subprogram` and `check_amendment`; a case with a lock goes through
//! `check` like the others, its lock passed to it. The journal cases are not
//! compile cases: they are counted as skipped, with the reason (the Rust
//! verifier runs them in `crates/verify-journal/tests/conformance.rs`).
//!
//! A case of language 0.6 (`"language": "mandate/0.6"`), which the
//! TypeScript runner skips, is run here like the others: its expectation is
//! written by hand, and the result is compared with it as it is. Every other
//! case is written for the TypeScript too, and an E0103 in the Rust's result
//! is compared without the versions only the Rust reads, the cases that
//! needs counted (`mandate_testkit::rust_only`).
//!
//! This supersedes the part of `crates/mandate-ir/tests/conformance.rs` that
//! ran the cases a JSON reader alone decides; that test keeps the cases
//! whose pinned hashes `mandate-ir` alone gives.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]

mod common;

use std::collections::BTreeMap;

use common::{
    Applied, Observed, applied_source, case_config, case_libraries, check_with_libraries,
    kind_named, modules_of, patched_source, read_source, run_amendment, run_library_case,
    run_subprogram, subprogram_case, with_library_modules,
};
use mandate_ir::{JsValue, Value, canonicalize, parse, stringify};
use mandate_syntax::SourceKind;
use mandate_testkit::{
    Miss, check_pending, item_name, omission, read_json, repo_path, run_held_gate, rust_only,
    subdirectories,
};

/// The items the Rust compiler does not give yet: none. What the list is for
/// now: a new rule of the language is written first as a conformance case,
/// listed here (a glob for a family of codes the Rust does not give, or an
/// item by name), and the list is shortened by the commit that makes the Rust
/// pass it. Every pending item is held to failing only by omission
/// (`mandate_testkit::run_held_gate`).
const PENDING: &[&str] = &[];

/// The front door a compile case goes through, as `doorOf` in
/// the diagnostic-vector test of the TypeScript reference compiler named it.
fn door_of(case: &Value) -> &'static str {
    if case.get("library").is_some() {
        "library"
    } else if case.get("amendment").is_some() {
        "check_amendment"
    } else if case.get("subprogram").is_some() {
        "check_subprogram"
    } else if case.get("patch").is_some() {
        if case.get("base").is_some() {
            "apply_ops"
        } else {
            "check_patched"
        }
    } else {
        "check"
    }
}

/// `deepEqual(a, b)` of the case runner of the TypeScript reference compiler for
/// JSON values: the
/// same canonical text (members in any order, arrays in order).
fn deep_equal(a: &JsValue, b: &Value) -> bool {
    stringify(a)
        .and_then(|t| parse(&t).ok())
        .is_some_and(|p| canonicalize(&p.value) == canonicalize(b))
}

/// `compareResult(expect, got)`: every difference, none when the case holds.
fn compare_result(expect: &Value, got: &Observed) -> Vec<String> {
    let mut problems = Vec::new();
    let want_ok = expect.get("ok").and_then(|v| match v {
        Value::Bool(b) => Some(*b),
        _ => None,
    });
    if want_ok != Some(got.ok) {
        problems.push(format!("ok: expected {want_ok:?}, got {}", got.ok));
    }
    let want = expect
        .get("diagnostics")
        .and_then(Value::as_array)
        .unwrap_or_default();
    let n = want.len().max(got.diagnostics.len());
    for i in 0..n {
        let (w, h) = (want.get(i), got.diagnostics.get(i));
        let (w, h) = match (w, h) {
            (None, Some(h)) => {
                problems.push(format!(
                    "diagnostic {i}: unexpected {} at {:?}",
                    h.code,
                    h.at.path.as_deref().unwrap_or("")
                ));
                continue;
            }
            (Some(w), None) => {
                problems.push(format!("diagnostic {i}: missing {}", canonicalize(w)));
                continue;
            }
            (Some(w), Some(h)) => (w, h),
            (None, None) => continue,
        };
        let code = w.get("code").and_then(Value::as_str).unwrap_or_default();
        if h.code != code {
            problems.push(format!(
                "diagnostic {i}: expected code {code}, got {}",
                h.code
            ));
        }
        let path = w.get("path").and_then(Value::as_str).unwrap_or_default();
        let have = h.at.path.as_deref().unwrap_or("");
        if have != path {
            problems.push(format!(
                "diagnostic {i} ({code}): expected path {path:?}, got {have:?}"
            ));
        }
        if let Some(facts) = w.get("facts").and_then(Value::as_object) {
            for (key, value) in facts.iter() {
                let found = h.facts.as_ref().and_then(|f| f.get(key));
                if !found.is_some_and(|f| deep_equal(f, value)) {
                    problems.push(format!(
                        "diagnostic {i} ({code}): fact {key}: expected {}, got {:?}",
                        canonicalize(value),
                        found.and_then(stringify)
                    ));
                }
            }
        }
    }
    // 0.6: whether a library case of `add` or `upgrade` gives back a lock.
    if let Some(written) = expect.get("written") {
        let want = matches!(written, Value::Bool(true));
        if got.written != Some(want) {
            problems.push(format!("written: expected {want}, got {:?}", got.written));
        }
    }
    if let Some(hashes) = expect.get("hashes") {
        let got_hashes = got.hashes.clone();
        if !got_hashes.as_ref().is_some_and(|h| deep_equal(h, hashes)) {
            problems.push(format!(
                "hashes: expected {}, got {:?}",
                canonicalize(hashes),
                got_hashes.as_ref().and_then(stringify)
            ));
        }
    }
    problems
}

/// What a compile case is run with.
struct Case {
    id: String,
    door: &'static str,
    value: Value,
}

/// Whether a diagnostic Rust gives is the expected one `w` as the README
/// compares them: the same code and path, and `facts` a subset.
fn same_diagnostic(w: &Value, h: &mandate_ir::Diagnostic) -> bool {
    let code = w.get("code").and_then(Value::as_str).unwrap_or_default();
    let path = w.get("path").and_then(Value::as_str).unwrap_or_default();
    h.code == code
        && h.at.path.as_deref().unwrap_or("") == path
        && w.get("facts")
            .and_then(Value::as_object)
            .is_none_or(|facts| {
                facts.iter().all(|(key, value)| {
                    h.facts
                        .as_ref()
                        .and_then(|f| f.get(key))
                        .is_some_and(|f| deep_equal(f, value))
                })
            })
}

/// A case's result held to the rule of the gate: `Ok` when it meets the
/// case; else whether Rust's diagnostics are the expected ones with some
/// left out, in order.
fn verdict(expect: &Value, result: &Observed) -> Result<(), Miss> {
    let problems = compare_result(expect, result);
    if problems.is_empty() {
        return Ok(());
    }
    let want = expect
        .get("diagnostics")
        .and_then(Value::as_array)
        .unwrap_or_default();
    let shown = |h: &mandate_ir::Diagnostic| {
        format!("{} at {:?}", h.code, h.at.path.as_deref().unwrap_or(""))
    };
    match omission(want, &result.diagnostics, same_diagnostic, shown) {
        Ok(_) => Err(Miss::Omits(problems.join("\n    "))),
        Err(why) => Err(Miss::Differs(format!(
            "{why}\n    {}",
            problems.join("\n    ")
        ))),
    }
}

/// Whether the case expects a diagnostic of `code`.
fn expects(case: &Value, code: &str) -> bool {
    case.get("expect")
        .and_then(|e| e.get("diagnostics"))
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .any(|d| d.get("code").and_then(Value::as_str) == Some(code))
}

/// Whether the case is of a language only the Rust reads: its expectation
/// is written by hand, and is compared with what the Rust gives whole.
fn of_rust_only_language(case: &Value) -> bool {
    case.get("language")
        .and_then(Value::as_str)
        .is_some_and(|l| rust_only::RUST_ONLY_LANGUAGES.contains(&l))
}

/// Runs a `check` case as `runCompileCase` does: the modules loaded
/// together (they must load), the lock read, then `check`; and the case's
/// `language`, when it gives one, is the one the program declares. A case
/// the TypeScript runs is held to the Rust's result without the versions
/// only the Rust reads (`mandate_testkit::rust_only`); `changed` counts the
/// cases that needs.
fn run(c: &Case, changed: &mut usize) -> Result<(), Miss> {
    let (expect, mut result) = prepare(c).map_err(Miss::Differs)?;
    if !of_rust_only_language(&c.value)
        && rust_only::diagnostics_as_typescript(&mut result.diagnostics)
    {
        *changed += 1;
    }
    verdict(&expect, &result)
}

/// The case's `expect` and what `check` gives for it, or what keeps the
/// case from being run.
fn prepare(c: &Case) -> Result<(Value, Observed), String> {
    let dir = format!("conformance/{}", c.id);
    let case = &c.value;
    // 0.6: a library case, `add`, `upgrade` or `publish`.
    if c.door == "library" {
        let r = run_library_case(&dir, case)?;
        return Ok((case.get("expect").ok_or("no expect")?.clone(), r.observed));
    }
    let input = case.get("input").ok_or("no input")?;
    let kind = kind_named(input.get("kind").and_then(Value::as_str).unwrap_or("mdt"));
    let text = match input.get("text").and_then(Value::as_str) {
        Some(t) => t.to_owned(),
        None => read_source(&repo_path(
            &dir,
            input.get("file").and_then(Value::as_str).ok_or("no file")?,
        ))?,
    };
    let names: Vec<String> = case
        .get("modules")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let files: Vec<String> = names.iter().map(|m| repo_path(&dir, m)).collect();
    let modules = modules_of(&files, &names)?;
    let lock = case
        .get("lock")
        .and_then(Value::as_str)
        .map(|l| repo_path(&dir, l));
    // `check_subprogram` and `check_amendment`: the case's input must check
    // without errors (`standsOn`), and is the program the door stands on.
    if matches!(c.door, "check_subprogram" | "check_amendment") {
        // 0.6: a parent whose lock pins libraries is checked with them, and
        // the door is handed their modules as the package carries them.
        let libraries = case_libraries(&dir, case);
        let parent = check_with_libraries(&text, kind, Some(&modules), None, &libraries, None)?;
        let modules = with_library_modules(&modules, &libraries)?;
        let (Some(program), true) = (parent.program.as_ref(), parent.ok) else {
            return Err("the parent must check without errors".to_owned());
        };
        if let Some(language) = case.get("language").and_then(Value::as_str)
            && program.get("language").and_then(Value::as_str) != Some(language)
        {
            return Err(format!(
                "the case says language {language}, the parent declares otherwise"
            ));
        }
        let door = match case.get("subprogram") {
            Some(s) => run_subprogram(&subprogram_case(&dir, s, program)?, program, &modules)?,
            None => run_amendment(
                case.get("amendment").ok_or("no amendment")?,
                program,
                &modules,
            )?,
        };
        return Ok((
            case.get("expect").ok_or("no expect")?.clone(),
            door.observed,
        ));
    }
    // `check_patched`: the patch applied to the loaded IR, and the patched
    // IR checked as JSON text.
    let (text, kind) = match case.get("patch").and_then(Value::as_array) {
        // `apply_ops`: `applyOps(program, base, patch)`; if it refuses the patch (E0130, E0131)
        // that is the result, else the patched IR is checked.
        Some(patch) if c.door == "apply_ops" => {
            let base = case.get("base").and_then(Value::as_str).ok_or("no base")?;
            match applied_source(&text, kind, base, patch)? {
                Applied::Source(patched) => (patched, SourceKind::Json),
                Applied::Refused(refused) => {
                    return Ok((
                        case.get("expect").ok_or("no expect")?.clone(),
                        Observed::from(&*refused),
                    ));
                }
            }
        }
        Some(patch) => (patched_source(&text, kind, patch)?, SourceKind::Json),
        None => (text, kind),
    };
    let revoked = case_config(&dir, case)?.map(|c| c.revoked().clone());
    let result = check_with_libraries(
        &text,
        kind,
        Some(&modules),
        lock.as_deref(),
        &case_libraries(&dir, case),
        revoked.as_ref(),
    )?;
    if let Some(language) = case.get("language").and_then(Value::as_str) {
        // A program that does not load still declares a language: from the
        // JSON text when there is no program. The runner reads that text
        // with `JSON.parse`, which takes the fractions and lone surrogates
        // the strict reader refuses (the S11 cases); such a text is not
        // looked into here.
        let program_language = result
            .program
            .as_ref()
            .and_then(|p| p.get("language"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let from_text = || match parse(&text) {
            Ok(p) => Some(
                p.value
                    .get("language")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            ),
            Err(_) => None,
        };
        let declared = match program_language {
            Some(l) => Some(l),
            None if kind == SourceKind::Json => match from_text() {
                Some(l) => l,
                None => Some(language.to_owned()),
            },
            // Mandate text that does not read (a case of 0.6 about where a
            // doc line may stand): the header it starts with.
            None => header_of(&text),
        };
        // A case about a version no compiler reads (it expects E0103) may
        // name instead the version of the compiler it is written for: one of
        // the versions only the Rust reads (`conformance/README.md`). So may
        // a case about how a program of an earlier version meets what that
        // version adds (a 0.6 field in a program of 0.5, E0104d; a program
        // of 0.5 that imports a module of 0.6, E1603), which the TypeScript
        // could not run or would write vectors for.
        let read = declared.as_deref().and_then(mandate_ir::Language::from_tag);
        let rust_only = rust_only::RUST_ONLY_LANGUAGES.contains(&language);
        let for_rust = rust_only
            && match read {
                None => expects(case, "MDT-E0103"),
                Some(d) => mandate_ir::Language::from_tag(language).is_some_and(|l| d < l),
            };
        if declared.as_deref() != Some(language) && !for_rust {
            return Err(format!(
                "the case says language {language}, the program declares {declared:?}"
            ));
        }
    }
    Ok((
        case.get("expect").ok_or("no expect")?.clone(),
        Observed::from(&result),
    ))
}

/// The language a Mandate text declares, read from its first line that is
/// neither blank nor a comment: `mandate @ 0.6` is `mandate/0.6`, and a text
/// whose first line is something else declares none (it is not read further:
/// the parser has said what it is).
fn header_of(text: &str) -> Option<String> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("//"))?;
    let version = line.strip_prefix("mandate @ ")?;
    Some(format!("mandate/{}", version.trim()))
}

#[test]
fn the_header_of_a_text_that_does_not_read() {
    assert_eq!(
        header_of("// a comment\n\n  mandate @ 0.6\n\nmodule m @ 0.1\n/// x\n").as_deref(),
        Some("mandate/0.6")
    );
    assert_eq!(header_of("module m @ 0.1\n"), None);
    assert_eq!(header_of(""), None);
}

#[test]
fn conformance_gate() {
    check_pending(PENDING).expect("the pending list");
    let dirs = subdirectories("conformance").expect("the conformance directory");
    let mut items: Vec<(String, Case)> = Vec::new();
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    for id in &dirs {
        let value = read_json(&format!("conformance/{id}/case.json")).unwrap();
        assert_eq!(
            value.get("format").and_then(Value::as_str),
            Some("mandate/conformance-case/0.1"),
            "{id}"
        );
        assert_eq!(
            value.get("id").and_then(Value::as_str),
            Some(id.as_str()),
            "the id is the directory name"
        );
        match value.get("kind").and_then(Value::as_str) {
            Some("compile") => {}
            Some("journal") => {
                *skipped
                    .entry("journal cases: a run's journal, which crates/verify-journal checks")
                    .or_default() += 1;
                continue;
            }
            _ => {
                *skipped
                    .entry("run cases: the runtime's, with no runner in the compiler")
                    .or_default() += 1;
                continue;
            }
        }
        let codes: Vec<&str> = value
            .get("expect")
            .and_then(|e| e.get("diagnostics"))
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|d| d.get("code").and_then(Value::as_str))
            .collect();
        let door = door_of(&value);
        let name = item_name(door, &format!("conformance/{id}"), &codes);
        items.push((
            name,
            Case {
                id: id.clone(),
                door,
                value,
            },
        ));
    }
    let rust_only_cases = items
        .iter()
        .filter(|(_, c)| of_rust_only_language(&c.value))
        .count();
    let mut changed: usize = 0;
    let gate = run_held_gate("conformance cases", PENDING, items, |c| {
        run(c, &mut changed)
    });
    for (reason, n) in &skipped {
        println!("  skipped {n}: {reason}");
    }
    println!(
        "  of them {rust_only_cases} of language {}, which only the Rust reads, each expectation written by hand",
        rust_only::RUST_ONLY_LANGUAGES.join(", ")
    );
    let count = rust_only::check_count("conformance cases", changed);
    if let Err(report) = gate {
        panic!("{report}");
    }
    if let Err(report) = count {
        panic!("{report}");
    }
    assert!(
        rust_only_cases > 0,
        "no case of a language only the Rust reads"
    );
}

/// `apply_json_patch` does what `applyJsonPatch` of
/// the case runner of the TypeScript reference compiler did on the edges the cases do not all
/// reach: `-` is the end only for `add`, an index has no leading zero and
/// stays within the array, `replace` and `remove` need a member that is
/// there, the root can be replaced but not removed, a member that is there
/// keeps its place, and the operations are checked in order with the
/// operation named in the message. Each expectation, message included, is
/// what `applyJsonPatch` gives on the same input in Node (its functions
/// taken from the file and run through `node:module`'s
/// `stripTypeScriptTypes`).
#[test]
fn the_runners_json_patch() {
    let doc = parse(r#"{"a":[1,2],"b":{"x":1,"y":2}}"#).unwrap().value;
    let ops = |text: &str| parse(text).unwrap().value;
    let apply = |text: &str| {
        common::apply_json_patch(&doc, ops(text).as_array().unwrap()).map(|v| canonical_order(&v))
    };
    let ok = |text: &str| apply(text).unwrap();
    assert_eq!(
        ok(r#"[{"op":"add","path":"/a/-","value":3}]"#),
        r#"{"a":[1,2,3],"b":{"x":1,"y":2}}"#
    );
    assert_eq!(
        ok(r#"[{"op":"add","path":"/a/0","value":0}]"#),
        r#"{"a":[0,1,2],"b":{"x":1,"y":2}}"#
    );
    assert_eq!(
        ok(r#"[{"op":"add","path":"/b/x","value":9}]"#),
        r#"{"a":[1,2],"b":{"x":9,"y":2}}"#
    );
    assert_eq!(
        ok(r#"[{"op":"add","path":"/b/z","value":3}]"#),
        r#"{"a":[1,2],"b":{"x":1,"y":2,"z":3}}"#
    );
    assert_eq!(
        ok(r#"[{"op":"replace","path":"/a/1","value":5}]"#),
        r#"{"a":[1,5],"b":{"x":1,"y":2}}"#
    );
    assert_eq!(
        ok(r#"[{"op":"remove","path":"/b/x"}]"#),
        r#"{"a":[1,2],"b":{"y":2}}"#
    );
    assert_eq!(
        ok(r#"[{"op":"replace","path":"","value":{"c":1}}]"#),
        r#"{"c":1}"#
    );
    let err = |text: &str| apply(text).unwrap_err();
    assert_eq!(
        err(r#"[{"op":"remove","path":"/a/0"},{"op":"replace","path":"/a/-","value":1}]"#),
        "patch operation 1 (replace /a/-): \"-\" is not an array index"
    );
    assert_eq!(
        err(r#"[{"op":"remove","path":"/a/01"}]"#),
        "patch operation 0 (remove /a/01): \"01\" is not an array index"
    );
    assert_eq!(
        err(r#"[{"op":"add","path":"/a/3","value":1}]"#),
        "patch operation 0 (add /a/3): index 3 is out of range"
    );
    assert_eq!(
        err(r#"[{"op":"replace","path":"/a/2","value":1}]"#),
        "patch operation 0 (replace /a/2): index 2 is out of range"
    );
    assert_eq!(
        err(r#"[{"op":"replace","path":"/b/z","value":1}]"#),
        "patch operation 0 (replace /b/z): there is no member \"z\""
    );
    assert_eq!(
        err(r#"[{"op":"add","path":"/c/z","value":1}]"#),
        "patch operation 0 (add /c/z): there is no member \"c\""
    );
    assert_eq!(
        err(r#"[{"op":"remove","path":""}]"#),
        "patch operation 0 (remove ): the document root cannot be removed"
    );
    assert_eq!(
        err(r#"[{"op":"move","path":"/a"}]"#),
        "patch operation 0 (move /a): op \"move\" is not supported; use add, replace or remove"
    );
    assert_eq!(
        err(r#"[{"op":"add","path":"a","value":1}]"#),
        "patch operation 0 (add a): \"a\" is not a JSON Pointer"
    );
    assert_eq!(
        err(r#"[{"op":"add","path":"/a/0/x","value":1}]"#),
        "patch operation 0 (add /a/0/x): the parent is not an object or an array"
    );
}

/// The value as compact JSON in its member order, as `JSON.stringify`.
fn canonical_order(v: &Value) -> String {
    stringify(&JsValue::from(v)).unwrap()
}
