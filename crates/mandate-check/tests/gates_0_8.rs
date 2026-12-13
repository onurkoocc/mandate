//! G2 of language 0.8 (spec/assurance.md "A model's output and critical
//! effects") where a conformance case cannot say it: the self-review program
//! under 0.7 beside its case of 0.8, a function of an older module whose
//! handler reads a name bound nowhere, a definition of another module, and
//! the identity of the diagnostics (one per place, kind and criterion, in a
//! fixed order). No TypeScript reads 0.8, so every expectation is written by
//! hand.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use mandate_check::{CheckOptions, check};
use mandate_ir::{Diagnostic, JsValue};
use mandate_syntax::SourceKind;
use mandate_testkit::read_text;

/// The self-review program of 0.8 as one file (`claude/self-review` at
/// `b3132a5`, its two `use local.review…` lines written out).
const SELF_REVIEW: &str = "conformance/E0240/program.mdt";

/// `text`, which begins with its header `mandate @ 0.8`, with the header
/// written as `mandate @ <version>`.
fn as_version(text: &str, version: &str) -> String {
    let rest = text
        .strip_prefix("mandate @ 0.8\n")
        .expect("the header first");
    format!("mandate @ {version}\n{rest}")
}

/// `code at path {facts}` of each diagnostic but W0601 and W0310, with the
/// facts whose values are strings, in the order the check gives them.
fn shown(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .filter(|d| d.code != "MDT-W0601" && d.code != "MDT-W0310")
        .map(|d| {
            let facts: Vec<String> = d
                .facts
                .iter()
                .flat_map(|f| f.iter())
                .filter_map(|(k, v)| match v {
                    JsValue::String(s) => Some(format!("{k}={s}")),
                    _ => None,
                })
                .collect();
            format!(
                "{} at {} {{{}}}",
                d.code,
                d.at.path.as_deref().unwrap_or(""),
                facts.join(", ")
            )
        })
        .collect()
}

fn found(text: &str) -> Vec<String> {
    shown(&check(text, SourceKind::Mdt, &CheckOptions::default()).diagnostics)
}

/// The diagnostics of `text` checked with the module `module`.
fn checked_with(text: &str, module: &str) -> Vec<Diagnostic> {
    let p = mandate_syntax::load(module, SourceKind::Mdt)
        .program
        .unwrap();
    let name = p
        .get("module")
        .and_then(mandate_ir::Value::as_str)
        .unwrap()
        .to_owned();
    let mut m = mandate_check::Modules::new();
    m.insert(name, p);
    let opts = CheckOptions {
        modules: Some(&m),
        ..CheckOptions::default()
    };
    check(text, SourceKind::Mdt, &opts).diagnostics
}

#[test]
fn the_self_review_program_of_0_7_checks_with_a_warning_for_each_static_criterion() {
    let text = as_version(&read_text(SELF_REVIEW).unwrap(), "0.7");
    let result = check(&text, SourceKind::Mdt, &CheckOptions::default());
    assert!(result.ok, "{:?}", shown(&result.diagnostics));
    let paths: Vec<_> = result
        .diagnostics
        .iter()
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        paths,
        [
            "MDT-W0601 at /defs/Grounded/accept/confident/by/static",
            "MDT-W0601 at /defs/Grounded/accept/evidence/by/static",
            "MDT-W0601 at /defs/Grounded/accept/graded/by/static",
            "MDT-W0601 at /defs/Grounded/accept/known_file/by/static",
            "MDT-W0601 at /defs/Grounded/accept/known_line/by/static",
            "MDT-W0601 at /defs/Grounded/accept/same_task/by/static",
        ]
    );
}

/// A program of `version` with a contract `Small` a clerk may waive, a
/// contract `Twice` with two such criteria, and the workflow body `body`.
fn program(version: &str, body: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.assurance.ids @ 0.1\n\nuse std.{{model}}\n\nrole clerk \"Clerk\"\n\n/// A small number; a clerk may waive it.\ncontract Small(n: Int) {{\n  accept small \"It is small\"\n    by static n < 3\n    waive by clerk\n}}\n\n/// Two criteria a clerk may waive, the later name first.\ncontract Twice(n: Int) {{\n  accept zeta \"It is small\"\n    by static n < 3\n    waive by clerk\n  accept alpha \"It is positive\"\n    by static n > 0\n    waive by clerk\n}}\n\n/// Checks n against Small.\nfn checked(n: Int) -> Bool {{\n  let ok = verify n against Small(n)\n  true\n}}\n\ncapability M = model.infer(tier: standard)\n\nworkflow Run(i: Int) -> Bool\n  caps   M\n  budget {{ time: 1h }}\n{{\n{body}\n}}\n"
    )
}

