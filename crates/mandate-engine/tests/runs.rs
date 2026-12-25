//! What the run cases do not reach: the modes that send nothing, retention,
//! a replay without its values, and an owner with a new key.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;

use ed25519_compact::{KeyPair, Seed};
use mandate_engine::{
    Adapters, Asked, Call, Called, Deed, Engine, Error, Form, Found, Model, Outside, Places,
    Settings,
};
use mandate_lang::canonical::digest;
use mandate_lang::lock::{Assurance, Package, Pin, Portable, Retest, join, open_file};
use mandate_ledger::{Host, Ledger, base64url, raw_digest};
use mandate_runtime::Json;

const DAY: i64 = 24 * 60 * 60 * 1000;
const PROGRAM: &str = r#"mandate @ 1.0
module test.runs @ 1.0
use adapters.csv.{write_new_csv}

role owner "Owner"
output out: Folder "Results"
type Row = { no: Text }

workflow Case(no: Text) -> Bool
  owner owner
  caps [fs.write_new(out)]
  budget { time: 5m }
{
  write_new_csv(out, "{no}.csv", [Row { no: no }])
  true
}
"#;

fn json(text: &str) -> Json {
    let text: String = text.split_whitespace().collect();
    Json::read_outside(text.as_bytes()).unwrap()
}

fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(members) => &members[name],
        other => panic!("{other:?}"),
    }
}

fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    match get(json, name) {
        Json::Text(text) => text,
        other => panic!("{other:?}"),
    }
}

fn manifest() -> Json {
    let file = format!(r#"{{"bytes":1,"digest":"sha256:{}"}}"#, "0".repeat(64));
    let systems = [
        "linux-aarch64",
        "linux-x86_64",
        "macos-aarch64",
        "macos-x86_64",
        "windows-x86_64",
    ];
    let targets = systems.map(|system| format!(r#""{system}":{file}"#));
    json(&format!(
        r#"{{"format":"mandate/adapter/1.0","name":"adapters.csv","version":"1.0.0",
        "targets":{{{}}},"destinations":[],"secrets":[],"isolation":"defined",
        "operations":{{"write_new_csv":{{"effect":"write","retry":"non_retryable","key":null,
        "reconcile":null,"touches":["output"],"input_schema":{{"type":"object"}},
        "output_schema":{{"type":"object"}},"time_ms":60000,"output_bytes":1048576}}}}}}"#,
        targets.join(",")
    ))
}

fn package() -> Package {
    let pin = Pin {
        version: "1.0.0".to_owned(),
        digest: digest("mandate/adapter/1.0", &manifest()),
    };
    let portable = Portable {
        libraries: BTreeMap::new(),
        adapters: BTreeMap::from([("adapters.csv".to_owned(), pin)]),
        assurance: Assurance {
            supervised_runs: 0,
            sample_rows: 0,
            retest: Retest::Stop,
        },
        lineage: None,
        signatures: Vec::new(),
    };
    open_file(join(PROGRAM, &portable).as_bytes(), &[]).unwrap()
}

/// A key of the made-up owner.
struct Key(KeyPair);

impl Key {
    fn new(n: u8) -> Key {
        Key(KeyPair::from_seed(Seed::new([n; 32])))
    }

    fn der(&self) -> Vec<u8> {
        let head = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        [&head[..], &self.0.pk[..]].concat()
    }

    fn id(&self) -> String {
        raw_digest(&self.der()).to_string()
    }

    fn known(&self) -> Json {
        json(&format!(
            r#"{{"alg":"ed25519","key":"{}","member":"ana","protection":"software",
            "public_key":"{}","roles":["owner"],"rp_id":null,"until":null}}"#,
            self.id(),
            base64url(&self.der())
        ))
    }

    fn sign(&self, record: &Json) -> Json {
        let message = format!("mandate/decision/1.0\n{}", record.to_canonical());
        let sig = base64url(&self.0.sk.sign(message.as_bytes(), None)[..]);
        let signature = json(&format!(r#"{{"alg":"ed25519","sig":"{sig}"}}"#));
        let members = [("record", record.clone()), ("signature", signature)];
        Json::Object(members.map(|(name, value)| (name.to_owned(), value)).into())
    }
}

fn binding(package: &Package, keys: &[&Key]) -> Json {
    let mut keys: Vec<String> = keys.iter().map(|key| format!("\"{}\"", key.id())).collect();
    keys.sort();
    json(&format!(
        r#"{{"format":"mandate/binding/1.0","package":"{}","model":null,
        "roles":{{"owner":[{}]}},"secrets":{{}}}}"#,
        package.package_digest.as_str(),
        keys.join(",")
    ))
}

