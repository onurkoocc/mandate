//! The diagnostics gate: the whole result `mandate_check::check` gives for
//! every input of `vectors/diagnostics/` (see `vectors/README.md`,
//! "diagnostics/") must be the stored one byte for byte, as JSON text in
//! the compiler's member order (`JSON.stringify(result, null, 2)`): `ok`,
//! `hashes`, and every diagnostic whole (`code`, `severity`, `message`, `at`
//! with its span, `docs`, `facts`, `repair`), in the same order. Nothing is
//! masked.
//!
//! The items are the stored result of every compile case of `conformance/`
//! (`<door> @ conformance/<id> [codes]`) and the four stored results of
//! every golden program (`check`, `check --module`, `check --lock`, `load`
//! `@ <program> [codes]`), named by the codes the stored result holds (see
//! `mandate_testkit::codes`), so that what is pending is listed by family.
//!
//! The one difference of the Rust compiler is taken out first: an E0103 is
//! compared without the versions only the Rust reads, and the items that
//! needs are counted (`mandate_testkit::rust_only`). The cases of language
//! 0.6, which no TypeScript result holds, are the gate of
//! `diagnostics_0_6.rs`.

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
    Applied, applied_source, check_text, check_with, kind_named, modules_of, patched_source,
    read_source, run_amendment, run_subprogram, subprogram_case, value_text,
};
use mandate_check::Modules;
use mandate_ir::{Diagnostic, JsValue, Value, stringify, stringify_pretty};
use mandate_syntax::{SourceKind, kind_of, load};
use mandate_testkit::{
    Miss, before_0_8, check_pending, compare_text, item_name, omission, read_json, repo_path,
    result_codes, run_held_gate, rust_only, stored_cases, stored_programs,
};

/// The items the Rust compiler does not give yet: none. What the list is for
/// now: a new rule of the language is written first as a conformance case or
/// a vector, listed here (a glob for a family of codes the Rust does not
/// give, or an item by name), and the list is shortened by the commit that
/// makes the Rust pass it. Every pending item is held to failing only by
/// omission (`mandate_testkit::run_held_gate`).
const PENDING: &[&str] = &[];

/// The stored result `expected` (its text) against the diagnostics Rust
/// gives, for an item whose text differs (`difference`): whether Rust's are
/// the stored ones with some left out, in order, each compared whole.
fn held(expected: &str, actual: &[Diagnostic], difference: String) -> Miss {
    let Ok(stored) = mandate_testkit::parse_json(expected.as_bytes()) else {
        return Miss::Excluded {
            rule: "a stored result held as text, with a number the strict JSON reader does not read",
            why: difference,
        };
    };
    let want: Vec<String> = match &stored {
        Value::Array(items) => items.as_slice(),
        other => other
            .get("diagnostics")
            .and_then(Value::as_array)
            .unwrap_or_default(),
    }
    .iter()
    .map(|d| stringify(&JsValue::from(d)).unwrap_or_default())
    .collect();
    let got: Vec<String> = actual
        .iter()
        .map(|d| stringify(&d.to_js()).unwrap_or_default())
        .collect();
    match omission(&want, &got, |w, g| w == g, Clone::clone) {
        Ok(_) => Miss::Omits(difference),
        Err(why) => Miss::Differs(format!("{why}\n{difference}")),
    }
}

/// `compare_text(expected, actual)`, held to omission when it differs.
fn compare_held(expected: &str, actual: &str, diagnostics: &[Diagnostic]) -> Result<(), Miss> {
    compare_text(expected, actual).map_err(|why| held(expected, diagnostics, why))
}

/// What an item compares.
enum Item {
    /// A stored conformance result.
    Case {
        door: String,
        dir: String,
        input: String,
        kind: String,
        modules: Vec<String>,
        lock: Option<String>,
        expected: String,
    },
    /// A stored result of a golden program.
    Program {
        program: String,
        slot: String,
        modules: Vec<String>,
        lock: Option<String>,
        expected: String,
    },
}

