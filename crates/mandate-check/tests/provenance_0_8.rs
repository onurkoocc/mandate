//! Where a key and a template come from in language 0.8 (spec/assurance.md
//! "Where a key and a template come from"): one program per row, each the
//! module `HEAD` with the row's text after it. Every program is also checked
//! as 0.7, which has neither rule and refuses none of them by E0210, E0211
//! or E0240. No TypeScript reads 0.8, so every expectation is written by
//! hand; W0207, W0232, W0310 and W0601 are left out.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use mandate_check::{CheckOptions, check};
use mandate_ir::JsValue;
use mandate_syntax::SourceKind;

const HEAD: &str = r#"mandate @ 0.8

module example.assurance.provenance @ 0.1

use std.{component, git, human, model, test, tool}
use std.decision.{Choice, threshold}

role clerk "Clerk"

type Mode = Fast | Slow
type Change = { branch: Text, risk: Int }
type Note = { text: Text, lines: List<Text> }
type Plan = { summary: Text }

capability PR = git.pr("example/app")
capability M  = model.infer(tier: standard)
capability MD = model.infer(tier: decision)

effect pay(amount: Int) -> Receipt<Text>
  requires caps git.pr("example/app")
  critical
  idempotency required

effect send(text: Text) -> Receipt<Text>
  requires caps git.pr("example/app")
  critical
  idempotency required

effect file(note: Note) -> Receipt<Text>
  requires caps git.pr("example/app")
  critical
  idempotency required

effect jot(text: Text) -> Receipt<Text>
  requires caps git.pr("example/app")

/// The change is small.
contract Small(c: Change) {
  accept small "The change is small" by static c.risk < 5
}

/// The text is short.
contract Short(t: Text) {
  accept short "The text is short" by static len(t) < 80
}

/// The plan says what changes.
contract PlanAccepted(plan: Plan) {
  accept summarized "The plan says what changes" by static plan.summary != ""
}

connector ex = mcp("https://exchange.example.com/mcp")
  version "1.0"
  class   internal
{
  tool find(ref: Text) -> Untrusted<Option<Text>>
    read_only

  tool place(lots: Int, note: Text, ref: Text) -> Receipt<Text>
    critical
    idempotency key ref
    retry_class reconcilable
    reconcile by find
}

capability Find  = tool.call(ex, find)
capability Place = tool.call(ex, place)

component app {
  repo  "example/app"
  root  "/work/app"
  lang  ts
  owner role "clerk"
}

capability Repos = component.repo(app)

"#;

/// A workflow with `body`, its inputs `flag`, `id` and `outside`.
fn run(body: &str) -> String {
    format!(
        "workflow Run(flag: Bool, id: Text, outside: Untrusted<Text>) -> Bool\n  caps   PR, M, MD, Find, Place, Repos\n  budget {{ time: 1h }}\n{{\n{body}\n  true\n}}\n"
    )
}

/// The diagnostics of `text`, each as `code path` and an E0240's reason.
fn found(text: &str) -> Vec<String> {
    check(text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| {
            !["MDT-W0207", "MDT-W0232", "MDT-W0310", "MDT-W0601"].contains(&d.code.as_str())
        })
        .map(|d| {
            let reason = d
                .facts
                .iter()
                .flat_map(|f| f.iter())
                .find(|(k, _)| *k == "reason")
                .map(|(_, v)| match v {
                    JsValue::String(s) => format!(" {s}"),
                    other => format!(" {other:?}"),
                })
                .unwrap_or_default();
            format!(
                "{} {}{reason}",
                d.code,
                d.at.path.as_deref().unwrap_or_default()
            )
        })
        .collect()
}

