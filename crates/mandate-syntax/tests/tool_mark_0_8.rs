//! The tool member `irreversible` is read only in a program of 0.8 or later
//! (spec/assurance.md "A connector's irreversible write tool"). In a program
//! of 0.6 or 0.7 the word where a tool's member stands is the E0101 it was in
//! the release 1.0.0, whole: code, severity, message, span and nothing more.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, missing_docs)]

use mandate_ir::stringify;
use mandate_syntax::parse_mdt;

/// A program of `version` whose tool `place_order` is marked `irreversible`
/// on line 14.
fn marked(version: &str) -> String {
    format!(
        "mandate @ {version}

module m @ 0.1

type Order = {{ sku: Text }}

/// A shop.
connector shop = mcp(\"https://shop.example.com/mcp\")
  version \"1.0\"
  class   internal
{{
  tool place_order(order: Order, key: Text) -> Receipt<Text>
    critical
    irreversible
    idempotency key key
    retry_class idempotent
}}
"
    )
}

/// The one diagnostic of the release 1.0.0 for the mark in an older program.
const E0101: &str = r#"{"code":"MDT-E0101","severity":"error","message":"Expected tool or '}' in connector body but found 'irreversible'.","at":{"span":[14,5,14,17]},"docs":"mandate explain MDT-E0101"}"#;

/// The diagnostics of `version`'s program, each as its JSON.
fn diagnostics(version: &str) -> Vec<String> {
    let r = parse_mdt(&marked(version));
    assert!(r.program.is_none(), "{version}");
    r.diagnostics
        .iter()
        .map(|d| stringify(&d.to_js()).unwrap())
        .collect()
}

#[test]
fn tool_clause_of_0_6_keeps_e0101() {
    assert_eq!(diagnostics("0.6"), [E0101]);
}

#[test]
fn tool_clause_of_0_7_keeps_e0101() {
    assert_eq!(diagnostics("0.7"), [E0101]);
}

#[test]
fn tool_clause_of_0_8_is_the_mark() {
    let r = parse_mdt(&marked("0.8"));
    assert!(r.diagnostics.is_empty(), "{:?}", r.diagnostics);
    assert!(r.program.is_some());
}
