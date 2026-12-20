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
    shown(&check(text, SourceKind::Mdt, &CheckOptions::default()).diagnostics)
}

fn shown(diagnostics: &[mandate_ir::Diagnostic]) -> Vec<String> {
    diagnostics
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

/// What a model gives: `k` a text, `c` a record.
macro_rules! from_model {
    ($rest:literal) => {
        concat!(
            "  let k = infer Text from \"Which text?\"\n  let c = infer Change from \"Which change?\"\n",
            $rest
        )
    };
}

#[test]
fn a_text_holds_what_was_put_into_it() {
    const ARG: &str = "MDT-E0210 /defs/Run/body/2/value/args/0/value";
    const NEXT: &str = "MDT-E0210 /defs/Run/body/3/value/args/0/value";
    hold(&[
        (
            "a template",
            "",
            from_model!("  effect send(\"note: {k}\") idempotent_by id"),
            &[ARG],
        ),
        (
            "a template of an outside text",
            "",
            "  effect send(\"note: {outside}\") idempotent_by id",
            &["MDT-E0211 /defs/Run/body/0/value/args/0/value"],
        ),
        (
            "a template of a model's text and an outside one",
            "",
            from_model!("  effect send(\"{k}{outside}\") idempotent_by id"),
            &["MDT-E0211 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a field in a template",
            "",
            from_model!("  effect send(\"{c.branch}\") idempotent_by id"),
            &[ARG],
        ),
        (
            "a record in a template",
            "",
            from_model!("  effect send(\"{c}\") idempotent_by id"),
            &[ARG],
        ),
        (
            "a decision in a template",
            "",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  effect send(\"{d}\") idempotent_by id",
            &["MDT-E0210 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "a confident choice in a template",
            "",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let t = switch threshold(d, min_confidence: 0.85) {\n    Confident(m) => \"{m}\"\n    Uncertain    => \"none\"\n  }\n  effect send(t) idempotent_by id",
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a field of a type that holds a model's value",
            "type Guess = { id: Text, guess: Inferred<Text> }\n\n",
            from_model!("  effect send(\"{Guess { id: id, guess: k }}\") idempotent_by id"),
            &[ARG],
        ),
        (
            "quote",
            "",
            from_model!("  effect send(quote(k)) idempotent_by id"),
            &[ARG],
        ),
        (
            "quote in a template",
            "",
            from_model!("  effect send(\"{quote(k)}\") idempotent_by id"),
            &[ARG],
        ),
        (
            "peek in a template",
            "",
            from_model!("  effect send(\"{peek(k)}\") idempotent_by id"),
            &["MDT-E0240 /defs/Run/body/2/value/args/0/value peeked_argument"],
        ),
        (
            "a write tool",
            "",
            from_model!("  let r = effect ex.place(1, \"{k}\") idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/2/value/args/1/value"],
        ),
        (
            "a key",
            "",
            from_model!("  effect pay(1) idempotent_by \"{id}-{k}\""),
            &["MDT-E0210 /defs/Run/body/2/value/idempotent_by"],
        ),
        (
            "an outside text in a key",
            "",
            "  effect pay(1) idempotent_by \"{outside}\"",
            &["MDT-E0210 /defs/Run/body/0/value/idempotent_by"],
        ),
        (
            "a change set's key",
            "",
            concat!(
                "  let k = infer Text from \"Which key?\"\n",
                change_set!("\"{k}\"")
            ),
            &["MDT-E0210 /defs/Run/body/3/value/idempotent_by"],
        ),
        (
            "a let",
            "",
            from_model!("  let t = \"{k}\"\n  effect send(t) idempotent_by id"),
            &[NEXT],
        ),
        (
            "a typed let",
            "",
            from_model!("  let t: Text = \"{k}\"\n  effect send(t) idempotent_by id"),
            &[NEXT],
        ),
        (
            "a template of a template",
            "",
            from_model!("  let t = \"{k}\"\n  effect send(\"a {t}\") idempotent_by id"),
            &[NEXT],
        ),
        (
            "a concatenation",
            "",
            from_model!("  let t = \"a\" + \"{k}\"\n  effect send(t) idempotent_by id"),
            &[NEXT],
        ),
        (
            "a record and a list in it",
            "",
            from_model!(
                "  let n = Note { text: id, lines: [id, \"{k}\"] }\n  effect file(n) idempotent_by id"
            ),
            &[NEXT],
        ),
        (
            "a list typed by its other item",
            "",
            from_model!(
                "  let n = Note { text: id, lines: [id, k] }\n  effect file(n) idempotent_by id"
            ),
            &[NEXT],
        ),
        (
            "a list of an outside text in a template and in a key",
            "",
            "  let xs = [id, outside]\n  effect send(\"{xs}\") idempotent_by id\n  effect pay(1) idempotent_by xs",
            &[
                "MDT-E0211 /defs/Run/body/1/value/args/0/value",
                "MDT-E0210 /defs/Run/body/2/value/idempotent_by",
            ],
        ),
        (
            "a list in a list",
            "",
            from_model!("  let xs = [[id], [k]]\n  effect send(\"{xs}\") idempotent_by id"),
            &[NEXT],
        ),
        (
            "a record's field",
            "",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [id] }\n  effect send(n.text) idempotent_by id"
            ),
            &[NEXT],
        ),
        (
            "a function's value",
            "fn title(t: Inferred<Text>) -> Text {\n  \"title: {t}\"\n}\n\n",
            from_model!("  effect send(title(k)) idempotent_by id"),
            &[ARG],
        ),
        (
            "a function's return",
            "fn title(t: Inferred<Text>, b: Bool) -> Text {\n  if b {\n    return \"title: {t}\"\n  }\n  \"none\"\n}\n\n",
            from_model!("  effect send(title(k, flag)) idempotent_by id"),
            &[ARG],
        ),
        (
            "a function handed the text",
            "fn same(t: Text) -> Text {\n  t\n}\n\n",
            from_model!("  effect send(same(\"{k}\")) idempotent_by id"),
            &[ARG],
        ),
        (
            "a skill with a body",
            "agent Namer {\n  role   \"Names.\"\n  caps   M\n  budget { tokens: 40k, steps: 4 }\n  skill name(t: Text) -> Text ! {Model} {\n    let k = infer Text from \"Which name?\"\n    \"name: {k}\"\n  }\n}\n\n",
            "  let t = delegate Namer.name(id)\n  effect send(t) idempotent_by id",
            &["MDT-E0210 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "an item of a map",
            "",
            from_model!(
                "  let sent = map n in [\"{k}\"] max 1 {\n    n\n  }\n  effect send(\"{sent}\") idempotent_by id"
            ),
            &[NEXT],
        ),
        (
            "a map's value",
            "",
            "  let notes = map x in [id] max 3 {\n    let k = infer Text from \"Which text?\"\n    \"note: {k}\"\n  }\n  effect send(\"{notes}\") idempotent_by id",
            &["MDT-E0210 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "a switch's value",
            "",
            from_model!(
                "  let t = switch flag {\n    x => \"{k}\"\n  }\n  effect send(t) idempotent_by id"
            ),
            &[NEXT],
        ),
        (
            "the value of on unmet",
            "",
            from_model!(
                "  let t = verify k against Short(k) on unmet(open) => \"unmet: {k}\"\n  effect send(t) idempotent_by id"
            ),
            &[NEXT],
        ),
        (
            "the value of on error",
            "",
            from_model!(
                "  let t = id\n  on error(e) => \"failed: {k}\"\n  effect send(t) idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/4/value/args/0/value"],
        ),
        (
            "what an error says",
            "",
            "  let t = id\n  on error(e) => \"failed: {e}\"\n  effect send(t) idempotent_by id",
            &["MDT-E0211 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a branch of a par",
            "",
            from_model!(
                "  par {\n    a = \"{k}\"\n    b = id\n  }\n  effect send(a) idempotent_by id\n  effect send(b) idempotent_by id"
            ),
            &[NEXT],
        ),
    ]);
}

#[test]
fn what_was_verified_or_only_decided_is_no_models_text() {
    hold(&[
        (
            "a verified value in a template",
            "",
            from_model!(
                "  let v = verify k against Short(k)\n  let w = verify c against Small(c)\n  effect send(\"note: {v} on {w.branch}\") idempotent_by \"{id}-{v}\""
            ),
            &[],
        ),
        (
            "a verified template",
            "",
            from_model!(
                "  let t = \"note: {k}\"\n  let v = verify t against Short(t)\n  effect send(v) idempotent_by v"
            ),
            &[],
        ),
        (
            "a verified record of a template",
            "/// The note is short.\ncontract Brief(n: Note) {\n  accept short \"The note is short\" by static len(n.text) < 80\n}\n\n",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [] }\n  let v = verify n against Brief(n)\n  effect file(v) idempotent_by id\n  effect send(v.text) idempotent_by id"
            ),
            &[],
        ),
        (
            "a function that verifies what it is handed",
            "fn clean(t: Text) -> Text {\n  let v = verify t against Short(t)\n  v\n}\n\n",
            from_model!("  effect send(clean(\"{k}\")) idempotent_by id"),
            &[],
        ),
        (
            "another field of the record",
            "",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [id] }\n  let m = Note { text: id, lines: n.lines }\n  effect file(m) idempotent_by id"
            ),
            &[],
        ),
        (
            "a list of a verified value",
            "",
            from_model!(
                "  let v = verify k against Short(k)\n  let n = Note { text: id, lines: [id, v] }\n  effect file(n) idempotent_by id"
            ),
            &[],
        ),
        (
            "a length",
            "",
            from_model!("  effect pay(len(\"{k}\")) idempotent_by id"),
            &[],
        ),
        (
            "a receipt, and what a condition picks",
            "",
            from_model!(
                "  let r = effect jot(\"{k}\")\n  let t = switch \"{k}\" {\n    x => \"one\"\n  }\n  effect send(t) idempotent_by id\n  effect send(\"{r}\") idempotent_by id"
            ),
            &[],
        ),
        (
            "a text shown to a person, an input and a count",
            "",
            from_model!(
                "  human.ask(\"Send {k}?\", role: clerk)\n  effect send(\"{id}: {len(k)}\") idempotent_by \"{id}\""
            ),
            &[],
        ),
        (
            "an effect that is not critical",
            "",
            from_model!("  effect jot(\"{k}\")"),
            &[],
        ),
    ]);
}

#[test]
fn what_an_operator_makes_holds_its_operands() {
    hold(&[
        (
            "a text and a list",
            "",
            from_model!("  effect send(\"note: \" + [k]) idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a list in a key",
            "",
            from_model!("  effect send(id) idempotent_by id + [k]"),
            &["MDT-E0210 /defs/Run/body/2/value/idempotent_by"],
        ),
        (
            "an outside text",
            "",
            "  effect send(\"note: \" + [outside]) idempotent_by id + [outside]",
            &[
                "MDT-E0211 /defs/Run/body/0/value/args/0/value",
                "MDT-E0210 /defs/Run/body/0/value/idempotent_by",
            ],
        ),
        (
            "a write tool",
            "",
            from_model!("  let r = effect ex.place(1, \"note: \" + [k]) idempotent_by id + [k]"),
            &[
                "MDT-E0210 /defs/Run/body/2/value/args/1/value",
                "MDT-E0210 /defs/Run/body/2/value/idempotent_by",
            ],
        ),
        (
            "a change set's key",
            "",
            concat!(
                "  let k = infer Text from \"Which key?\"\n",
                change_set!("id + [k]")
            ),
            &["MDT-E0210 /defs/Run/body/3/value/idempotent_by"],
        ),
        (
            "what a map gives",
            "",
            "  let ks = map x in [id] max 2 {\n    infer Text from \"Which text?\"\n  }\n  effect send(\"notes: \" + ks) idempotent_by id + ks",
            &[
                "MDT-E0210 /defs/Run/body/1/value/args/0/value",
                "MDT-E0210 /defs/Run/body/1/value/idempotent_by",
            ],
        ),
        (
            "a chain",
            "",
            from_model!(
                "  effect send(\"a\" + (\"b\" + [k])) idempotent_by id\n  effect send(\"a\" + [k] + \"b\") idempotent_by id"
            ),
            &[
                "MDT-E0210 /defs/Run/body/2/value/args/0/value",
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
            ],
        ),
        (
            "a list on the left, in a list",
            "",
            from_model!("  let t = \"\" + [[k] + id]\n  effect send(t) idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/3/value/args/0/value"],
        ),
        (
            "a record and a list of records",
            "type Guess = { id: Text, guess: Inferred<Text> }\n\n",
            from_model!(
                "  effect send(\"a\" + [Guess { id: id, guess: k }]) idempotent_by id\n  effect send(\"a\" + [c]) idempotent_by id"
            ),
            &[
                "MDT-E0210 /defs/Run/body/2/value/args/0/value",
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
            ],
        ),
        (
            "a decision",
            "",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  effect send(\"mode: \" + [d]) idempotent_by id + [d]",
            &[
                "MDT-E0210 /defs/Run/body/1/value/args/0/value",
                "MDT-E0210 /defs/Run/body/1/value/idempotent_by",
            ],
        ),
        (
            "a number and a list of one",
            "",
            from_model!(
                "  effect pay(1 + [c.risk]) idempotent_by id\n  effect pay(1 - [c.risk]) idempotent_by id\n  effect pay(2 * [c.risk]) idempotent_by id\n  effect pay(8 / [c.risk]) idempotent_by id"
            ),
            &[
                "MDT-E0210 /defs/Run/body/2/value/args/0/value",
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
                "MDT-E0210 /defs/Run/body/4/value/args/0/value",
                "MDT-E0210 /defs/Run/body/5/value/args/0/value",
            ],
        ),
        (
            "a let of it",
            "",
            from_model!("  let t: Text = \"note: \" + [k]\n  effect send(t) idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/3/value/args/0/value"],
        ),
    ]);
}

#[test]
fn a_value_of_a_wider_type_holds_what_went_into_it() {
    hold(&[
        (
            "a range",
            "",
            from_model!("  let r = 1..c.risk\n  effect send(\"{r}\") idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/3/value/args/0/value"],
        ),
        (
            "the arms of a switch of two types",
            "fn pick(o: Outcome<Text>, t: Inferred<Text>) -> Text {\n  switch o {\n    Ok(x)     => [t]\n    Failed(e) => \"none\"\n  }\n}\n\n",
            from_model!(
                "  let os = map x in [id] max 1 {\n    x\n  }\n  let rs = map o in os max 1 {\n    pick(o, k)\n  }\n  effect send(\"{rs}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/4/value/args/0/value"],
        ),
        (
            "the arms of a switch, as a key",
            "fn pick(o: Outcome<Text>, t: Inferred<Text>) -> Text {\n  switch o {\n    Ok(x)     => [t]\n    Failed(e) => \"none\"\n  }\n}\n\n",
            from_model!(
                "  let os = map x in [id] max 1 {\n    x\n  }\n  let rs = map o in os max 1 {\n    pick(o, k)\n  }\n  effect pay(1) idempotent_by rs"
            ),
            &["MDT-E0210 /defs/Run/body/4/value/idempotent_by"],
        ),
        (
            "the ways of an if of two types",
            "fn pick(b: Bool, t: Inferred<Text>) -> Text {\n  if b {\n    [t]\n  } else {\n    \"none\"\n  }\n}\n\n",
            from_model!("  effect send(pick(flag, k)) idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "an if without else",
            "fn pick(b: Bool, t: Inferred<Text>) -> Text {\n  if b {\n    t\n  }\n}\n\n",
            from_model!("  effect send(pick(flag, k)) idempotent_by id"),
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a value and its on error",
            "",
            from_model!(
                "  let t = [k]\n  on error(e) => id\n  effect send(\"{t}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/4/value/args/0/value"],
        ),
        (
            "a value and its on unmet",
            "",
            from_model!(
                "  let t = verify k against Short(k) on unmet(open) => [k]\n  effect send(\"{t}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/3/value/args/0/value"],
        ),
        (
            "a branch of a par and what its name was",
            "",
            from_model!(
                "  let a = id\n  par {\n    a = [k]\n    b = id\n  }\n  on error(e) => \"failed\"\n  effect send(\"{a}\") idempotent_by id\n  effect send(\"{b}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/5/value/args/0/value"],
        ),
        (
            "a prompt",
            "",
            from_model!(
                "  let p = prompt\"\"\"\n  Say {quote(k)}.\n  \"\"\"\n  effect send(\"{p}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/3/value/args/0/value"],
        ),
        (
            "a list in a prompt",
            "",
            from_model!(
                "  let p = prompt\"\"\"\n  Say {[k]}.\n  \"\"\"\n  effect send(\"{p}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/3/value/args/0/value"],
        ),
        (
            "a record of a type with a parameter",
            "type Box<T> = { v: T }\n\n",
            from_model!(
                "  let b = Box { v: [k] }\n  effect send(\"{b}\") idempotent_by id\n  let xs = b.v\n  effect send(\"{xs}\") idempotent_by id"
            ),
            &[
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
                "MDT-E0210 /defs/Run/body/5/value/args/0/value",
            ],
        ),
        (
            "a type written without its parameter",
            "fn shown(xs: List) -> Text {\n  \"{xs}\"\n}\n\n",
            from_model!(
                "  let xs: List = [k]\n  effect send(\"{xs}\") idempotent_by id\n  effect send(shown([k])) idempotent_by id"
            ),
            &[
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
                "MDT-E0210 /defs/Run/body/4/value/args/0/value",
            ],
        ),
        (
            "a name inside an error's payload",
            "",
            "  let ks = map x in [id] max 1 {\n    infer Text from \"Which text?\"\n  }\n  let ts = map o in ks max 1 {\n    switch o {\n      Ok(t) => \"fine\"\n      Failed(Rejected(m)) => \"{m}\"\n      Failed(e) => \"failed\"\n    }\n  }\n  effect send(\"{ts}\") idempotent_by id",
            &["MDT-E0211 /defs/Run/body/2/value/args/0/value"],
        ),
    ]);
}

#[test]
fn a_value_made_of_what_is_known_holds_nothing() {
    hold(&[
        (
            "a verified value",
            "",
            from_model!(
                "  let v = verify k against Short(k)\n  effect send(\"note: \" + [v]) idempotent_by id + [v]"
            ),
            &[],
        ),
        (
            "the inputs and a count",
            "",
            from_model!(
                "  effect send(\"note: \" + [id] + len(k)) idempotent_by id + [id]\n  effect pay(1 + len([k])) idempotent_by id"
            ),
            &[],
        ),
        (
            "a range of a count",
            "",
            from_model!("  let r = 1..len(k)\n  effect send(\"{r}\") idempotent_by id"),
            &[],
        ),
        (
            "two types that hold nothing",
            "type Box<T> = { v: T }\n\nfn pick(o: Outcome<Text>, t: Text) -> Text {\n  switch o {\n    Ok(x)     => [t]\n    Failed(e) => \"none\"\n  }\n}\n\nfn some(b: Bool, t: Text) -> Text {\n  if b {\n    t\n  }\n}\n\n",
            from_model!(
                "  let b = Box { v: [id] }\n  let os = map x in [id] max 1 {\n    x\n  }\n  let rs = map o in os max 1 {\n    pick(o, id)\n  }\n  effect send(\"{rs}\") idempotent_by some(flag, id)\n  effect send(\"{b}\") idempotent_by id"
            ),
            &[],
        ),
        (
            "an effect that is not critical",
            "",
            from_model!("  effect jot(\"note: \" + [k])"),
            &[],
        ),
    ]);
}

#[test]
fn an_item_of_a_list_of_records_is_any_of_them() {
    hold(&[
        (
            "the model's record last",
            "",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [id] }\n  let m = infer Note from \"Which note?\"\n  let ls = map x in [n, m] max 1 {\n    x.lines\n  }\n  effect send(\"{ls}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/5/value/args/0/value"],
        ),
        (
            "the model's record first",
            "",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [id] }\n  let m = infer Note from \"Which note?\"\n  let ls = map x in [m, n] max 1 {\n    x.lines\n  }\n  effect send(\"{ls}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/5/value/args/0/value"],
        ),
        (
            "the literal alone",
            "",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [id] }\n  let m = infer Note from \"Which note?\"\n  let ls = map x in [n] max 1 {\n    x.lines\n  }\n  effect send(\"{ls}\") idempotent_by id"
            ),
            &[],
        ),
        (
            "the other field of the literal",
            "",
            from_model!(
                "  let n = Note { text: \"{k}\", lines: [id] }\n  let m = infer Note from \"Which note?\"\n  let ls = map x in [n] max 1 {\n    x.text\n  }\n  effect send(\"{ls}\") idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/5/value/args/0/value"],
        ),
    ]);
}