/// Checks each row (`name`, the declarations before the workflow, its body,
/// what 0.8 gives), and that 0.7 gives none of the rules' codes.
fn hold(rows: &[(&str, &str, &str, &[&str])]) {
    let mut wrong = Vec::new();
    for (name, before, body, expected) in rows {
        let text = format!("{HEAD}{before}{}", run(body));
        let got = found(&text);
        if got != *expected {
            wrong.push(format!(
                "{name}:\n  expected {expected:?}\n  got      {got:?}"
            ));
        }
        let old = text.replacen("mandate @ 0.8", "mandate @ 0.7", 1);
        let refused: Vec<String> = found(&old)
            .into_iter()
            .filter(|d| {
                ["MDT-E0210", "MDT-E0211", "MDT-E0240"]
                    .iter()
                    .any(|c| d.starts_with(c))
            })
            .collect();
        if !refused.is_empty() {
            wrong.push(format!("{name}, as 0.7: {refused:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A change set on the plan `p`, keyed by `key`.
macro_rules! change_set {
    ($key:literal) => {
        concat!(
            "  let p0 = Plan { summary: \"s\" }\n  let p = verify p0 against PlanAccepted(p0)\n  let r = changeset(p) {\n    member app = git.open_pr(p)\n    order app\n    approve role \"clerk\"\n  } idempotent_by ",
            $key
        )
    };
}

#[test]
fn a_critical_writes_key_is_no_models_output_and_no_outside_value() {
    hold(&[
        (
            "a declared effect, a model's text",
            "",
            "  let k = infer Text from \"Which key?\"\n  effect pay(1) idempotent_by k",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "an outside text",
            "",
            "  effect pay(1) idempotent_by outside",
            &["MDT-E0210 /defs/Run/body/0/value/idempotent_by"],
        ),
        (
            "what a person typed is an outside text",
            "",
            "  let k = human.ask(\"Which key?\", role: clerk)\n  effect pay(1) idempotent_by k",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "a field of a model's record",
            "",
            "  let c = infer Change from \"Which change?\"\n  effect pay(1) idempotent_by c.branch",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "a text made of a model's",
            "",
            "  let k = infer Text from \"Which key?\"\n  effect pay(1) idempotent_by id + k",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "a record that holds a model's value",
            "type Key = { id: Text, part: Inferred<Text> }\n\n",
            "  let k = infer Text from \"Which key?\"\n  effect pay(1) idempotent_by Key { id: id, part: k }",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "a decision",
            "",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  effect pay(1) idempotent_by d",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "an item of a model's list",
            "",
            "  let ks = infer List<Text> from \"Which keys?\"\n  let rs = map k in ks max 3 {\n    effect pay(1) idempotent_by k\n  }",
            &["MDT-E0210 /defs/Run/body/1/value/body/0/value/idempotent_by"],
        ),
        (
            "a write tool",
            "",
            "  let k = infer Text from \"Which key?\"\n  let r = effect ex.place(1, \"n\") idempotent_by k",
            &["MDT-E0210 /defs/Run/body/1/value/idempotent_by"],
        ),
        (
            "a change set",
            "",
            concat!(
                "  let k = infer Text from \"Which key?\"\n",
                change_set!("k")
            ),
            &["MDT-E0210 /defs/Run/body/3/value/idempotent_by"],
        ),
        (
            "peek, a declared effect",
            "",
            "  let k = infer Text from \"Which key?\"\n  effect pay(1) idempotent_by peek(k)",
            &["MDT-E0240 /defs/Run/body/1/value/idempotent_by peeked_argument"],
        ),
        (
            "peek, a write tool",
            "",
            "  let k = infer Text from \"Which key?\"\n  let r = effect ex.place(1, \"n\") idempotent_by \"a-{peek(k)}\"",
            &["MDT-E0240 /defs/Run/body/1/value/idempotent_by peeked_argument"],
        ),
        (
            "peek, a change set",
            "",
            concat!(
                "  let k = infer Text from \"Which key?\"\n",
                change_set!("peek(k)")
            ),
            &["MDT-E0240 /defs/Run/body/3/value/idempotent_by peeked_argument"],
        ),
        (
            "an effect that is not critical",
            "",
            "  let k = infer Text from \"Which key?\"\n  effect jot(\"n\") idempotent_by k",
            &[],
        ),
        (
            "an input, a verified value and a text of them",
            "",
            "  let c = infer Change from \"Which change?\"\n  let v = verify c against Small(c)\n  effect pay(1) idempotent_by id\n  effect pay(2) idempotent_by v.branch\n  effect pay(3) idempotent_by \"{id}-{v.branch}\"",
            &[],
        ),
    ]);
}

#[test]
fn a_receipt_carries_the_trace_of_its_key() {
    hold(&[
        (
            "a write tool's",
            "",
            "  let c = infer Change from \"Which change?\"\n  let v = verify c against Small(c)\n  let a = effect ex.place(1, \"n\") idempotent_by \"A\"\n  let r = effect ex.place(1, \"n\") idempotent_by v.branch\n  if r == a {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\"",
            &["MDT-E0240 /defs/Run/body/5/value branch"],
        ),
        (
            "a change set's",
            "",
            concat!(
                "  let c = infer Change from \"Which change?\"\n  let v = verify c against Small(c)\n",
                change_set!("v.branch"),
                "\n  if r == r {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\""
            ),
            &["MDT-E0240 /defs/Run/body/6/value branch"],
        ),
        (
            "a key of no model's",
            "",
            "  let c = infer Change from \"Which change?\"\n  let a = effect ex.place(1, \"n\") idempotent_by \"A\"\n  let r = effect ex.place(1, \"n\") idempotent_by id\n  if r == a {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\"",
            &[],
        ),
    ]);
}

/// A contract on `b` whose criterion's verifier is `by`.
macro_rules! judged {
    ($by:literal) => {
        concat!(
            "/// The flag is judged.\ncontract Judged(b: Bool) {\n  accept ok \"It is judged\" by ",
            $by,
            "\n}\n\n"
        )
    };
}

/// The statement `first`, then a question its value decides on and `pay`.
macro_rules! asked_after {
    ($first:literal) => {
        concat!(
            $first,
            "\n  let n = len(\"x\")\n  if v == false {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\""
        )
    };
}

#[test]
fn the_handler_of_a_verify_a_review_judges_gives_a_models_value() {
    const CAUGHT: &str =
        asked_after!("  let v = verify flag against Judged(flag)\n  on error(e) => false");
    const REFUSED: &[&str] = &["MDT-E0240 /defs/Run/body/4/value branch"];
    hold(&[
        (
            "a static part, then a review",
            judged!("static b and review()"),
            CAUGHT,
            REFUSED,
        ),
        (
            "a review, then a static part",
            judged!("review() and static b"),
            CAUGHT,
            REFUSED,
        ),
        (
            "a test, a static part and a review",
            judged!("test.unit(\"t\") and static b and review()"),
            CAUGHT,
            REFUSED,
        ),
        (
            "a review in an invariant",
            "/// The flag is judged.\ncontract Judged(b: Bool) {\n  accept set \"It is set\" by static b\n  invariant ok \"It is judged\" by static b and review()\n}\n\n",
            CAUGHT,
            REFUSED,
        ),
        (
            "a review in a function's verify",
            concat!(
                judged!("static b and review()"),
                "fn judge(b: Bool) -> Bool {\n  let v = verify b against Judged(b)\n  true\n}\n\n"
            ),
            asked_after!("  let v = judge(flag)\n  on error(e) => false"),
            REFUSED,
        ),
        (
            "a review in a function a criterion calls",
            concat!(
                judged!("static b and review()"),
                "fn judge(b: Bool) -> Bool {\n  let v = verify b against Judged(b)\n  true\n}\n\n/// The flag passes.\ncontract Outer(b: Bool) {\n  accept ok \"It passes\" by static judge(b)\n}\n\n"
            ),
            asked_after!("  let v = verify flag against Outer(flag)\n  on error(e) => false"),
            REFUSED,
        ),
        (
            "a handler of one error, and of any other",
            judged!("static b and review()"),
            "  let v = verify flag against Judged(flag)\n  on error(Rejected(r)) => false\n  on error(_) => true\n  let n = len(\"x\")\n  if v == false {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\"",
            &["MDT-E0240 /defs/Run/body/5/value branch"],
        ),
        (
            "the handler of a statement that holds the verify",
            concat!(
                judged!("static b and review()"),
                "fn same(b: Bool) -> Bool {\n  b\n}\n\n"
            ),
            asked_after!(
                "  let v = same(verify flag against Judged(flag))\n  on error(e) => false"
            ),
            REFUSED,
        ),
        (
            "the handler of a par",
            judged!("static b and review()"),
            "  let v = true\n  par {\n    v = verify flag against Judged(flag)\n    w = len(\"x\")\n  }\n  on error(e) => false\n  if v == false {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\"",
            &["MDT-E0240 /defs/Run/body/4/value branch"],
        ),
        (
            "the name the handler binds",
            judged!("static b and review()"),
            "  let v = verify flag against Judged(flag)\n  on error(e) => switch peek(e) {\n    Rejected(r) => {\n      human.ask(\"Go on?\", role: clerk)\n      true\n    }\n    _ => true\n  }\n  effect pay(1) idempotent_by \"p\"",
            &["MDT-E0240 /defs/Run/body/2/value branch"],
        ),
        (
            "a map whose items are judged",
            judged!("static b and review()"),
            "  let vs = map f in [flag, true] max 2 {\n    verify f against Judged(f)\n  }\n  if len(vs) > 1 and vs == vs {\n    human.ask(\"Go on?\", role: clerk)\n  }\n  effect pay(1) idempotent_by \"p\"",
            &["MDT-E0240 /defs/Run/body/2/value branch"],
        ),
        (
            "no review",
            judged!("static b and test.unit(\"t\")"),
            CAUGHT,
            &[],
        ),
        (
            "a question on every way",
            judged!("static b and review()"),
            "  let v = verify flag against Judged(flag)\n  on error(e) => false\n  human.ask(\"Go on?\", role: clerk)\n  effect pay(1) idempotent_by \"p\"",
            &[],
        ),
    ]);
}