/// The output a golden slot is: `check_module` is `check --module`.
fn output_of(slot: &str) -> String {
    match slot {
        "check_module" => "check --module".to_owned(),
        "check_lock" => "check --lock".to_owned(),
        other => other.to_owned(),
    }
}

fn items() -> Vec<(String, Item)> {
    let mut out = Vec::new();
    for c in stored_cases().expect("the conformance vectors") {
        let name = format!("conformance/{}", c.name);
        let dir = before_0_8(&name);
        let (codes, expected) = match (&c.result, &c.text) {
            (Some(v), _) => (result_codes(v), value_text(v)),
            (None, Some(t)) => (
                result_codes(&mandate_testkit::parse_json(t.as_bytes()).expect("text")),
                t.clone(),
            ),
            (None, None) => panic!("{}: no result", c.name),
        };
        let input = match &c.input_file {
            Some(f) => repo_path(&dir, f),
            None => String::new(),
        };
        out.push((
            item_name(&c.door, &name, &codes),
            Item::Case {
                door: c.door.clone(),
                modules: c.modules.iter().map(|m| repo_path(&dir, m)).collect(),
                lock: c.lock.as_ref().map(|l| repo_path(&dir, l)),
                dir,
                input,
                kind: c.input_kind.clone(),
                expected,
            },
        ));
    }
    for p in stored_programs().expect("the golden vectors") {
        let results = p
            .results
            .iter()
            .map(|(slot, v)| (slot.clone(), result_codes(v), value_text(v)));
        let texts = p.texts.iter().map(|(slot, t)| {
            let v = mandate_testkit::parse_json(t.as_bytes()).expect("text");
            (slot.clone(), result_codes(&v), t.clone())
        });
        for (slot, codes, expected) in results.chain(texts) {
            out.push((
                item_name(&output_of(&slot), &p.program, &codes),
                Item::Program {
                    program: p.program.clone(),
                    slot,
                    modules: p.modules.clone(),
                    lock: p.lock.clone(),
                    expected,
                },
            ));
        }
    }
    out
}

/// The modules of a list of files, loaded once for each list.
struct ModuleCache(BTreeMap<Vec<String>, Result<Modules, String>>);