struct Computer {
    folder: PathBuf,
    now: Cell<i64>,
    draws: Cell<u8>,
    writes: RefCell<Vec<Json>>,
    host: KeyPair,
}

impl Computer {
    fn new(name: &str) -> Computer {
        let name = format!("mandate-engine-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Computer {
            folder,
            now: Cell::new(1_800_000_000_000),
            draws: Cell::new(0),
            writes: RefCell::default(),
            host: KeyPair::from_seed(Seed::new([9; 32])),
        }
    }

    fn engine(&self, keys: &[&Key], retention_days: Option<i64>) -> Engine<'_> {
        let settings = Settings {
            locale: mandate_card::LOCALE.to_owned(),
            keys: keys.iter().map(|key| key.known()).collect(),
            origin: None,
            answer_within: None,
            sees: BTreeMap::new(),
            assurance: None,
            retention_days,
            worker: "one".to_owned(),
        };
        let outside = Outside {
            host: self,
            adapters: self,
            model: self,
            places: self,
        };
        let ledger = Ledger::create(&self.folder.join("ledger.db"), self).unwrap();
        Engine::open(ledger, outside, settings).unwrap()
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Host for Computer {
    fn now(&self) -> i64 {
        self.now.get()
    }

    fn random(&self) -> Option<[u8; 32]> {
        self.draws.set(self.draws.get() + 1);
        Some([self.draws.get(); 32])
    }

    fn public_key(&self) -> [u8; 32] {
        self.host.pk[..].try_into().unwrap()
    }

    fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        self.host.sk.sign(message, None)[..].try_into().ok()
    }
}

impl Adapters for Computer {
    fn manifest(&self, _: &str) -> Option<Json> {
        Some(manifest())
    }

