//! A connector's write tool marked `irreversible` in the views of language
//! 0.8 (spec/assurance.md "A connector's irreversible write tool"): the
//! authority view, the program's document, the diff and the card, beside the
//! same program as 0.7. No TypeScript reads 0.8, so every expectation is
//! written by hand.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use mandate_ir::{Value, stringify};
use mandate_syntax::{SourceKind, load};
use mandate_views::{
    Block, Doc, authority, card, card_doc, diff_doc, md_escape, program_doc, to_html, to_markdown,
};

/// The note the card of 0.8 gives after its table of connector tools.
const NOTE: &str = "The classes in this table are declared by the program, not proven by the server: Mandate does not check that a read-only tool changes nothing or that a server drops a repeated write with the same idempotency key, and a non_retryable write can end with its outcome unknown.";

/// A shop of `version` whose `place_order` is marked when `marked`, with the
/// declared irreversible effect `ship` and `git.merge`, each given the order
/// the owner saw.
fn shop(version: &str, marked: bool) -> String {
    let mark = if marked { "    irreversible\n" } else { "" };
    format!(
        "mandate @ {version}

module example.assurance.shop @ 0.1

use std.{{git, human, tool}}

role owner \"Owner\"

type Order = {{ sku: Text, quantity: Int }}

capability Pr = git.pr(\"example/app\")
capability Place = tool.call(shop, place_order)

/// A shop that takes orders.
connector shop = mcp(\"https://shop.example.com/mcp\")
  version \"1.0\"
  class   internal
{{
  tool find_order(key: Text) -> Untrusted<Option<Text>>
    read_only

  tool place_order(order: Verified<Order, Approved>, key: Text) -> Receipt<Text>
    critical
{mark}    idempotency key key
    retry_class reconcilable
    reconcile by find_order
}}

effect ship(o: Verified<Order>) -> Receipt<Text>
  requires caps git.pr(\"example/app\")
  critical
  irreversible
  idempotency required

/// An order the owner approves.
contract Approved(o: Order) {{
  accept approved \"The owner approves the order\" by human.approve(role: owner)
}}

/// Places, ships and merges an order once the owner approves it.
workflow Placing(o: Order) -> Bool
  caps   Pr, Place
  budget {{ steps: 8 }}
{{
  let approved = verify o against Approved(o)
  let placed = effect shop.place_order(approved) idempotent_by o.sku
  let shipped = effect ship(approved) idempotent_by o.sku
  let merged = effect git.merge(approved) idempotent_by o.sku
  true
}}
"
    )
}

fn program(text: &str) -> Value {
    let l = load(text, SourceKind::Mdt);
    assert!(
        l.diagnostics
            .iter()
            .all(|d| d.severity != mandate_ir::Severity::Error),
        "{:?}",
        l.diagnostics
    );
    l.program.unwrap()
}

fn authority_text(p: &Value) -> String {
    stringify(&authority(p).to_js()).unwrap()
}

fn effects(by_default: bool, marked: bool) -> [String; 3] {
    let person = if by_default {
        "irreversible; a person authorizes by default"
    } else {
        "irreversible; a person authorizes"
    };
    let tool = if marked {
        person
    } else {
        "critical; policy authorizes"
    };
    [
        format!("git.merge ({person})"),
        format!("ship ({person})"),
        format!("shop.place_order ({tool})"),
    ]
}

#[test]
fn the_authority_view_shows_the_mark_and_whom_the_default_asks() {
    let marked = authority_text(&program(&shop("0.8", true)));
    assert!(
        marked.contains("\"shop.place_order (write, critical, irreversible, retry reconcilable)\""),
        "{marked}"
    );
    for e in effects(true, true) {
        assert!(marked.contains(&format!("\"{e}\"")), "{e}: {marked}");
    }
    let unmarked = authority_text(&program(&shop("0.8", false)));
    assert!(
        unmarked.contains("\"shop.place_order (write, critical, retry reconcilable)\""),
        "{unmarked}"
    );
    for e in effects(true, false) {
        assert!(unmarked.contains(&format!("\"{e}\"")), "{e}: {unmarked}");
    }
    // 0.7 keeps its words.
    let older = authority_text(&program(&shop("0.7", false)));
    for e in effects(false, false) {
        assert!(older.contains(&format!("\"{e}\"")), "{e}: {older}");
    }
    assert!(!older.contains("by default"), "{older}");
}

#[test]
fn the_program_document_says_the_same() {
    let marked = to_markdown(&program_doc(&program(&shop("0.8", true)), None, None));
    for e in effects(true, true) {
        assert!(marked.contains(&md_escape(&e)), "{e}: {marked}");
    }
    let older = to_markdown(&program_doc(&program(&shop("0.7", false)), None, None));
    for e in effects(false, false) {
        assert!(older.contains(&md_escape(&e)), "{e}: {older}");
    }
    assert!(!older.contains("by default"), "{older}");
}

fn diff_text(before: &str, after: &str) -> String {
    to_markdown(&diff_doc(&program(before), &program(after), None))
}

#[test]
fn the_diff_says_when_a_tool_became_irreversible_and_each_side_in_its_words() {
    let (marked, unmarked) = (shop("0.8", true), shop("0.8", false));
    let same = diff_text(&marked, &marked);
    let line = same
        .lines()
        .find(|l| l.contains("external effects unchanged"))
        .unwrap_or_else(|| panic!("{same}"));
    for e in effects(true, true) {
        assert!(line.contains(&md_escape(&e)), "{e}: {line}");
    }
    let added = diff_text(&unmarked, &marked);
    assert!(
        added.contains("~ connector shop.place_order became irreversible"),
        "{added}"
    );
    let taken = diff_text(&marked, &unmarked);
    assert!(
        taken.contains("~ connector shop.place_order is no longer irreversible"),
        "{taken}"
    );
    // A program of 0.7 and the same program moved to 0.8: the words of the
    // irreversible effects differ, so no line says they are unchanged.
    let moved = diff_text(&shop("0.7", false), &unmarked);
    assert!(!moved.contains("external effects unchanged"), "{moved}");
    let older = diff_text(&shop("0.7", false), &shop("0.7", false));
    assert!(older.contains("external effects unchanged"), "{older}");
}

fn card_of(text: &str) -> Doc {
    card_doc(&program(text), "Placing", None, None).unwrap()
}

/// The block after the table of connector tools.
fn after_tool_table(doc: &Doc) -> Option<&Block> {
    let tools = |b: &&Block| matches!(b, Block::Table { head, .. } if head.first().map(String::as_str) == Some("Connector"));
    doc.blocks.iter().skip_while(|b| !tools(b)).nth(1)
}

#[test]
fn the_card_shows_the_mark_and_notes_what_the_classes_rest_on_from_0_8() {
    let doc = card_of(&shop("0.8", true));
    let md = to_markdown(&doc);
    assert!(
        md.contains(&md_escape(
            "place_order (critical, irreversible, retry reconcilable; held by workflow Placing)"
        )),
        "{md}"
    );
    assert!(
        matches!(after_tool_table(&doc), Some(Block::Note(n)) if n == NOTE),
        "{md}"
    );
    assert_eq!(md.matches(&md_escape(NOTE)).count(), 1, "{md}");
    assert_eq!(
        to_html(&doc)
            .matches("The classes in this table are declared")
            .count(),
        1
    );
    let json = stringify(
        &card(&program(&shop("0.8", true)), "Placing", None, None)
            .unwrap()
            .to_js(),
    )
    .unwrap();
    assert!(json.contains("\"irreversible\":true"), "{json}");
    assert!(!json.contains("The classes in this table"), "{json}");
    // The owner authorizes the marked tool: a row of the questions.
    assert!(md.contains(&owner_row()), "{md}");
    // Unmarked: no member, and the cell as it was.
    let unmarked = shop("0.8", false);
    let json = stringify(
        &card(&program(&unmarked), "Placing", None, None)
            .unwrap()
            .to_js(),
    )
    .unwrap();
    assert!(!json.contains("\"irreversible\":true"), "{json}");
    let md = to_markdown(&card_of(&unmarked));
    assert!(
        md.contains(&md_escape(
            "place_order (critical, retry reconcilable; held by workflow Placing)"
        )),
        "{md}"
    );
    assert!(!md.contains(&owner_row()), "{md}");
    assert_eq!(md.matches(&md_escape(NOTE)).count(), 1, "{md}");
    // 0.7: no note.
    let older = card_of(&shop("0.7", false));
    assert!(
        !matches!(after_tool_table(&older), Some(Block::Note(_))),
        "{}",
        to_markdown(&older)
    );
    assert!(!to_markdown(&older).contains(&md_escape(NOTE)));
}

#[test]
fn the_card_shows_no_compensation_of_a_marked_tool() {
    let text = shop("0.8", true)
        .replace(
            "    reconcile by find_order\n",
            "    reconcile by find_order\n    compensation cancel_order\n",
        )
        .replace(
            "  tool find_order(",
            "  tool cancel_order(order: Text, key: Text) -> Receipt<Text>\n    critical\n    idempotency key key\n    retry_class idempotent\n\n  tool find_order(",
        );
    let doc = card_of(&text);
    for out in [to_markdown(&doc), to_html(&doc)] {
        assert!(!out.contains("ompensation"), "{out}");
        assert!(!out.contains("cancel"), "{out}");
    }
}

/// A library of 0.8 whose `pub` connector's write tool is marked, and one
/// of 0.8 whose `pub` workflow calls that tool through the connector it
/// imports.
fn imported() -> mandate_check::Modules {
    let shops = "mandate @ 0.8\n\nmodule example.library.shops @ 1.0\n\npub type Order = { sku: Text }\n\n/// A shop.\npub connector shop = mcp(\"https://shop.example.com/mcp\")\n  version \"1.0\"\n  class   internal\n{\n  tool place_order(order: Verified<Order>, key: Text) -> Receipt<Text>\n    critical\n    irreversible\n    idempotency key key\n    retry_class idempotent\n}\n";
    let flows = "mandate @ 0.8\n\nmodule example.library.flows @ 1.0\n\nuse std.{human, tool}\nuse example.library.shops.{shop, Order}\n\npub role owner \"Owner\"\n\ncapability Place = tool.call(shop, place_order)\n\n/// An order the owner approves.\ncontract Approved(o: Order) {\n  accept approved \"The owner approves the order\" by human.approve(role: owner)\n}\n\n/// Places an order once the owner approves it.\npub workflow Placing(o: Order) -> Bool\n  caps   Place\n  budget { steps: 4 }\n{\n  let approved = verify o against Approved(o)\n  let placed = effect shop.place_order(approved) idempotent_by o.sku\n  true\n}\n";
    let mut m = mandate_check::Modules::new();
    m.insert("example.library.shops".to_owned(), program(shops));
    m.insert("example.library.flows".to_owned(), program(flows));
    m
}

#[test]
fn a_workflow_that_calls_an_imported_marked_tool_is_irreversible_in_its_signature_and_view() {
    let m = imported();
    let mut own = mandate_check::Modules::new();
    let flows = m.get("example.library.flows").unwrap().clone();
    own.insert("example.library.flows".to_owned(), flows.clone());
    let reach = mandate_check::modules::reach_of_modules(&m);
    let sig = mandate_check::library::signature::signature(&own, &m, &reach);
    let entry = stringify(&mandate_ir::JsValue::Object(sig.to_js())).unwrap();
    assert!(entry.contains("\"irreversible\""), "{entry}");
    let view = stringify(&mandate_views::authority_with(&flows, Some(&m)).to_js()).unwrap();
    assert!(
        view.contains("\"shop.place_order (irreversible; a person authorizes by default)\""),
        "{view}"
    );
}

/// The card's question to the owner to authorize the marked tool.
fn owner_row() -> String {
    format!(
        "| owner | no lock was given | no lock was given | outside any stage | {} | once |",
        md_escape("Authorize the effect shop.place_order")
    )
}

#[test]
fn the_diff_reads_an_imported_marked_tool_as_irreversible_and_a_mark_taken_away_as_authority() {
    let m = imported();
    let flows = m.get("example.library.flows").unwrap().clone();
    let same = to_markdown(&mandate_views::diff_doc_with(
        &flows,
        &flows,
        None,
        Some(&m),
    ));
    let line = same
        .lines()
        .find(|l| l.contains("external effects unchanged"))
        .unwrap_or_else(|| panic!("{same}"));
    assert!(
        line.contains(&md_escape(
            "shop.place_order (irreversible; a person authorizes by default)"
        )),
        "{line}"
    );
    // The mark taken away hands the tool from a person to a policy: that is
    // not "no authority added". The mark given takes authority away.
    let (marked, unmarked) = (shop("0.8", true), shop("0.8", false));
    let taken = diff_text(&marked, &unmarked);
    assert!(!taken.contains("no authority added"), "{taken}");
    let added = diff_text(&unmarked, &marked);
    assert!(added.contains("no authority added"), "{added}");
}
