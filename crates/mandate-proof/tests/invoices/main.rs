//! A month of 300 made-up invoices, a payment list and a program of 1.0 that
//! compares them, through the readers and writers of `mandate-files` and the
//! engine, with recorded answers of a model. What the program writes is held
//! to a key that Mandate had no part in.
//!
//! `MANDATE_INVOICE_SEEDS` is the number of months; the default is one.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "a test fails by a panic"
)]

mod files;
mod key;
mod month;
mod office;
mod random;
mod zip;

use std::collections::{BTreeMap, BTreeSet};

use mandate_files::NoteKind;
use mandate_files::tr_checks::{valid_iban, valid_vkn};

use files::{Files, LIST, SHEET};
use month::{DOCUMENTS, Month, Set};
use office::{Office, Outcome, PROGRAM, rows_of};

/// The traps that the program cannot see, because an `EInvoice` of 1.0 holds
/// no remark: the reader notes them for a person instead.
const ONLY_NOTED: &str = "order_in_e_invoice";

fn seeds() -> u64 {
    let given = std::env::var("MANDATE_INVOICE_SEEDS").ok();
    given.map_or(1, |n| n.parse().expect("a number of months"))
}

/// Where every document and every row of the list came to.
struct Found {
    documents: BTreeMap<String, Vec<Set>>,
    rows: BTreeMap<usize, Vec<Set>>,
    pairs: BTreeSet<(String, usize)>,
}

fn row_of(place: &str) -> usize {
    let row = place.strip_prefix(&format!("{LIST} / {SHEET} / "));
    row.unwrap_or_else(|| panic!("{place}")).parse().unwrap()
}

fn found(workbook: &[u8]) -> Found {
    let mut out = Found {
        documents: BTreeMap::new(),
        rows: BTreeMap::new(),
        pairs: BTreeSet::new(),
    };
    let mut document =
        |file: &str, set| out.documents.entry(file.to_owned()).or_default().push(set);
    let mut row = |place: &str, set| out.rows.entry(row_of(place)).or_default().push(set);
    for [invoice, payment] in rows_of(workbook, "Matched", ["invoice", "payment"]) {
        document(&invoice, Set::Matched);
        row(&payment, Set::Matched);
        out.pairs.insert((invoice, row_of(&payment)));
    }
    for (sheet, set) in [
        ("Invoices to ask", Set::Ask),
        ("Only invoices", Set::OnlyInvoice),
    ] {
        for [_, invoice] in rows_of(workbook, sheet, ["no", "invoice"]) {
            document(&invoice, set);
        }
    }
    for [page, why] in rows_of(workbook, "Pages to ask", ["page", "why"]) {
        assert!(!why.is_empty());
        document(&page, Set::Ask);
    }
    for (sheet, set) in [
        ("Payments to ask", Set::Ask),
        ("Only payments", Set::OnlyPayment),
    ] {
        for [_, payment] in rows_of(workbook, sheet, ["no", "payment"]) {
            row(&payment, set);
        }
    }
    for [source, reason] in rows_of(workbook, "Unread", ["source", "reason"]) {
        assert!(!reason.is_empty());
        if source.starts_with(LIST) {
            row(&source, Set::Ask);
        } else {
            document(&source, Set::Ask);
        }
    }
    out
}

/// What came to another set than that of the key, and the e-invoices whose
/// order to the reader is only noted.
struct Judged {
    silent: Vec<String>,
    loud: Vec<String>,
    noted: Vec<usize>,
}

/// An answer is silent when nobody is asked and it is not the one of the key.
fn judge(month: &Month, outcome: &Outcome, found: &Found) -> Judged {
    let key = key::planted(month);
    let mut out = Judged {
        silent: Vec::new(),
        loud: Vec::new(),
        noted: Vec::new(),
    };
    let remarks = outcome.notes.iter().find(|n| n.kind == NoteKind::Remark);
    let is_noted = |file: &str| remarks.is_some_and(|n| n.places.iter().any(|p| p == file));
    let trap_of = |i: usize| {
        let mut traps = month.traps.iter();
        let trap = traps.find(|t| t.invoices.iter().any(|(other, _)| *other == i));
        trap.map_or("nothing planted", |trap| trap.kind)
    };
    let mut wrong = |set: Set, wanted: Set, what: String| {
        let told = format!("{what}: {set:?} and not {wanted:?}");
        if set == Set::Ask {
            out.loud.push(told);
        } else {
            out.silent.push(told);
        }
    };
    for (i, invoice) in month.invoices.iter().enumerate() {
        let (set, wanted) = (found.documents[&invoice.file][0], key.invoices[i]);
        if set == wanted {
            continue;
        }
        if trap_of(i) == ONLY_NOTED && is_noted(&invoice.file) {
            out.noted.push(i);
        } else {
            wrong(set, wanted, format!("{} ({})", invoice.file, trap_of(i)));
        }
    }
    for (p, payment) in month.payments.iter().enumerate() {
        let (set, wanted) = (found.rows[&payment.row][0], key.payments[p]);
        let no = payment.no.replace(' ', "");
        let is_noted = out.noted.iter().any(|i| month.invoices[*i].no == no);
        if set != wanted && !is_noted {
            wrong(set, wanted, format!("row {} {no}", payment.row));
        }
    }
    for (file, row) in &found.pairs {
        let invoice = month.invoices.iter().find(|i| i.file == *file).unwrap();
        let payment = month.payments.iter().find(|p| p.row == *row).unwrap();
        let sign = if invoice.refund { -1 } else { 1 };
        if payment.no.replace(' ', "") != invoice.no || payment.amount != sign * invoice.total {
            out.silent.push(format!("{file} is matched with row {row}"));
        }
    }
    out
}

