//! Several processes on one ledger, and processes that die: at every write
//! to its files, at any moment, on a full disk and on a disk that fails.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use common::*;
use mandate_ledger::{Class, Error, Ledger, Purpose, State};

const WORK: &str = "LEDGER_WORK";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Sealed,
}
use Kind::{Plain, Sealed};

impl Kind {
    fn enter<'h>(self, db: &Path, host: &'h Fake) -> Result<Ledger<'h>, Error> {
        match self {
            Plain => Ledger::create(db, host),
            Sealed => enter(db, host),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Plain => "plain",
            Sealed => "sealed",
        }
    }
}

fn say(line: &str) {
    let mut out = std::io::stdout();
    out.write_all(format!("\n@{line}\n").as_bytes()).unwrap();
    out.flush().unwrap();
}

fn worker(kind: Kind, db: &Path, work: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "the_work_of_a_child_process",
            "--ignored",
            "--nocapture",
        ])
        .env(WORK, work)
        .env("LEDGER_DB", db)
        .env("LEDGER_KIND", kind.name())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn said(output: &Output) -> Vec<String> {
    lines_said(&String::from_utf8_lossy(&output.stdout))
}

fn lines_said(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix('@'))
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "the other tests start it as a process of its own"]
fn the_work_of_a_child_process() {
    let Ok(work) = std::env::var(WORK) else {
        return;
    };
    let db = std::path::PathBuf::from(std::env::var("LEDGER_DB").unwrap());
    let sealed = std::env::var("LEDGER_KIND").unwrap() == Sealed.name();
    let kind = if sealed { Sealed } else { Plain };
    let host = Fake::real();
    let done = match work.as_str() {
        "drive" => drive_one(kind, &db, &host),
        "many" => drive_many(kind, &db, &host),
        "erase" => erase_input(kind, &db, &host),
        _ => race(kind, &db, &host),
    };
    if let Err(error) = done {
        say(&format!("error {}", error.reason()));
    }
}

fn drive_one(kind: Kind, db: &Path, host: &Fake) -> Result<(), Error> {
    let mut ledger = kind.enter(db, host)?;
    let world = db.with_file_name("world.txt");
    let send = |key: &str| {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&world)
            .unwrap();
        file.write_all(format!("{key}\n").as_bytes()).unwrap();
    };
    drive(&mut ledger, say, send)?;
    say("end");
    Ok(())
}

fn erase_input(kind: Kind, db: &Path, host: &Fake) -> Result<(), Error> {
    let mut ledger = kind.enter(db, host)?;
    let run = ledger.read(|tx| tx.runs(None))?[0].run.clone();
    let input = commit_of(&mut ledger, &run, "run_accepted", "input");
    erase_by_request(&mut ledger, &[&input], &[&run])?;
    say("end");
    Ok(())
}

fn drive_many(kind: Kind, db: &Path, host: &Fake) -> Result<(), Error> {
    let mut ledger = kind.enter(db, host)?;
    loop {
        let hash = ledger.write(|tx| {
            let run = accept(tx, "dry_run", "null")?;
            tx.append(&run, "run_cancelled", json("{}"))
        })?;
        say(&hash);
    }
}

/// Asks again as long as the ledger is busy: on a slow disk no other process may
/// have stored anything during a whole wait.
fn patient<T>(mut work: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    loop {
        match work() {
            Err(Error::Busy) => {}
            done => return done,
        }
    }
}

