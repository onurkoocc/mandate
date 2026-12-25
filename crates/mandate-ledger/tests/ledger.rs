//! One process and one ledger: what is stored, what is refused, what a commit
//! without an answer leaves, the export, and what changed or erased content
//! does.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use mandate_ledger::{Class, Error, Export, Grant, Ledger, Moment, Purpose, State};
use mandate_runtime::Json;
use rusqlite::Connection;

fn reason<T>(result: Result<T, Error>) -> String {
    match result {
        Ok(_) => "nothing refused it".to_owned(),
        Err(error) => error.reason().to_owned(),
    }
}

#[test]
fn a_run_is_driven_to_its_end_and_exported() {
    let folder = Folder::new("export");
    let host = Fake::new("export");
    let (mut ledger, run) = finished(&folder.db(), &host);
    ledger.check().unwrap();
    let (state, used, fence) = ledger
        .read(|tx| {
            let run = tx.run(&run)?;
            Ok((run.state(), run.used(), run.fence()))
        })
        .unwrap();
    assert_eq!((state, fence), (State::Succeeded, 1));
    assert_eq!(used.count("tokens"), Some(412));
    assert_eq!(used.spend("USD").unwrap().to_string(), "0.002");

    let whole = Export {
        files: true,
        withhold: None,
    };
    let bytes = ledger.export(&run, &whole).unwrap();
    let words = String::from_utf8(bytes.clone()).unwrap();
    assert!(
        words
            .lines()
            .all(|line| Json::read_canonical(line.as_bytes()).is_ok())
    );
    assert!(words.contains("INPUTMARK"));
    assert_verified(&ledger, &bytes);
    let withhold = |of: Purpose, _: Class| of == Purpose::Input;
    let less = Export {
        files: false,
        withhold: Some(&withhold),
    };
    let less = String::from_utf8(ledger.export(&run, &less).unwrap()).unwrap();
    assert_verified(&ledger, less.as_bytes());
    assert!(!less.contains("INPUTMARK") && less.contains("\"withheld\""));
    if let Ok(out) = std::env::var("LEDGER_EXPORTS") {
        let out = PathBuf::from(out);
        std::fs::write(out.join("whole.ndjson"), &bytes).unwrap();
        std::fs::write(out.join("less.ndjson"), &less).unwrap();
        std::fs::write(out.join("trust.json"), trust(&ledger).to_canonical()).unwrap();
        let input = commit_of(&mut ledger, &run, "run_accepted", "input");
        erase_by_request(&mut ledger, &[&input], &[&run]).unwrap();
        let erased = ledger.export(&run, &whole).unwrap();
        std::fs::write(out.join("erased.ndjson"), &erased).unwrap();
    }
}