#[test]
fn a_programs_own_decision_type_is_no_models_output() {
    hold(&[
        (
            "a record of it",
            "type Decision = { why: Text }\n\n",
            "  let o = Decision { why: id }\n  effect send(\"{o}\") idempotent_by id\n  effect pay(1) idempotent_by \"{o.why}\"",
            &[],
        ),
        (
            "a list of it, and one in another type",
            "type Decision = { why: Text }\n\ntype Log = { last: Decision }\n\n",
            "  let o = [Decision { why: id }]\n  effect send(\"{o}\") idempotent_by id\n  let l = Log { last: Decision { why: id } }\n  effect send(\"{l}\") idempotent_by id",
            &[],
        ),
        (
            "an outcome of it",
            "type DecisionOutcome = { why: Text }\n\n",
            "  let o = DecisionOutcome { why: id }\n  effect send(\"{o}\") idempotent_by id",
            &[],
        ),
        (
            "a model's text in it",
            "type Decision = { why: Text }\n\n",
            "  let k = infer Text from \"Why?\"\n  let o = Decision { why: \"{k}\" }\n  effect send(\"{o}\") idempotent_by id",
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a model's decision read with peek",
            "type Decision = { why: Text }\n\n",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let o: Decision = peek(d)\n  effect send(\"{o}\") idempotent_by id",
            &[
                "MDT-E0210 /defs/Run/body/2/value/args/0/value",
                "MDT-E0240 /defs/Run/body/2/value/args/0/value peeked_argument",
            ],
        ),
        (
            "a policy's outcome",
            "type DecisionOutcome = { why: Text }\n\n",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let o: DecisionOutcome = threshold(d, min_confidence: 0.85)\n  effect send(\"{o}\") idempotent_by id\n  effect pay(1) idempotent_by o",
            &[
                "MDT-E0210 /defs/Run/body/2/value/args/0/value",
                "MDT-E0210 /defs/Run/body/3/value/idempotent_by",
            ],
        ),
        (
            "a policy's outcome handed to a function",
            "type DecisionOutcome = { why: Text }\n\nfn shown(o: DecisionOutcome) -> Text {\n  \"{o}\"\n}\n\n",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  effect send(shown(threshold(d, min_confidence: 0.85))) idempotent_by id",
            &["MDT-E0210 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "a policy's outcome in a record of it",
            "type DecisionOutcome = { why: Text }\n\ntype Log = { last: DecisionOutcome }\n\n",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let o = Log { last: threshold(d, min_confidence: 0.85) }\n  effect send(\"{o}\") idempotent_by id",
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a policy's outcome in a list after it",
            "type DecisionOutcome = { why: Text }\n\n",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let o = [DecisionOutcome { why: id }, threshold(d, min_confidence: 0.85)]\n  effect send(\"{o}\") idempotent_by id",
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
        (
            "a choice of a program that has its own",
            "type DecisionOutcome = { why: Text }\n\n",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let o = switch threshold(d, min_confidence: 0.85) {\n    Confident(m) => \"{m}\"\n    Uncertain    => \"none\"\n  }\n  effect send(\"{o}\") idempotent_by id",
            &["MDT-E0210 /defs/Run/body/2/value/args/0/value"],
        ),
    ]);
}

/// The known limit of the rule on the key (docs/KNOWN-LIMITS.md): a key only
/// decided by a model's output is accepted.
#[test]
fn a_key_a_model_only_picks_is_accepted() {
    hold(&[
        (
            "a key with a count of a model's text",
            "",
            "  let k = infer Text from \"Which text?\"\n  effect pay(1) idempotent_by \"{id}-{len(k)}\"",
            &[],
        ),
        (
            "a key a policy's outcome picks",
            "",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let key = switch threshold(d, min_confidence: 0.85) {\n    Confident(m) => \"a\"\n    Uncertain    => \"b\"\n  }\n  effect pay(1) idempotent_by \"{id}-{key}\"",
            &[],
        ),
        (
            "a key a function picks by a model's text",
            "fn part(t: Inferred<Text>) -> Text {\n  if len(t) > 3 {\n    \"a\"\n  } else {\n    \"b\"\n  }\n}\n\n",
            "  let k = infer Text from \"Which text?\"\n  effect pay(1) idempotent_by \"{id}-{part(k)}\"",
            &[],
        ),
    ]);
}

#[test]
fn a_parameter_that_takes_anything_takes_no_models_and_no_outside_value() {
    const REVERT: &[&str] = &["MDT-E0210 /defs/Run/body/2/value/args/0/value"];
    hold(&[
        (
            "git.revert, a model's text",
            "",
            from_model!("  effect git.revert(k) idempotent_by id"),
            REVERT,
        ),
        (
            "git.close_pr, a model's record",
            "",
            from_model!("  effect git.close_pr(c) idempotent_by id"),
            REVERT,
        ),
        (
            "git.close_pr, a field of a model's record",
            "",
            from_model!("  effect git.close_pr(c.branch) idempotent_by id"),
            REVERT,
        ),
        (
            "git.comment, what it comments on",
            "",
            from_model!("  effect git.comment(k, \"seen\") idempotent_by id"),
            REVERT,
        ),
        (
            "an outside value",
            "",
            "  effect git.revert(outside) idempotent_by id",
            &["MDT-E0211 /defs/Run/body/0/value/args/0/value"],
        ),
        (
            "what a person typed",
            "",
            "  let w = human.ask(\"Which one?\", role: clerk)\n  effect git.revert(w) idempotent_by id",
            &["MDT-E0211 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "a list that holds one",
            "",
            from_model!("  effect git.revert([id, k]) idempotent_by id"),
            REVERT,
        ),
        (
            "a record that holds one",
            "type Guess = { id: Text, guess: Inferred<Text> }\n\n",
            from_model!("  effect git.revert(Guess { id: id, guess: k }) idempotent_by id"),
            REVERT,
        ),
        (
            "a template that holds one",
            "",
            from_model!("  effect git.revert(\"{k}\") idempotent_by id"),
            REVERT,
        ),
        (
            "a decision",
            "",
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  effect git.revert(d) idempotent_by id",
            &["MDT-E0210 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "peek",
            "",
            from_model!("  effect git.revert(peek(k)) idempotent_by id"),
            &["MDT-E0240 /defs/Run/body/2/value/args/0/value peeked_argument"],
        ),
        (
            "a member of a change set",
            "",
            from_model!(
                "  let p0 = Plan { summary: \"s\" }\n  let p = verify p0 against PlanAccepted(p0)\n  let r = changeset(p) {\n    member app = git.revert(k)\n    order app\n    approve role \"clerk\"\n  } idempotent_by id"
            ),
            &["MDT-E0210 /defs/Run/body/4/value/members/app/args/0/value"],
        ),
    ]);
}

#[test]
fn a_parameter_that_takes_anything_takes_a_verified_value_and_the_runtimes_handle() {
    hold(&[
        (
            "a verified value and a part of it",
            "",
            from_model!(
                "  let v = verify c against Small(c)\n  effect git.revert(v) idempotent_by \"a\"\n  effect git.close_pr(v.branch) idempotent_by \"b\"\n  effect git.comment(v, v.branch) idempotent_by \"c\""
            ),
            &[],
        ),
        (
            "an input and a constant",
            "",
            "  effect git.revert(id) idempotent_by \"a\"\n  effect git.close_pr(\"12\") idempotent_by \"b\"",
            &[],
        ),
        (
            "the pull request git.open_pr gave",
            "",
            from_model!(
                "  let v = verify c against Small(c)\n  let pr = effect git.open_pr(v) idempotent_by \"a\"\n  effect git.comment(pr, \"seen\") idempotent_by \"b\"\n  effect git.close_pr(pr) idempotent_by \"c\"\n  effect git.revert(pr) idempotent_by \"d\""
            ),
            &[],
        ),
        (
            "an input whose type the program declares",
            "type Issue = { id: Text, open: Bool }\n\nworkflow Comment(issue: Issue) -> Bool\n  caps   PR\n  budget { time: 1h }\n{\n  effect git.comment(issue, \"seen\") idempotent_by issue.id\n  true\n}\n\n",
            "  let n = 1",
            &[],
        ),
        (
            "the receipt of a write tool",
            "",
            "  let r = effect ex.place(1, \"n\") idempotent_by id\n  effect git.comment(r, \"placed\") idempotent_by id",
            &[],
        ),
    ]);
}

#[test]
fn deploy_and_migrate_take_no_models_environment() {
    let program = |version: &str, body: &str| {
        let head = HEAD
            .replacen("mandate @ 0.8", &format!("mandate @ {version}"), 1)
            .replacen("use std.{component,", "use std.{component, env,", 1);
        let run = run(body).replacen("caps   PR,", "caps   Ship, Move, PR,", 1);
        format!(
            "{head}environment prod {{\n  class internal\n  authorize deploy by human(role: \"clerk\")\n}}\n\ncapability Ship = env.deploy(prod)\ncapability Move = env.migrate(prod)\n\n/// A clerk approves the change.\ncontract Approved(c: Change) {{\n  accept ok \"A clerk approves the change\" by human.approve(role: clerk)\n}}\n\n{run}"
        )
    };
    for effect in ["deploy", "migrate"] {
        let body = |to: &str| {
            format!(
                "{}  let v = verify c against Approved(c)\n  let r = effect {effect}(v, {to}) idempotent_by id",
                from_model!("")
            )
        };
        assert_eq!(found(&program("0.8", &body("prod"))), [""; 0], "{effect}");
        for (to, code) in [("k", "MDT-E0210"), ("outside", "MDT-E0211")] {
            let at = format!("{code} /defs/Run/body/3/value/args/1/value");
            let got = found(&program("0.8", &body(to)));
            assert!(got.contains(&at), "{effect}({to}): {got:?}");
            let old = found(&program("0.7", &body(to)));
            assert!(!old.contains(&at), "{effect}({to}) as 0.7: {old:?}");
        }
    }
}

/// A module of `version` that makes texts of a model's value.
fn titles(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.titles @ 1.0\n\n/// A title of t.\npub fn title(t: Inferred<Text>) -> Text ! {{}} {{\n  \"title: {{t}}\"\n}}\n\n/// The text itself.\npub fn same(t: Text) -> Text ! {{}} {{\n  t\n}}\n"
    )
}

#[test]
fn another_modules_text_holds_what_was_put_into_it() {
    let program = format!(
        "{}{}",
        HEAD.replacen(
            "use std.",
            "use example.library.titles.{title, same}\nuse std.",
            1
        ),
        run(from_model!(
            "  effect send(title(k)) idempotent_by id\n  effect send(same(\"{k}\")) idempotent_by id"
        ))
    );
    for version in ["0.7", "0.8"] {
        let p = mandate_syntax::load(&titles(version), SourceKind::Mdt)
            .program
            .unwrap();
        let mut m = mandate_check::Modules::new();
        m.insert("example.library.titles".to_owned(), p);
        let opts = CheckOptions {
            modules: Some(&m),
            ..CheckOptions::default()
        };
        assert_eq!(
            shown(&check(&program, SourceKind::Mdt, &opts).diagnostics),
            [
                "MDT-E0210 /defs/Run/body/2/value/args/0/value",
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
            ],
            "a module of {version}"
        );
    }
}

/// A module of `version` whose functions give what the model decided.
fn modes(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.modes @ 1.0\n\nuse std.decision.{{Choice, threshold}}\n\npub type Mode = Fast | Slow\n\n/// The mode the model is sure of.\npub fn sure(d: Inferred<Decision<Mode>>, other: Mode) -> Mode ! {{}} {{\n  switch threshold(d, min_confidence: 0.85) {{\n    Confident(m) => m\n    Uncertain    => other\n  }}\n}}\n\n/// Its name.\npub fn named(d: Inferred<Decision<Mode>>) -> Text ! {{}} {{\n  switch threshold(d, min_confidence: 0.85) {{\n    Confident(m) => \"mode {{m}}\"\n    Uncertain    => \"none\"\n  }}\n}}\n\n/// A word for it.\npub fn word(d: Inferred<Decision<Mode>>) -> Text ! {{}} {{\n  switch threshold(d, min_confidence: 0.85) {{\n    Confident(Fast) => \"fast\"\n    Confident(m)    => \"slow\"\n    Uncertain       => \"none\"\n  }}\n}}\n"
    )
}

/// What the pattern `Confident(m)` of a module before 0.8 binds is of a plain
/// type, and a model's output for a program of 0.8.
#[test]
fn what_an_older_module_takes_out_of_a_decision_is_a_models_output() {
    let modules = |version: &str| {
        let p = mandate_syntax::load(&modes(version), SourceKind::Mdt)
            .program
            .unwrap();
        let mut m = mandate_check::Modules::new();
        m.insert("example.library.modes".to_owned(), p);
        m
    };
    let older = modules("0.7");
    let found = |version: &str, body: &str| {
        let head = HEAD
            .replacen("mandate @ 0.8", &format!("mandate @ {version}"), 1)
            .replacen("type Mode = Fast | Slow\n", "", 1)
            .replacen(
                "use std.",
                "use example.library.modes.{Mode, sure, named, word}\nuse std.",
                1,
            );
        let body = format!(
            "  let d = infer Choice<Mode> from \"Which mode?\"\n  let f = Mode.Fast\n{body}"
        );
        let opts = CheckOptions {
            modules: Some(&older),
            ..CheckOptions::default()
        };
        let text = format!("{head}{}", run(&body));
        shown(&check(&text, SourceKind::Mdt, &opts).diagnostics)
    };
    let alone = check(&modes("0.7"), SourceKind::Mdt, &CheckOptions::default());
    assert_eq!(shown(&alone.diagnostics), [""; 0]);
    let refused = [
        ("  effect send(named(d)) idempotent_by id", "args/0/value"),
        (
            "  effect send(\"a\") idempotent_by named(d)",
            "idempotent_by",
        ),
        (
            "  effect git.revert(sure(d, f)) idempotent_by id",
            "args/0/value",
        ),
        (
            "  effect send(\"{sure(d, f)}\") idempotent_by id",
            "args/0/value",
        ),
    ];
    for (body, at) in refused {
        assert_eq!(
            found("0.8", body),
            [format!("MDT-E0210 /defs/Run/body/2/value/{at}")],
            "{body}"
        );
        assert_eq!(found("0.7", body), [""; 0], "{body}, as 0.7");
    }
    let decided = "  effect send(word(d)) idempotent_by id";
    assert_eq!(found("0.8", decided), [""; 0]);
}

/// Agents whose skill `draft` has a body (`Fixed`, `Shown`), is the model's
/// (`Worker`) or is another party's (`Partner`).
const DRAFTERS: &str = "agent Fixed {\n  caps   M\n  budget { time: 1m }\n  skill draft() -> Text ! {} {\n    \"fixed\"\n  }\n}\n\nagent Shown {\n  caps   M\n  budget { time: 1m }\n  skill draft() -> Text ! {Model} {\n    let k = infer Text from \"Which text?\"\n    \"{k}\"\n  }\n}\n\nagent Worker {\n  caps   M\n  budget { steps: 4, time: 1m }\n  skill draft() -> Text ! {Model}\n}\n\nagent remote Partner = a2a(\"https://agents.example.com/card.json\")\n  skills {\n    draft() -> Text\n  }\n\n";

#[test]
fn what_a_fallback_gives_is_known_as_the_fallback_is() {
    const ARG: &str = "MDT-E0210 /defs/Run/body/1/value/args/0/value";
    const KEY: &str = "MDT-E0210 /defs/Run/body/1/value/idempotent_by";
    hold(&[
        (
            "a model's, as the argument",
            DRAFTERS,
            "  let t = delegate Fixed.draft() supervise degrade(to: Worker)\n  effect send(t) idempotent_by id",
            &[ARG],
        ),
        (
            "a model's, as the key",
            DRAFTERS,
            "  let t = delegate Fixed.draft() supervise degrade(to: Worker)\n  effect send(id) idempotent_by t",
            &[KEY],
        ),
        (
            "another party's",
            DRAFTERS,
            "  let t = delegate Fixed.draft() supervise degrade(to: Partner)\n  effect send(t) idempotent_by id",
            &["MDT-E0211 /defs/Run/body/1/value/args/0/value"],
        ),
        (
            "another party's that the author trusts",
            "agent remote Trusted = a2a(\"https://agents.example.com/card.json\")\n  trust trusted\n  skills {\n    draft() -> Text\n  }\n\n",
            "  let t = delegate Trusted.draft()\n  effect send(t) idempotent_by id",
            &[],
        ),
        (
            "a text of a model's in its body",
            DRAFTERS,
            "  let t = delegate Fixed.draft() supervise degrade(to: Shown)\n  effect send(t) idempotent_by id",
            &[ARG],
        ),
        (
            "a model's, verified",
            DRAFTERS,
            "  let t = delegate Fixed.draft() supervise degrade(to: Worker)\n  let v = verify t against Short(t)\n  effect send(v) idempotent_by id",
            &[],
        ),
        (
            "fixed by a body too",
            DRAFTERS,
            "  let t = delegate Fixed.draft() supervise restart(max: 2)\n  effect send(t) idempotent_by id",
            &[],
        ),
    ]);
}

/// A module of `version` with an agent whose skills have bodies: `make`
/// gives a text of a model's value, also through a function of the module,
/// and `plain` a text of its own.
fn helpers(version: &str) -> String {
    format!(
        "mandate @ {version}\n\nmodule example.library.helpers @ 1.0\n\nuse std.{{model}}\n\ncapability Mo = model.infer(tier: standard)\n\nfn shown(t: Inferred<Text>) -> Text {{\n  \"{{t}}\"\n}}\n\npub agent Helper {{\n  caps   Mo\n  budget {{ time: 1m }}\n  skill make() -> Text ! {{Model}} {{\n    let k = infer Text from \"What?\"\n    \"{{k}}\"\n  }}\n  skill through() -> Text ! {{Model}} {{\n    let k = infer Text from \"What?\"\n    shown(k)\n  }}\n  skill plain() -> Text ! {{Model}} {{\n    let k = infer Text from \"What?\"\n    \"plain\"\n  }}\n}}\n"
    )
}

#[test]
fn what_a_skill_of_another_module_gives_holds_what_its_body_put_into_it() {
    for version in ["0.7", "0.8"] {
        let p = mandate_syntax::load(&helpers(version), SourceKind::Mdt)
            .program
            .unwrap();
        let mut m = mandate_check::Modules::new();
        m.insert("example.library.helpers".to_owned(), p);
        let found = |main: &str, body: &str| {
            let head = HEAD
                .replacen("mandate @ 0.8", &format!("mandate @ {main}"), 1)
                .replacen(
                    "use std.",
                    "use example.library.helpers.{Helper}\nuse std.",
                    1,
                );
            let opts = CheckOptions {
                modules: Some(&m),
                ..CheckOptions::default()
            };
            let text = format!("{head}{}", run(body));
            shown(&check(&text, SourceKind::Mdt, &opts).diagnostics)
        };
        for skill in ["make", "through"] {
            let body =
                format!("  let t = delegate Helper.{skill}()\n  effect send(t) idempotent_by t");
            assert_eq!(
                found("0.8", &body),
                [
                    "MDT-E0210 /defs/Run/body/1/value/args/0/value",
                    "MDT-E0210 /defs/Run/body/1/value/idempotent_by",
                ],
                "{skill}, a module of {version}"
            );
            if version == "0.7" {
                assert_eq!(found("0.7", &body), [""; 0], "{skill}, as 0.7");
            }
        }
        let fallback = "  let t = delegate Local.make() supervise degrade(to: Helper)\n  effect send(t) idempotent_by id";
        let local = "agent Local {\n  caps   M\n  budget { time: 1m }\n  skill make() -> Text ! {} {\n    \"fixed\"\n  }\n  skill through() -> Text ! {} {\n    \"fixed\"\n  }\n}\n\n";
        let head = format!(
            "{}{local}",
            HEAD.replacen(
                "use std.",
                "use example.library.helpers.{Helper}\nuse std.",
                1
            )
        );
        let opts = CheckOptions {
            modules: Some(&m),
            ..CheckOptions::default()
        };
        let text = format!("{head}{}", run(fallback));
        assert_eq!(
            shown(&check(&text, SourceKind::Mdt, &opts).diagnostics),
            ["MDT-E0210 /defs/Run/body/1/value/args/0/value"],
            "a fallback, a module of {version}"
        );
        let plain = "  let t = delegate Helper.plain()\n  effect send(t) idempotent_by id";
        assert_eq!(found("0.8", plain), [""; 0], "a module of {version}");
    }
}

#[test]
fn quote_in_a_prompt_is_the_built_in_one_whatever_the_program_defines() {
    const OWN: &str = "fn quote(x: Inferred<Text>) -> Text {\n  \"ok\"\n}\n\n";
    hold(&[
        (
            "a model's text in a prompt",
            OWN,
            from_model!(
                "  let p = prompt\"\"\"\n  {quote(k)}\n  \"\"\"\n  effect send(\"{p}\") idempotent_by \"{p}\""
            ),
            &[
                "MDT-E0210 /defs/Run/body/3/value/args/0/value",
                "MDT-E0210 /defs/Run/body/3/value/idempotent_by",
            ],
        ),
        (
            "an input in a prompt",
            "fn quote(x: Text) -> Text {\n  \"ok\"\n}\n\n",
            "  let p = prompt\"\"\"\n  {quote(id)}\n  \"\"\"\n  effect send(\"{p}\") idempotent_by id",
            &[],
        ),
        (
            "the program's own outside a prompt",
            OWN,
            from_model!("  effect send(quote(k)) idempotent_by id"),
            &[],
        ),
    ]);
}

#[test]
fn a_critical_parameters_type_holds_no_models_and_no_outside_value_anywhere() {
    const NONE: &str = "  let n = 1";
    hold(&[
        (
            "a list",
            "effect post(xs: List<Inferred<Text>>) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n  critical\n  idempotency required\n\n",
            NONE,
            &["MDT-E0210 /defs/post/params/0/type"],
        ),
        (
            "a field",
            "type Issue = { id: Text, body: Untrusted<Text> }\n\neffect post(i: Issue) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n  critical\n  idempotency required\n\n",
            NONE,
            &["MDT-E0210 /defs/post/params/0/type"],
        ),
        (
            "a write tool's",
            "connector mail = mcp(\"https://mail.example.com/mcp\")\n  version \"1.0\"\n  class   internal\n{\n  tool find(ref: Text) -> Untrusted<Option<Text>>\n    read_only\n\n  tool post(xs: List<Inferred<Text>>, ref: Text) -> Receipt<Text>\n    critical\n    idempotency key ref\n    retry_class reconcilable\n    reconcile by find\n}\n\n",
            NONE,
            &["MDT-E0210 /defs/mail/tools/post/params/0/type"],
        ),
        (
            "a verified one",
            "effect post(xs: List<Verified<Text>>) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n  critical\n  idempotency required\n\n",
            NONE,
            &[],
        ),
        (
            "one of an effect that is not critical",
            "effect post(xs: List<Inferred<Text>>) -> Receipt<Text>\n  requires caps git.pr(\"example/app\")\n\n",
            NONE,
            &[],
        ),
    ]);
}

/// A write tool of a module of 0.7, whose check reads the top of a
/// parameter's type only.
#[test]
fn an_older_modules_critical_parameter_takes_no_models_value_either() {
    let library = "mandate @ 0.7\n\nmodule example.library.posts @ 1.0\n\npub connector mail = mcp(\"https://mail.example.com/mcp\")\n  version \"1.0\"\n  class   internal\n{\n  tool find(ref: Text) -> Untrusted<Option<Text>>\n    read_only\n\n  tool put(xs: List<Inferred<Text>>, ref: Text) -> Receipt<Text>\n    critical\n    idempotency key ref\n    retry_class reconcilable\n    reconcile by find\n}\n";
    let loaded = mandate_syntax::load(library, SourceKind::Mdt);
    let mut m = mandate_check::Modules::new();
    m.insert("example.library.posts".to_owned(), loaded.program.unwrap());
    let found = |version: &str, body: &str| {
        let head = HEAD
            .replacen("mandate @ 0.8", &format!("mandate @ {version}"), 1)
            .replacen("use std.", "use example.library.posts.{mail}\nuse std.", 1);
        let opts = CheckOptions {
            modules: Some(&m),
            ..CheckOptions::default()
        };
        let run = run(body).replacen("caps   PR,", "caps   PR, Put,", 1);
        let text = format!("{head}capability Put = tool.call(mail, put)\n\n{run}");
        shown(&check(&text, SourceKind::Mdt, &opts).diagnostics)
    };
    let call = from_model!("  let r = effect mail.put([k]) idempotent_by id");
    assert_eq!(
        found("0.8", call),
        ["MDT-E0210 /defs/Run/body/2/value/args/0/value"]
    );
    assert_eq!(found("0.7", call), [""; 0]);
    let plain = "  let r = effect mail.put([id]) idempotent_by id";
    assert_eq!(found("0.8", plain), [""; 0]);
}

#[test]
fn a_count_and_a_yes_or_no_are_only_decided_by_what_they_read() {
    const XS: &str = "MDT-E0210 /defs/Run/body/3/value/args/0/value";
    hold(&[
        (
            "the length of a list",
            "",
            from_model!(
                "  let xs = [\"ok\", k]\n  effect send(\"count: {xs.length}\") idempotent_by \"count-{xs.length}\""
            ),
            &[],
        ),
        (
            "the length of a list a model gave",
            "",
            from_model!(
                "  let xs = [\"ok\", k]\n  effect pay(xs.length) idempotent_by id\n  effect pay(len(xs)) idempotent_by id"
            ),
            &[],
        ),
        (
            "in, a comparison and what is made of them",
            "",
            from_model!(
                "  let xs = [\"ok\", k]\n  let a = \"ok\" in xs\n  let b = \"{k}\" == \"yes\" and not a\n  let d = b or \"{k}\" != id\n  effect send(\"{a} {b} {d} {not d}\") idempotent_by id"
            ),
            &[],
        ),
        (
            "a comparison of lists",
            "",
            from_model!("  let b = [k] == [\"yes\"]\n  effect send(\"{b}\") idempotent_by \"{b}\""),
            &[],
        ),
        (
            "the list itself",
            "",
            from_model!("  let xs = [\"ok\", k]\n  effect send(\"{xs}\") idempotent_by id"),
            &[XS],
        ),
        (
            "a field named length",
            "type Rope = { length: Text }\n\n",
            from_model!(
                "  let r = Rope { length: \"{k}\" }\n  effect send(r.length) idempotent_by id"
            ),
            &[XS],
        ),
        (
            "a number made of one",
            "",
            from_model!("  let r = 1 + c.risk\n  effect send(\"{-r}\") idempotent_by id"),
            &[XS],
        ),
        (
            "peek in a comparison",
            "",
            from_model!("  let b = peek(k) == \"yes\"\n  effect send(\"{b}\") idempotent_by id"),
            &["MDT-E0240 /defs/Run/body/3/value/args/0/value peeked_argument"],
        ),
    ]);
}

#[test]
fn the_message_of_an_untyped_parameter_names_the_field_and_the_ways_out() {
    let message = |types: &str, body: &str| {
        let run = run(body).replacen("outside: Untrusted<Text>", "i: Issue", 1);
        let text = format!("{HEAD}{types}{run}");
        check(&text, SourceKind::Mdt, &CheckOptions::default())
            .diagnostics
            .into_iter()
            .find(|d| ["MDT-E0210", "MDT-E0211"].contains(&d.code.as_str()))
            .map(|d| d.message)
            .unwrap()
    };
    let types = "type Body = { text: Untrusted<Text> }\ntype Issue = { id: Text, body: Body }\n\n";
    assert_eq!(
        message(types, "  effect git.comment(i, \"seen\") idempotent_by id"),
        "An argument of git.comment is Issue, whose field body.text is Untrusted<Text>, a value from outside: a critical effect takes only verified values. Give it the plain field it needs instead of the whole value, or verify the whole value first."
    );
    assert_eq!(
        message(types, "  effect git.revert([i]) idempotent_by id"),
        "An argument of git.revert is List<Issue>, whose field body.text is Untrusted<Text>, a value from outside: a critical effect takes only verified values. Give it the plain field it needs instead of the whole value, or verify the whole value first."
    );
    assert_eq!(
        message(
            types,
            from_model!("  effect git.revert(k) idempotent_by id")
        ),
        "An argument of git.revert is Inferred<Text>, a model's output: a critical effect takes only verified values. Verify the value first."
    );
}