#[test]
fn a_verify_in_a_function_is_reported_once_at_its_definition_whichever_call_reaches_it() {
    let body = "  let d = infer Int from \"How many?\"\n  let a = checked(peek(d))\n  let b = checked(peek(d) + 1)\n  checked(i)";
    assert_eq!(
        found(&program("0.8", body)),
        [
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value {}",
            "MDT-W0207 at /defs/Run/body/2/value/args/0/value/left {}",
            "MDT-E0240 at /defs/checked/body/0/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ]
    );
    // An argument that reads no model output: nothing.
    assert_eq!(found(&program("0.8", "  checked(i)")), Vec::<String>::new());
    // 0.7 has no G2.
    assert_eq!(
        found(&program("0.7", body)),
        [
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value {}",
            "MDT-W0207 at /defs/Run/body/2/value/args/0/value/left {}",
        ]
    );
}

#[test]
fn the_criteria_of_one_verify_come_in_the_order_of_their_names() {
    let body = "  let d = peek(infer Int from \"How many?\")\n  let ok = verify d against Twice(d)\n  true";
    assert_eq!(
        found(&program("0.8", body)),
        [
            "MDT-W0207 at /defs/Run/body/0/value {}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Twice, criterion=alpha}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Twice, criterion=zeta}",
        ]
    );
}

/// A module of 0.7 whose function's handler gives the name its `let` binds:
/// it checks in 0.7, and in 0.8 that name is bound nowhere in the handler.
const PICKERS: &str = "mandate @ 0.7\n\nmodule example.library.pickers @ 1.0\n\n/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = b\n  on error(e) => y\n}\n";

/// `PICKERS` with a handler that gives a constant.
const ZEROS: &str = "mandate @ 0.7\n\nmodule example.library.pickers @ 1.0\n\n/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = b\n  on error(e) => 0\n}\n";

/// A program of `version` that verifies what `pick` gives against a
/// criterion a clerk may waive.
fn picking(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.reader @ 0.1\n\nuse std.{{model}}\nuse example.library.pickers.{{pick}}\n\nrole clerk \"Clerk\"\n\n/// A small number; a clerk may waive it.\ncontract Small(n: Int) {{\n  accept small \"It is small\"\n    by static n < 3\n    waive by clerk\n}}\n\ncapability ModelStd = model.infer(tier: standard, max_class: internal)\n\nworkflow Read(i: Int) -> Bool\n  caps   ModelStd\n  budget {{ time: 5m, steps: 4 }}\n{{\n  let n = pick(i)\n  let ok = verify n against Small(n)\n  true\n}}\n"
    )
}

#[test]
fn a_name_an_older_modules_handler_reads_from_nowhere_is_read_as_a_models_output() {
    // spec/assurance.md "`on error` in 0.8": the checker gives `y` in the
    // handler of `pick` the unknown value, which passes every check of a
    // type. G2 does not read it as a value that reads no model: it is
    // traced, so what `pick` gives is, and the verify of it against a
    // criterion a clerk may waive is refused.
    assert_eq!(
        shown(&checked_with(&picking("0.8"), PICKERS)),
        [
            "MDT-E0240 at /defs/Read/body/1/value {reason=waivable_criterion, contract=Small, criterion=small}"
        ]
    );
    // A handler that gives a constant: nothing.
    assert_eq!(
        shown(&checked_with(&picking("0.8"), ZEROS)),
        Vec::<String>::new()
    );
    // 0.7 has no G2; the module checks on its own.
    assert_eq!(
        shown(&checked_with(&picking("0.7"), PICKERS)),
        Vec::<String>::new()
    );
    assert_eq!(
        shown(&check(PICKERS, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        Vec::<String>::new()
    );
}

/// A module of 0.7 with a function that verifies its argument against a
/// criterion a clerk may waive.
const CHECKERS: &str = "mandate @ 0.7\n\nmodule example.library.checkers @ 1.0\n\nrole clerk \"Clerk\"\n\n/// A small number; a clerk may waive it.\ncontract Small(n: Int) {\n  accept small \"It is small\"\n    by static n < 3\n    waive by clerk\n}\n\n/// Checks n against Small.\npub fn checked(n: Int) -> Bool ! {Human} {\n  let ok = verify n against Small(n)\n  true\n}\n";

#[test]
fn a_verify_in_another_modules_function_is_reported_at_the_call_that_reaches_it() {
    let text = "mandate @ 0.8\n\nmodule example.library.caller @ 0.1\n\nuse std.{model}\nuse example.library.checkers.{checked}\n\ncapability M = model.infer(tier: standard)\n\nworkflow Run(i: Int) -> Bool\n  caps   M\n  budget { time: 1h }\n{\n  let d = infer Int from \"How many?\"\n  checked(peek(d))\n}\n";
    let found = checked_with(text, CHECKERS);
    assert_eq!(
        shown(&found),
        [
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Small, criterion=small, definition=checked, module=example.library.checkers, at=/defs/checked/body/0/value}",
        ]
    );
    let e = found.iter().find(|d| d.code == "MDT-E0240").unwrap();
    assert!(
        e.message
            .ends_with("It is in checked of the module example.library.checkers, which the program reaches here."),
        "{}",
        e.message
    );
}
