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

/// A program of 0.8 with the workflow body `body` (its parameter `u` reads
/// no model): a contract a clerk approves, one a clerk may waive, one of two
/// changes whose first a clerk may waive, a function that gives back its
/// change, and a critical effect.
fn binding(body: &str) -> String {
    format!(
        "mandate @ 0.8\n\nmodule example.assurance.binding @ 0.1\n\nuse std.{{git, human, model}}\n\nrole clerk \"Clerk\"\n\ntype Change = {{ branch: Text, risk: Int }}\n\ncapability PR = git.pr(\"example/app\")\ncapability M  = model.infer(tier: standard)\n\n/// A clerk approves the change.\ncontract Approved(c: Change) {{\n  accept approved \"A clerk approves it\"\n    by human.approve(role: clerk)\n}}\n\n/// A change is small; a clerk may waive it.\ncontract Small(c: Change) {{\n  accept small \"The change is small\"\n    by static c.risk < 3\n    waive by clerk\n}}\n\n/// The first change is small; a clerk may waive it.\ncontract Both(a: Change, b: Change) {{\n  accept small \"The first change is small\"\n    by static a.risk < 3\n    waive by clerk\n}}\n\n/// The change it is given.\nfn same(c: Change) -> Change {{\n  c\n}}\n\neffect pay(amount: Int) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n  critical\n  idempotency required\n\nworkflow Run(u: Change) -> Bool\n  caps   PR, M\n  budget {{ time: 1h }}\n{{\n  let d = infer Change from \"Which change?\"\n{body}\n  true\n}}\n"
    )
}

#[test]
fn only_a_positional_argument_hands_a_contract_its_subject_whole() {
    // The run binds no named argument of a contract: the person is shown
    // null, so the verified value keeps the model's output, and a criterion
    // a clerk may waive over it is refused (`E0240s` holds the same with
    // peek and a critical effect).
    assert_eq!(
        found(&binding(
            "  let v = verify d against Approved(c: d)\n  let w = verify v against Small(v)"
        )),
        [
            "MDT-E0240 at /defs/Run/body/2/value {reason=waivable_criterion, contract=Small, criterion=small}"
        ]
    );
    // By position, the person approved what `d` holds.
    assert_eq!(
        found(&binding(
            "  let v = verify d against Approved(d)\n  let w = verify v against Small(v)"
        )),
        Vec::<String>::new()
    );
}

#[test]
fn a_contracts_parameters_are_its_positional_arguments_in_order() {
    // `Both(zz: u, d)`: the run binds `a` to `d` and `b` to null; the name
    // `zz` binds nothing (`E0240t` holds `Both(b: u, d)`).
    assert_eq!(
        found(&binding("  let ok = verify u against Both(zz: u, d)")),
        [
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Both, criterion=small}"
        ]
    );
    // A traced named argument still makes the verify a traced one; with `a`
    // bound to `u`, the criterion reads no model's output and nothing is
    // refused: the criterion is independent there.
    assert_eq!(
        found(&binding("  let ok = verify u against Both(u, b: d)")),
        Vec::<String>::new()
    );
}

#[test]
fn a_functions_parameters_are_its_positional_arguments() {
    // The run binds a function's parameters to its positional arguments
    // alone (`interp.ts` `call`): `same(c: …)` gives null back, and what
    // `peek` read does not reach the effect through it.
    assert_eq!(
        found(&binding(
            "  let y = same(c: peek(d))\n  effect pay(y.risk) idempotent_by \"made-up\""
        )),
        ["MDT-W0207 at /defs/Run/body/1/value/args/0/value {}"]
    );
    assert_eq!(
        found(&binding(
            "  let y = same(peek(d))\n  effect pay(y.risk) idempotent_by \"made-up\""
        )),
        [
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/2/value/args/0/value {reason=peeked_argument, effect=pay}",
        ]
    );
}

