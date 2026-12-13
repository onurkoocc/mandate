//! The scope of an `on error` handler in language 0.8 (spec/assurance.md
//! "`on error` in 0.8") where a conformance case cannot say it: the same
//! program as 0.8 and as 0.7, side by side. A case of 0.8 holds the 0.8 side
//! of three of them (`E0405d`, `E0405e`, `E0120h`); the 0.7 side, which
//! checks, and the programs that give the same in both versions are here,
//! with the rest of the rule: a handler spelled as a strategy whose name is
//! bound, a constant after a failed `par`, a pattern's handler and the
//! handler of another module's function. No TypeScript reads 0.8, so every
//! expectation is written by hand.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use mandate_check::{CheckOptions, check};
use mandate_syntax::SourceKind;
use mandate_testkit::read_text;

/// A `let` binds `x` again before a handler that gives `x`.
const LET: &str = "conformance/E0405d/program.mdt";
/// A `par` binds `x` again before a handler.
const PAR: &str = "conformance/E0405e/program.mdt";
/// A handler gives the name its `let` binds.
const UNBOUND: &str = "conformance/E0120h/program.mdt";

/// Where the merge of each program stands.
const MERGE: &str = "/defs/Merging/body/3/value";

/// `text` with its header `mandate @ 0.8` written as `mandate @ <version>`.
fn as_version(text: &str, version: &str) -> String {
    assert_eq!(text.matches("\nmandate @ 0.8\n").count(), 1, "one header");
    text.replace("\nmandate @ 0.8\n", &format!("\nmandate @ {version}\n"))
}

/// `text` with `from` written as `to`, which it holds once.
fn with(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from:?} once");
    text.replace(from, to)
}

/// `code at path` of each diagnostic of `text` but W0601.
fn found(text: &str) -> Vec<String> {
    check(text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| d.code != "MDT-W0601")
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect()
}

fn program(path: &str) -> String {
    read_text(path).unwrap()
}