impl ModuleCache {
    fn get(&mut self, files: &[String], names: &[String]) -> Result<&Modules, String> {
        self.0
            .entry(files.to_vec())
            .or_insert_with(|| modules_of(files, names))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// One item; `changed` counts the items whose result is compared without the
/// versions only the Rust reads (`mandate_testkit::rust_only`).
fn run(item: &Item, cache: &mut ModuleCache, changed: &mut usize) -> Result<(), Miss> {
    match item {
        Item::Case {
            door,
            dir,
            input,
            kind,
            modules,
            lock,
            expected,
        } => {
            let case = read_json(&format!("{dir}/case.json")).map_err(Miss::Differs)?;
            let text = if input.is_empty() {
                case.get("input")
                    .and_then(|i| i.get("text"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| Miss::Differs("no input text".to_owned()))?
                    .to_owned()
            } else {
                read_source(input).map_err(Miss::Differs)?
            };
            let mods = if modules.is_empty() {
                None
            } else {
                Some(cache.get(modules, modules).map_err(Miss::Differs)?)
            };
            // `check_subprogram` and `check_amendment`: the input must check
            // without errors, and is the program the door stands on.
            if matches!(door.as_str(), "check_subprogram" | "check_amendment") {
                let mods = mods.ok_or_else(|| Miss::Differs("no modules".to_owned()))?;
                let parent =
                    check_with(&text, kind_named(kind), Some(mods), None).map_err(Miss::Differs)?;
                let (Some(program), true) = (parent.program.as_ref(), parent.ok) else {
                    return Err(Miss::Differs(
                        "the parent must check without errors".to_owned(),
                    ));
                };
                let r = match case.get("subprogram") {
                    Some(sp) => subprogram_case(dir, sp, program)
                        .and_then(|c| run_subprogram(&c, program, mods)),
                    None => run_amendment(
                        case.get("amendment")
                            .ok_or_else(|| Miss::Differs("no amendment".to_owned()))?,
                        program,
                        mods,
                    ),
                }
                .map_err(Miss::Differs)?;
                return compare_held(expected, &r.text, &r.observed.diagnostics);
            }
            // `check_patched`: the case's patch applied to the loaded IR,
            // and the patched IR checked as `JSON.stringify` text.
            let (text, kind) = match case.get("patch").and_then(Value::as_array) {
                // `apply_ops`: `applyOps(program, base, patch)`; a refused patch (E0130, E0131) is
                // the result, else the patched IR is checked.
                Some(patch) if door == "apply_ops" => {
                    let base = case
                        .get("base")
                        .and_then(Value::as_str)
                        .ok_or_else(|| Miss::Differs("no base".to_owned()))?;
                    match applied_source(&text, kind_named(kind), base, patch)
                        .map_err(Miss::Differs)?
                    {
                        Applied::Source(patched) => (patched, SourceKind::Json),
                        Applied::Refused(refused) => {
                            return compare_held(
                                expected,
                                &check_text(&refused),
                                &refused.diagnostics,
                            );
                        }
                    }
                }
                Some(patch) if door == "check_patched" => (
                    patched_source(&text, kind_named(kind), patch).map_err(Miss::Differs)?,
                    SourceKind::Json,
                ),
                _ => (text, kind_named(kind)),
            };
            let mut r = check_with(&text, kind, mods, lock.as_deref()).map_err(Miss::Differs)?;
            if rust_only::diagnostics_as_typescript(&mut r.diagnostics) {
                *changed += 1;
            }
            compare_held(expected, &check_text(&r), &r.diagnostics)
        }
        Item::Program {
            program,
            slot,
            modules,
            lock,
            expected,
        } => {
            let text = read_source(program).map_err(Miss::Differs)?;
            let kind = kind_of(program);
            let mut checked = |mods: Option<&Modules>, lock: Option<&str>| {
                let mut r = check_with(&text, kind, mods, lock).map_err(Miss::Differs)?;
                if rust_only::diagnostics_as_typescript(&mut r.diagnostics) {
                    *changed += 1;
                }
                Ok::<_, Miss>(r)
            };
            let (actual, diagnostics) = match slot.as_str() {
                "load" => {
                    let mut diagnostics = load(&text, kind).diagnostics;
                    if rust_only::diagnostics_as_typescript(&mut diagnostics) {
                        *changed += 1;
                    }
                    let mut t = stringify_pretty(&JsValue::Array(
                        diagnostics.iter().map(Diagnostic::to_js).collect(),
                    ))
                    .unwrap_or_default();
                    t.push('\n');
                    (t, diagnostics)
                }
                "check" => {
                    let r = checked(None, None)?;
                    (check_text(&r), r.diagnostics)
                }
                "check_module" => {
                    let mods = cache.get(modules, modules).map_err(Miss::Differs)?;
                    let r = checked(Some(mods), None)?;
                    (check_text(&r), r.diagnostics)
                }
                "check_lock" => {
                    let mods = cache.get(modules, modules).map_err(Miss::Differs)?;
                    let r = checked(Some(mods), lock.as_deref())?;
                    (check_text(&r), r.diagnostics)
                }
                other => return Err(Miss::Differs(format!("no slot {other}"))),
            };
            compare_held(expected, &actual, &diagnostics)
        }
    }
}

#[test]
fn diagnostics_gate() {
    check_pending(PENDING).expect("the pending list");
    let mut cache = ModuleCache(BTreeMap::new());
    let mut changed: usize = 0;
    let gate = run_held_gate("diagnostic vectors", PENDING, items(), |item| {
        run(item, &mut cache, &mut changed)
    });
    let count = rust_only::check_count("diagnostic vectors", changed);
    if let Err(report) = gate {
        panic!("{report}");
    }
    if let Err(report) = count {
        panic!("{report}");
    }
}