#[test]
fn every_connection_has_its_settings_and_a_new_enough_sqlite() {
    assert!(rusqlite::version_number() >= mandate_ledger::OLDEST_SQLITE);
    let folder = Folder::new("settings");
    let host = Fake::new("settings");
    let (ledger, _) = finished(&folder.db(), &host);
    drop(ledger);
    let raw = Connection::open(folder.db()).unwrap();
    let mode: String = raw
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(folder.db()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_wrong_path_a_wrong_file_and_a_wrong_key_are_refused() {
    let folder = Folder::new("wrong");
    let host = Fake::new("wrong");
    assert_eq!(reason(Ledger::open(&folder.db(), &host)), "no_ledger");
    assert!(!folder.db().exists());
    drop(Ledger::create(&folder.db(), &host).unwrap());
    let other = Fake::new("wrong").other_key();
    assert_eq!(
        reason(Ledger::open(&folder.db(), &other)),
        "foreign_ledger_key"
    );

    let text = folder.path().join("text.db");
    std::fs::write(
        &text,
        "a text that is long enough to be read as a header, and is none".repeat(20),
    )
    .unwrap();
    assert_eq!(reason(Ledger::open(&text, &host)), "not_a_ledger");
    assert_eq!(reason(Ledger::create(&text, &host)), "not_a_ledger");
    let foreign = folder.path().join("foreign.db");
    let raw = Connection::open(&foreign).unwrap();
    raw.execute_batch("CREATE TABLE a (b)").unwrap();
    drop(raw);
    assert_eq!(reason(Ledger::create(&foreign, &host)), "not_a_ledger");
}

#[test]
fn a_commit_is_stored_or_not_whatever_was_heard_of_it() {
    let folder = Folder::new("commit");
    let host = Fake::new("commit");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    for (moment, stored) in [(Moment::BeforeCommit, 0), (Moment::AfterCommit, 1)] {
        *host.stop.borrow_mut() = Some((moment, "run_accepted"));
        let stopped = ledger.write(|tx| accept(tx, "live", "null"));
        assert_eq!(stopped, Err(Error::Stopped));
        *host.stop.borrow_mut() = None;
        let mut again = Ledger::open(&folder.db(), &host).unwrap();
        assert_eq!(again.read(|tx| tx.runs(None)).unwrap().len(), stored);
        assert_eq!(ledger.read(|tx| tx.runs(None)).unwrap().len(), stored);
    }
}

#[test]
fn a_refused_event_takes_its_whole_transaction_with_it() {
    let folder = Folder::new("refused");
    let host = Fake::new("refused");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let id = ledger.id().to_owned();
    let run = ledger.write(|tx| accept(tx, "live", "null")).unwrap();
    let run = run.as_str();
    let mut refused = |kind: &str, data: &str| {
        reason(ledger.write(|tx| {
            tx.append(run, "cancel_requested", json(r#"{"by":"person"}"#))?;
            tx.append(run, kind, json(data))
        }))
    };
    assert_eq!(refused("run_running", "{}"), "lease_order");
    assert_eq!(refused("run_waiting", r#"{"waits":["/a"]}"#), "run_order");
    assert_eq!(refused("run_waiting", r#"{"waits":[]}"#), "shape");
    assert_eq!(refused("run_running", r#"{"a":1}"#), "unknown_field");
    assert_eq!(refused("lease_revoked", "{}"), "missing_field");
    assert_eq!(refused("made_up", "{}"), "unknown_event");
    assert_eq!(refused("payload_erased", "{}"), "needs_its_own_call");
    assert_eq!(
        refused(
            "x_a",
            r#"{"s":{"class":"public","commit":"a","of":"input"}}"#
        ),
        "shape"
    );
    let slot = format!(
        r#"{{"tariff":{{"class":"public","commit":"sha256:{}","of":"tariff"}}}}"#,
        "0".repeat(64)
    );
    assert_eq!(refused("tariff_recorded", &slot), "payload_missing");

    let swallowed = ledger.write(|tx| {
        tx.append(run, "cancel_requested", json(r#"{"by":"person"}"#))?;
        let _ = tx.append(run, "run_running", json("{}"));
        Ok(())
    });
    assert_eq!(reason(swallowed), "lease_order");
    let uncited = ledger.write(|tx| tx.keep(Purpose::Result, Class::Public, &json("1")));
    assert_eq!(reason(uncited), "payload_unreferenced");
    let unnamed = ledger.write(|tx| {
        let (document, _) = package();
        let card = card(tx, "a")?;
        let one = Signed {
            kind: "approve_package",
            role: "owner",
            subject: &mandate_ledger::digest(&document),
            terms: r#"{"mode":"live"}"#,
            payload: None,
            expires: None,
            question: None,
            card: &card,
        };
        let signed = envelope(tx, &id, &one);
        tx.keep_decision(&signed, |_| Err("signature_invalid".to_owned()))
    });
    assert_eq!(reason(unnamed), "signature_invalid");
    let read = ledger.read(|tx| tx.append(run, "run_cancelled", json("{}")));
    assert_eq!(reason(read), "read_only_transaction");
    assert_eq!(
        reason(ledger.read(|tx| tx.events("run_none", 0))),
        "unknown_run"
    );

    assert_eq!(ledger.read(|tx| tx.events(run, 0)).unwrap().len(), 1);
    ledger.check().unwrap();
}

#[test]
fn a_value_that_cannot_be_written_is_not_kept() {
    let folder = Folder::new("values");
    let host = Fake::new("values");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let mut keep =
        |of: Purpose, value: Json| reason(ledger.write(|tx| tx.keep(of, Class::Public, &value)));
    let fraction = Json::read_outside(b"1.5").unwrap();
    assert_eq!(keep(Purpose::Result, fraction), "unstorable_result");
    let deep = (0..60).fold(Json::Null, |inner, _| Json::List(vec![inner]));
    assert_eq!(keep(Purpose::Result, deep), "unstorable_result");
    let tagged = json(r#"{"$made_up":1}"#);
    assert_eq!(keep(Purpose::Params, tagged), "unstorable_result");
    assert_eq!(keep(Purpose::Card, json("1")), "unstorable_result");
    assert_eq!(keep(Purpose::File, json(r#""a""#)), "unstorable_result");
    let long = Json::Text("a".repeat(17 << 20));
    assert_eq!(keep(Purpose::Card, long), "too_large");
    let deep = (0..59).fold(Json::Null, |inner, _| Json::List(vec![inner]));
    assert_eq!(keep(Purpose::Result, deep), "payload_unreferenced");
}

#[test]
fn a_lease_belongs_to_one_worker_until_it_is_silent() {
    let folder = Folder::new("lease");
    let host = Fake::new("lease");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let run = ledger.write(|tx| accept(tx, "dry_run", "null")).unwrap();
    let mut take = |who: &str, stale: i64| ledger.write(|tx| tx.acquire(&run, who, "start", stale));
    assert_eq!(take("one", 600_000), Ok(1));
    assert_eq!(reason(take("two", 600_000)), "run_is_driven");
    host.clock.set(host.clock.get() + 600_000);
    assert_eq!(take("two", 600_000), Ok(2));
    let old = ledger.write_held(&run, 1, |tx| tx.append(&run, "run_running", json("{}")));
    assert_eq!(reason(old), "stale_lease");
    ledger
        .write_held(&run, 2, |tx| tx.append(&run, "run_running", json("{}")))
        .unwrap();
    ledger.write(|tx| tx.release(&run, 2)).unwrap();
    assert_eq!(reason(ledger.write(|tx| tx.hold(&run, 2))), "stale_lease");
    let next = ledger.write(|tx| tx.acquire(&run, "three", "resume", 600_000));
    assert_eq!(next, Ok(3));
    ledger
        .write(|tx| {
            tx.append(
                &run,
                "lease_revoked",
                json(r#"{"fence":3,"reason":"halt"}"#),
            )
        })
        .unwrap();
    assert_eq!(reason(ledger.write(|tx| tx.hold(&run, 3))), "stale_lease");
    ledger.check().unwrap();
}

fn start(ledger: &mut Ledger<'_>) -> (String, i64) {
    ledger
        .write(|tx| {
            let run = accept(tx, "dry_run", "null")?;
            let fence = tx.acquire(&run, "me", "start", 0)?;
            tx.append(&run, "run_running", json("{}"))?;
            Ok((run, fence))
        })
        .unwrap()
}

#[test]
fn an_operation_has_one_owner_across_runs() {
    let folder = Folder::new("operation");
    let host = Fake::new("operation");
    let (mut ledger, first) = finished(&folder.db(), &host);
    let (second, _) = start(&mut ledger);
    let key = ledger
        .read(|tx| Ok(tx.operation("made-up", "fs.write_new", "sonuc")))
        .unwrap();
    let owner = ledger.read(|tx| tx.owner(&key)).unwrap().unwrap();
    assert_eq!(
        (owner.run.as_str(), owner.state.as_str()),
        (first.as_str(), "applied")
    );
    assert!(owner.ended && owner.receipt.is_some());
    let same = json(r#"{"file":"sonuc.xlsx","rows":1}"#);
    let other = json(r#"{"file":"sonuc.xlsx","rows":2}"#);
    let compared = ledger.read(|tx| {
        Ok((
            tx.is_value(&owner.params, &same)?,
            tx.is_value(&owner.params, &other)?,
        ))
    });
    assert_eq!(compared, Ok((Some(true), Some(false))));

    let claim = |kind: &'static str, more: String| {
        let (second, key) = (second.clone(), key.clone());
        move |tx: &mut mandate_ledger::Tx<'_>| {
            let params = tx.keep(Purpose::Params, Class::Public, &json("{}"))?;
            let params = params.json().to_canonical();
            let data = format!(r#"{{"command":"/w","operation":"{key}","params":{params}{more}}}"#);
            tx.append(&second, kind, json(&data))
        }
    };
    let by = |event: &str| format!(r#","owner_event":"{event}","owner_run":"{first}""#);
    assert_eq!(
        reason(ledger.write(claim("operation_claimed", String::new()))),
        "operation_owned"
    );
    let more = format!(r#"{},"reason":"never_committed""#, by(&owner.event));
    assert_eq!(
        reason(ledger.write(claim("operation_taken_over", more))),
        "owner_state"
    );
    let reuse = |event: &str| {
        let owner = by(event);
        let data = format!(r#"{{"command":"/w","operation":"{key}"{owner},"receipt":null}}"#);
        json(&data)
    };
    let wrong = format!("sha256:{}", "0".repeat(64));
    let wrong = ledger.write(|tx| tx.append(&second, "operation_reused", reuse(&wrong)));
    assert_eq!(reason(wrong), "owner_mismatch");
    ledger
        .write(|tx| tx.append(&second, "operation_reused", reuse(&owner.event)))
        .unwrap();
    ledger.check().unwrap();
}

#[test]
fn an_owner_that_never_sent_gives_its_operation_up_when_its_run_ends() {
    let folder = Folder::new("take-over");
    let host = Fake::new("take-over");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let key = ledger.read(|tx| Ok(tx.operation("a", "b", "c"))).unwrap();
    let mut before: Option<String> = None;
    for _ in 0..3 {
        let (run, _) = start(&mut ledger);
        let owner = ledger.read(|tx| tx.owner(&key)).unwrap();
        assert_eq!(owner.as_ref().map(|o| o.run.clone()), before);
        ledger
            .write(|tx| {
                let params = tx.keep(Purpose::Params, Class::Public, &json("{}"))?;
                let params = params.json().to_canonical();
                let (kind, more) = match &owner {
                    None => ("operation_claimed", String::new()),
                    Some(o) => (
                        "operation_taken_over",
                        format!(
                            r#","owner_event":"{}","owner_run":"{}","reason":"never_committed""#,
                            o.event, o.run
                        ),
                    ),
                };
                let data =
                    format!(r#"{{"command":"/w","operation":"{key}","params":{params}{more}}}"#);
                tx.append(&run, kind, json(&data))
            })
            .unwrap();
        ledger.check().unwrap();
        ledger
            .write(|tx| tx.append(&run, "run_cancelled", json("{}")))
            .unwrap();
        before = Some(run);
    }
}

#[test]
fn every_changed_row_is_found() {
    let folder = Folder::new("rows");
    let host = Fake::new("rows");
    let (ledger, run) = finished(&folder.db(), &host);
    drop(ledger);
    let last = format!("(SELECT max(seq) FROM event WHERE run = '{run}')");
    let zeros = "0".repeat(64);
    let edits = [
        ("UPDATE event SET body = replace(body, '\"tokens\":412', '\"tokens\":41')".to_owned(), "hash_mismatch"),
        ("UPDATE event SET type = 'x_a' WHERE type = 'command_completed'".to_owned(), "hash_mismatch"),
        ("UPDATE event SET sig = NULL WHERE seq = 1".to_owned(), "anchor_missing"),
        ("UPDATE event SET sig = zeroblob(64) WHERE seq = 1".to_owned(), "signature_invalid"),
        ("UPDATE event SET sig = zeroblob(64) WHERE type = 'command_completed'".to_owned(), "anchor_unreferenced"),
        ("DELETE FROM event WHERE seq = 4".to_owned(), "seq_gap"),
        (format!("DELETE FROM event WHERE seq = {last}"), "seq_gap"),
        ("DELETE FROM event WHERE seq = 4; UPDATE event SET seq = seq - 1 WHERE seq > 4".to_owned(), "seq_gap"),
        ("UPDATE run SET state = 'running'".to_owned(), "revision_mismatch"),
        ("UPDATE run SET seq = seq - 1".to_owned(), "seq_gap"),
        ("UPDATE payload SET value = replace(value, 'INPUTMARK', 'INPUTMARC')".to_owned(), "payload_mismatch"),
        (format!("UPDATE payload SET salt = '{zeros}' WHERE purpose = 'receipt'"), "payload_mismatch"),
        ("UPDATE payload SET data = x'00' WHERE data IS NOT NULL".to_owned(), "payload_mismatch"),
        ("UPDATE payload SET class = 'public' WHERE purpose = 'card'".to_owned(), "payload_mismatch"),
        ("UPDATE payload SET salt = NULL, value = NULL, data = NULL, erased = 1 WHERE purpose = 'input'".to_owned(), "erasure_unrecorded"),
        ("DELETE FROM payload WHERE purpose = 'input'".to_owned(), "payload_missing"),
        ("DELETE FROM citation".to_owned(), "citation_mismatch"),
        ("UPDATE decision SET envelope = replace(envelope, 'member_one', 'member_two')".to_owned(), "decision_mismatch"),
        ("UPDATE decision SET envelope = replace(envelope, '\"sig\":\"', '\"sig\":\"A')".to_owned(), "decision_mismatch"),
        ("DELETE FROM decision".to_owned(), "decision_missing"),
        ("UPDATE evidence SET record = replace(record, '\"passed\":true', '\"passed\":false')".to_owned(), "evidence_mismatch"),
        ("UPDATE evidence SET sig = zeroblob(64)".to_owned(), "evidence_mismatch"),
        ("DELETE FROM evidence".to_owned(), "evidence_missing"),
        ("UPDATE package SET program = replace(program, 'accounting', 'accountinc')".to_owned(), "package_mismatch"),
        ("DELETE FROM operation".to_owned(), "owner_mismatch"),
        ("UPDATE operation SET state = 'claimed'".to_owned(), "owner_mismatch"),
        ("UPDATE operation SET receipt = NULL".to_owned(), "owner_mismatch"),
        ("UPDATE operation SET event = 'a'".to_owned(), "owner_mismatch"),
        ("UPDATE reservation SET cost = NULL".to_owned(), "reservation_mismatch"),
        ("DELETE FROM reservation".to_owned(), "reservation_mismatch"),
        ("UPDATE lease SET fence = 9".to_owned(), "lease_order"),
        ("UPDATE approval SET binding = 'a'".to_owned(), "approval_mismatch"),
        ("UPDATE binding SET document = replace(document, 'owner', 'ownex')".to_owned(), "wrong_binding"),
        ("UPDATE ledger SET secret = zeroblob(32)".to_owned(), "ledger_identity"),
        ("UPDATE ledger SET id = 'ldg_0'".to_owned(), "ledger_identity"),
    ];
    let copy = folder.path().join("copy.db");
    for (edit, expected) in &edits {
        std::fs::copy(folder.db(), &copy).unwrap();
        let raw = Connection::open(&copy).unwrap();
        raw.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA journal_mode = DELETE")
            .unwrap();
        raw.execute_batch(edit).unwrap();
        assert!(raw.total_changes() > 0, "{edit}");
        drop(raw);
        let found = Ledger::open(&copy, &host).and_then(|mut ledger| ledger.check());
        assert_eq!(&reason(found), expected, "{edit}");
    }
}

#[test]
fn a_changed_byte_of_the_file_never_changes_what_is_told() {
    let folder = Folder::new("bytes");
    let host = Fake::new("bytes");
    let (mut ledger, run) = finished(&folder.db(), &host);
    let whole = Export {
        files: true,
        withhold: None,
    };
    let export = |ledger: &mut Ledger<'_>| {
        host.clock.set(T0 + 90_000_000);
        ledger.export(&run, &whole)
    };
    let words = String::from_utf8(export(&mut ledger).unwrap()).unwrap();
    drop(ledger);
    let bytes = std::fs::read(folder.db()).unwrap();
    let copy = folder.path().join("copy.db");
    let (mut found, mut same) = (0, 0);
    for at in (0..bytes.len()).step_by(149) {
        let mut bad = bytes.clone();
        bad[at] ^= 0x15;
        std::fs::write(&copy, &bad).unwrap();
        let told = Ledger::open_waiting(&copy, &host, Duration::from_millis(100)).and_then(
            |mut ledger| {
                ledger.check()?;
                export(&mut ledger)
            },
        );
        for tail in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(folder.path().join(format!("copy.db{tail}")));
        }
        match told {
            Err(_) => found += 1,
            Ok(told) => {
                let told = String::from_utf8(told).unwrap();
                let differs = told.lines().zip(words.lines()).find(|(a, b)| a != b);
                assert_eq!(differs, None, "byte {at}");
                assert_eq!(told.len(), words.len(), "byte {at}");
                same += 1;
            }
        }
    }
    println!("{found} changed bytes were found, {same} changed nothing that is told");
    assert!(found > same / 4 && found > 100);
}

fn marks(folder: &Path, words: &[u8]) -> Vec<&'static str> {
    ["", "-wal", "-shm"]
        .into_iter()
        .filter(|tail| holds(&folder.join(format!("a.db{tail}")), words))
        .collect()
}

#[test]
fn an_erasure_leaves_no_old_byte_in_the_files() {
    let folder = Folder::new("erase");
    let host = Fake::new("erase");
    let (mut ledger, run) = finished(&folder.db(), &host);
    let input = commit_of(&mut ledger, &run, "run_accepted", "input");
    let request = commit_of(&mut ledger, &run, "command_dispatched", "request");
    let file = ledger
        .read(|tx| {
            let events = tx.events(&run, 0)?;
            let prepared = events
                .iter()
                .find(|(e, _)| text(e, "type") == "action_prepared");
            let Json::List(files) = get(get(&prepared.unwrap().0, "data"), "files") else {
                panic!("no files");
            };
            Ok(text(&files[0], "commit").to_owned())
        })
        .unwrap();
    let commits = [input.as_str(), &request, &file];
    let mut gone: Vec<Vec<u8>> = vec![
        b"INPUTMARK".to_vec(),
        b"REQUESTMARK".to_vec(),
        b"FILEMARK".to_vec(),
    ];
    for commit in commits {
        let payload = ledger.read(|tx| tx.payload(commit)).unwrap().unwrap();
        gone.push(payload.salt.into_bytes());
    }
    for words in &gone {
        assert!(!marks(folder.path(), words).is_empty());
    }

    let reader = Connection::open(folder.db()).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM event")
        .unwrap();
    let _: i64 = reader
        .query_row("SELECT count(*) FROM payload", [], |r| r.get(0))
        .unwrap();
    drop(ledger);
    let mut ledger = Ledger::open_waiting(&folder.db(), &host, Duration::from_millis(50)).unwrap();
    erase_by_request(&mut ledger, &commits, &[&run]).unwrap();
    assert_eq!(ledger.scrub(), Ok(false));
    assert!(!marks(folder.path(), b"INPUTMARK").is_empty());
    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    assert_eq!(ledger.scrub(), Ok(true));
    for words in &gone {
        let found = marks(folder.path(), words);
        assert!(
            found.is_empty(),
            "{:?} in {found:?}",
            String::from_utf8_lossy(words)
        );
    }
    assert!(!marks(folder.path(), b"CARDMARK").is_empty());

    assert_eq!(ledger.read(|tx| tx.payload(&input)), Ok(None));
    ledger.check().unwrap();
    let export = ledger.export(&run, &Export::default()).unwrap();
    assert_verified(&ledger, &export);
    let export = String::from_utf8(export).unwrap();
    assert_eq!(export.matches("\"state\":\"erased\"").count(), 3);
    let again = erase_by_request(&mut ledger, &[&input], &[&run]);
    assert_eq!(reason(again), "payload_erased");
}

#[test]
fn an_erasure_names_every_run_that_cites_the_payload() {
    let folder = Folder::new("erase-runs");
    let host = Fake::new("erase-runs");
    let (mut ledger, first) = finished(&folder.db(), &host);
    let events = ledger.read(|tx| tx.events(&first, 0)).unwrap();
    let approved = events
        .iter()
        .find(|(event, _)| text(event, "type") == "package_approved")
        .unwrap();
    let data = get(&approved.0, "data");
    let shown = get(data, "card");
    let decision = text(data, "decision");
    let accept_and_approve = |tx: &mut mandate_ledger::Tx<'_>| {
        let run = accept(tx, "live", "null")?;
        use_approval(tx, &run, decision, "live", shown)?;
        Ok(run)
    };
    let second = ledger.write(accept_and_approve).unwrap();
    let text_of_card = text(get(shown, "text"), "commit").to_owned();
    let alone = erase_by_request(&mut ledger, &[&text_of_card], &[&first]);
    assert_eq!(reason(alone), "erasure_incomplete");
    let early = erase_by_request(&mut ledger, &[&text_of_card], &[&first, &second]);
    assert_eq!(reason(early), "run_order");
    ledger
        .write(|tx| tx.append(&second, "run_cancelled", json("{}")))
        .unwrap();
    erase_by_request(&mut ledger, &[&text_of_card], &[&first, &second]).unwrap();
    assert_eq!(reason(ledger.write(accept_and_approve)), "payload_erased");
    ledger.check().unwrap();
    for run in [&first, &second] {
        let export = ledger.export(run, &Export::default()).unwrap();
        assert_verified(&ledger, &export);
    }
}

#[test]
fn a_payload_is_erased_without_a_decision_when_its_time_is_over() {
    let folder = Folder::new("retention");
    let host = Fake::new("retention");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let run = ledger
        .write(|tx| {
            let run = accept(tx, "dry_run", "30")?;
            tx.append(&run, "run_cancelled", json("{}"))?;
            Ok(run)
        })
        .unwrap();
    let input = commit_of(&mut ledger, &run, "run_accepted", "input");
    let mut erase = || {
        let grant = Grant {
            run: &run,
            decision: None,
            card: None,
            origin: None,
        };
        ledger.write(|tx| tx.erase(&[&input], &[grant]))
    };
    assert_eq!(reason(erase()), "erasure_unauthorized");
    host.clock.set(host.clock.get() + 30 * 86_400_000);
    erase().unwrap();
    ledger.check().unwrap();
    let export = ledger.export(&run, &Export::default()).unwrap();
    assert_verified(&ledger, &export);
}

#[test]
fn a_file_that_cannot_be_written_stops_by_name() {
    let folder = Folder::new("read-only");
    let host = Fake::new("read-only");
    let (ledger, _) = finished(&folder.db(), &host);
    drop(ledger);
    let mut may = std::fs::metadata(folder.db()).unwrap().permissions();
    may.set_readonly(true);
    std::fs::set_permissions(folder.db(), may.clone()).unwrap();
    let found = reason(Ledger::open(&folder.db(), &host));
    #[cfg(unix)]
    std::os::unix::fs::PermissionsExt::set_mode(&mut may, 0o600);
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    may.set_readonly(false);
    std::fs::set_permissions(folder.db(), may).unwrap();
    assert_eq!(found, "ledger_read_only");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |mode| std::fs::set_permissions(folder.path(), PermissionsExt::from_mode(mode));
        mode(0o500).unwrap();
        let found = reason(Ledger::open(&folder.db(), &host));
        let made = reason(Ledger::create(&folder.path().join("b.db"), &host));
        mode(0o700).unwrap();
        assert_eq!(
            (found.as_str(), made.as_str()),
            ("ledger_read_only", "ledger_read_only")
        );
    }
    Ledger::open(&folder.db(), &host).unwrap().check().unwrap();
}

#[test]
fn a_writer_that_holds_the_lock_too_long_is_named() {
    let folder = Folder::new("busy");
    let host = Fake::new("busy");
    let (ledger, _) = finished(&folder.db(), &host);
    drop(ledger);
    let raw = Connection::open(folder.db()).unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut ledger = Ledger::open_waiting(&folder.db(), &host, Duration::from_millis(50)).unwrap();
    assert_eq!(ledger.read(|tx| tx.runs(None)).unwrap().len(), 1);
    assert_eq!(
        reason(ledger.write(|tx| accept(tx, "live", "null"))),
        "ledger_busy"
    );
    raw.execute_batch("ROLLBACK").unwrap();
    ledger.write(|tx| accept(tx, "live", "null")).unwrap();
}
