//! One process and one ledger: what is stored, what is refused, what a commit
//! without an answer leaves, the export, and what changed or erased content
//! does.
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
use mandate_ledger::{
    Access, Class, Error, Export, Grant, Ledger, Moment, Purpose, State, Tx, base64url, digest,
    raw_digest, time_text,
};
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
    let used = used.unwrap();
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
        move |tx: &mut Tx<'_>| {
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
    let receipt = ledger
        .read(|tx| tx.payload(owner.receipt.as_deref().unwrap()))
        .unwrap()
        .unwrap();
    let receipt = receipt.slot.json().to_canonical();
    let reuse = |event: &str, receipt: &str| {
        let owner = by(event);
        let data = format!(r#"{{"command":"/w","operation":"{key}"{owner},"receipt":{receipt}}}"#);
        json(&data)
    };
    let zeros = format!("sha256:{}", "0".repeat(64));
    for (event, receipt) in [(zeros.as_str(), receipt.as_str()), (&owner.event, "null")] {
        let wrong =
            ledger.write(|tx| tx.append(&second, "operation_reused", reuse(event, receipt)));
        assert_eq!(reason(wrong), "owner_mismatch");
    }
    let other = ledger.write(|tx| {
        let other = tx.keep(Purpose::Receipt, Class::Confidential, &json("{}"))?;
        let other = other.json().to_canonical();
        tx.append(&second, "operation_reused", reuse(&owner.event, &other))
    });
    assert_eq!(reason(other), "owner_mismatch");
    ledger
        .write(|tx| tx.append(&second, "operation_reused", reuse(&owner.event, &receipt)))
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
        ("UPDATE payload SET body = CAST(replace(CAST(body AS TEXT), 'INPUTMARK', 'INPUTMARC') AS BLOB) WHERE purpose = 'input'".to_owned(), "payload_mismatch"),
        (format!("UPDATE payload SET body = CAST('{zeros}' || substr(body, 65) AS BLOB) WHERE purpose = 'receipt'"), "payload_mismatch"),
        ("UPDATE payload SET body = CAST(replace(CAST(body AS TEXT), 'FILEMARK', 'FILEMARC') AS BLOB) WHERE purpose = 'file'".to_owned(), "payload_mismatch"),
        ("UPDATE payload SET class = 'public' WHERE purpose = 'card'".to_owned(), "payload_mismatch"),
        ("UPDATE payload SET body = NULL, erased = 1 WHERE purpose = 'input'".to_owned(), "erasure_unrecorded"),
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
    changed_bytes(false);
}

#[test]
fn a_changed_byte_of_a_sealed_file_never_changes_what_is_told() {
    changed_bytes(true);
}

