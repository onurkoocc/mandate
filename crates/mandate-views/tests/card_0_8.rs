//! The card of a program of 0.8 (rule G3, spec/assurance.md "Card"): a batch
//! commit step's key holds across runs of 0.8, and a card whose table of
//! connector tools has a write says, after the table, what a write's key
//! holds across runs. The invoice flow of 0.7, relabelled 0.8 with one
//! criterion `by static false` (rule G2 refuses the one of 0.7 there), keeps
//! the sentences of its 0.7 card byte for byte (`card_0_7.rs`), and the
//! card's JSON gains no member.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    missing_docs
)]

use mandate_check::library::LibrarySource;
use mandate_check::{CheckOptions, Modules};
use mandate_ir::{Value, stringify};
use mandate_syntax::{SourceKind, load};
use mandate_testkit::{library_files, read_json, read_text};
use mandate_views::{Block, Doc, card_doc_given, card_given, to_html, to_markdown};

const INVOICES: &str = "fixtures/attention/invoices.mdt";
const INVOICES_LOCK: &str = "fixtures/attention/invoices.lock.json";

const ACROSS_RUNS: &str = "Each write called with an idempotency key is idempotent by that key across runs of 0.8 of the same tenant and control plane that call the same tool on the same server with the same credential: a later run reuses the first result when its arguments are the same, and otherwise stops or fails. A run of 0.7 or earlier does not see these keys, and the members of a change set keep their key within their run.";

const TOOLS: &str = "Connector tools the workflow and its agents may call:";

fn source() -> LibrarySource {
    let (manifest, files) = library_files("fixtures/library/acme.connectors").unwrap();
    LibrarySource { manifest, files }
}

fn library_modules() -> Modules {
    mandate_check::library::load_library(&source(), false, "acme")
        .unwrap()
        .modules
}

/// The invoice flow in `language`: the fixture of 0.7, its header rewritten.
fn invoices(language: &str) -> Value {
    let text = read_text(INVOICES).unwrap();
    assert!(text.starts_with("mandate @ 0.7\n"));
    let mut text = text.replacen("mandate @ 0.7", &format!("mandate @ {language}"), 1);
    if language != "0.7" {
        // 0.8 refuses a criterion a person may waive that compares a model's
        // output (rule G2, `MDT-E0240` waivable_criterion); one that holds
        // no model's output (`by static false`, every item goes to the
        // reviewer) it accepts. The flow, its tools and its commit step are
        // the same.
        let compared = "by static near(inv.total_cents, m.order.total_cents, 2)";
        assert!(text.contains(compared));
        text = text.replacen(compared, "by static false", 1);
    }
    load(&text, SourceKind::Mdt).program.unwrap()
}

/// The card of the invoice flow in `language`: its document and its JSON.
fn invoices_card(language: &str) -> (Doc, String) {
    let (p, m, libs) = (invoices(language), library_modules(), [source()]);
    let lock: Value = read_json(INVOICES_LOCK).unwrap();
    let given = CheckOptions {
        lock: Some(&lock),
        modules: Some(&m),
        libraries: Some(&libs),
        ..CheckOptions::default()
    };
    let doc = card_doc_given(&p, "MatchInvoices", Some(&lock), Some(&m), &given)
        .unwrap()
        .unwrap();
    let js = card_given(&p, "MatchInvoices", Some(&lock), Some(&m), &given)
        .unwrap()
        .unwrap()
        .to_js();
    (doc, stringify(&js).unwrap())
}

/// The block after the table of connector tools, if any, past the note on what
/// the classes of the table rest on that a card of 0.8 has right after it
/// (rule G1).
fn after_tools(doc: &Doc) -> Option<&Block> {
    let at = doc
        .blocks
        .iter()
        .position(|b| matches!(b, Block::P(p) if p == TOOLS))
        .expect("a table of connector tools");
    assert!(matches!(doc.blocks.get(at + 1), Some(Block::Table { .. })));
    match doc.blocks.get(at + 2) {
        Some(Block::Note(n)) if n.starts_with("The classes in this table are declared") => {
            doc.blocks.get(at + 3)
        }
        other => other,
    }
}

const COMMIT: &str = "Each accepted item is posted as its own action by erp.post_draft_invoice (a critical write tool, retry class reconcilable), authorized by policy, idempotent by invoice_no";

#[test]
fn the_commit_sentence_of_a_card_of_0_8_says_the_key_holds_across_runs_of_0_8() {
    let (doc, json) = invoices_card("0.8");
    let want = format!("{COMMIT} across runs of 0.8. Nobody is asked about one item.");
    assert!(
        doc.blocks
            .iter()
            .any(|b| matches!(b, Block::P(p) if *p == want)),
        "{:?}",
        doc.blocks
    );
    assert!(json.contains(&want), "the card's commits[].text");
    assert!(to_html(&doc).contains(&want));
    // Markdown escapes the `_` of the key.
    assert!(
        to_markdown(&doc).contains(
            &want
                .replace("invoice_no", "invoice\\_no")
                .replace("post_draft_invoice", "post\\_draft\\_invoice")
        )
    );
    assert!(!json.contains("within this run"));
}

#[test]
fn a_card_of_0_8_with_a_write_tool_says_after_its_tool_table_what_a_key_holds_across_runs() {
    let (doc, json) = invoices_card("0.8");
    assert_eq!(after_tools(&doc), Some(&Block::P(ACROSS_RUNS.to_owned())));
    assert!(to_html(&doc).contains(&format!("<p>{ACROSS_RUNS}</p>")));
    assert!(to_markdown(&doc).contains(ACROSS_RUNS));
    // The paragraph is the card's text only: the JSON has no member for it.
    assert!(!json.contains("across runs of 0.8 of the same tenant"));
}

#[test]
fn the_same_flow_as_0_7_keeps_its_sentences() {
    let (doc, json) = invoices_card("0.7");
    let want = format!("{COMMIT} within this run. Nobody is asked about one item.");
    assert!(json.contains(&want));
    assert_ne!(after_tools(&doc), Some(&Block::P(ACROSS_RUNS.to_owned())));
    assert!(!to_markdown(&doc).contains("across runs"));
}

/// A program of 0.8 whose connector has only a read tool.
const READS: &str = r#"mandate @ 0.8

module test.reads @ 0.1

use std.{tool}

/// A draft found.
type Found = { draft_id: Text }

/// The ERP, read only.
connector erp = mcp("https://erp.example/mcp")
  version "1"
  class   internal
{
  tool find_draft(key: Text) -> Untrusted<Option<Found>>
    read_only
}

capability ErpFind = tool.call(erp, find_draft)

/// Says yes.
workflow Yes(key: Text) -> Bool
  caps   ErpFind
  budget { time: 10m }
{
  true
}
"#;

#[test]
fn a_card_of_0_8_without_a_write_tool_has_no_paragraph_after_its_tool_table() {
    let p = load(READS, SourceKind::Mdt).program.unwrap();
    let doc = card_doc_given(&p, "Yes", None, None, &CheckOptions::default())
        .unwrap()
        .unwrap();
    assert_ne!(after_tools(&doc), Some(&Block::P(ACROSS_RUNS.to_owned())));
    assert!(!to_markdown(&doc).contains("across runs"));
}
