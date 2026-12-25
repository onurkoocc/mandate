//! A ledger whose payloads are sealed: what can be read in its files, what a
//! changed or moved row does, what a lost key leaves, and how the key is made.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use common::*;
use mandate_ledger::{
    Access, BUSY_WAIT, Class, Error, Export, Key, Ledger, Purpose, Standing, State,
};
use rusqlite::Connection;

const WHOLE: Export<'_> = Export {
    files: true,
    withhold: None,
};

fn reason<T>(result: Result<T, Error>) -> String {
    match result {
        Ok(_) => "nothing refused it".to_owned(),
        Err(error) => error.reason().to_owned(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        write!(out, "{b:02x}").unwrap();
        out
    })
}

fn unlock<'h>(db: &Path, host: &'h Fake, key: &Key) -> Result<Ledger<'h>, Error> {
    Ledger::open_as(db, host, Access::Key(key), BUSY_WAIT)
}

fn locked<'h>(db: &Path, host: &'h Fake) -> Ledger<'h> {
    Ledger::open_as(db, host, Access::KeyLost, BUSY_WAIT).unwrap()
}

/// The commitment, the purpose and the stored bytes of every payload.
fn bodies(raw: &Connection) -> Vec<(String, String, Vec<u8>)> {
    let find = "SELECT digest, purpose, body FROM payload WHERE body IS NOT NULL ORDER BY id";
    let mut find = raw.prepare(find).unwrap();
    let rows = find.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)));
    rows.unwrap().map(Result::unwrap).collect()
}

fn put(raw: &Connection, commit: &str, body: &[u8]) {
    let change = "UPDATE payload SET body = ?2 WHERE digest = ?1";
    assert_eq!(raw.execute(change, (commit, body)).unwrap(), 1);
}

/// What must not be in a file: the words of the payloads, their salts, and the
/// secret of the operations.
fn private(ledger: &mut Ledger<'_>, raw: &Connection, name: &str) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = ["INPUTMARK", "REQUESTMARK", "FILEMARK", "CARDMARK"]
        .iter()
        .map(|word| word.as_bytes().to_vec())
        .collect();
    for (commit, _, _) in bodies(raw) {
        let payload = ledger.read(|tx| tx.payload(&commit)).unwrap().unwrap();
        out.push(payload.salt.into_bytes());
        let value = payload.value.to_canonical().into_bytes();
        if value.len() > 12 {
            out.push(value);
        }
        out.extend(payload.data);
    }
    out.push(sha(&format!("made-up {name} 2")).to_vec());
    out
}

fn found_in(db: &Path, words: &[u8]) -> Vec<&'static str> {
    ["", "-wal", "-shm"]
        .into_iter()
        .filter(|tail| holds(&db.with_file_name(format!("a.db{tail}")), words))
        .collect()
}

#[test]
fn no_private_byte_is_in_the_files() {
    for sealed in [false, true] {
        let folder = Folder::new(&format!("private-{sealed}"));
        let host = Fake::new("private");
        let db = folder.db();
        let (mut ledger, key) = if sealed {
            let (ledger, _, key) = finished_sealed(&db, &host);
            (ledger, Some(key))
        } else {
            (finished(&db, &host).0, None)
        };
        let raw = Connection::open(&db).unwrap();
        let mut words = private(&mut ledger, &raw, "private");
        assert!(words.len() > 20);
        words.extend(key.iter().map(|key| key.expose().to_vec()));
        words.extend(key.iter().map(|key| hex(key.expose()).into_bytes()));
        let in_log = std::fs::metadata(db.with_file_name("a.db-wal")).unwrap();
        assert!(in_log.len() > 100_000);
        for word in &words {
            let found = found_in(&db, word);
            let shown = String::from_utf8_lossy(word);
            assert_eq!(found.is_empty(), sealed, "{shown:?} in {found:?}");
        }
        let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
        let busy: i64 = raw.query_row(checkpoint, [], |row| row.get(0)).unwrap();
        assert_eq!(busy, 0);
        for word in &words {
            assert_eq!(found_in(&db, word).is_empty(), sealed);
        }
    }
}