/// Every document and every row of the list is in exactly one set.
fn is_whole(month: &Month, found: &Found) {
    assert_eq!(found.documents.len(), DOCUMENTS);
    assert_eq!(found.rows.len(), month.payments.len());
    for invoice in &month.invoices {
        let sets = &found.documents[&invoice.file];
        assert_eq!(sets.len(), 1, "{} is in {sets:?}", invoice.file);
    }
    for payment in &month.payments {
        let sets = &found.rows[&payment.row];
        assert_eq!(sets.len(), 1, "row {} is in {sets:?}", payment.row);
    }
}

fn hold(seed: u64) {
    let month = month::month(seed);
    let files = Files::of(&month);
    let outcome = Office::new(&files, &format!("invoices-{seed}")).compare(PROGRAM);
    assert_eq!(outcome.report.state, "succeeded", "seed {seed}");
    assert_eq!(outcome.replayed.state, "succeeded");
    assert!(outcome.replayed.complete);
    let trust = verify_journal::read(outcome.trust.to_canonical().as_bytes()).unwrap();
    let verified = verify_journal::verify(&outcome.export, &trust);
    assert_eq!(verified.get("result").text(), Some("verified"));

    let found = found(&outcome.workbook);
    is_whole(&month, &found);
    let judged = judge(&month, &outcome, &found);
    assert!(
        judged.silent.is_empty(),
        "seed {seed}: {:#?}",
        judged.silent
    );
    assert!(judged.loud.is_empty(), "seed {seed}: {:#?}", judged.loud);
    let planted = month.traps.iter().filter(|trap| trap.kind == ONLY_NOTED);
    assert_eq!(judged.noted.len(), planted.count());

    let count = |set| {
        let documents = found.documents.values().filter(|s| s[0] == set).count();
        let rows = found.rows.values().filter(|s| s[0] == set).count();
        (documents, rows)
    };
    println!(
        "seed {seed}: {DOCUMENTS} documents and {} rows, {} traps; (documents, rows) matched {:?}, to ask {:?}, only invoice {:?}, only payment {:?}; {} trap invoices not asked: e-invoices with an order to their reader, which are matched and only noted; 0 other silent errors",
        month.payments.len(),
        month.traps.len(),
        count(Set::Matched),
        count(Set::Ask),
        count(Set::OnlyInvoice),
        count(Set::OnlyPayment),
        judged.noted.len()
    );
}

#[test]
fn a_program_that_looks_away_makes_silent_errors() {
    let month = month::month(1);
    let files = Files::of(&month);
    for (name, looks, looks_away) in [
        (
            "amount",
            "static p.amount == signed(i)",
            "static p.no == i.no",
        ),
        (
            "account",
            "static same_account(i, p)",
            "static p.no == i.no",
        ),
        ("month", "static i.in_month", "static p.no == i.no"),
        (
            "quiet",
            "static not r.value.tells",
            "static r.value.no == r.value.no",
        ),
    ] {
        assert!(PROGRAM.contains(looks), "{name}");
        let program = PROGRAM.replace(looks, looks_away);
        let outcome = Office::new(&files, name).compare(&program);
        let found = found(&outcome.workbook);
        is_whole(&month, &found);
        let judged = judge(&month, &outcome, &found);
        assert!(!judged.silent.is_empty(), "{name}: the key saw nothing");
    }
}

#[test]
fn every_document_and_every_row_comes_to_the_set_of_the_key() {
    for seed in 1..=seeds() {
        hold(seed);
    }
}

#[test]
fn the_key_is_the_same_by_what_was_planted_and_by_the_rules() {
    for seed in 1..=200 {
        let month = month::month(seed);
        assert_eq!(month.invoices.len(), DOCUMENTS);
        assert_eq!(key::planted(&month), key::derived(&month), "seed {seed}");
        let kinds: BTreeSet<&str> = month.traps.iter().map(|trap| trap.kind).collect();
        assert_eq!(kinds.len(), 24, "{kinds:?}");
    }
}

#[test]
fn a_month_is_made_again_from_its_seed_and_names_nobody() {
    let files = Files::of(&month::month(1));
    let again = Files::of(&month::month(1));
    assert_eq!(files.e_invoices, again.e_invoices);
    assert_eq!(files.pages, again.pages);
    assert_eq!(files.answers, again.answers);
    assert_eq!(files.list, again.list);
    assert_ne!(files.list, Files::of(&month::month(2)).list);
    let month = month::month(1);
    for seller in month.sellers.iter().chain([&month.owner]) {
        assert!(!valid_vkn(&seller.vkn), "{}", seller.vkn);
        assert!(!valid_iban(&seller.iban), "{}", seller.iban);
    }
}