fn changed_bytes(sealed: bool) {
    let name = format!("bytes-{sealed}");
    let folder = Folder::new(&name);
    let host = Fake::new(&name);
    let (mut ledger, run, key) = if sealed {
        let (ledger, run, key) = finished_sealed(&folder.db(), &host);
        (ledger, run, Some(key))
    } else {
        let (ledger, run) = finished(&folder.db(), &host);
        (ledger, run, None)
    };
    let access = key.as_ref().map_or(Access::Plain, Access::Key);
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
        std::fs::copy(folder.db(), &copy).unwrap();
        std::fs::write(&copy, &bad).unwrap();
        let told = Ledger::open_as(&copy, &host, access, Duration::from_millis(100)).and_then(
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
    let unchecked = ledger.write(|tx| {
        let run = accept(tx, "live", "null")?;
        use_approval(tx, &run, decision, "live", shown)
    });
    assert_eq!(reason(unchecked), "decision_unchecked");
    let ended = ledger.write(|tx| tx.use_decision(decision, |_| Err("key_ended".to_owned())));
    assert_eq!(reason(ended), "key_ended");
    let accept_and_approve = |tx: &mut Tx<'_>| {
        let run = accept(tx, "live", "null")?;
        tx.use_decision(decision, |_| Ok(()))?;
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

/// A live run that a worker drives.
fn live(ledger: &mut Ledger<'_>) -> String {
    let id = ledger.id().to_owned();
    ledger
        .write(|tx| {
            let run = accept(tx, "live", "null")?;
            approve(tx, &id, &run, "live")?;
            tx.acquire(&run, "me", "start", 0)?;
            tx.append(&run, "run_running", json("{}"))?;
            Ok(run)
        })
        .unwrap()
}

fn say(tx: &mut Tx<'_>, run: &str, kind: &str, data: &str) -> Result<String, Error> {
    tx.append(run, kind, json(data))
}

/// Claims one operation and prepares `/a` for another, or for none.
fn prepare(tx: &mut Tx<'_>, run: &str, claimed: &str, named: Option<&str>) -> Result<(), Error> {
    let params = tx.keep(Purpose::Params, Class::Public, &json("{}"))?;
    let params = params.json().to_canonical();
    let claim = format!(r#"{{"command":"/a","operation":"{claimed}","params":{params}}}"#);
    say(tx, run, "operation_claimed", &claim)?;
    let adapter = raw_digest(b"made-up adapter");
    let named = quoted(named);
    let data = format!(
        r#"{{"adapter":"{adapter}","command":"/a","effect":"ledger.write","evidence":[],"files":[],"irreversible":false,"operation":{named},"params":{params},"retry":"idempotent"}}"#
    );
    say(tx, run, "action_prepared", &data)?;
    Ok(())
}

fn allow(tx: &mut Tx<'_>, run: &str, ms: i64) -> Result<String, Error> {
    let expires = time_text(tx.now() + ms)?;
    let data = format!(r#"{{"by":"policy","command":"/a","decision":null,"expires":"{expires}"}}"#);
    say(tx, run, "action_authorized", &data)
}

const SEND: &str = r#"{"command":"/a","fence":1,"visit":1}"#;

fn verified(ledger: &mut Ledger<'_>, run: &str) {
    let export = ledger.export(run, &Export::default()).unwrap();
    assert_verified(ledger, &export);
}

#[test]
fn a_receipt_that_comes_after_another_run_found_it_applied_is_kept() {
    for kind in ["action_confirmed", "action_reconciled"] {
        let folder = Folder::new(&format!("late-{kind}"));
        let host = Fake::new(kind);
        let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
        let key = ledger.read(|tx| Ok(tx.operation("a", "b", "c"))).unwrap();
        let first = live(&mut ledger);
        ledger
            .write(|tx| {
                prepare(tx, &first, &key, Some(&key))?;
                allow(tx, &first, 900_000)?;
                say(tx, &first, "action_committed", SEND)?;
                let lost = r#"{"command":"/a","detail":null,"visit":1}"#;
                say(tx, &first, "action_unknown", lost)
            })
            .unwrap();
        let second = live(&mut ledger);
        let owner = ledger.read(|tx| tx.owner(&key)).unwrap().unwrap();
        let by = format!(r#""owner_event":"{}","owner_run":"{first}""#, owner.event);
        let found = format!(r#"{{"answer":"applied","command":"/a","operation":"{key}",{by}}}"#);
        ledger
            .write(|tx| say(tx, &second, "operation_reconciled", &found))
            .unwrap();
        ledger.check().unwrap();
        let said = ledger
            .write(|tx| {
                let receipt = tx.keep(Purpose::Receipt, Class::Public, &json("{}"))?;
                let slot = receipt.json().to_canonical();
                let data = if kind == "action_confirmed" {
                    format!(r#"{{"command":"/a","receipt":{slot},"visit":1}}"#)
                } else {
                    format!(
                        r#"{{"answer":"applied","command":"/a","decision":null,"receipt":{slot},"source":"adapter"}}"#
                    )
                };
                Ok((say(tx, &first, kind, &data)?, receipt.commit))
            })
            .unwrap();
        ledger.check().unwrap();
        let owner = ledger.read(|tx| tx.owner(&key)).unwrap().unwrap();
        assert_eq!((owner.event, owner.receipt), (said.0, Some(said.1)));
        verified(&mut ledger, &first);
        verified(&mut ledger, &second);
    }
}

#[test]
fn a_claim_stands_by_the_action_that_names_its_operation() {
    let folder = Folder::new("other-action");
    let host = Fake::new("other-action");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let keys = ledger
        .read(|tx| Ok(["1", "2", "3"].map(|key| tx.operation("a", "b", key))))
        .unwrap();
    let cancel = r#"{"command":"/a"}"#;
    for (claimed, named) in [(&keys[0], None), (&keys[1], Some(keys[2].as_str()))] {
        let (run, _) = start(&mut ledger);
        ledger
            .write(|tx| {
                prepare(tx, &run, claimed, named)?;
                say(tx, &run, "action_cancelled", cancel)
            })
            .unwrap();
        ledger.check().unwrap();
        let owner = ledger.read(|tx| tx.owner(claimed)).unwrap().unwrap();
        assert_eq!(owner.state, "claimed");
        if let Some(named) = named {
            ledger
                .write(|tx| {
                    let params = tx.keep(Purpose::Params, Class::Public, &json("{}"))?;
                    let params = params.json().to_canonical();
                    let claim =
                        format!(r#"{{"command":"/a","operation":"{named}","params":{params}}}"#);
                    say(tx, &run, "operation_claimed", &claim)
                })
                .unwrap();
            ledger.check().unwrap();
            let owner = ledger.read(|tx| tx.owner(named)).unwrap().unwrap();
            assert_eq!(owner.state, "cancelled");
        }
    }
}

#[test]
fn an_earlier_authorization_still_covers_a_send() {
    let folder = Folder::new("authorizations");
    let host = Fake::new("authorizations");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let key = ledger.read(|tx| Ok(tx.operation("a", "b", "c"))).unwrap();
    let run = live(&mut ledger);
    ledger
        .write(|tx| {
            prepare(tx, &run, &key, Some(&key))?;
            allow(tx, &run, 900_000)?;
            allow(tx, &run, 5_000)
        })
        .unwrap();
    host.clock.set(host.clock.get() + 2_000_000);
    let late = ledger.write(|tx| say(tx, &run, "action_committed", SEND));
    assert_eq!(reason(late), "authorization_expired");
    host.clock.set(host.clock.get() - 2_000_000 + 60_000);
    ledger
        .write(|tx| say(tx, &run, "action_committed", SEND))
        .unwrap();
    verified(&mut ledger, &run);
}

#[test]
fn data_leaves_on_an_approval_that_the_same_run_may_use_again() {
    let folder = Folder::new("egress");
    let host = Fake::new("egress");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let id = ledger.id().to_owned();
    let run = ledger
        .write(|tx| {
            let run = accept(tx, "supervised", "null")?;
            approve(tx, &id, &run, "supervised")?;
            Ok(run)
        })
        .unwrap();
    let events = ledger.read(|tx| tx.events(&run, 0)).unwrap();
    let (approved, _) = events.last().unwrap();
    let approved = get(approved, "data").to_canonical();
    let unchecked = ledger.write(|tx| say(tx, &run, "egress_approved", &approved));
    assert_eq!(reason(unchecked), "decision_unchecked");
    let decision = text(&json(&approved), "decision").to_owned();
    for _ in 0..2 {
        ledger
            .write(|tx| {
                tx.use_decision(&decision, |_| Ok(()))?;
                say(tx, &run, "egress_approved", &approved)
            })
            .unwrap();
    }
    ledger.check().unwrap();
    verified(&mut ledger, &run);

    let bare = ledger.write(|tx| accept(tx, "supervised", "null")).unwrap();
    let begun = ledger.write(|tx| {
        tx.use_decision(&decision, |_| Ok(()))?;
        say(tx, &bare, "egress_approved", &approved)?;
        tx.acquire(&bare, "me", "start", 0)?;
        say(tx, &bare, "run_running", "{}")
    });
    assert_eq!(reason(begun), "package_not_approved");
}

#[test]
fn no_step_begins_when_the_time_is_used_up() {
    let folder = Folder::new("time");
    let host = Fake::new("time");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let mut begin = |last: i64, prepares: bool| {
        let run = live(&mut ledger);
        for silent in [600_000, 600_000, last] {
            host.clock.set(host.clock.get() + silent);
            let note = ledger.write(|tx| say(tx, &run, "x_note", "{}"));
            note.unwrap();
        }
        let begun = ledger.write(|tx| {
            if prepares {
                let operation = tx.operation("made-up", "ledger.write", &run);
                return prepare(tx, &run, &operation, None);
            }
            let request = tx.keep(Purpose::Request, Class::Public, &json("{}"))?;
            let request = request.json().to_canonical();
            let read = format!(
                r#"{{"attempt":1,"command":"/c","kind":"file","request":{request},"reserved":{{}}}}"#
            );
            say(tx, &run, "command_dispatched", &read).map(drop)
        });
        begun.err().map(|error| error.reason().to_owned())
    };
    for prepares in [false, true] {
        assert_eq!(begin(590_000, prepares), None, "{prepares}");
        let late = begin(600_000, prepares);
        assert_eq!(late.as_deref(), Some("limits_mismatch"), "{prepares}");
    }
}

#[test]
fn a_cost_by_kinds_belongs_to_a_call_of_a_model() {
    let folder = Folder::new("kinds");
    let host = Fake::new("kinds");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let kinds = r#""by_kind":{"cache_read":1,"cache_write":2,"input":3,"output":4}"#;
    let whole = format!(r#"{{{kinds},"spend":{{"USD":"1"}},"tokens":10}}"#);
    let (plain, unpaid) = (r#"{"tokens":10}"#, format!(r#"{{{kinds},"tokens":10}}"#));
    for (kind, cost, refused) in [
        ("infer", whole.as_str(), None),
        ("infer", "null", None),
        ("infer", &unpaid, Some("cost_mismatch")),
        ("infer", &whole.replace("USD", "EUR"), Some("cost_mismatch")),
        ("infer", plain, Some("cost_mismatch")),
        ("infer", &whole.replace("10}", "11}"), Some("cost_mismatch")),
        ("file", "{}", None),
        ("file", plain, Some("cost_mismatch")),
        ("file", r#"{"spend":{"USD":"1"}}"#, Some("cost_mismatch")),
        ("file", &whole, Some("cost_mismatch")),
    ] {
        for settles in [false, true] {
            let done = ledger.write(|tx| {
                let run = accept(tx, "dry_run", "null")?;
                price(tx, &run)?;
                tx.acquire(&run, "me", "start", 0)?;
                say(tx, &run, "run_running", "{}")?;
                let request = tx.keep(Purpose::Request, Class::Public, &json("{}"))?;
                let request = request.json().to_canonical();
                let sent = format!(
                    r#"{{"attempt":1,"command":"/c","kind":"{kind}","request":{request},"reserved":{{}}}}"#
                );
                say(tx, &run, "command_dispatched", &sent)?;
                if settles {
                    let lost = r#"{"attempt":1,"command":"/c","reserved":{}}"#;
                    say(tx, &run, "charge_possible", lost)?;
                    if cost == "null" {
                        return Ok(String::new());
                    }
                    let data = format!(r#"{{"attempt":1,"command":"/c","cost":{cost}}}"#);
                    return say(tx, &run, "charge_settled", &data);
                }
                let result = tx.keep(Purpose::Result, Class::Public, &json("{}"))?;
                let result = result.json().to_canonical();
                let data = format!(
                    r#"{{"attempt":1,"command":"/c","cost":{cost},"fault":null,"outcome":"succeeded","result":{result}}}"#
                );
                say(tx, &run, "command_completed", &data)
            });
            let found = done.err().map(|error| error.reason().to_owned());
            assert_eq!(found.as_deref(), refused, "{kind} {cost} {settles}");
        }
    }
}

#[test]
fn the_origin_of_an_event_is_that_of_the_signature() {
    let folder = Folder::new("origin");
    let host = Fake::new("origin");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let id = ledger.id().to_owned();
    let page = Some("http://localhost:4100");
    let other = Some("http://localhost:4101");
    for (signed_at, told, expected) in [
        (None, None, None),
        (None, page, Some("origin_mismatch")),
        (page, page, None),
        (page, other, Some("origin_mismatch")),
        (page, None, Some("origin_mismatch")),
    ] {
        let done = ledger.write(|tx| {
            let run = accept(tx, "live", "null")?;
            let card = card(tx, "a")?;
            let (document, _) = package();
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
            let mut signed = envelope(tx, &id, &one);
            if let (Some(origin), Json::Object(members)) = (signed_at, &mut signed) {
                let client = format!(r#"{{"origin":"{origin}","type":"webauthn.get"}}"#);
                let signature = format!(
                    r#"{{"alg":"webauthn-es256","authenticator_data":"AAAA","client_data_json":"{}","sig":"AAAA"}}"#,
                    base64url(client.as_bytes())
                );
                members.insert("signature".to_owned(), json(&signature));
            }
            let decision = tx.keep_decision(&signed, |_| Ok(()))?;
            let card = card.to_canonical();
            let data = format!(
                r#"{{"card":{card},"decision":"{decision}","mode":"live","origin":{}}}"#,
                quoted(told)
            );
            say(tx, &run, "package_approved", &data)
        });
        let refused = done.err().map(|error| error.reason().to_owned());
        assert_eq!(refused.as_deref(), expected, "{signed_at:?} {told:?}");
    }
    ledger.check().unwrap();
}

const ASKED: &str =
    r#"{"give":"a","model":"m","prompt":"p","provider":"made_up","schema":{},"step":"s"}"#;

/// What a call cost cannot be verified here: there is no tariff.
#[test]
fn every_amount_that_is_stored_can_be_verified() {
    let folder = Folder::new("amounts");
    let host = Fake::new("amounts");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let largest = i128::MAX.to_string();
    let over = "170141183460469231731687303715884105728";
    let nines = "9".repeat(45);
    let long = format!("{}.{}1", "9".repeat(30), "0".repeat(17));
    let (mut stored, mut refused) = (0, 0);
    for amount in [
        "0",
        "0.000000000000000001",
        "1.5",
        "100",
        &largest,
        over,
        &nines,
        &long,
    ] {
        for place in ["reserved", "cost", "settled", "limits"] {
            let done = ledger.write(|tx| {
                let run = if place == "limits" {
                    let (document, program) = package();
                    let input = tx.keep(Purpose::Input, Class::Public, &json("{}"))?;
                    let places = json(r#"{"paths":{"invoices":"in","reports":"out"}}"#);
                    let manifest = tx.keep(Purpose::Manifest, Class::Public, &places)?;
                    let data = accepted("dry_run", &input, &manifest, "null").to_canonical();
                    let data = data.replace(r#""USD":"2""#, &format!(r#""USD":"{amount}""#));
                    return tx.accept(&document, &program, json(&data));
                } else {
                    accept(tx, "dry_run", "null")?
                };
                price(tx, &run)?;
                tx.acquire(&run, "me", "start", 0)?;
                say(tx, &run, "run_running", "{}")?;
                let request = tx.keep(Purpose::Request, Class::Public, &json(ASKED))?;
                let request = request.json().to_canonical();
                let money = format!(r#"{{"spend":{{"USD":"{amount}"}}}}"#);
                let paid = money.replacen('{', r#"{"by_kind":{"cache_read":0,"cache_write":0,"input":0,"output":0},"tokens":0,"#, 1);
                let reserved = if place == "reserved" { money.as_str() } else { "{}" };
                say(
                    tx,
                    &run,
                    "command_dispatched",
                    &format!(
                        r#"{{"attempt":1,"command":"/c","kind":"infer","request":{request},"reserved":{reserved}}}"#
                    ),
                )?;
                if place == "reserved" {
                    return Ok(run);
                }
                let result = tx.keep(Purpose::Result, Class::Public, &json("{}"))?;
                let result = result.json().to_canonical();
                let cost = if place == "cost" { paid.as_str() } else { "null" };
                say(
                    tx,
                    &run,
                    "command_completed",
                    &format!(
                        r#"{{"attempt":1,"command":"/c","cost":{cost},"fault":null,"outcome":"succeeded","result":{result}}}"#
                    ),
                )?;
                if place == "settled" {
                    let data = format!(r#"{{"attempt":1,"command":"/c","cost":{paid}}}"#);
                    say(tx, &run, "charge_settled", &data)?;
                }
                Ok(run)
            });
            let last = done.as_ref().err().map_or("", Error::reason).to_owned();
            match done {
                Ok(run) => {
                    stored += 1;
                    let used = ledger.read(|tx| Ok(tx.run(&run)?.used())).unwrap();
                    if place != "limits" {
                        assert_eq!(used.unwrap().spend("USD").unwrap().to_string(), amount);
                    }
                    if matches!(place, "limits" | "reserved") {
                        verified(&mut ledger, &run);
                    }
                }
                Err(error) => {
                    refused += 1;
                    let known = ["decimal_range", "spend", "limits_mismatch"];
                    assert!(known.contains(&error.reason()), "{amount} {place} {error}");
                }
            }
            let never = [over, nines.as_str(), long.as_str()].contains(&amount);
            assert!(
                !never || last == "decimal_range",
                "{amount} {place}: {last}"
            );
        }
    }
    println!("{stored} amounts stored, {refused} refused");
}

#[test]
fn a_payload_is_not_printed() {
    let folder = Folder::new("debug");
    let host = Fake::new("debug");
    let (mut ledger, run) = finished(&folder.db(), &host);
    let input = commit_of(&mut ledger, &run, "run_accepted", "input");
    let payload = ledger.read(|tx| tx.payload(&input)).unwrap().unwrap();
    let printed = format!("{payload:?}");
    assert!(printed.contains(&input));
    assert!(!printed.contains("INPUTMARK") && !printed.contains(&payload.salt));
}

#[cfg(unix)]
#[test]
fn a_file_that_others_may_read_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("shared");
    let host = Fake::new("shared");
    let mode = |mode| std::fs::set_permissions(folder.db(), PermissionsExt::from_mode(mode));
    std::fs::write(folder.db(), b"").unwrap();
    mode(0o644).unwrap();
    let made = Ledger::create(&folder.db(), &host);
    assert_eq!(reason(made), "ledger_not_private");
    assert_eq!(std::fs::metadata(folder.db()).unwrap().len(), 0);
    mode(0o600).unwrap();
    drop(Ledger::create(&folder.db(), &host).unwrap());
    mode(0o640).unwrap();
    assert_eq!(
        reason(Ledger::open(&folder.db(), &host)),
        "ledger_not_private"
    );
}

#[test]
fn an_operation_whose_row_is_lost_is_not_claimed_again() {
    let folder = Folder::new("lost-row");
    let host = Fake::new("lost-row");
    let (ledger, _) = finished(&folder.db(), &host);
    drop(ledger);
    let raw = Connection::open(folder.db()).unwrap();
    raw.execute_batch("DELETE FROM operation").unwrap();
    drop(raw);
    let mut ledger = Ledger::open(&folder.db(), &host).unwrap();
    let (run, _) = start(&mut ledger);
    let key = ledger
        .read(|tx| Ok(tx.operation("made-up", "fs.write_new", "sonuc")))
        .unwrap();
    let again = ledger.write(|tx| prepare(tx, &run, &key, Some(&key)));
    assert_eq!(reason(again), "owner_mismatch");
    assert_eq!(reason(ledger.read(|tx| tx.owner(&key))), "owner_mismatch");
}

#[test]
fn the_time_of_a_transaction_is_read_after_the_wait_for_the_lock() {
    let folder = Folder::new("clock");
    let host = Fake::real();
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let key = ledger.read(|tx| Ok(tx.operation("a", "b", "c"))).unwrap();
    let run = live(&mut ledger);
    let raw = Connection::open(folder.db()).unwrap();
    let ends = ledger
        .write(|tx| {
            prepare(tx, &run, &key, Some(&key))?;
            allow(tx, &run, 400)?;
            Ok(tx.now() + 400)
        })
        .unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap();
    let other = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        let clock = Fake::real();
        let released = mandate_ledger::Host::now(&clock);
        raw.execute_batch("ROLLBACK").unwrap();
        released
    });
    let mut began = 0;
    let sent = ledger.write(|tx| {
        began = tx.now();
        say(tx, &run, "action_committed", SEND)
    });
    let released = other.join().unwrap();
    assert!(
        released > ends && began >= released,
        "{ends} {released} {began}"
    );
    assert_eq!(reason(sent), "authorization_expired");
}

#[test]
fn a_new_ledger_is_made_by_many_at_once() {
    let folder = Folder::new("create-race");
    let start = std::sync::Barrier::new(6);
    for round in 0..80 {
        let path = folder.path().join(format!("{round}.db"));
        let ids: Vec<String> = std::thread::scope(|scope| {
            let made: Vec<_> = (0..6)
                .map(|n| {
                    let (start, path) = (&start, &path);
                    scope.spawn(move || {
                        let host = Fake::new(&format!("create {round} {n}"));
                        start.wait();
                        let ledger = Ledger::create(path, &host);
                        ledger.map(|ledger| ledger.id().to_owned())
                    })
                })
                .collect();
            made.into_iter()
                .map(|one| one.join().unwrap().unwrap())
                .collect()
        });
        assert!(ids.windows(2).all(|pair| pair[0] == pair[1]), "{ids:?}");
    }
}

#[test]
fn a_halt_is_seen_by_every_process() {
    let folder = Folder::new("halt");
    let host = Fake::new("halt");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let mut other = Ledger::open(&folder.db(), &host).unwrap();
    assert_eq!(other.read(|tx| tx.is_halted()), Ok(false));
    ledger.write(|tx| tx.halt(true)).unwrap();
    assert_eq!(other.read(|tx| tx.is_halted()), Ok(true));
    other.write(|tx| tx.halt(false)).unwrap();
    assert_eq!(ledger.read(|tx| tx.is_halted()), Ok(false));
}

#[test]
fn an_offer_that_nothing_came_of_is_withdrawn() {
    let folder = Folder::new("offer");
    let host = Fake::new("offer");
    let (mut ledger, run) = finished(&folder.db(), &host);
    let about = json(r#"{"command":"/a"}"#);
    let value = json(r#""OFFERMARK""#);
    let of = Purpose::DecisionPayload;
    let slot = ledger
        .write(|tx| tx.offer(of, Class::Internal, &value, Some(&run), &about))
        .unwrap();
    assert_eq!(ledger.read(|tx| tx.offered(&slot.commit)), Ok(Some(about)));
    assert_eq!(
        ledger.read(|tx| tx.is_value(&slot.commit, &value)),
        Ok(Some(true))
    );
    ledger.check().unwrap();
    ledger.write(|tx| tx.withdraw(&run)).unwrap();
    assert_eq!(ledger.read(|tx| tx.offered(&slot.commit)), Ok(None));
    let gone = ledger.read(|tx| tx.payload(&slot.commit));
    assert_eq!(reason(gone), "payload_missing");
    assert!(marks(folder.path(), b"OFFERMARK").is_empty());
    ledger.check().unwrap();
}

#[test]
fn a_package_is_approved_before_any_run_of_it() {
    let folder = Folder::new("approve-first");
    let host = Fake::new("approve-first");
    let mut ledger = Ledger::create(&folder.db(), &host).unwrap();
    let name = ledger.id().to_owned();
    let (document, _) = package();
    let id = ledger
        .write(|tx| {
            let words = json(r#""CARDMARK""#);
            let slot = tx.offer(Purpose::Card, Class::Internal, &words, None, &json("{}"))?;
            let card = json(&format!(
                r#"{{"hidden":0,"locale":"tr-TR","template":"{}","text":{}}}"#,
                raw_digest(b"template"),
                slot.json().to_canonical()
            ));
            let one = Signed {
                kind: "approve_package",
                role: "owner",
                subject: &digest(&document),
                terms: r#"{"mode":"live"}"#,
                payload: None,
                expires: None,
                question: None,
                card: &card,
            };
            let signed = envelope(tx, &name, &one);
            let id = tx.keep_decision(&signed, |_| Ok(()))?;
            tx.approve(&id)?;
            Ok(id)
        })
        .unwrap();
    let package = digest(&document);
    assert_eq!(
        ledger.read(|tx| tx.approvals(&package)),
        Ok(vec![id.clone()])
    );
    let bound = ledger.read(|tx| tx.approved_binding(&package)).unwrap();
    assert_eq!(bound, Some(digest(&binding())));
    let unchecked = ledger.write(|tx| tx.approve(&id));
    assert_eq!(reason(unchecked), "decision_unchecked");
    ledger.check().unwrap();
}
