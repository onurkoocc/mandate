//! An event of a type the verifier does not know is read and verified as any
//! event is: its type is a string in its hash, and only the run's state events
//! must be anchored (spec/journal.md). A later language may add event types
//! (work plan G3 adds eight `operation_*` events); an export that holds them
//! verifies with this verifier as it is. The runtime's verifier is held to the
//! same by runtime/test/operations-ground.test.ts, whose run's export, with an
//! `operation_claimed` event before the run's last anchor, is
//! `tests/data/unknown-event-anchored.json` (the runtime's public key beside it
//! in `unknown-event-anchored.pem`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]

use verify_journal::export::Event;
use verify_journal::{
    Code, Json, PublicKey, Status, event_hash, public_keys_in, read_export, verify, verify_export,
};

fn case(file: &str) -> Vec<u8> {
    mandate_testkit::read_bytes(&format!("conformance/J01/{file}")).expect("J01")
}

fn keys() -> Vec<PublicKey> {
    public_keys_in(&String::from_utf8(case("key.pem")).expect("text")).expect("a key")
}

/// J01's export with one more event of type `kind` after its last, hashed on
/// the chain as the runtime would write it.
fn with_event(kind: &str) -> verify_journal::Export {
    let mut x = read_export(&case("export.json")).expect("J01 reads");
    let last = x.events.last().expect("an event").clone();
    let mut e = Event {
        seq: last.seq + 1,
        kind: kind.to_owned(),
        data: Json::Object(vec![(
            "operation".to_owned(),
            Json::String("sha256:made-up".to_owned()),
        )]),
        at: last.at,
        hash: None,
    };
    e.hash = Some(event_hash(&x.run, &e, last.hash.as_deref()));
    x.events.push(e);
    x
}

#[test]
fn an_event_of_an_unknown_type_verifies_as_one_of_a_known_type() {
    let keys = keys();
    let before = verify_export(&case("export.json"), &keys);
    assert_eq!(before.status, Status::Verified);

    let unknown = verify(&with_event("operation_claimed"), &keys);
    let known = verify(&with_event("action_prepared"), &keys);
    assert_eq!(unknown.status, Status::Verified);
    assert_eq!(unknown, known);
    // The new event is past the last anchor: the tail no signature covers yet,
    // and nothing else.
    let seq = before.last_seq.expect("a last seq") + 1;
    assert_eq!(
        unknown
            .findings
            .iter()
            .map(|f| (f.code, f.seq))
            .collect::<Vec<_>>(),
        vec![(Code::UnanchoredTail, Some(seq))]
    );
    assert_eq!(unknown.events, before.events + 1);
}

#[test]
fn an_export_naming_an_unknown_type_is_read_and_its_chain_judged() {
    // A non-state event's type renamed in the bytes: the export is still of an
    // export's shape, and its chain breaks at that event, as for any edit.
    let text = String::from_utf8(case("export.json")).expect("text");
    let x = read_export(text.as_bytes()).expect("J01 reads");
    let renamed = x
        .events
        .iter()
        .find(|e| !e.kind.starts_with("run_"))
        .expect("a non-state event");
    let events = text.find("\"events\"").expect("events");
    let kind = &renamed.kind;
    let from = format!("\"{kind}\"");
    let at = events + text[events..].find(&from).expect("its type");
    let edited = format!(
        "{}\"operation_reused\"{}",
        &text[..at],
        &text[at + from.len()..]
    );
    let read = read_export(edited.as_bytes()).expect("read with an unknown type");
    assert!(read.events.iter().any(|e| e.kind == "operation_reused"));
    let r = verify_export(edited.as_bytes(), &keys());
    assert_eq!(r.status, Status::Broken);
    assert!(
        r.findings
            .iter()
            .all(|f| f.code != Code::MalformedExport && f.code != Code::ExportOverLimit)
    );
}

#[test]
fn the_runtimes_export_with_an_unknown_type_under_an_anchor_verifies() {
    let keys = public_keys_in(
        &mandate_testkit::read_text("crates/verify-journal/tests/data/unknown-event-anchored.pem")
            .expect("the key"),
    )
    .expect("a key");
    let bytes =
        mandate_testkit::read_bytes("crates/verify-journal/tests/data/unknown-event-anchored.json")
            .expect("the export");
    let x = read_export(&bytes).expect("it reads");
    let seq = x
        .events
        .iter()
        .find(|e| e.kind == "operation_claimed")
        .expect("the event")
        .seq;
    let r = verify_export(&bytes, &keys);
    assert_eq!(r.status, Status::Verified);
    assert!(r.findings.is_empty(), "{:?}", r.findings);
    assert_eq!(r.unanchored, 0);
    assert!(r.anchored_through.expect("anchored") > seq);
}
