//! The gate rule and `ungrounded_verify` of G2 in language 0.8
//! (spec/assurance.md "A model's output and critical effects"), one program
//! per row. Each file under `tests/gates/` is the body of a module that
//! begins with `tests/gates/prelude.mdt`. The comment above each group names
//! the bullet of the step plan it holds. No TypeScript reads 0.8, so every
//! expectation is written by hand; W0232, W0310 and W0601 are left out.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{Duration, Instant};

use mandate_check::{CheckOptions, check};
use mandate_ir::limits::GATE_STEPS;
use mandate_ir::{Diagnostic, JsValue};
use mandate_syntax::SourceKind;
use mandate_testkit::{files, read_text};

const DIR: &str = "crates/mandate-check/tests/gates";

/// The program of a row: the prelude, then the row's file.
fn program(name: &str) -> String {
    let prelude = read_text(&format!("{DIR}/prelude.mdt")).unwrap();
    let body = read_text(&format!("{DIR}/{name}.mdt")).unwrap();
    format!("{prelude}\n{body}")
}

/// A diagnostic as `code at path {facts}`.
fn shown(d: &Diagnostic) -> String {
    let facts: Vec<String> = d
        .facts
        .iter()
        .flat_map(|f| f.iter())
        .map(|(k, v)| match v {
            JsValue::String(s) => format!("{k}={s}"),
            other => format!("{k}={other:?}"),
        })
        .collect();
    format!(
        "{} at {} {{{}}}",
        d.code,
        d.at.path.as_deref().unwrap_or(""),
        facts.join(", ")
    )
}

/// The diagnostics of `text` but W0232, W0310 and W0601.
fn found(text: &str) -> Vec<String> {
    check(text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| !["MDT-W0232", "MDT-W0310", "MDT-W0601"].contains(&d.code.as_str()))
        .map(shown)
        .collect()
}