fn race(kind: Kind, db: &Path, host: &Fake) -> Result<(), Error> {
    let me = std::process::id().to_string();
    let mut ledger = patient(|| kind.enter(db, host))?;
    for _ in 0..4 {
        patient(|| ledger.write(|tx| accept(tx, "dry_run", "null")))?;
    }
    for info in patient(|| ledger.read(|tx| tx.runs(Some(State::Accepted))))? {
        match patient(|| ledger.write(|tx| tx.acquire(&info.run, &me, "start", i64::MAX))) {
            Ok(1) => say(&format!("lease {}", info.run)),
            Ok(fence) => say(&format!("wrong fence {fence}")),
            Err(Error::Refused(reason)) if reason == "run_is_driven" => {}
            Err(error) => return Err(error),
        }
    }
    for n in 0..20 {
        let claimed = patient(|| {
            ledger.write(|tx| {
                let run = accept(tx, "dry_run", "null")?;
                tx.acquire(&run, &me, "start", 0)?;
                tx.append(&run, "run_running", json("{}"))?;
                let key = tx.operation("made-up", "fs.write_new", &n.to_string());
                if tx.owner(&key)?.is_some() {
                    return Ok(false);
                }
                let params = tx.keep(Purpose::Params, Class::Public, &json("{}"))?;
                let params = params.json().to_canonical();
                let data = format!(r#"{{"command":"/w","operation":"{key}","params":{params}}}"#);
                tx.append(&run, "operation_claimed", json(&data))?;
                Ok(true)
            })
        })?;
        if claimed {
            say(&format!("claim {n}"));
        }
    }
    say("end");
    Ok(())
}

#[test]
fn several_processes_share_one_ledger() {
    share(Plain);
}

#[test]
fn several_processes_share_one_sealed_ledger() {
    share(Sealed);
}

fn share(kind: Kind) {
    let folder = Folder::new(&format!("race-{}", kind.name()));
    let children: Vec<_> = (0..5)
        .map(|_| worker(kind, &folder.db(), "race").spawn().unwrap())
        .collect();
    let mut heard = BTreeMap::new();
    for child in children {
        let output = child.wait_with_output().unwrap();
        let lines = said(&output);
        assert_eq!(lines.last().map(String::as_str), Some("end"), "{lines:?}");
        for line in lines.into_iter().filter(|line| line != "end") {
            *heard.entry(line).or_insert(0) += 1;
        }
    }
    assert!(heard.values().all(|n| *n == 1), "{heard:?}");
    let claims = heard
        .keys()
        .filter(|line| line.starts_with("claim "))
        .count();
    assert_eq!(claims, 20);
    assert!(heard.keys().any(|line| line.starts_with("lease ")));
    let host = Fake::real();
    let mut ledger = kind.enter(&folder.db(), &host).unwrap();
    ledger.check().unwrap();
    assert_eq!(ledger.read(|tx| tx.runs(None)).unwrap().len(), 5 * 24);
}

#[test]
fn a_process_killed_at_any_moment_loses_nothing_it_was_told() {
    kill(Plain);
}

#[test]
fn a_process_killed_with_a_sealed_ledger_loses_nothing_it_was_told() {
    kill(Sealed);
}

fn kill(kind: Kind) {
    let folder = Folder::new(&format!("killed-{}", kind.name()));
    let host = Fake::real();
    drop(kind.enter(&folder.db(), &host).unwrap());
    let mut told = vec![];
    for round in 0..25_u64 {
        let mut child = worker(kind, &folder.db(), "many").spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut text = String::new();
        if round % 2 == 0 {
            std::thread::sleep(Duration::from_millis(40 + round * 7));
        } else {
            while !text.lines().any(|line| line.starts_with('@')) {
                assert!(out.read_line(&mut text).unwrap() > 0, "{text}");
            }
            std::thread::sleep(Duration::from_millis(round * 7));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        out.read_to_string(&mut text).unwrap();
        told.extend(lines_said(&text));
    }
    let mut ledger = kind.enter(&folder.db(), &host).unwrap();
    ledger.check().unwrap();
    let mut stored = std::collections::BTreeSet::new();
    let runs = ledger.read(|tx| tx.runs(None)).unwrap();
    for info in &runs {
        assert_eq!(info.state, "cancelled");
        let events = ledger.read(|tx| tx.events(&info.run, 0)).unwrap();
        stored.extend(events.into_iter().map(|(_, hash)| hash));
    }
    println!(
        "{} commits were answered, {} runs are stored",
        told.len(),
        runs.len()
    );
    assert!(told.len() > 10);
    assert!(told.iter().all(|hash| stored.contains(hash)));
}

#[cfg(target_os = "linux")]
mod boundaries {
    use super::*;
    use mandate_ledger::Export;

    fn library(folder: &Folder) -> std::path::PathBuf {
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/boundary.c");
        let library = folder.path().join("boundary.so");
        let made = Command::new("cc")
            .args(["-O1", "-shared", "-fPIC", "-o"])
            .arg(&library)
            .args([source, "-ldl"])
            .status()
            .unwrap();
        assert!(made.success());
        library
    }

    /// What a worker said, and whether it lived to its end.
    fn run(
        library: &Path,
        kind: Kind,
        db: &Path,
        work: &str,
        how: &str,
        at: u32,
    ) -> (Vec<String>, bool) {
        let output = worker(kind, db, work)
            .env("LD_PRELOAD", library)
            .env("BOUNDARY_HOW", how)
            .env("BOUNDARY_AT", at.to_string())
            .output()
            .unwrap();
        (said(&output), output.status.success())
    }

    fn boundaries(library: &Path, tools: &Folder, kind: Kind, db: &Path, work: &str) -> u32 {
        let count = tools.path().join("count");
        let whole = worker(kind, db, work)
            .env("LD_PRELOAD", library)
            .env("BOUNDARY_COUNT", &count)
            .output()
            .unwrap();
        assert_eq!(said(&whole).last().map(String::as_str), Some("end"));
        std::fs::read_to_string(count).unwrap().parse().unwrap()
    }

    /// Another process finishes the run, and nothing that was told is lost.
    fn recovers(kind: Kind, db: &Path, lines: &[String], what: &str) {
        let next = worker(kind, db, "drive").output().unwrap();
        let next = said(&next);
        assert_eq!(
            next.last().map(String::as_str),
            Some("end"),
            "{what}: {next:?}"
        );
        let host = Fake::real();
        let mut ledger = kind.enter(db, &host).unwrap();
        ledger
            .check()
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        let runs = ledger.read(|tx| tx.runs(None)).unwrap();
        assert_eq!(runs.len(), 1, "{what}");
        assert_eq!(runs[0].state, "succeeded", "{what}");
        let events = ledger.read(|tx| tx.events(&runs[0].run, 0)).unwrap();
        for hash in lines.iter().filter(|line| line.starts_with("sha256:")) {
            assert!(events.iter().any(|(_, stored)| stored == hash), "{what}");
        }
        let export = ledger.export(&runs[0].run, &Export::default()).unwrap();
        assert_verified(&ledger, &export);
        let world = std::fs::read_to_string(db.with_file_name("world.txt")).unwrap();
        let mut keys: Vec<&str> = world.lines().collect();
        keys.dedup();
        assert_eq!(keys.len(), 1, "{what}");
    }

    fn sweep(
        kind: Kind,
        name: &str,
        how: &'static str,
        every: u32,
        judge: impl Fn(&[String], bool, u32) + Sync,
    ) {
        let name = &format!("{name}-{}", kind.name());
        let tools = Folder::new(&format!("{name}-tools"));
        let library = library(&tools);
        let folder = Folder::new(&format!("{name}-count"));
        let all = boundaries(&library, &tools, kind, &folder.db(), "drive");
        println!(
            "{} {how}: {all} writes and syncs, one of {every} tried",
            kind.name()
        );
        assert!(all > 50);
        let tried: Vec<u32> = (1..=all).filter(|at| at % every == 0).collect();
        std::thread::scope(|scope| {
            for part in 0..4 {
                let (library, judge) = (&library, &judge);
                let mine = tried.iter().skip(part).step_by(4);
                scope.spawn(move || {
                    for at in mine {
                        let folder = Folder::new(&format!("{name}-{at}"));
                        let (lines, lived) = run(library, kind, &folder.db(), "drive", how, *at);
                        judge(&lines, lived, *at);
                        recovers(kind, &folder.db(), &lines, &format!("{how} at {at}"));
                    }
                });
            }
        });
    }

    fn died(lines: &[String], lived: bool, at: u32) {
        assert!(!lived, "nothing died at {at}");
        let failed = lines.iter().any(|line| line.starts_with("error"));
        assert!(!failed, "{lines:?}");
    }

    #[test]
    fn a_death_before_any_write_is_recovered() {
        die_before(Plain);
    }

    #[test]
    fn a_death_before_any_write_is_recovered_when_sealed() {
        die_before(Sealed);
    }

    fn die_before(kind: Kind) {
        sweep(kind, "before", "before", 1, died);
    }

    #[test]
    fn a_death_in_the_middle_of_any_write_is_recovered() {
        die_within(Plain);
    }

    #[test]
    fn a_death_in_the_middle_of_any_write_is_recovered_when_sealed() {
        die_within(Sealed);
    }

    fn die_within(kind: Kind) {
        sweep(kind, "torn", "torn", 1, died);
    }

    #[test]
    fn a_full_disk_stops_by_its_name() {
        fill(Plain);
    }

    #[test]
    fn a_full_disk_stops_by_its_name_when_sealed() {
        fill(Sealed);
    }

    fn fill(kind: Kind) {
        sweep(kind, "full", "full", 5, |lines, _, at| {
            let end = lines.last().map(String::as_str);
            let named = matches!(end, Some("error disk_full" | "end"));
            assert!(named, "{at}: {lines:?}");
        });
    }

    #[test]
    fn a_disk_that_cannot_sync_never_gets_a_yes() {
        fail_sync(Plain);
    }

    #[test]
    fn a_disk_that_cannot_sync_never_gets_a_yes_when_sealed() {
        fail_sync(Sealed);
    }

    fn fail_sync(kind: Kind) {
        sweep(kind, "sync", "sync", 5, |lines, _, at| {
            let end = lines.last().map(String::as_str);
            let named = ["error commit_unanswered", "error storage_error", "end"];
            let named = end.is_some_and(|end| named.contains(&end));
            assert!(named, "{at}: {lines:?}");
        });
    }

    #[test]
    fn an_erasure_that_dies_is_finished_by_the_next_opening() {
        die_erasing(Plain);
    }

    #[test]
    fn an_erasure_that_dies_is_finished_by_the_next_opening_when_sealed() {
        die_erasing(Sealed);
    }

    fn die_erasing(kind: Kind) {
        let tools = Folder::new(&format!("erasing-tools-{}", kind.name()));
        let library = library(&tools);
        let ready = Folder::new(&format!("erasing-ready-{}", kind.name()));
        let host = Fake::real();
        let mut ledger = kind.enter(&ready.db(), &host).unwrap();
        let one = drive(&mut ledger, |_| {}, |_| {}).unwrap();
        let input = commit_of(&mut ledger, &one, "run_accepted", "input");
        let id = ledger.id().to_owned();
        drop(ledger);
        let raw = rusqlite::Connection::open(ready.db()).unwrap();
        let find = "SELECT body FROM payload WHERE digest = ?1";
        let stored: Vec<u8> = raw.query_row(find, [&input], |row| row.get(0)).unwrap();
        drop(raw);
        let folder = Folder::new(&format!("erasing-{}", kind.name()));
        let again = || {
            for tail in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(folder.path().join(format!("a.db{tail}")));
            }
            std::fs::copy(ready.db(), folder.db()).unwrap();
            if kind == Sealed {
                std::fs::copy(key_file(&ready.db(), &id), key_file(&folder.db(), &id)).unwrap();
            }
        };
        again();
        let all = boundaries(&library, &tools, kind, &folder.db(), "erase");
        println!("an erasure has {all} writes and syncs");
        let mut erased = 0;
        for at in 1..=all {
            again();
            let (_, lived) = run(&library, kind, &folder.db(), "erase", "torn", at);
            assert!(!lived, "nothing died at {at}");
            let mut ledger = kind.enter(&folder.db(), &host).unwrap();
            assert_eq!(ledger.scrub(), Ok(true));
            ledger.check().unwrap();
            let is_erased = ledger.read(|tx| tx.payload(&input)).unwrap().is_none();
            let left = ["a.db", "a.db-wal"]
                .iter()
                .any(|name| holds(&folder.path().join(name), &stored[..64]));
            assert_eq!(left, !is_erased, "at {at}");
            erased += u32::from(is_erased);
        }
        assert!(erased > 10 && erased < all, "{erased} of {all}");
    }
}