#[test]
fn the_export_is_the_one_of_a_plain_ledger() {
    let host = Fake::new("same");
    let folder = Folder::new("same-plain");
    let (mut ledger, run) = finished(&folder.db(), &host);
    host.clock.set(T0 + 90_000_000);
    let plain = ledger.export(&run, &WHOLE).unwrap();

    let host = Fake::new("same");
    let folder = Folder::new("same-sealed");
    let (mut ledger, run, _) = finished_sealed(&folder.db(), &host);
    assert!(ledger.is_sealed());
    ledger.check().unwrap();
    host.clock.set(T0 + 90_000_000);
    let sealed = ledger.export(&run, &WHOLE).unwrap();
    assert_verified(&ledger, &sealed);
    let sealed = String::from_utf8(sealed).unwrap();
    assert!(sealed.contains("INPUTMARK") && sealed.contains("\"enc\":null"));
    assert_eq!(
        sealed.lines().count(),
        plain.split(|b| *b == b'\n').count() - 1
    );
    assert_eq!(sealed.as_bytes(), plain);
}

#[test]
fn every_changed_byte_of_a_payload_is_found() {
    let folder = Folder::new("sealed-bytes");
    let host = Fake::new("sealed-bytes");
    let (mut ledger, _, _) = finished_sealed(&folder.db(), &host);
    let raw = Connection::open(folder.db()).unwrap();
    raw.execute_batch("PRAGMA synchronous = OFF").unwrap();
    let mut tried = 0;
    for of in ["input", "file"] {
        let (commit, _, body) = bodies(&raw).into_iter().find(|one| one.1 == of).unwrap();
        for at in 0..body.len() {
            let mut bad = body.clone();
            bad[at] ^= 1 << (at % 8);
            put(&raw, &commit, &bad);
            let read = reason(ledger.read(|tx| tx.payload(&commit)));
            assert_eq!(read, "payload_mismatch", "{of}, byte {at}");
            tried += 1;
        }
        let longer = [&body[..], b"0"].concat();
        for bad in [&[][..], &body[..10], &body[..24], &body[..40], &longer] {
            put(&raw, &commit, bad);
            assert_eq!(reason(ledger.check()), "payload_mismatch");
        }
        put(&raw, &commit, &body);
        ledger.check().unwrap();
    }
    assert!(tried > 200);
}

#[test]
fn a_row_never_takes_the_place_of_another() {
    let folder = Folder::new("swapped");
    let host = Fake::new("swapped");
    let (mut ledger, run, _) = finished_sealed(&folder.db(), &host);
    let raw = Connection::open(folder.db()).unwrap();
    let all = bodies(&raw);
    let mut same_purpose = 0;
    for pair in all.iter().flat_map(|a| all.iter().map(move |b| (a, b))) {
        let ((one, of, body), (other, other_of, other_body)) = pair;
        if one >= other {
            continue;
        }
        same_purpose += u32::from(of == other_of);
        put(&raw, one, other_body);
        put(&raw, other, body);
        for commit in [one, other] {
            let read = reason(ledger.read(|tx| tx.payload(commit)));
            assert_eq!(read, "payload_mismatch");
        }
        assert_eq!(reason(ledger.check()), "payload_mismatch");
        assert_eq!(reason(ledger.export(&run, &WHOLE)), "payload_mismatch");
        put(&raw, one, body);
        put(&raw, other, other_body);
    }
    assert!(same_purpose > 0);
    for change in ["class = 'public'", "purpose = 'subject'"] {
        let input = &all.iter().find(|one| one.1 == "input").unwrap().0;
        let was = "class = 'confidential', purpose = 'input'";
        for (set, expected) in [(change, "payload_mismatch"), (was, "nothing refused it")] {
            let edit = format!("UPDATE payload SET {set} WHERE digest = ?1");
            raw.execute(&edit, [input]).unwrap();
            assert_eq!(reason(ledger.read(|tx| tx.payload(input))), expected);
        }
    }
    ledger.check().unwrap();
}