/// Each row: its file under `tests/gates/` and what 0.8 gives.
const ROWS: &[(&str, &[&str])] = &[
    // 1797, 1803: after a two-armed merge the effect is refused (branch); a question after the merge passes.
    (
        "merge",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("merge_p", &[]),
    // 1804: human.review after the merge is no gate.
    (
        "review_after",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1797, 1805: an Uncertain arm that asks and returns (early_return); a question before the effect in the Confident arm passes.
    (
        "early",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=early_return, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("early_p", &[]),
    // 1806: a question before the decision does not count.
    (
        "before",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    ("before_p", &[]),
    // 1807: a question under an untraced condition in one arm.
    (
        "cond",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("cond_p", &[]),
    // 1808: short-circuit.
    (
        "short",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    ("short_p", &[]),
    // The right operand of `and` is walked as evaluated with a way past it: a question there is a gate on the ways through it, not on the way past it.
    ("and_inside_p", &[]),
    (
        "and_inside",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/go/body/0}",
        ],
    ),
    ("and_operand_p", &[]),
    (
        "and_operand",
        &[
            "MDT-E0240 at /defs/Run/body/2/value/right/cases/0/then/body/0/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1809: verify (5) with a traced static part, a person's criterion and on unmet giving a value.
    (
        "v5",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("v5_indep", &[]),
    ("v5_esc", &[]),
    // 1810: require.
    (
        "require",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("require_untraced", &[]),
    ("require_esc", &[]),
    // 1811: a function that asks only when the model is unsure.
    (
        "fn_traced",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/gate/body/0}",
        ],
    ),
    ("fn_untraced", &[]),
    ("fn_always", &[]),
    // 1812: a question in a sibling par branch.
    (
        "par_sibling",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/branches/b}",
        ],
    ),
    ("par_sibling_p", &[]),
    // 1797, 1813: until (loop).
    (
        "until_q",
        &[
            "MDT-E0240 at /defs/Run/body/1/body/0/value {reason=loop, effect=pay, decision=/defs/Run/body/1}",
        ],
    ),
    ("until", &[]),
    // 1814: the same untraced condition in both arms (the price of precision).
    (
        "same_cond",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    // 1815: a contract with one independent and one traced static part.
    (
        "mixed",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1792, 1794, 1816: an effect in the Confident arm, laundered through a let, gated by an independent verifier, or a verify under if not sure.
    (
        "arm_effect",
        &[
            "MDT-E0240 at /defs/Run/body/1/value/cases/0/then/body/0/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "laundered",
        &[
            "MDT-E0240 at /defs/Run/body/2/then/0/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    (
        "arm_tested",
        &[
            "MDT-E0240 at /defs/Run/body/2/value/cases/0/then/body/1/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    (
        "cond_verify",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/3}",
        ],
    ),
    // 1817: an irreversible effect whose argument a person approved before the decision (without S3's mark: git.merge).
    (
        "irreversible",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=git.merge, decision=/defs/Run/body/3/value}",
        ],
    ),
    // 1818: the envelope gives pay to a person; charge is refused.
    (
        "envelope",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=charge, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("envelope_p", &[]),
    // 1819: a person's verify in the arm whose on unmet gives a value.
    (
        "expiring",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    // 1801, 1820: an approval of something else; a branch on the verified value or on the model's own.
    (
        "unrelated",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/3}",
        ],
    ),
    (
        "unrelated_field",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    ("unrelated_p", &[]),
    (
        "x_field",
        &[
            "MDT-W0207 at /defs/Run/body/2/cond/left/of {}",
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    // 1821: the value on unmet gives.
    (
        "unmet_value",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    // 1822: a handler that catches human.ask's error.
    (
        "handler",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1823: a question in one branch of a later par.
    (
        "par_before",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("par_before_p", &[]),
    // 1824: the effect at the start of a round, the decision at its end.
    (
        "round",
        &[
            "MDT-E0240 at /defs/Run/body/1/body/0/value {reason=branch, effect=pay, decision=/defs/Run/body/1/body/1/value}",
        ],
    ),
    // 1825: the value a function returns.
    (
        "retval",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/3}",
        ],
    ),
    ("retval_p", &[]),
    // 1826: a decision in a protected statement whose handler asks.
    (
        "protected",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1827: a return inside an expression, an on unmet, a handler and a loop body.
    (
        "expr_return",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=early_return, effect=pay, decision=/defs/stepper/body/0/value}",
        ],
    ),
    (
        "er_unmet",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=early_return, effect=pay, decision=/defs/unmet_step/body/0/value}",
        ],
    ),
    (
        "er_handler",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=early_return, effect=pay, decision=/defs/handler_step/body/0/value}",
        ],
    ),
    (
        "er_loop",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=early_return, effect=pay, decision=/defs/loop_step/body/0}",
        ],
    ),
    // 1828: a contract's own model (ungrounded_verify and branch; waivable_criterion with waive by).
    (
        "own_model",
        &[
            "MDT-W0207 at /defs/Ready/accept/ready/by/static {}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Ready}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "own_model_w",
        &[
            "MDT-W0207 at /defs/ReadyW/accept/ready/by/static {}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=ReadyW, criterion=ready}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=ReadyW}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1829: a question in an argument len, quote or peek does not evaluate.
    (
        "len_arg",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "quote_arg",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "peek_arg",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/cases/1/then/body/0/value {}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1830: the trace through a switch pattern, a par binding, a map item and a handler's pattern.
    (
        "tr_pattern",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/cases/0/then {}",
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/pick/body/0}",
        ],
    ),
    ("tr_pattern_p", &[]),
    (
        "tr_par",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/pick/body/0}",
        ],
    ),
    ("tr_par_p", &[]),
    (
        "tr_map",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/over {}",
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/pick/body/0}",
        ],
    ),
    ("tr_map_p", &[]),
    (
        "tr_handler",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/pick_text/body/0}",
        ],
    ),
    ("tr_handler_p", &[]),
    // 1831: a handler reads the earlier, traced x.
    (
        "h_scope",
        &[
            "MDT-E0240 at /defs/Run/body/5/value {reason=branch, effect=pay, decision=/defs/pickv/body/0}",
        ],
    ),
    // 1833: a handler of PolicyDenied only; with a catch-all inner handler the escalate's own error still reaches the outer handler.
    (
        "pattern_edge",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // The escalate in the inner handler is a gate only when it ends
    // normally; its own failure goes to the outer handler and on to the
    // effect, so the plan's "passes" holds only without an outer handler
    // (pattern_edge_pn).
    (
        "pattern_edge_p",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("pattern_edge_pn", &[]),
    ("pattern_edge_n", &[]),
    // 1834: from the handler of a fail_fast map to the effect.
    (
        "map_ff",
        &[
            "MDT-E0240 at /defs/Run/body/3/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // Each item of a map is `Ok` or `Failed` by whether its body failed,
    // which what the body read decides: the list carries it, `peek`
    // included. In `map_outcome` the model's `m` decides which items of
    // `rs` are `Ok`, and the second map branches on that before a checked
    // delegate. In `map_outcome_peek` the length of `rs` is read with
    // `peek` though it is the list's: the rule refuses more than it needs.
    (
        "map_outcome",
        &[
            "MDT-E0240 at /defs/Run/body/2/value/body/0/value/cases/0/then/body/0/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/2/value/body/0/value}",
        ],
    ),
    (
        "map_outcome_peek",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/body/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/2/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // 1835: a bodiless delegate to an agent with write capabilities (the first critical effect by name); a read-only agent.
    (
        "deleg",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("deleg_read", &[]),
    // A `par` with no branch runs none and goes on (the parser and the
    // schema take it): what follows it is reached.
    (
        "par_empty",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // Under `supervise degrade(to: F)` the run hands the skill to `F` once
    // the first attempt fails: `Backup`'s bodiless skill with write
    // capabilities is checked although `Buyer`'s has a body, and what
    // `Guesser` gives is the model's although `Picker` returns a literal.
    // Without `degrade` only the skill with a body runs.
    (
        "deleg_degrade",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "deleg_degrade_value",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1}",
        ],
    ),
    ("deleg_body", &[]),
    // Which agent's value `r` is depends on whether `Picker` failed, which
    // what its body read decides.
    (
        "deleg_degrade_peek",
        &[
            "MDT-W0207 at /defs/Picker/skills/pick/body/0/value {}",
            "MDT-E0240 at /defs/Run/body/1/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // 1836: a program with E0210 gets no E0240.
    ("x_e0210", &["MDT-E0210 at /defs/Run/body/2/cond {}"]),
    // 1837: a verify with no on unmet and no handler ends the run.
    ("run_ending", &[]),
    // 1838: two decisions, one diagnostic for the smaller path.
    (
        "two",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 1799: ungrounded_verify through a function.
    (
        "ungrounded_fn",
        &["MDT-E0240 at /defs/check_firm/body/0/value {reason=ungrounded_verify, contract=Firm}"],
    ),
    // 1797, 1842 to 1845: what passes: by static false, a person's criterion alone, an independent verifier, no critical effect.
    ("sfalse", &[]),
    ("approve_only", &[]),
    ("tested_p", &[]),
    ("noeffect", &[]),
    // 1839, 1847: the shapes of Gate A and of the Bybit flows.
    ("gate_a", &[]),
    ("bybit", &[]),
    // 1840: an empty list of a model (Known limits, "Liste uzunluğu").
    (
        "empty_list",
        &["MDT-W0207 at /defs/Run/body/1/value/over {}"],
    ),
    // 1858: the budget handler, a member of a change set, a question in narrow or an escalate to no person, a return in a contract.
    (
        "budget_h",
        &[
            "MDT-E0240 at /defs/Run/on/0/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("budget_h_none", &[]),
    (
        "member",
        &[
            "MDT-E0240 at /defs/Run/body/4/value/members/app {reason=branch, effect=git.open_pr, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("member_p", &[]),
    // An irreversible member whose argument a person approved passes both
    // rules: the verification E0405 asks for (by human.approve, of the value
    // the person saw) is itself the gate G2 asks for between the decision and
    // the member.
    ("member_merge", &[]),
    (
        "narrow_q",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "esc_q",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    ("esc_q_p", &[]),
    (
        "odd_return",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=early_return, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "c_return",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=early_return, effect=pay, decision=/defs/gate_c/body/0/value/args/1/value}",
        ],
    ),
    // An error with no node of its own (`?` on an `Err`, here and in a
    // function) still reaches the handler of the statement it is in.
    (
        "fault_try",
        &[
            "MDT-E0240 at /defs/Run/body/3/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "fault_fn",
        &[
            "MDT-E0240 at /defs/Run/body/3/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A criterion that calls a verifier reserves budget, as `infer`,
    // `plan` and `delegate` do: the budget handler is reached from it.
    (
        "budget_verify",
        &[
            "MDT-E0240 at /defs/Run/on/0/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A declared effect asks the owner about a governance-class file it may
    // carry, though no one authorizes it: an `on unmet` that runs it asks a
    // person (the question count's place of kind `governance`).
    (
        "unmet_note",
        &["MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Small}"],
    ),
    // That question is an event, but no gate: a decision before it still
    // reaches the critical effect after it.
    (
        "note_no_gate",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // What `human.review` gives carries its items' trace: a branch on how
    // many there are is a model's decision.
    (
        "review_len",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/over {}",
            "MDT-E0240 at /defs/Run/body/4/then/0/value {reason=branch, effect=pay, decision=/defs/Run/body/4}",
        ],
    ),
    // The value of a loop whose `until` reads a model's output is traced.
    (
        "loop_value",
        &[
            "MDT-E0240 at /defs/Run/body/2/then/0/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    // A model branch whose arms hold no event is silent, though an
    // untraced `if` with an effect follows it at once.
    ("silent_then_if", &[]),
    // An item's error goes on to the next item: what the body runs before
    // a model branch is in its region (whose `return` names the reason).
    (
        "map_next_item",
        &[
            "MDT-E0240 at /defs/Run/body/1/value/body/0/value {reason=early_return, effect=pay, decision=/defs/Run/body/1/value/body/1/value}",
        ],
    ),
    // The same question in the handler a `Rejected` goes to.
    (
        "rejected_note",
        &["MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Small}"],
    ),
    // An `if` whose arm runs a declared effect is a decision.
    (
        "if_note",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    // A declared critical effect in an `on unmet` is a question (its
    // governance-class file) as well as an event.
    (
        "unmet_pay",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Small}",
            "MDT-E0240 at /defs/Run/body/1/value/on_unmet/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A connector's tool no person authorizes, and a batch commit step in a
    // map's body, ask no one: only the branch is reported.
    (
        "unmet_tool",
        &[
            "MDT-E0240 at /defs/Run/body/1/value/on_unmet/then {reason=branch, effect=ex.place, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "unmet_batch",
        &[
            "MDT-E0240 at /defs/Run/body/1/value/on_unmet/then/body/0/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // The end of a budget handler goes back only to the node it was entered
    // from: no way leads from a node in a model branch through the handler
    // to one before the branch, and on to an effect that ran before it.
    ("budget_before", &[]),
    // A node that reserves budget in one arm of a model branch reaches a
    // pausing handler (an event): a critical effect after the branch is
    // still reached with no gate.
    (
        "budget_after",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A workflow with no budget handler pauses when its budget runs out and
    // asks whether to go on: it is read as one whose handler holds a single
    // pause (an event, no gate). `budget_none` is `budget_after` without its
    // handler and gives what `budget_after` gives (the test below holds the
    // two the same).
    (
        "budget_none",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // With no handler, a node that reserves budget only before the decision
    // reaches the pause and comes back to itself alone: nothing.
    ("budget_none_before", &[]),
    // The walk follows what the run evaluates (`runtime/src/interp.ts`),
    // one row for each finding of the step's first outside reading.
    // 1: a function of the program named like a built-in is called, as the
    // run calls it: its question is no gate after its own decision.
    (
        "fn_named_len",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/len/body/0}",
        ],
    ),
    // 2: an argument the run does not evaluate (`len`'s second) neither
    // returns nor ends the walk.
    (
        "unread_argument",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 3: the run never evaluates a `supervise` strategy's arguments: a
    // question there is no gate.
    (
        "supervise_argument",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 4: a change set's key is evaluated before its members are prepared and
    // authorized: a decision in the key reaches the member.
    (
        "changeset_key",
        &[
            "MDT-E0240 at /defs/Run/body/3/value/members/app {reason=branch, effect=git.open_pr, decision=/defs/Run/body/3/value/idempotent_by}",
        ],
    ),
    // 5: criteria run static first, then by name, and one a person answers
    // only when every one before it was met: `z` fails first and `a`'s
    // question is not asked.
    (
        "criteria_order",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    // The gate is where a person's answer is taken: the parts of a criterion
    // run in their order, each whether or not one before it was met, so a
    // model's branch (`b or …`) or review after the approval decides after
    // the person, and the "met" of the `verify` is no gate. With the
    // approval last it is.
    (
        "criteria_approve_first",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/C/accept/a/by/all/1/static}",
        ],
    ),
    ("criteria_approve_last", &[]),
    (
        "criteria_approve_review",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=branch, effect=pay, decision=/defs/Run/body/0/value}",
        ],
    ),
    ("criteria_review_approve", &[]),
    // 6: a union whose variant holds `Inferred<…>` is traced.
    (
        "union_payload",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=branch, effect=pay, decision=/defs/Run/body/0/value}",
        ],
    ),
    // 7: a function's value is `peek`ed when a `return` depends on a
    // `peek`ed condition, through its last expression too.
    (
        "peek_return",
        &[
            "MDT-W0207 at /defs/Run/body/0/value/args/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/0/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // 8: forty nested `loop until f(b)` are walked once each (each `until`
    // read ahead doubled the work: seven seconds at 22 levels, a minute at
    // 25).
    ("until_nested", &[]),
    // 9: an `until` with no model's output renames no other decision.
    (
        "loop_decision",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // 10: a bare `human.approve` is an event, never a gate.
    (
        "bare_approve",
        &[
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // The audit against the run. A record's fields are evaluated in the
    // order of their names (the question in `a` comes before the decision
    // in `b`), and a prompt's `quote` calls no function of the program of
    // that name: both held before, and these rows keep them now that a
    // function of the program is called before a built-in. An `invariant` a
    // person answers is a question (an `on unmet` that asks).
    (
        "record_order",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=branch, effect=pay, decision=/defs/pick/body/1/value}",
        ],
    ),
    ("record_order_p", &[]),
    (
        "prompt_quote",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A question in an argument of `quote` in a prompt, or of a criterion's
    // `human.approve` (an `invariant` alone, or after an `accept`), is
    // asked, and is no gate: those are arguments of a built-in.
    (
        "prompt_quote_ask",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "approve_arg_ask",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "approve_arg_ask_accept",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "invariant_ask",
        &[
            "MDT-W0207 at /defs/Ready/accept/ready/by/static {}",
            "MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Ready}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // The arguments of a `narrow` in a `map`'s or `delegate`'s `with caps` are
    // evaluated by the run when one is not a text literal (`capsAt`): a
    // decision made there reaches the effects after it. As an expression,
    // `narrow` is not evaluated and its arguments decide nothing.
    (
        "narrow_map",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value/caps/0/args/0/value}",
        ],
    ),
    (
        "narrow_map_fn",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/which/body/0}",
        ],
    ),
    (
        "narrow_ret",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "narrow_delegate",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value/caps/0/args/0/value}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value/caps/0/args/0/value}",
        ],
    ),
    ("narrow_text", &[]),
    // Forty `quote` parts in a prompt: the fronts of the walk are sets, so the
    // work is linear (it doubled at each part).
    ("quote_parts", &[]),
    // A `verify` in an argument the run does not evaluate is still read for
    // `ungrounded_verify`.
    (
        "unread_verify",
        &[
            "MDT-W0207 at /defs/Ready/accept/ready/by/static {}",
            "MDT-E0240 at /defs/Run/body/1/value/args/1/value {reason=ungrounded_verify, contract=Ready}",
        ],
    ),
    // The arguments of a `with caps` narrow are evaluated only when its base
    // comes out as exactly one capability: a `return` in them may be skipped,
    // and a question in what the run reads as written is no gate.
    (
        "caps_var_base",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value}",
            "MDT-E0240 at /defs/Run/body/5/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "caps_fn_base",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value}",
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "caps_fn",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value}",
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "caps_switch",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=git.close_pr, decision=/defs/Run/body/1/value}",
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // `<expr>.narrow(…)` as an expression, whatever `<expr>` is, evaluates
    // nothing: a question in it is no gate.
    (
        "narrow_chain",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "narrow_fn_base",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A connector's tool named `narrow` is a tool call, as the run resolves
    // it before `narrow`: its value carries what its argument carries.
    (
        "tool_narrow",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value/of {}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    // What is reported of a place is reported where the run does not
    // evaluate it too: a criterion a person may waive, a peeked argument.
    (
        "unread_waivable",
        &[
            "MDT-W0207 at /defs/Ready/accept/ready/by/static {}",
            "MDT-E0240 at /defs/Run/body/1/value/args/1/value {reason=waivable_criterion, contract=Ready, criterion=ready}",
            "MDT-E0240 at /defs/Run/body/1/value/args/1/value {reason=ungrounded_verify, contract=Ready}",
        ],
    ),
    (
        "unread_peek",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/args/1/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/1/value/args/1/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // A parameter read in the right operand of `or` alone is not read for
    // sure: the criterion is constant, and no independent one.
    (
        "param_or",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    // A parameter read after a `return` that some way takes, in a `map`'s body
    // that may run for no item, or in a handler alone, is not read on every
    // way: the criterion is no independent one, for `waivable_criterion` and
    // for `ungrounded_verify`.
    (
        "param_return",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    // A `return` in the `require` of a contract `D` judged inside `early`
    // ends `early`: its value reads a parameter of `Small` only through
    // what `D` is given (`D(true)` none, `D(c)` the change).
    (
        "param_return_contract",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    ("param_return_contract_arg", &[]),
    (
        "param_return_unmet",
        &["MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Ready}"],
    ),
    (
        "param_map",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    (
        "param_map_unmet",
        &["MDT-E0240 at /defs/Run/body/1/value {reason=ungrounded_verify, contract=Ready}"],
    ),
    (
        "param_handler",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    // A verifier that is no call gets no argument (`interp.ts` `criterion`):
    // the question in `D(ask_then_true())` is never asked, and clears nothing.
    (
        "verifier_verify",
        &[
            "MDT-E0240 at /defs/Run/body/4/value {reason=branch, effect=pay, decision=/defs/Run/body/2/value}",
        ],
    ),
    // Each verifier part reserves budget when the run comes to it, before the
    // parts after it: the budget handler that pays is reached at the review,
    // before the question of the static part after it.
    (
        "budget_verify_part",
        &[
            "MDT-E0240 at /defs/Run/on/0/then {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // Whether the run enters a verify's `on unmet`, or the `on error` its
    // `Rejected` fails into, depends on what the verify reads: a `return`
    // there carries its `peek`, whatever the handler branches on.
    (
        "peek_return_unmet",
        &[
            "MDT-W0207 at /defs/Run/body/0/value/args/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/0/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // So does a value that leaves such a place: the value `on unmet` gives
    // when it ends, a name a handled `par` binds (its branch's value or the
    // one before it), and what a handler of a `delegate` gives when the
    // skill's body read the value.
    (
        "peek_unmet_value",
        &[
            "MDT-W0207 at /defs/Run/body/0/value/args/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/0/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    (
        "peek_par_handled",
        &[
            "MDT-W0207 at /defs/Run/body/0/value/args/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/0/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    (
        "peek_skill_handled",
        &[
            "MDT-W0207 at /defs/Picker/skills/pick/body/0/value {}",
            "MDT-E0240 at /defs/Run/body/2/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    (
        "peek_return_error",
        &[
            "MDT-W0207 at /defs/Run/body/0/value/args/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/0/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // In `ensures`, `result` is the workflow's result, whatever its
    // parameters are named: one named `result` is hidden, and a literal
    // result reads no model.
    (
        "ensures_result_param",
        &[
            "MDT-W0207 at /defs/Run/body/0/value {}",
            "MDT-E0240 at /defs/checked/body/0/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    (
        "ensures_peek",
        &[
            "MDT-W0207 at /defs/Run/body/0/value {}",
            "MDT-E0240 at /defs/checked/body/0/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    ("ensures_literal", &[]),
    // Two more programs the rule refuses that the run could not be misled
    // by (docs/KNOWN-LIMITS.md): a criterion that reads its parameter on
    // every way, through a function that returns a literal on one, is
    // constant for the rule; and a `return` in an `on unmet` the run never
    // enters (the criterion is `static true`) carries the `peek` the
    // `verify` reads.
    (
        "over_return_unread",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=waivable_criterion, contract=Limited, criterion=small}",
        ],
    ),
    (
        "over_never_unmet",
        &[
            "MDT-W0207 at /defs/Run/body/0/value/args/0/value/args/0/value {}",
            "MDT-E0240 at /defs/Run/body/0/value/args/0/value {reason=peeked_argument, effect=pay}",
        ],
    ),
    // A function (or a nested contract) met twice, first inside a model's
    // branch: the second place is not shared with the first, so the
    // decision's region holds both and the critical effect is refused
    // (`h` verifies, `g` calls it twice, the criterion reads `g`).
    (
        "reuse_or",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/g/body/0/value}",
        ],
    ),
    (
        "reuse_if",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/g/body/0}",
        ],
    ),
    (
        "reuse_if_other",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/g/body/0}",
        ],
    ),
    (
        "reuse_arms",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/g/body/0}",
        ],
    ),
    (
        "reuse_and",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/g/body/0/value}",
        ],
    ),
    (
        "reuse_traced",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/g/body/0/value}",
        ],
    ),
    (
        "reuse_nested",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/C1/accept/c1/by/static}",
        ],
    ),
    // The bound of the gate check (spec/assurance.md "The bound"): a chain
    // of contracts each of which verifies the one below twice, the known
    // limit's, unfolds each contract once for each way to reach it. At 30
    // levels the walk passes the limit and stops: the workflow is one E0105
    // and nothing else of G2, the decision's E0240 included.
    ("chain_over", &[CHAIN_OVER]),
    // At six levels it stays under the limit and gives what it gives with
    // no bound: the decision reaches the effect past the merge.
    (
        "chain_under",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    // A caught verify a review judges: its handler runs when the model says so (branch); a question whatever it gave passes.
    (
        "caught_review",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/2}",
        ],
    ),
    ("caught_review_asked", &[]),
    // A key a model gives through `peek` (peeked_argument); one made from a verified value passes.
    (
        "key_peek",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/idempotent_by/parts/1/expr {}",
            "MDT-E0240 at /defs/Run/body/1/value/idempotent_by {reason=peeked_argument, effect=pay}",
        ],
    ),
    ("key_verified", &[]),
];

/// The one diagnostic of a workflow `Run` whose gate check passes
/// [`GATE_STEPS`]: no fact of it says how far past.
const CHAIN_OVER: &str = "MDT-E0105 at /defs/Run {limit=Number(500000.0)}";

/// Whether `d`, as [`shown`], is the E0105 of the gate check's bound, which
/// 0.7 never gives.
fn gate_bound(d: &str) -> bool {
    d == CHAIN_OVER
}

#[test]
fn each_program_gets_what_its_row_names() {
    let mut wrong = Vec::new();
    for (name, want) in ROWS {
        let got = found(&program(name));
        if got != *want {
            wrong.push(format!("{name}: {got:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_file_has_a_row() {
    let mut on_disk: Vec<String> = files(DIR)
        .unwrap()
        .into_iter()
        .filter(|f| f != "prelude.mdt")
        .collect();
    on_disk.sort();
    let mut rows: Vec<String> = ROWS.iter().map(|(n, _)| format!("{n}.mdt")).collect();
    rows.sort();
    assert_eq!(on_disk, rows);
}

/// Language 0.7 has no G2: the same programs, relabelled 0.7, get no E0240
/// and no E0105 of its bound, and what else 0.8 gives them is what 0.7
/// gives; a row with no other diagnostic (each graph case of the step plan's
/// checklist among them) is clean as 0.7.
#[test]
fn no_program_gets_e0240_as_0_7() {
    let mut wrong = Vec::new();
    for (name, want) in ROWS {
        let text = program(name).replacen("mandate @ 0.8", "mandate @ 0.7", 1);
        let got = found(&text);
        let rest: Vec<String> = want
            .iter()
            .filter(|d| !d.starts_with("MDT-E0240") && !gate_bound(d))
            .map(|d| (*d).to_owned())
            .collect();
        if got != rest {
            wrong.push(format!("{name}: {got:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The chain of [`ROWS`]' `chain_over`, `levels` deep, with one capability
/// for a prelude (so that 60 levels stay within 64 definitions), built by
/// repetition.
fn chain(levels: usize, header: &str) -> String {
    let mut text = format!(
        "{header}\n\nmodule example.chain @ 0.1\n\nuse std.{{git}}\n\ncapability PR = git.pr(\"example/app\")\n\n"
    );
    text.push_str("contract C0(b: Bool) {\n  accept ok \"ok\" by static b\n}\n\n");
    for k in 1..=levels {
        let below = k.saturating_sub(1);
        text.push_str(&format!(
            "contract C{k}(b: Bool) {{\n  require verify b against C{below}(b)\n  accept ok \"ok\" by static verify b against C{below}(b)\n}}\n\n"
        ));
    }
    text.push_str(&format!(
        "workflow Run(flag: Bool) -> Bool\n  caps   PR\n  budget {{ time: 1h }}\n{{\n  let v = verify flag against C{levels}(flag)\n  true\n}}\n"
    ));
    text
}

/// The program of the review of the bound whose work the walk did not
/// count: the chain of [`chain`] at 11 levels, whose `C0` reads a list of
/// `items` items in its `require`, each walked again at each of the 2048
/// times `C0` is unfolded (18 s at 20000 items before each expression took
/// a step).
fn list_chain(items: usize) -> String {
    let list = vec!["b"; items].join(", ");
    chain(11, "mandate @ 0.8").replacen(
        "accept ok \"ok\" by static b\n",
        &format!("require len([{list}]) >= 0\n  accept ok \"ok\" by static b\n"),
        1,
    )
}

/// The other program of that review: a budget handler that calls a function
/// with `returns` `return`s, in a workflow with as many nodes that reserve
/// budget, so that each end of the handler has an edge back to each of them
/// (14 s at 2000 before each edge took a step).
fn handler_program(returns: usize) -> String {
    let ifs = "  if b {\n    return true\n  }\n".repeat(returns);
    let infers = vec!["infer Bool from \"x\""; returns].join(", ");
    format!(
        "mandate @ 0.8\n\nmodule example.handler @ 0.1\n\nuse std.{{git, model}}\n\ncapability PR = git.pr(\"example/app\")\ncapability M = model.infer(tier: standard)\n\nfn g(b: Bool) -> Bool {{\n{ifs}  false\n}}\n\ncontract C0(b: Bool) {{\n  accept ok \"ok\" by static len([{infers}, true]) >= 0\n}}\n\non budget_exceeded in Run => g(true)\n\nworkflow Run(flag: Bool) -> Bool\n  caps   PR, M\n  budget {{ time: 1h }}\n{{\n  let v = verify flag against C0(flag)\n  true\n}}\n"
    )
}

/// The errors of `text`.
fn errors(text: &str) -> Vec<String> {
    check(text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| d.code.starts_with("MDT-E"))
        .map(shown)
        .collect()
}

/// The walk stops at the limit: a chain of 30 levels and one of 60, whose
/// unfolding would double 30 times more, each end at once with one E0105
/// (the known limit took 18 s at 20 levels before the bound). The time
/// allowed is far above what either takes, so that a loaded machine does not
/// fail it, and far below what an unfolding to its end would take. As 0.7
/// the same programs get no error. This chain, whose workflow does nothing
/// but verify, passes the limit at 13 levels (docs/KNOWN-LIMITS.md): 12
/// still check.
#[test]
fn a_chain_past_the_limit_stops_at_once() {
    assert_eq!(errors(&chain(12, "mandate @ 0.8")), Vec::<String>::new());
    assert_eq!(errors(&chain(13, "mandate @ 0.8")), [CHAIN_OVER]);
    assert!(
        CHAIN_OVER.contains(&format!("limit=Number({GATE_STEPS}.0)")),
        "{CHAIN_OVER}"
    );
    for levels in [30, 60] {
        let start = Instant::now();
        let got = errors(&chain(levels, "mandate @ 0.8"));
        let took = start.elapsed();
        assert_eq!(got, [CHAIN_OVER], "{levels} levels");
        assert!(took < Duration::from_secs(10), "{levels} levels: {took:?}");
        println!("{levels} levels: {took:?}");
        assert_eq!(
            errors(&chain(levels, "mandate @ 0.7")),
            Vec::<String>::new(),
            "{levels} levels as 0.7"
        );
    }
}

/// The two programs of the review whose work the walk did not count stop at
/// the limit too: each expression the walk enters, and each edge it adds,
/// takes a step. Each took over 10 s before; the time allowed is far above
/// what either takes now.
#[test]
fn work_the_walk_repeats_is_counted() {
    for (name, text) in [
        ("list", list_chain(20_000)),
        ("handler", handler_program(2000)),
    ] {
        let start = Instant::now();
        let got = errors(&text);
        let took = start.elapsed();
        assert_eq!(got, [CHAIN_OVER], "{name}");
        assert!(took < Duration::from_secs(10), "{name}: {took:?}");
        println!("{name}: {took:?}");
    }
    // Under the limit the handler program checks as before.
    assert_eq!(errors(&handler_program(10)), Vec::<String>::new());
}

/// No budget handler is read as a handler that holds a single `pause`: each
/// program with a workflow `Run` and no budget handler gets the same with
/// `on budget_exceeded in Run => pause` (`budget_none` is such a program).
#[test]
fn no_budget_handler_is_a_pausing_one() {
    let mut n = 0;
    for (name, _) in ROWS {
        let text = program(name);
        if text.contains("on budget_exceeded") || !text.contains("workflow Run(") {
            continue;
        }
        let paused = text.replacen(
            "workflow Run(",
            "on budget_exceeded in Run => pause\n\nworkflow Run(",
            1,
        );
        assert_eq!(found(&paused), found(&text), "{name}");
        n += 1;
    }
    assert!(n > 1, "{n} programs");
}

/// Programs written as IR, which `mandate check x.json` reads by the same
/// [`check`]: a form the source never writes is anywhere the schema allows
/// it. Two are `union_payload` with its union `U` written inline where the
/// source names it, in the workflow's parameter (`union_param`) or in a
/// record's field (`union_field`), and `U` not defined: the parameter holds
/// a model's output, and the branch on it decides. `par_empty` is `merge`
/// with `{"op":"par","branches":{}}` before the effect, which the run runs
/// past. `fn_dotted` defines a function `shop.narrow` beside the connector
/// `shop`: the run never calls a function by a name with a `.` (`interp.ts`
/// `call`), so `shop.narrow(peek(d).branch)` is the connector's tool, which
/// reads the peeked value, and the waivable `Small` it is verified against
/// is no gate.
const IR_ROWS: &[(&str, &[&str])] = &[
    (
        "fn_dotted",
        &[
            "MDT-W0207 at /defs/Run/body/1/value/args/0/value/of {}",
            "MDT-E0240 at /defs/Run/body/2/value {reason=waivable_criterion, contract=Small, criterion=small}",
        ],
    ),
    (
        "par_empty",
        &[
            "MDT-E0240 at /defs/Run/body/3/value {reason=branch, effect=pay, decision=/defs/Run/body/1/value}",
        ],
    ),
    (
        "union_param",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=branch, effect=pay, decision=/defs/Run/body/0/value}",
        ],
    ),
    (
        "union_field",
        &[
            "MDT-E0240 at /defs/Run/body/1/value {reason=branch, effect=pay, decision=/defs/Run/body/0/value}",
        ],
    ),
];

const IR_DIR: &str = "crates/mandate-check/tests/gates_ir";

/// The diagnostics of the IR `text` but W0232, W0310 and W0601.
fn found_ir(text: &str) -> Vec<String> {
    check(text, SourceKind::Json, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| !["MDT-W0232", "MDT-W0310", "MDT-W0601"].contains(&d.code.as_str()))
        .map(shown)
        .collect()
}

#[test]
fn each_ir_program_gets_what_its_row_names() {
    let mut on_disk = files(IR_DIR).unwrap();
    on_disk.sort();
    let mut rows: Vec<String> = IR_ROWS.iter().map(|(n, _)| format!("{n}.json")).collect();
    rows.sort();
    assert_eq!(on_disk, rows);
    for (name, want) in IR_ROWS {
        let text = read_text(&format!("{IR_DIR}/{name}.json")).unwrap();
        assert_eq!(found_ir(&text), *want, "{name}");
        // As 0.7 the same IR gets no E0240.
        let old = text.replacen("\"mandate/0.8\"", "\"mandate/0.7\"", 1);
        assert_ne!(old, text, "{name}");
        assert!(
            found_ir(&old).iter().all(|d| !d.starts_with("MDT-E0240")),
            "{name}"
        );
    }
}
