//! The host with the reference test adapter as a real process.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::Folder;
use mandate_host::Refused;
use mandate_host::adapter::{Host, Outcome, Pin, Reconciled, Server, target};
use mandate_host::guard::Guard;
use mandate_lang::canonical::{digest, raw_digest};
use mandate_runtime::Json;

const ADAPTER: &str = env!("CARGO_BIN_EXE_mandate-test-adapter");
const GUARD: &str = env!("CARGO_BIN_EXE_mandate-guard");
const OPERATIONS: &str = include_str!("../test-adapter/operations.json");
const KEY: &str = "hmac-sha256:made-up";

fn json(text: &str) -> Json {
    Json::read(text.as_bytes()).unwrap()
}

struct Setup {
    folder: Folder,
    program: PathBuf,
    manifest: String,
    pin: Pin,
    entries: BTreeMap<String, String>,
}

fn pin(manifest: &str) -> Pin {
    Pin {
        name: "adapters.reference".to_owned(),
        version: "1.0".to_owned(),
        manifest: digest("mandate/adapter/1.0", &json(manifest)),
    }
}

impl Setup {
    fn new() -> Setup {
        Setup::with(OPERATIONS)
    }

    fn with(operations: &str) -> Setup {
        let folder = Folder::new();
        fs::create_dir(folder.path().join("record")).unwrap();
        let program = folder.path().join("adapter program");
        fs::copy(ADAPTER, &program).unwrap();
        let bytes = fs::read(&program).unwrap();
        let manifest = format!(
            r#"{{"format":"mandate/adapter/1.0","name":"adapters.reference","version":"1.0",
            "targets":{{"{}":{{"bytes":{},"digest":"{}"}}}},"operations":{operations},
            "destinations":[],"secrets":["RECORD_FOLDER"],"isolation":"defined"}}"#,
            target(),
            bytes.len(),
            raw_digest(&bytes)
        );
        let entries = BTreeMap::from([("RECORD_FOLDER".to_owned(), "made-up entry".to_owned())]);
        Setup {
            pin: pin(&manifest),
            folder,
            program,
            manifest,
            entries,
        }
    }

    fn record(&self) -> PathBuf {
        self.folder.path().join("record")
    }

    fn lines(&self) -> usize {
        fs::read_to_string(self.record().join("record"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn start(&self) -> Result<Server, Refused> {
        let guard = Guard {
            program: GUARD.into(),
            args: Vec::new(),
        };
        let host = Host::open(&self.folder.path().join("host"), guard)?;
        let record = self.record().to_str().unwrap().to_owned();
        let safe = |entry: &str| (entry == "made-up entry").then(|| record.clone());
        host.start(
            &self.pin,
            self.manifest.as_bytes(),
            &self.program,
            &self.entries,
            &safe,
        )
    }

    fn refused(&self) -> &'static str {
        match self.start() {
            Ok(_) => panic!("the adapter was started"),
            Err(refused) => refused.reason,
        }
    }
}

fn pay(server: &mut Server, how: &str) -> Outcome {
    let input = format!(r#"{{"amount":"12.5","do":"{how}"}}"#);
    server.call("pay", &json(&input), None)
}

fn line(n: u32) -> Json {
    json(&format!(r#"{{"line":{n}}}"#))
}

#[test]
fn every_class_of_operation_is_called() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    let echo = json(r#"{"text":"Ödenecek ı \u0000 1"}"#);
    assert_eq!(
        server.call("echo", &echo, None),
        Outcome::Done(echo.clone())
    );
    let write = json(r#"{"amount":"750","no":"A-1"}"#);
    assert_eq!(
        server.reconcile("book", &json(r#"{"no":"A-1"}"#), KEY),
        Reconciled::NotApplied
    );
    assert_eq!(
        server.call("put", &write, Some(KEY)),
        Outcome::Done(line(1))
    );
    assert_eq!(
        server.call("put", &write, Some(KEY)),
        Outcome::Done(line(1))
    );
    assert_eq!(
        server.call("book", &write, Some("hmac-sha256:other")),
        Outcome::Done(line(2))
    );
    let find = json(r#"{"no":"A-1"}"#);
    assert_eq!(
        server.reconcile("book", &find, "hmac-sha256:other"),
        Reconciled::Applied(line(2))
    );
    assert_eq!(pay(&mut server, ""), Outcome::Done(line(3)));
    assert_eq!(pay(&mut server, "says"), Outcome::Done(line(4)));
    assert_eq!(setup.lines(), 4);
}

#[test]
fn an_adapter_that_is_not_the_pinned_one_is_not_started() {
    let mut setup = Setup::new();
    setup.manifest = setup.manifest.replace("3000", "3001");
    assert_eq!(setup.refused(), "adapter_mismatch");

    let mut setup = Setup::new();
    setup.pin.version = "1.1".to_owned();
    assert_eq!(setup.refused(), "adapter_mismatch");

    let setup = Setup::new();
    let mut bytes = fs::read(&setup.program).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&setup.program, &bytes).unwrap();
    assert_eq!(setup.refused(), "adapter_target");
    bytes.push(0);
    fs::write(&setup.program, &bytes).unwrap();
    assert_eq!(setup.refused(), "adapter_target");

    let mut setup = Setup::new();
    let other = if target() == "linux-aarch64" {
        "linux-x86_64"
    } else {
        "linux-aarch64"
    };
    setup.manifest = setup.manifest.replace(&target(), other);
    setup.pin = pin(&setup.manifest);
    assert_eq!(setup.refused(), "adapter_target");
}

#[test]
fn the_copy_that_is_started_is_compared_each_time() {
    let setup = Setup::new();
    drop(setup.start().unwrap());
    let programs = setup.folder.path().join("host").join("programs");
    let copy = fs::read_dir(&programs)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(&copy).unwrap();
    fs::write(&copy, "made-up").unwrap();
    let mut server = setup.start().unwrap();
    assert_eq!(pay(&mut server, ""), Outcome::Done(line(1)));
    drop(server);
    let work = setup.folder.path().join("host").join("work");
    assert_eq!(fs::read_dir(work).unwrap().count(), 0);
}

#[test]
fn other_tools_and_loose_schemas_are_refused() {
    let less = Setup::with(&OPERATIONS.replacen(r#""minimum":1"#, r#""minimum":0"#, 1));
    assert_eq!(less.refused(), "adapter_tools");
    let renamed = Setup::with(&OPERATIONS.replace(r#""pay""#, r#""pays""#));
    assert_eq!(renamed.refused(), "adapter_tools");
    let number = OPERATIONS.replacen(
        r#""amount":{"type":"string"}"#,
        r#""amount":{"type":"number"}"#,
        1,
    );
    assert_eq!(Setup::with(&number).refused(), "adapter_schema");
}

#[test]
fn an_adapter_gets_its_secrets_and_nothing_else() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    let ask = json(r#"{"text":"","do":"environment"}"#);
    let Outcome::Done(Json::Object(answer)) = server.call("echo", &ask, None) else {
        panic!("no answer");
    };
    let Some(Json::Text(text)) = answer.get("text") else {
        panic!("no text");
    };
    let text = text.replace("SystemRoot,", "").replace(",SystemRoot", "");
    assert_eq!(text, "RECORD_FOLDER args=0 files=0");

    let mut setup = Setup::new();
    setup.entries.insert("OTHER".to_owned(), "x".to_owned());
    assert_eq!(setup.refused(), "adapter_secret");
    setup.entries.clear();
    assert_eq!(setup.refused(), "adapter_secret");
    setup
        .entries
        .insert("RECORD_FOLDER".to_owned(), "no such entry".to_owned());
    assert_eq!(setup.refused(), "missing_secret");
    setup.manifest = setup.manifest.replace("RECORD_FOLDER", "LD_PRELOAD");
    setup.pin = pin(&setup.manifest);
    setup.entries = BTreeMap::from([("LD_PRELOAD".to_owned(), "made-up entry".to_owned())]);
    assert_eq!(setup.refused(), "adapter_secret");
}

#[test]
fn what_the_host_can_see_is_wrong_is_not_sent() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    let write = json(r#"{"amount":"1","no":"A-1"}"#);
    let mut call = |name: &str, input: &Json, key: Option<&str>| server.call(name, input, key);
    assert_eq!(
        call("take", &write, None),
        Outcome::NotSent("unknown_operation")
    );
    assert_eq!(
        call("pay", &write, None),
        Outcome::NotSent("invalid_parameters")
    );
    let number = json(r#"{"amount":1}"#);
    assert_eq!(
        call("pay", &number, None),
        Outcome::NotSent("invalid_parameters")
    );
    assert_eq!(call("book", &write, None), Outcome::NotSent("key"));
    let plain = json(r#"{"amount":"1"}"#);
    assert_eq!(call("pay", &plain, Some(KEY)), Outcome::NotSent("key"));
    let long = json(&format!(
        r#"{{"amount":"1","pad":"{}"}}"#,
        "x".repeat(4 << 20)
    ));
    assert_eq!(call("pay", &long, None), Outcome::NotSent("request_size"));
    assert_eq!(call("pay", &plain, None), Outcome::Done(line(1)));
}

#[test]
fn only_the_typed_answer_proves_that_nothing_was_done() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    assert_eq!(
        pay(&mut server, "refuse"),
        Outcome::NotApplied("closed".to_owned())
    );
    for how in ["refuse_unknown", "refuse_and_more", "refuse_in_words"] {
        assert_eq!(
            pay(&mut server, how),
            Outcome::Unknown("adapter_error"),
            "{how}"
        );
    }
    assert_eq!(setup.lines(), 0);
    assert_eq!(
        pay(&mut server, "error_before"),
        Outcome::Unknown("adapter_error")
    );
    assert_eq!(setup.lines(), 0);
    assert_eq!(
        pay(&mut server, "error_after"),
        Outcome::Unknown("adapter_error")
    );
    assert_eq!(setup.lines(), 1);
}

#[test]
fn a_connection_that_fails_after_the_send_leaves_the_outcome_unknown() {
    for (how, reason, applied) in [
        ("die_before", "adapter_closed", 0),
        ("die_after", "adapter_closed", 1),
        ("silent", "adapter_time", 0),
        ("flood", "adapter_output", 1),
        ("garbage", "adapter_protocol", 1),
        ("fraction", "adapter_answer", 1),
        ("other_id", "adapter_protocol", 1),
        ("asks", "adapter_protocol", 1),
    ] {
        let setup = Setup::new();
        let mut server = setup.start().unwrap();
        let from = Instant::now();
        assert_eq!(pay(&mut server, how), Outcome::Unknown(reason), "{how}");
        assert!(from.elapsed() < Duration::from_secs(8), "{how}");
        assert_eq!(setup.lines(), applied, "{how}");
        if how != "fraction" {
            assert_eq!(
                pay(&mut server, ""),
                Outcome::NotSent("adapter_closed"),
                "{how}"
            );
            assert_eq!(setup.lines(), applied, "{how}");
        }
    }
}

#[test]
fn an_adapter_that_never_stops_writing_cannot_hold_the_host() {
    let operations = OPERATIONS
        .replace(
            r#""output_bytes": 4096"#,
            r#""output_bytes": 1099511627776"#,
        )
        .replace(r#""time_ms": 3000"#, r#""time_ms": 500"#);
    for how in ["flood", "chatter"] {
        let setup = Setup::with(&operations);
        let mut server = setup.start().unwrap();
        let from = Instant::now();
        assert_eq!(
            pay(&mut server, how),
            Outcome::Unknown("adapter_time"),
            "{how}"
        );
        assert!(from.elapsed() < Duration::from_secs(4), "{how}");
    }
}

#[test]
fn what_a_killed_host_left_does_not_reach_a_later_one() {
    let setup = Setup::new();
    let host = setup.folder.path().join("host");
    fs::create_dir_all(host.join("programs")).unwrap();
    for n in 1..=500 {
        let name = format!("{}-{n}", std::process::id());
        let run = host.join("work").join(format!(".run-{name}"));
        fs::create_dir_all(run.join("work")).unwrap();
        fs::write(run.join("work").join("old"), "x").unwrap();
        fs::write(run.join("old"), "x").unwrap();
        fs::write(host.join("programs").join(format!(".part-{name}")), "x").unwrap();
    }
    let mut server = setup.start().unwrap();
    let ask = json(r#"{"text":"","do":"environment"}"#);
    let Outcome::Done(answer) = server.call("echo", &ask, None) else {
        panic!("no answer");
    };
    assert!(answer.to_canonical().contains("files=0"), "{answer:?}");
}

#[test]
fn an_adapter_that_ends_after_its_answer_is_not_written_to_again() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    assert_eq!(pay(&mut server, "ends"), Outcome::Done(line(1)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(pay(&mut server, ""), Outcome::NotSent("adapter_closed"));
    assert_eq!(setup.lines(), 1);
}

#[test]
fn a_second_answer_closes_the_connection() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    let first = pay(&mut server, "twice");
    std::thread::sleep(Duration::from_millis(300));
    let second = pay(&mut server, "");
    assert!(
        first == Outcome::Unknown("adapter_protocol")
            || second == Outcome::NotSent("adapter_protocol"),
        "{first:?} {second:?}"
    );
    assert_eq!(setup.lines(), 1);
}

#[test]
fn an_adapter_that_does_not_read_cannot_hold_the_host() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    assert_eq!(pay(&mut server, "deaf"), Outcome::Done(line(1)));
    let long = json(&format!(
        r#"{{"amount":"1","pad":"{}"}}"#,
        "x".repeat(1 << 20)
    ));
    let from = Instant::now();
    assert_eq!(
        server.call("pay", &long, None),
        Outcome::Unknown("adapter_time")
    );
    assert!(from.elapsed() < Duration::from_secs(8));
    assert_eq!(setup.lines(), 1);
}

fn is_alive(record: &Path) -> bool {
    let size = || fs::metadata(record.join("alive")).map_or(0, |m| m.len());
    let before = size();
    std::thread::sleep(Duration::from_millis(600));
    size() != before
}

fn wait_for_life(record: &Path) {
    let from = Instant::now();
    while !record.join("alive").exists() {
        assert!(from.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_process_that_the_adapter_started_ends_with_it() {
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    assert_eq!(pay(&mut server, "child"), Outcome::Done(line(1)));
    wait_for_life(&setup.record());
    assert!(is_alive(&setup.record()));
    drop(server);
    assert!(!is_alive(&setup.record()));
}

#[test]
fn every_process_ends_when_the_host_is_killed() {
    let folder = Folder::new();
    let mut host = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_host_that_is_killed", "--ignored"])
        .env("HOST_SAYS", folder.path().join("where"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let from = Instant::now();
    let record = loop {
        let said = fs::read_to_string(folder.path().join("where")).unwrap_or_default();
        if let Some(record) = said.strip_suffix('\n') {
            break PathBuf::from(record);
        }
        assert!(from.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(20));
    };
    wait_for_life(&record);
    assert!(is_alive(&record));
    host.kill().unwrap();
    host.wait().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(!is_alive(&record));
    let _ = fs::remove_dir_all(record.parent().unwrap());
}

#[test]
#[ignore = "another test starts it as a process of its own"]
fn the_host_that_is_killed() {
    let Some(says) = std::env::var_os("HOST_SAYS") else {
        return;
    };
    let setup = Setup::new();
    let mut server = setup.start().unwrap();
    assert_eq!(pay(&mut server, "child"), Outcome::Done(line(1)));
    fs::write(says, format!("{}\n", setup.record().display())).unwrap();
    std::thread::sleep(Duration::from_secs(120));
}