    fn ready(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn call(&self, call: &Call<'_>) -> Called {
        self.writes.borrow_mut().push(call.params.clone());
        let receipt = format!(r#"{{"bytes":7,"digest":"{}"}}"#, raw_digest(b"made-up"));
        Called::Done(receipt.into_bytes())
    }

    fn find(&self, _: &Call<'_>) -> Found {
        Found::Unknown
    }
}

impl Model for Computer {
    fn infer(&self, _: &Json, _: &Json, _: Option<&str>) -> Asked {
        Asked::Lost
    }
}

impl Places for Computer {
    fn secret(&self, _: &str) -> Option<String> {
        None
    }

    fn path(&self, name: &str) -> Option<String> {
        Some(format!("/made-up/{name}"))
    }
}

fn refused<T>(result: Result<T, Error>) -> String {
    match result {
        Ok(_) => "nothing refused it".to_owned(),
        Err(error) => error.reason().to_owned(),
    }
}

fn approve(engine: &mut Engine<'_>, package: &Package, binding: &Json, mode: &str, key: &Key) {
    let form = Form::Package {
        package,
        binding,
        mode,
    };
    let prepared = engine.prepare("ana", &form).unwrap();
    assert!(!prepared.card.is_empty());
    let report = engine.decide(&key.sign(&prepared.record), None).unwrap();
    assert!(report.is_none());
}

fn start(engine: &mut Engine<'_>, package: &Package, binding: &Json, mode: &str, no: &str) -> Run {
    let input = json(&format!(r#"{{"no":"{no}"}}"#));
    engine
        .start(package, binding, None, mode, &input)
        .map(|report| (report.run, report.state))
}

type Run = Result<(String, String), Error>;

fn journal(engine: &mut Engine<'_>, run: &str) -> Vec<Json> {
    let export = engine.export(run).unwrap();
    let lines = export
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty());
    let lines = lines.map(|line| Json::read(line).unwrap());
    lines
        .filter(|line| text(line, "line") == "event")
        .map(|line| get(&line, "event").clone())
        .collect()
}

fn count(events: &[Json], kind: &str) -> usize {
    events.iter().filter(|e| text(e, "type") == kind).count()
}

#[test]
fn a_test_and_a_dry_run_need_no_approval_and_send_nothing() {
    let (computer, key, package) = (Computer::new("dry"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    for mode in ["test", "dry_run"] {
        let (run, state) = start(&mut engine, &package, &binding, mode, "A-1").unwrap();
        assert_eq!(state, "succeeded", "{mode}");
        let events = journal(&mut engine, &run);
        assert_eq!(count(&events, "action_would_apply"), 1);
        assert_eq!(count(&events, "action_committed"), 0);
        assert!(engine.replay(&run, None).unwrap().complete);
    }
    assert!(computer.writes.borrow().is_empty());
    for mode in ["supervised", "live"] {
        let started = start(&mut engine, &package, &binding, mode, "A-1");
        assert_eq!(refused(started), "package_not_approved");
    }
    let started = start(&mut engine, &package, &binding, "made_up", "A-1");
    assert_eq!(refused(started), "unknown_mode");
    assert_eq!(engine.runs().unwrap().len(), 2);
}

#[test]
fn an_approval_for_supervised_runs_is_none_for_live_ones() {
    let (computer, key, package) = (Computer::new("modes"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "supervised", &key);
    let started = start(&mut engine, &package, &binding, "live", "A-1");
    assert_eq!(refused(started), "package_not_approved");
    let (run, state) = start(&mut engine, &package, &binding, "supervised", "A-1").unwrap();
    assert_eq!(state, "waiting");
    assert!(computer.writes.borrow().is_empty());
    let form = Form::Question {
        run: &run,
        nth: 1,
        deed: Deed::Approve,
    };
    let prepared = engine.prepare("ana", &form).unwrap();
    let forged = Key::new(2).sign(&prepared.record);
    assert_eq!(refused(engine.decide(&forged, None)), "signature_invalid");
    let signed = key.sign(&prepared.record);
    let report = engine.decide(&signed, None).unwrap().unwrap();
    assert_eq!(report.state, "succeeded");
    assert_eq!(computer.writes.borrow().len(), 1);
    let again = engine.decide(&signed, None).unwrap().unwrap();
    assert_eq!(again.state, "succeeded");
    assert_eq!(computer.writes.borrow().len(), 1);
}

#[test]
fn a_halt_refuses_a_start_until_it_is_lifted() {
    let (computer, key, package) = (Computer::new("halt"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "live", &key);
    engine.halt().unwrap();
    drop(engine);
    let mut engine = computer.engine(&[&key], None);
    let started = start(&mut engine, &package, &binding, "live", "A-1");
    assert_eq!(refused(started), "halted");
    engine.lift().unwrap();
    let (_, state) = start(&mut engine, &package, &binding, "live", "A-1").unwrap();
    assert_eq!(state, "succeeded");
}

#[test]
fn what_is_kept_too_long_is_erased_and_the_replay_says_so() {
    let (computer, key, package) = (Computer::new("retention"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], Some(2));
    approve(&mut engine, &package, &binding, "live", &key);
    let (run, _) = start(&mut engine, &package, &binding, "live", "A-1").unwrap();
    computer.now.set(computer.now.get() + 2 * DAY - 1);
    engine.tick().unwrap();
    assert_eq!(count(&journal(&mut engine, &run), "payload_erased"), 0);
    assert!(engine.replay(&run, None).unwrap().complete);
    computer.now.set(computer.now.get() + 1);
    engine.tick().unwrap();
    let events = journal(&mut engine, &run);
    assert!(count(&events, "payload_erased") > 0);
    let report = engine.replay(&run, None).unwrap();
    assert_eq!(
        (report.state.as_str(), report.complete),
        ("succeeded", false)
    );
    engine.tick().unwrap();
    assert_eq!(journal(&mut engine, &run).len(), events.len());
    drop(engine);
    computer.engine(&[&key], Some(2));
}

#[test]
fn an_owner_with_a_new_key_erases_after_an_approval_that_names_it() {
    let (computer, old, new) = (Computer::new("keys"), Key::new(1), Key::new(2));
    let package = package();
    let first = binding(&package, &[&old]);
    let second = binding(&package, &[&new]);
    let mut engine = computer.engine(&[&old], None);
    approve(&mut engine, &package, &first, "live", &old);
    let (run, _) = start(&mut engine, &package, &first, "live", "A-1").unwrap();
    drop(engine);
    let form = Form::Erasure {
        run: &run,
        purpose: "params",
    };
    let mut engine = computer.engine(&[&new], None);
    assert_eq!(refused(engine.prepare("ana", &form)), "key_not_bound");
    approve(&mut engine, &package, &second, "live", &new);
    let prepared = engine.prepare("ana", &form).unwrap();
    engine.decide(&new.sign(&prepared.record), None).unwrap();
    let events = journal(&mut engine, &run);
    assert_eq!(count(&events, "payload_erased"), 1);
    assert_eq!(refused(engine.prepare("ana", &form)), "nothing_to_erase");
}
