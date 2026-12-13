//! The scope of an `on error` handler in language 0.8 (spec/assurance.md
//! "`on error` in 0.8") where a conformance case cannot say it: the same
//! program as 0.8 and as 0.7, side by side. A case of 0.8 holds the 0.8 side
//! of three of them (`E0405d`, `E0405e`, `E0120h`); the 0.7 side, which
//! checks, and the programs that give the same in both versions are here. No
//! TypeScript reads 0.8, so every expectation is written by hand.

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