#[test]
fn a_handler_after_a_let_that_binds_its_name_again_reads_the_earlier_binding_in_0_8_only() {
    let text = program(LET);
    assert_eq!(found(&text), [format!("MDT-E0405 at {MERGE}")]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
    assert!(found(&as_version(&text, "0.6")).is_empty());
}

#[test]
fn a_name_the_handled_let_does_not_bind_again_is_the_same_in_both_versions() {
    // The second `let` binds `z`: the handler gives the earlier `x` in both
    // versions, and `z` after it is either value.
    let text = program(LET);
    let text = with(
        &text,
        "let x = verify c against NeedsApproval(c)",
        "let z = verify c against NeedsApproval(c)",
    );
    let text = with(&text, "git.merge(x)", "git.merge(z)");
    for version in ["0.8", "0.7"] {
        assert_eq!(
            found(&as_version(&text, version)),
            [format!("MDT-E0405 at {MERGE}")],
            "{version}"
        );
    }
}

#[test]
fn after_a_failed_par_a_branch_name_joins_its_earlier_binding_in_0_8_only() {
    let text = program(PAR);
    assert_eq!(found(&text), [format!("MDT-E0405 at {MERGE}")]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn after_a_failed_par_a_branch_name_without_an_earlier_binding_is_the_branch_value() {
    // Nothing binds `x` before the `par`: after its handler `x` is the
    // branch's value, verified against a contract a person approves.
    let text = with(
        &program(PAR),
        "  let x = verify c against Automatic(c)\n",
        "  let w = verify c against Automatic(c)\n",
    );
    assert!(found(&text).is_empty(), "{:?}", found(&text));
}

#[test]
fn a_handler_that_gives_the_name_its_let_binds_is_e0120_in_0_8_only() {
    let text = program(UNBOUND);
    assert_eq!(found(&text), ["MDT-E0120 at /defs/Merging/body/1/then"]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn every_handler_after_one_statement_reads_the_scope_before_it() {
    // Two handlers after the `let`: the second, too, is read before it, so
    // `y` is unknown in each.
    let text = with(
        &program(UNBOUND),
        "  on error(e) => y\n",
        "  on error(PolicyDenied(p)) => y\n  on error(e) => y\n",
    );
    assert_eq!(
        found(&text),
        [
            "MDT-E0120 at /defs/Merging/body/1/then",
            "MDT-E0120 at /defs/Merging/body/2/then",
        ]
    );
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

/// The program of `LET` with `x` named `restart`, a supervision strategy's
/// name.
fn restart_bound() -> String {
    let text = program(LET);
    let text = with(
        &text,
        "let x = verify c against Automatic(c)",
        "let restart = verify c against Automatic(c)",
    );
    let text = with(
        &text,
        "let x = verify c against NeedsApproval(c)",
        "let restart = verify c against NeedsApproval(c)",
    );
    let text = with(&text, "on error(e) => x", "on error(e) => restart");
    with(&text, "git.merge(x)", "git.merge(restart)")
}

#[test]
fn a_handler_spelled_as_a_strategy_whose_name_is_bound_is_a_value_in_0_8() {
    // `restart` is bound before the handled `let`: the run reads that
    // binding, so the handler is a value, the earlier `restart`.
    let text = restart_bound();
    assert_eq!(found(&text), [format!("MDT-E0405 at {MERGE}")]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn a_called_strategy_whose_name_is_bound_is_a_call_of_a_value_in_0_8() {
    // `restart(max: 1)` with `restart` bound calls the value: nothing the
    // program can call. In 0.7 it is read as the strategy, by its spelling.
    let text = with(
        &restart_bound(),
        "on error(e) => restart",
        "on error(e) => restart(max: 1)",
    );
    assert_eq!(
        found(&text),
        ["MDT-E0120 at /defs/Merging/body/2/then/callee"]
    );
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn a_strategy_whose_name_nothing_binds_stays_a_strategy() {
    // The handler gives no value: `x` after it is the second `let`'s.
    let text = with(
        &program(LET),
        "on error(e) => x",
        "on error(e) => restart(max: 1)",
    );
    for version in ["0.8", "0.7"] {
        let got = found(&as_version(&text, version));
        assert!(got.is_empty(), "{version}: {got:?}");
    }
}

#[test]
fn a_strategy_beside_a_value_handler_leaves_the_value_handler_joined() {
    let text = with(
        &program(LET),
        "  on error(e) => x\n",
        "  on error(Timeout) => restart(max: 1)\n  on error(e) => x\n",
    );
    assert_eq!(found(&text), ["MDT-E0405 at /defs/Merging/body/4/value"]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn after_a_failed_par_a_branch_name_joins_a_constant_of_the_module() {
    // Nothing in the body binds `x` before the `par`, but the module does:
    // the run reads the constant after the handler.
    let text = with(
        &program(PAR),
        "  let x = verify c against Automatic(c)\n",
        "",
    );
    let text = with(
        &text,
        "capability Pr = git.pr(\"example/app\")\n",
        "capability Pr = git.pr(\"example/app\")\n\nlet x: Text = \"fallback\"\n",
    );
    assert_eq!(
        found(&text),
        [
            "MDT-E0201 at /defs/Merging/body/2/value/args/0/value",
            "MDT-E0405 at /defs/Merging/body/2/value",
        ]
    );
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn after_a_failed_par_a_strategy_handler_still_joins_the_branch_names() {
    // A failed `par` binds none of its names, whatever its handler is.
    let text = with(
        &program(PAR),
        "on error(e) => true",
        "on error(e) => restart(max: 1)",
    );
    assert_eq!(found(&text), [format!("MDT-E0405 at {MERGE}")]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

#[test]
fn a_branch_name_read_in_the_handler_of_its_par_with_no_earlier_binding_is_e0120() {
    let text = with(
        &program(PAR),
        "  let x = verify c against Automatic(c)\n",
        "",
    );
    let text = with(&text, "on error(e) => true", "on error(e) => x");
    assert_eq!(found(&text), ["MDT-E0120 at /defs/Merging/body/1/then"]);
    assert!(found(&as_version(&text, "0.7")).is_empty());
}

/// `fixtures/attention/owner.mdt` as a program of `version`, the body of
/// its pattern `Line` written as `body` and its application giving
/// `checker` as `checker`.
fn owner(version: &str, body: &str, checker: &str) -> String {
    let text = program("fixtures/attention/owner.mdt");
    let text = with(
        &text,
        "\nmandate @ 0.7\n",
        &format!("\nmandate @ {version}\n"),
    );
    let (head, rest) = text
        .split_once("  stage write \"Write the line\"\n  let line = delegate work(")
        .unwrap();
    let (_, tail) = rest.split_once("\n}\n").unwrap();
    let text = format!("{head}{body}}}\n{tail}");
    with(
        &text,
        "Line(work: Writer.write, checker: accountant)",
        &format!("Line(work: Writer.write, checker: {checker})"),
    )
}

/// The codes of `text`'s errors, each at its path.
fn errors(text: &str) -> Vec<String> {
    check(text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect()
}

#[test]
fn a_pattern_handler_naming_a_role_its_handled_let_binds_brings_the_role_in_0_8() {
    // In 0.8 the handler is read before the `let`, where `finance_lead` is
    // the module's role, which the pattern names other than through a slot.
    let body = "  let finance_lead = delegate work(Item { name: \"a\" })\n  on error(e) => human.ask(\"Failed?\", role: finance_lead)\n  human.ask(\"Continue?\", role: checker)\n";
    assert_eq!(
        errors(&owner("0.8", body, "accountant")),
        ["MDT-E1302 at /defs/Line/body/1/then/args/1/value"]
    );
    assert_eq!(
        errors(&owner("0.7", body, "accountant")),
        ["MDT-E1501 at /defs/Check/apply"]
    );
}

#[test]
fn a_slot_used_in_a_pattern_handler_is_not_captured_by_the_handled_let_in_0_8() {
    // `checker: finance_lead`, and the handler uses the slot after a `let`
    // of `finance_lead`: in 0.8 the handler is read before the `let`, so
    // the argument still names the role.
    let body = "  let answer = human.ask(\"Continue?\", role: checker)\n  let finance_lead = delegate work(Item { name: \"a\" })\n  on error(e) => human.ask(\"Failed?\", role: checker)\n  answer\n";
    assert!(errors(&owner("0.8", body, "finance_lead")).is_empty());
    assert_eq!(
        errors(&owner("0.7", body, "finance_lead")),
        ["MDT-E1306 at /defs/Check/apply/args/1/value"]
    );
}

/// A module of 0.7 whose function's handler gives the name its `let` binds:
/// it checks in 0.7.
const PICKERS: &str = "mandate @ 0.7\n\nmodule example.library.pickers @ 1.0\n\n/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = b\n  on error(e) => y\n}\n";

/// A program of `version` that calls `pick` of `PICKERS`.
fn picking(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.reader @ 0.1\n\nuse std.{{model}}\nuse example.library.pickers.{{pick}}\n\ncapability ModelStd = model.infer(tier: standard, max_class: internal)\n\nworkflow Read(i: Int) -> Int\n  caps   ModelStd\n  budget {{ time: 5m, steps: 4 }}\n{{\n  pick(i)\n}}\n"
    )
}

/// The diagnostics of `text` checked with the module `module`.
fn checked_with(text: &str, module: &str) -> Vec<mandate_ir::Diagnostic> {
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
fn an_older_modules_handler_reading_its_lets_name_is_e0120_where_0_8_reaches_it() {
    let found = checked_with(&picking("0.8"), PICKERS);
    let errors: Vec<_> = found
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .collect();
    assert_eq!(errors.len(), 1, "{found:?}");
    let e = errors.first().unwrap();
    assert_eq!(e.code, "MDT-E0120");
    assert_eq!(e.at.path.as_deref(), Some("/defs/Read/body/0/value"));
    let facts = e.facts.clone().unwrap();
    let fact = |k: &str| {
        facts
            .get(k)
            .and_then(mandate_ir::JsValue::as_str)
            .map(str::to_owned)
    };
    assert_eq!(fact("name").as_deref(), Some("y"));
    assert_eq!(fact("definition").as_deref(), Some("pick"));
    assert_eq!(fact("module").as_deref(), Some("example.library.pickers"));
    assert_eq!(fact("at").as_deref(), Some("/defs/pick/body/1/then"));
    // A 0.7 program reaches the same function as it always did, and the
    // module checks on its own.
    assert!(
        checked_with(&picking("0.7"), PICKERS)
            .iter()
            .all(|d| d.severity != mandate_ir::Severity::Error)
    );
    assert!(
        check(PICKERS, SourceKind::Mdt, &CheckOptions::default())
            .diagnostics
            .iter()
            .all(|d| d.severity != mandate_ir::Severity::Error)
    );
}

#[test]
fn a_handler_still_reads_what_was_bound_before_the_handled_statement() {
    // The handler gives `c`, the workflow's parameter, which is bound
    // before the handled `let`: it is in the handler's scope in 0.8.
    let text = with(
        &program(UNBOUND),
        "  on error(e) => y\n",
        "  on error(e) => verify c against NeedsApproval(c)\n",
    );
    assert!(found(&text).is_empty(), "{:?}", found(&text));
}

/// A module of `version` named `example.library.pickers` with `defs`.
fn pickers(version: &str, defs: &str) -> String {
    format!("mandate @ {version}\n\nmodule example.library.pickers @ 1.0\n\n{defs}")
}

/// A program of `version` that imports `names` of the pickers and runs
/// `body` in its workflow.
fn reading(version: &str, names: &str, body: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.reader @ 0.1\n\nuse std.{{model}}\nuse example.library.pickers.{{{names}}}\n\ncapability ModelStd = model.infer(tier: standard, max_class: internal)\n\nworkflow Read(i: Int) -> Int\n  caps   ModelStd\n  budget {{ time: 5m, steps: 4 }}\n{{\n{body}\n}}\n"
    )
}

/// Each error of `text` checked with `module`: its code, its path and, for
/// an E0120 of another module's handler, the name and where it stands.
fn module_errors(text: &str, module: &str) -> Vec<String> {
    checked_with(text, module)
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .map(|d| {
            let fact = |k: &str| {
                d.facts
                    .as_ref()
                    .and_then(|f| f.get(k))
                    .and_then(mandate_ir::JsValue::as_str)
                    .unwrap_or("")
                    .to_owned()
            };
            format!(
                "{} at {} ({} in {} at {})",
                d.code,
                d.at.path.as_deref().unwrap_or(""),
                fact("name"),
                fact("definition"),
                fact("at")
            )
        })
        .collect()
}

/// `pick`, whose handler holds a second handled statement and its handler,
/// which reads the name the first statement binds.
const NESTED: &str = "contract Positive(b: Int) {\n  accept positive \"Positive\" by static b > 0\n}\n\n/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = verify b against Positive(b)\n  on error(e) => switch b {\n    _ => {\n      let z = verify b against Positive(b)\n      on error(f) => y\n      b\n    }\n  }\n  b\n}\n";

#[test]
fn a_nested_handler_reading_the_outer_handled_name_is_e0120_where_0_8_reaches_it() {
    let module = pickers("0.7", NESTED);
    assert_eq!(
        module_errors(&reading("0.8", "pick", "  pick(0)"), &module),
        vec![
            "MDT-E0120 at /defs/Read/body/0/value (y in pick at /defs/pick/body/1/then/cases/0/then/body/1/then)"
                .to_owned()
        ]
    );
    assert!(module_errors(&reading("0.7", "pick", "  pick(0)"), &module).is_empty());
    assert!(errors(&module).is_empty());
}

/// `helper` reads a name nothing binds, as a symbolic argument, and `pick`'s
/// handler calls it.
const HELPED: &str = "/// Reads y.\npub fn helper() -> Int ! {} {\n  len(y)\n}\n\n/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = b\n  on error(e) => helper()\n}\n";

#[test]
fn what_a_called_function_reads_is_not_the_handlers_whatever_was_typed_first() {
    let module = pickers("0.7", HELPED);
    // `helper` typed first from inside `pick`'s handler, then before it.
    let first = module_errors(&reading("0.8", "pick", "  pick(i)"), &module);
    let before = module_errors(
        &reading("0.8", "helper, pick", "  let h = helper()\n  pick(i)"),
        &module,
    );
    assert!(first.is_empty(), "{first:?}");
    assert!(before.is_empty(), "{before:?}");
}

#[test]
fn a_handler_calling_the_name_its_statement_binds_is_e0120_where_0_8_reaches_it() {
    let module = pickers(
        "0.5",
        "/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = b\n  on error(e) => y()\n}\n",
    );
    assert_eq!(
        module_errors(&reading("0.8", "pick", "  pick(i)"), &module),
        vec![
            "MDT-E0120 at /defs/Read/body/0/value (y in pick at /defs/pick/body/1/then/callee)"
                .to_owned()
        ]
    );
    assert!(errors(&module).is_empty());
}

/// A workflow whose effect may end in an unknown outcome, handled by
/// `reconcile`, which `bound` binds before it.
fn reconciling(version: &str, bound: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule m @ 0.1\n\nuse std.{{git}}\n\ntype Issue = {{ id: Text }}\n\ncapability PR = git.pr(\"company/backend\")\n\nworkflow W(i: Issue) -> Bool\n  caps PR\n  budget {{ steps: 4 }}\n{{\n{bound}  effect git.comment(i, \"hello\") idempotent_by i.id\n  on error(UnknownOutcome) => reconcile\n  true\n}}\n"
    )
}

#[test]
fn an_unknown_outcome_handled_by_a_bound_reconcile_is_e0712_in_0_8_only() {
    let bound = "  let reconcile = true\n";
    assert_eq!(
        errors(&reconciling("0.8", bound)),
        vec!["MDT-E0712 at /defs/W/body/2/then".to_owned()]
    );
    assert!(errors(&reconciling("0.7", bound)).is_empty());
    assert!(errors(&reconciling("0.8", "")).is_empty());
}