#[test]
fn a_changed_payload_that_no_run_cites_is_found() {
    for sealed in [false, true] {
        let folder = Folder::new(&format!("uncited-{sealed}"));
        let host = Fake::new("uncited");
        let mut ledger = if sealed {
            finished_sealed(&folder.db(), &host).0
        } else {
            finished(&folder.db(), &host).0
        };
        let words = json(r#""OFFERMARK""#);
        let slot = ledger
            .write(|tx| tx.offer(Purpose::Card, Class::Internal, &words, None, &json("{}")))
            .unwrap();
        assert_eq!(ledger.read(|tx| tx.cited_by(&slot.commit)), Ok(vec![]));
        ledger.check().unwrap();
        let raw = Connection::open(folder.db()).unwrap();
        let all = bodies(&raw);
        let own = &all.iter().find(|one| one.0 == slot.commit).unwrap().2;
        let other = all.iter().find(|one| one.1 == "card").unwrap();
        assert_ne!(other.0, slot.commit);
        for bad in [&other.2[..], &own[..own.len() - 1], &[]] {
            put(&raw, &slot.commit, bad);
            assert_eq!(reason(ledger.check()), "payload_mismatch");
        }
        put(&raw, &slot.commit, own);
        ledger.check().unwrap();
        for (purpose, expected) in [("x", "payload_mismatch"), ("card", "nothing refused it")] {
            let edit = "UPDATE payload SET purpose = ?2 WHERE digest = ?1";
            raw.execute(edit, (&slot.commit, purpose)).unwrap();
            assert_eq!(reason(ledger.check()), expected);
        }
        ledger.write(|tx| tx.erase(&[&slot.commit], &[])).unwrap();
        assert_eq!(ledger.read(|tx| tx.payload(&slot.commit)), Ok(None));
        ledger.check().unwrap();
    }
}

#[test]
fn no_nonce_is_used_twice() {
    let mut nonces = BTreeSet::new();
    let mut count = 0;
    for name in ["one", "two"] {
        let folder = Folder::new(&format!("nonce-{name}"));
        let host = Fake::new("nonce");
        let (ledger, _, _) = finished_sealed(&folder.db(), &host);
        let raw = Connection::open(folder.db()).unwrap();
        let find = "SELECT secret FROM ledger";
        let secret: Vec<u8> = raw.query_row(find, [], |row| row.get(0)).unwrap();
        let stored = bodies(&raw).into_iter().map(|one| one.2).chain([secret]);
        for body in stored {
            nonces.insert(body[..24].to_vec());
            count += 1;
        }
        drop(ledger);
    }
    assert_eq!(nonces.len(), count);
}

#[test]
fn a_lost_key_erases_nothing() {
    let folder = Folder::new("lost");
    let host = Fake::new("lost");
    let (mut ledger, run, key) = finished_sealed(&folder.db(), &host);
    let request = commit_of(&mut ledger, &run, "command_dispatched", "request");
    erase_by_request(&mut ledger, &[&request], &[&run]).unwrap();
    let input = commit_of(&mut ledger, &run, "run_accepted", "input");
    let events = ledger.read(|tx| tx.events(&run, 0)).unwrap();
    let id = ledger.id().to_owned();
    drop(ledger);

    let other = Key::new(&sha("made-up other key")).unwrap();
    assert_eq!(
        reason(unlock(&folder.db(), &host, &other)),
        "payload_key_lost"
    );

    let mut ledger = locked(&folder.db(), &host);
    assert_eq!((ledger.id(), ledger.is_sealed()), (id.as_str(), true));
    assert_eq!(ledger.read(|tx| tx.events(&run, 0)), Ok(events));
    let state = ledger.read(|tx| Ok(tx.run(&run)?.state()));
    assert_eq!(state, Ok(State::Succeeded));
    assert_eq!(ledger.read(|tx| tx.payload(&request)), Ok(None));
    let lost = "payload_key_lost";
    assert_eq!(reason(ledger.read(|tx| tx.payload(&input))), lost);
    let value = json("{}");
    assert_eq!(reason(ledger.read(|tx| tx.is_value(&input, &value))), lost);
    let operation = |tx: &mut mandate_ledger::Tx<'_>| Ok(tx.operation("a", "b", "c"));
    assert_eq!(reason(ledger.read(operation)), lost);
    let idempotency = |tx: &mut mandate_ledger::Tx<'_>| Ok(tx.idempotency("a", "b", "c"));
    assert_eq!(reason(ledger.read(idempotency)), lost);
    assert_eq!(reason(ledger.write(|tx| accept(tx, "live", "null"))), lost);
    assert_eq!(reason(ledger.write(|tx| tx.halt(true))), lost);
    let erased = erase_by_request(&mut ledger, &[&input], &[&run]);
    assert_eq!(reason(erased), lost);
    assert_eq!(reason(ledger.check()), lost);

    assert_eq!(reason(ledger.export(&run, &WHOLE)), lost);
    let some = |of: Purpose, _: Class| of == Purpose::Input;
    let some = Export {
        files: true,
        withhold: Some(&some),
    };
    assert_eq!(reason(ledger.export(&run, &some)), lost);
    let all = |_: Purpose, _: Class| true;
    let all = Export {
        files: true,
        withhold: Some(&all),
    };
    let export = ledger.export(&run, &all).unwrap();
    assert_verified(&ledger, &export);
    let export = String::from_utf8(export).unwrap();
    assert_eq!(export.matches("\"state\":\"erased\"").count(), 1);
    assert_eq!(export.matches("\"state\":\"present\"").count(), 0);
    assert!(export.matches("\"state\":\"withheld\"").count() > 5);
    drop(ledger);

    let mut ledger = unlock(&folder.db(), &host, &key).unwrap();
    ledger.check().unwrap();
    assert!(ledger.read(|tx| tx.payload(&input)).unwrap().is_some());
}

#[test]
fn runs_are_stopped_without_the_key() {
    let folder = Folder::new("stopped");
    let host = Fake::new("stopped");
    let (mut ledger, ended, key) = finished_sealed(&folder.db(), &host);
    let run = ledger.write(|tx| accept(tx, "test", "null")).unwrap();
    drop(ledger);
    let mut ledger = locked(&folder.db(), &host);
    assert_eq!(reason(ledger.stop(Some(&ended))), "run_ended");
    assert_eq!(reason(ledger.stop(Some("run_made_up"))), "unknown_run");
    for _ in 0..2 {
        ledger.stop(Some(&run)).unwrap();
        ledger.stop(None).unwrap();
    }
    drop(ledger);
    let mut ledger = unlock(&folder.db(), &host, &key).unwrap();
    ledger.check().unwrap();
    let events = ledger.read(|tx| tx.events(&run, 0)).unwrap();
    let asked = events.iter().filter(|(event, _)| {
        event
            .to_canonical()
            .contains("\"type\":\"cancel_requested\"")
    });
    assert_eq!(asked.count(), 1);
    assert_eq!(ledger.read(|tx| tx.is_halted()), Ok(true));
}

#[test]
fn damage_is_not_taken_for_a_lost_key() {
    let folder = Folder::new("damaged");
    let host = Fake::new("damaged");
    let (ledger, _, key) = finished_sealed(&folder.db(), &host);
    drop(ledger);
    let copy = folder.path().join("copy.db");
    let flipped = "UPDATE ledger SET secret = CAST(substr(secret, 1, 64) || 'changed.' AS BLOB)";
    for (edit, with_key, without) in [
        (flipped, "ledger_identity", "ledger_identity"),
        (
            "UPDATE ledger SET secret = zeroblob(32)",
            "ledger_identity",
            "ledger_identity",
        ),
        (
            "UPDATE event SET type = 'x_a' WHERE type = 'command_completed'",
            "hash_mismatch",
            "hash_mismatch",
        ),
        (
            "UPDATE payload SET body = NULL, erased = 1 WHERE purpose = 'input'",
            "erasure_unrecorded",
            "erasure_unrecorded",
        ),
        (
            "UPDATE payload SET class = 'public' WHERE purpose = 'card'",
            "payload_mismatch",
            "payload_mismatch",
        ),
        ("DELETE FROM operation", "owner_mismatch", "owner_mismatch"),
        (
            "UPDATE payload SET body = zeroblob(200) WHERE purpose = 'input'",
            "payload_mismatch",
            "payload_key_lost",
        ),
    ] {
        std::fs::copy(folder.db(), &copy).unwrap();
        let raw = Connection::open(&copy).unwrap();
        raw.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA journal_mode = DELETE")
            .unwrap();
        raw.execute_batch(edit).unwrap();
        drop(raw);
        for (access, expected) in [(Access::Key(&key), with_key), (Access::KeyLost, without)] {
            let opened = Ledger::open_as(&copy, &host, access, BUSY_WAIT);
            let found = opened.and_then(|mut ledger| ledger.check());
            assert_eq!(reason(found), expected, "{edit}");
        }
    }
}

#[test]
fn a_key_that_is_not_kept_seals_nothing() {
    let folder = Folder::new("not-kept");
    let host = Fake::new("not-kept");
    let db = folder.db();
    let another = |_: &str, _: &Key| Ok(Key::new(&sha("made-up other key")).unwrap());
    let made = Ledger::create_sealed(&db, &host, another);
    assert_eq!(reason(made), "payload_key_not_kept");
    let made = Ledger::create_sealed(&db, &host, |_, _| Err("vault_locked"));
    assert_eq!(reason(made), "vault_locked");
    assert_eq!(std::fs::metadata(&db).unwrap().len(), 4096);
    assert_eq!(reason(Ledger::standing(&db)), "no_ledger");
    assert_eq!(reason(Ledger::open(&db, &host)), "no_ledger");

    let mut named = String::new();
    let ledger = Ledger::create_sealed(&db, &host, |id, key| {
        named = id.to_owned();
        assert_eq!(reason(Ledger::standing(&db)), "no_ledger");
        Ok(Key::new(key.expose()).unwrap())
    });
    assert_eq!(ledger.unwrap().id(), named);
}

#[test]
fn a_ledger_never_gets_another_key() {
    let folder = Folder::new("one-key");
    let host = Fake::new("one-key");
    let db = folder.db();
    let (ledger, _, key) = finished_sealed(&db, &host);
    let id = ledger.id().to_owned();
    drop(ledger);
    let plain = folder.path().join("plain.db");
    drop(finished(&plain, &host));
    for path in [&db, &plain] {
        let before = std::fs::read(path).unwrap();
        let made = Ledger::create_sealed(path, &host, |_, _| panic!("a key was made"));
        assert_eq!(reason(made), "ledger_exists");
        assert_eq!(std::fs::read(path).unwrap(), before);
    }
    let found = Ledger::standing(&db).unwrap();
    assert_eq!(found, Standing { id, sealed: true });
    assert!(!Ledger::standing(&plain).unwrap().sealed);
    unlock(&db, &host, &key).unwrap().check().unwrap();
}

#[test]
fn a_ledger_is_opened_as_what_it_is() {
    let folder = Folder::new("kinds");
    let host = Fake::new("kinds");
    let db = folder.db();
    let (ledger, _, key) = finished_sealed(&db, &host);
    drop(ledger);
    assert_eq!(reason(Ledger::open(&db, &host)), "payload_key_needed");
    assert_eq!(reason(Ledger::create(&db, &host)), "payload_key_needed");
    let foreign = Fake::new("kinds").other_key();
    assert_eq!(reason(unlock(&db, &foreign, &key)), "foreign_ledger_key");
    let plain = folder.path().join("plain.db");
    drop(finished(&plain, &host));
    for access in [Access::Key(&key), Access::KeyLost] {
        let opened = Ledger::open_as(&plain, &host, access, BUSY_WAIT);
        assert_eq!(reason(opened), "ledger_not_sealed");
    }
    assert!(!Ledger::open(&plain, &host).unwrap().is_sealed());
}

#[test]
fn a_ledger_of_a_trial_version_is_refused_by_name() {
    let folder = Folder::new("trial");
    let host = Fake::new("trial");
    let db = folder.db();
    drop(finished(&db, &host));
    let raw = Connection::open(&db).unwrap();
    raw.execute_batch("PRAGMA user_version = 1").unwrap();
    drop(raw);
    assert_eq!(reason(Ledger::standing(&db)), "old_ledger");
    assert_eq!(reason(Ledger::open(&db, &host)), "old_ledger");
    assert_eq!(reason(Ledger::create(&db, &host)), "old_ledger");
    let made = Ledger::create_sealed(&db, &host, |_, _| panic!("a key was made"));
    assert_eq!(reason(made), "old_ledger");
}

#[test]
fn an_erasure_leaves_no_sealed_byte_in_the_files() {
    let folder = Folder::new("sealed-erase");
    let host = Fake::new("sealed-erase");
    let (mut ledger, run, _) = finished_sealed(&folder.db(), &host);
    let input = commit_of(&mut ledger, &run, "run_accepted", "input");
    let raw = Connection::open(folder.db()).unwrap();
    let body = bodies(&raw).into_iter().find(|one| one.0 == input);
    drop(raw);
    let body = body.unwrap().2;
    assert!(!found_in(&folder.db(), &body[..64]).is_empty());
    erase_by_request(&mut ledger, &[&input], &[&run]).unwrap();
    assert_eq!(ledger.scrub(), Ok(true));
    assert!(found_in(&folder.db(), &body[..64]).is_empty());
    assert_eq!(ledger.read(|tx| tx.payload(&input)), Ok(None));
    ledger.check().unwrap();
    let export = ledger.export(&run, &WHOLE).unwrap();
    assert_verified(&ledger, &export);
    let export = String::from_utf8(export).unwrap();
    assert_eq!(export.matches("\"state\":\"erased\"").count(), 1);
}

#[test]
fn a_sealed_ledger_is_made_once_by_many_at_once() {
    let folder = Folder::new("sealed-race");
    let start = std::sync::Barrier::new(6);
    for round in 0..40 {
        let path = folder.path().join(format!("{round}.db"));
        let ids: BTreeSet<String> = std::thread::scope(|scope| {
            let made: Vec<_> = (0..6)
                .map(|n| {
                    let (start, path) = (&start, &path);
                    scope.spawn(move || {
                        let host = Fake::new(&format!("sealed {round} {n}"));
                        start.wait();
                        let mut ledger = enter(path, &host).unwrap();
                        ledger
                            .write(|tx| {
                                let run = accept(tx, "dry_run", "null")?;
                                tx.append(&run, "run_cancelled", json("{}"))
                            })
                            .unwrap();
                        ledger.id().to_owned()
                    })
                })
                .collect();
            made.into_iter().map(|one| one.join().unwrap()).collect()
        });
        assert_eq!(ids.len(), 1);
        let host = Fake::new("sealed reader");
        let mut ledger = enter(&path, &host).unwrap();
        ledger.check().unwrap();
        assert_eq!(ledger.read(|tx| tx.runs(None)).unwrap().len(), 6);
    }
}

#[test]
fn a_key_is_32_bytes_and_is_not_printed() {
    assert!(Key::new(&[7; 31]).is_none() && Key::new(&[7; 33]).is_none());
    let key = Key::new(&[7; 32]).unwrap();
    assert_eq!(key.expose(), &[7; 32]);
    assert_eq!(format!("{key:?}"), "Key(..)");
    assert_eq!(format!("{:?}", Access::Key(&key)), "Key(Key(..))");
}