/// A module of `version` whose function binds `k` with `Confident(k)` and
/// uses it as a plain `Mode` (as 0.7 binds it), and verifies it against a
/// criterion a clerk may waive.
fn pickers(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.pickers @ 1.0\n\nuse std.decision.{{Choice, threshold}}\n\nrole clerk \"Clerk\"\n\npub type Mode = Fast | Slow\n\n/// Whether a mode is wanted.\nfn wanted(m: Mode) -> Bool ! {{}} {{\n  true\n}}\n\n/// A wanted mode; a clerk may waive it.\ncontract Wanted(m: Mode) {{\n  accept wanted \"The mode is wanted\"\n    by static wanted(m)\n    waive by clerk\n}}\n\n/// Whether the model is sure of a wanted mode.\npub fn pick(d: Inferred<Decision<Mode>>) -> Bool ! {{Human}} {{\n  switch threshold(d, min_confidence: 0.85) {{\n    Confident(k) => {{\n      let ok = verify k against Wanted(k)\n      wanted(k)\n    }}\n    Uncertain    => false\n  }}\n}}\n"
    )
}

/// A program of `version` that calls `pick` with a model's decision.
fn picking_mode(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.chooser @ 0.1\n\nuse std.{{model}}\nuse std.decision.{{Choice}}\nuse example.library.pickers.{{pick, Mode}}\n\ncapability MD = model.infer(tier: decision)\n\nworkflow Run() -> Bool\n  caps   MD\n  budget {{ time: 1h }}\n{{\n  let d = infer Choice<Mode> from \"Which mode?\"\n  pick(d)\n}}\n"
    )
}

#[test]
fn confident_binds_by_the_language_of_the_source_that_holds_the_pattern() {
    // The module of 0.7 binds `k` as a plain `Mode`, alone and under a
    // program of 0.7 or of 0.8: no E0210 at `wanted(k)` under 0.8. The
    // trace is not the type's: `k` carries the decision's trace under 0.8,
    // so the criterion a clerk may waive over it is refused at the call that
    // reaches the function.
    let module = pickers("0.7");
    assert_eq!(
        shown(&check(&module, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        Vec::<String>::new()
    );
    assert_eq!(
        shown(&checked_with(&picking_mode("0.7"), &module)),
        ["MDT-W0232 at /defs/Run/body/0/value/type {}"]
    );
    assert_eq!(
        shown(&checked_with(&picking_mode("0.8"), &module)),
        [
            "MDT-W0232 at /defs/Run/body/0/value/type {}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Wanted, criterion=wanted, definition=pick, module=example.library.pickers, at=/defs/pick/body/0/value/cases/0/then/body/0/value}",
        ]
    );
    // The same module written in 0.8 binds `k` as `Inferred<Mode>`.
    assert_eq!(
        shown(&checked_with(&picking_mode("0.8"), &pickers("0.8"))),
        [
            "MDT-W0232 at /defs/Run/body/0/value/type {}",
            "MDT-E0210 at /defs/pick/body/0/value/cases/0/then/body/1/value/args/0/value {}",
        ]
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

#[test]
fn a_map_over_a_models_list_gives_a_list_that_reads_the_model() {
    // How many items the map gives is the model's list's: the value of a
    // map joins the trace of the list it maps, as `len` of that list does
    // (on 0.8 before the join, this verify was not refused).
    let body = "  let d = infer List<Int> from \"Which numbers?\"\n  let ones = map c in d max 4 {\n    1\n  }\n  let n = len(ones)\n  let ok = verify n against Small(n)\n  true";
    assert_eq!(
        found(&program("0.8", body)),
        [
            "MDT-E0240 at /defs/Run/body/3/value {reason=waivable_criterion, contract=Small, criterion=small}"
        ]
    );
    // A map over a list that reads no model output gives one that reads none.
    let plain = "  let ones = map c in [1, 2] max 4 {\n    1\n  }\n  let n = len(ones)\n  let ok = verify n against Small(n)\n  true";
    assert_eq!(found(&program("0.8", plain)), Vec::<String>::new());
}

#[test]
fn a_0_7_program_reads_no_definition_of_a_0_8_module() {
    // spec/assurance.md "A newer module": the 0.7 program gets E1609 at its
    // `use` and nothing the 0.8 rules type in the module. The module's own
    // E0210 is its own check's, under 0.8 (the command checks each module
    // given to it first and refuses the program with that error).
    let module = pickers("0.8");
    assert_eq!(
        shown(&checked_with(&picking_mode("0.7"), &module)),
        [
            "MDT-E1609 at /uses/0 {module=example.library.pickers, module_language=mandate/0.8, language=mandate/0.7}"
        ]
    );
    assert_eq!(
        shown(&check(&module, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        ["MDT-E0210 at /defs/pick/body/0/value/cases/0/then/body/1/value/args/0/value {}"]
    );
    // A 0.8 module with no error of its own, which 0.8 refuses under a 0.8
    // program: under a 0.7 program, E1609 alone.
    let checkers = CHECKERS.replacen("mandate @ 0.7", "mandate @ 0.8", 1);
    let caller = |v: &str| {
        format!(
            "mandate @ {v}\n\nmodule example.library.caller @ 0.1\n\nuse std.{{model}}\nuse example.library.checkers.{{checked}}\n\ncapability M = model.infer(tier: standard)\n\nworkflow Run(i: Int) -> Bool\n  caps   M\n  budget {{ time: 1h }}\n{{\n  let d = infer Int from \"How many?\"\n  checked(peek(d))\n}}\n"
        )
    };
    assert_eq!(
        shown(&check(&checkers, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        Vec::<String>::new()
    );
    assert_eq!(
        shown(&checked_with(&caller("0.7"), &checkers)),
        [
            "MDT-E1609 at /uses/0 {module=example.library.checkers, module_language=mandate/0.8, language=mandate/0.7}"
        ]
    );
    assert_eq!(
        shown(&checked_with(&caller("0.8"), &checkers))
            .iter()
            .map(|d| d.split(" {").next().unwrap_or_default().to_owned())
            .collect::<Vec<_>>(),
        [
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value",
            "MDT-E0240 at /defs/Run/body/1/value",
        ]
    );
}

/// A library of 0.7 with a pattern whose handler gives the name its `let`
/// binds.
const KEPT: &str = "mandate @ 0.7\n\nmodule example.library.kept @ 1.0\n\n/// Gives back n, or what it bound when that fails.\npub pattern Kept(n: const Int) -> Int\n{\n  let y = n\n  on error(e) => y\n}\n";

/// A program of `version` that applies `Kept`.
fn keeping(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.user @ 0.1\n\nuse std.{{model}}\nuse example.library.kept.{{Kept}}\n\ncapability M = model.infer(tier: standard)\n\nworkflow Run = Kept(n: 3)\n  caps   M\n  budget {{ time: 1h }}\n"
    )
}

#[test]
fn a_patterns_expansion_is_typed_by_the_programs_language() {
    // spec/assurance.md "A newer module": the expansion of a pattern of a
    // 0.7 library is part of the program, so a 0.8 program reads its
    // handler by the 0.8 rule (`y` is bound nowhere there), while a function
    // of that library would be typed by 0.7.
    assert_eq!(
        shown(&check(KEPT, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        Vec::<String>::new()
    );
    assert_eq!(
        shown(&checked_with(&keeping("0.8"), KEPT)),
        [
            "MDT-E0120 at /defs/Run/apply {name=y, expected=value, pattern=Kept, pattern_path=/defs/Kept/body/1/then, expanded_path=/defs/Run/body/1/then, module=example.library.kept}"
        ]
    );
    assert_eq!(
        shown(&checked_with(&keeping("0.7"), KEPT)),
        Vec::<String>::new()
    );
}

/// A module of 0.7 whose function asks a clerk only when the model is
/// unsure.
const ASKING: &str = "mandate @ 0.7\n\nmodule example.library.asking @ 1.0\n\nuse std.{human}\nuse std.decision.{Choice, threshold}\n\nrole clerk \"Clerk\"\n\npub type Mode = Fast | Slow\n\n/// Asks a clerk only when the model is unsure.\npub fn settle(d: Inferred<Decision<Mode>>) -> Bool ! {Human} {\n  switch threshold(d, min_confidence: 0.85) {\n    Confident(k) => true\n    Uncertain    => {\n      human.ask(\"Go on?\", role: clerk)\n      true\n    }\n  }\n}\n";

/// A program of `version` that hands `settle` a model's decision and then
/// pays, which a policy authorizes. (The program names `std.human`: the
/// body of a function of another module reads the program's standard
/// modules, in 0.7 as in 0.8.)
fn settling(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.payer @ 0.1\n\nuse std.{{git, human, model}}\nuse std.decision.{{Choice}}\nuse example.library.asking.{{settle, Mode}}\n\ncapability PR = git.pr(\"example/app\")\ncapability MD = model.infer(tier: decision)\n\neffect pay(amount: Int) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n  critical\n  idempotency required\n\nworkflow Run() -> Bool\n  caps   PR, MD\n  budget {{ time: 1h }}\n{{\n  let d = infer Choice<Mode> from \"Which mode?\"\n  let s = settle(d)\n  effect pay(1) idempotent_by \"made-up\"\n  true\n}}\n"
    )
}

/// A 0.8 module that breaks G2 on its own: the effect after a branch whose
/// only question is on one arm.
const BREAKING: &str = "mandate @ 0.8\n\nmodule example.library.breaking @ 1.0\n\nuse std.{git, human, model}\nuse std.decision.{Choice, threshold}\n\nrole clerk \"Clerk\"\n\ntype Mode = Fast | Slow\n\ncapability PR = git.pr(\"example/app\")\ncapability MD = model.infer(tier: decision)\n\neffect pay(amount: Int) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n  critical\n  idempotency required\n\nworkflow Pay() -> Bool\n  caps   PR, MD\n  budget { time: 1h }\n{\n  let d = infer Choice<Mode> from \"Which mode?\"\n  let m = switch threshold(d, min_confidence: 0.85) {\n    Confident(k) => true\n    Uncertain    => {\n      human.ask(\"Go on?\", role: clerk)\n      true\n    }\n  }\n  effect pay(1) idempotent_by \"made-up\"\n  true\n}\n";

#[test]
fn g2_reads_a_0_7_function_a_0_8_program_calls_and_leaves_0_7_programs_alone() {
    // The 0.8 program: the decision in the 0.7 function asks only when the
    // model is unsure, and the effect after the call is refused.
    assert_eq!(
        shown(&checked_with(&settling("0.8"), ASKING)),
        [
            "MDT-W0232 at /defs/Run/body/0/value/type {}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/settle/body/0/value}",
        ]
    );
    // The module alone, and under a 0.7 program, as 1.0.0 gives it.
    assert_eq!(
        shown(&check(ASKING, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        Vec::<String>::new()
    );
    assert_eq!(
        shown(&checked_with(&settling("0.7"), ASKING)),
        ["MDT-W0232 at /defs/Run/body/0/value/type {}"]
    );
    // A 0.8 module that breaks G2 gets E0240 alone; a 0.7 program given it
    // and not importing it is checked as without it.
    assert_eq!(
        shown(&check(BREAKING, SourceKind::Mdt, &CheckOptions::default()).diagnostics),
        [
            "MDT-W0232 at /defs/Pay/body/0/value/type {}",
            "MDT-E0240 at /defs/Pay/body/2/value {reason=branch, effect=pay, decision=/defs/Pay/body/1/value}",
        ]
    );
    assert_eq!(
        shown(&checked_with(&picking("0.7"), BREAKING)),
        shown(&check(&picking("0.7"), SourceKind::Mdt, &CheckOptions::default()).diagnostics)
    );
}
