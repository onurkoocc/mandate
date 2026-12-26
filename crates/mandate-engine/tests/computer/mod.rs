//! A made-up computer: a clock that stands, adapters that answer from a list,
//! and people with keys.
#![allow(dead_code, reason = "not every test asks for everything")]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use ed25519_compact::{KeyPair, Seed};
use mandate_engine::{
    Adapters, Asked, Call, Called, Engine, Error, Form, Found, Model, Outside, Permit, Places,
    Sent, Settings,
};
use mandate_lang::canonical::digest;
use mandate_lang::ir::Class;
use mandate_lang::lock::{Assurance, Library, Package, Pin, Portable, Retest, join, open_file};
use mandate_ledger::{Host, Ledger, Moment, base64url, raw_digest};
use mandate_runtime::Json;

pub const DAY: i64 = 24 * 60 * 60 * 1000;
pub const PROGRAM: &str = r#"mandate @ 1.0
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

pub fn json(text: &str) -> Json {
    let text: String = text.split_whitespace().collect();
    Json::read_outside(text.as_bytes()).unwrap()
}

pub fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(members) => &members[name],
        other => panic!("{other:?}"),
    }
}

pub fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    match get(json, name) {
        Json::Text(text) => text,
        other => panic!("{other:?}"),
    }
}

pub fn manifest(time_ms: i64) -> Json {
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
        "operations":{{"read_csv":{{"effect":"read_only","retry":"read_only","key":null,
        "reconcile":null,"touches":["input"],"input_schema":{{"type":"object"}},
        "output_schema":{{"type":"object"}},"time_ms":60000,"output_bytes":1048576}},
        "write_new_csv":{{"effect":"write","retry":"non_retryable","key":null,
        "reconcile":null,"touches":["output"],"input_schema":{{"type":"object"}},
        "output_schema":{{"type":"object"}},"time_ms":{time_ms},"output_bytes":1048576}}}}}}"#,
        targets.join(",")
    ))
}

/// The same adapter, whose write is repeated under the name of its file.
pub fn keyed() -> Json {
    let plain = manifest(60_000).to_canonical();
    let write = r#""effect":"write","input_schema":{"type":"object"},"key":null"#;
    assert!(plain.contains(write), "{plain}");
    let schema = r#"{"properties":{"name":{"type":"string"}},"type":"object"}"#;
    let named = format!(r#""effect":"write","input_schema":{schema},"key":"name""#);
    let named = plain.replace(write, &named);
    let named = named.replace("non_retryable", "idempotent");
    Json::read(named.as_bytes()).unwrap()
}

pub fn package() -> Package {
    package_of(PROGRAM, &manifest(60_000), &[])
}

pub fn package_of(program: &str, manifest: &Json, libraries: &[Library]) -> Package {
    let pin = Pin {
        version: "1.0.0".to_owned(),
        digest: digest("mandate/adapter/1.0", manifest),
    };
    let portable = Portable {
        libraries: libraries
            .iter()
            .map(|library| {
                let pin = Pin {
                    version: library.version.clone(),
                    digest: library.digest(),
                };
                (library.name.clone(), pin)
            })
            .collect(),
        adapters: BTreeMap::from([("adapters.csv".to_owned(), pin)])
            .into_iter()
            .filter(|(name, _)| program.contains(name))
            .collect(),
        assurance: Assurance {
            supervised_runs: 0,
            sample_rows: 0,
            retest: Retest::Stop,
        },
        lineage: None,
        signatures: Vec::new(),
    };
    open_file(join(program, &portable).as_bytes(), libraries).unwrap()
}

/// A key of the made-up owner.
pub struct Key(KeyPair, Option<&'static str>);

impl Key {
    pub fn new(n: u8) -> Key {
        Key(KeyPair::from_seed(Seed::new([n; 32])), None)
    }

    pub fn until(n: u8, end: &'static str) -> Key {
        Key(KeyPair::from_seed(Seed::new([n; 32])), Some(end))
    }

    pub fn der(&self) -> Vec<u8> {
        let head = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        [&head[..], &self.0.pk[..]].concat()
    }

    pub fn id(&self) -> String {
        raw_digest(&self.der()).to_string()
    }

    pub fn known(&self) -> Json {
        let until = self.1.map_or("null".to_owned(), |end| format!("\"{end}\""));
        json(&format!(
            r#"{{"alg":"ed25519","key":"{}","member":"ana","protection":"software",
            "public_key":"{}","roles":["owner"],"rp_id":null,"until":{until}}}"#,
            self.id(),
            base64url(&self.der())
        ))
    }

    pub fn sign(&self, record: &Json) -> Json {
        let message = format!("mandate/decision/1.0\n{}", record.to_canonical());
        let sig = base64url(&self.0.sk.sign(message.as_bytes(), None)[..]);
        let signature = json(&format!(r#"{{"alg":"ed25519","sig":"{sig}"}}"#));
        let members = [("record", record.clone()), ("signature", signature)];
        Json::Object(members.map(|(name, value)| (name.to_owned(), value)).into())
    }
}

pub fn binding(package: &Package, keys: &[&Key]) -> Json {
    let mut keys: Vec<String> = keys.iter().map(|key| format!("\"{}\"", key.id())).collect();
    keys.sort();
    json(&format!(
        r#"{{"format":"mandate/binding/1.0","package":"{}","model":null,
        "roles":{{"owner":[{}]}},"secrets":{{}}}}"#,
        package.package_digest.as_str(),
        keys.join(",")
    ))
}

pub struct Computer {
    folder: PathBuf,
    pub now: Cell<i64>,
    draws: Cell<u8>,
    pub writes: RefCell<Vec<Json>>,
    host: KeyPair,
    pub manifest: Json,
    /// What the adapter says to its next calls; a write is done when nothing
    /// is left.
    pub said: RefCell<VecDeque<Called>>,
    /// What the model answers to its next calls; no answer comes when nothing
    /// is left.
    pub answers: RefCell<VecDeque<Asked>>,
    /// Each request to a model: the request, the model and what the leave
    /// says.
    pub asked: RefCell<Vec<(Json, Json, Leave)>>,
    /// What left for the next requests, as the gate says.
    pub left: RefCell<VecDeque<Sent>>,
    /// The waits, in milliseconds.
    pub waits: RefCell<Vec<i64>>,
    /// What happens during the next request to a model, and during the next wait.
    pub during_request: RefCell<Option<During>>,
    pub during_wait: RefCell<Option<During>>,
    /// The process has to stop in the next wait, or after the next commit with
    /// an event of this type.
    pub dies_in_wait: Cell<bool>,
    /// The models without a destination may be on another computer all the same.
    pub hands_on: Cell<bool>,
    pub dies_after: Cell<Option<&'static str>>,
    pub secrets: RefCell<BTreeMap<String, String>>,
    /// How often an entry of the safe was read, and how long that takes.
    pub secret_reads: Cell<usize>,
    pub opens_in: Cell<i64>,
    /// What the roles may see, other than all but the restricted.
    pub sees: RefCell<BTreeMap<String, Class>>,
    pub assurance: Option<Assurance>,
    /// The approvals that let no run write any more.
    pub uncounted: RefCell<BTreeSet<String>>,
    /// What happens during the next call.
    pub during: RefCell<Option<During>>,
    /// Why no run may be taken up.
    pub unfit: Cell<Option<&'static str>>,
    /// How long a question may wait, in milliseconds.
    pub answer_within: Cell<Option<i64>>,
    /// The system gives no random numbers any more.
    pub is_spent: Cell<bool>,
}

/// What a [`Permit`] says.
pub struct Leave {
    pub package: String,
    pub binding: String,
    pub endpoint: String,
    pub max_class: Class,
    pub mode: String,
    pub decision: Option<String>,
}

pub type During = Box<dyn FnOnce(&Computer)>;

impl Computer {
    pub fn new(name: &str) -> Computer {
        let name = format!("mandate-engine-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Computer {
            folder,
            now: Cell::new(1_800_000_000_000),
            draws: Cell::new(0),
            writes: RefCell::default(),
            host: KeyPair::from_seed(Seed::new([9; 32])),
            manifest: manifest(60_000),
            said: RefCell::default(),
            answers: RefCell::default(),
            asked: RefCell::default(),
            left: RefCell::default(),
            waits: RefCell::default(),
            during_request: RefCell::default(),
            during_wait: RefCell::default(),
            dies_in_wait: Cell::default(),
            hands_on: Cell::default(),
            dies_after: Cell::default(),
            secrets: RefCell::default(),
            secret_reads: Cell::default(),
            opens_in: Cell::default(),
            sees: RefCell::default(),
            assurance: None,
            uncounted: RefCell::default(),
            during: RefCell::default(),
            unfit: Cell::default(),
            answer_within: Cell::default(),
            is_spent: Cell::default(),
        }
    }

    pub fn engine(&self, keys: &[&Key], retention_days: Option<i64>) -> Engine<'_> {
        self.engine_of("one", keys, retention_days)
    }

    pub fn engine_of(
        &self,
        worker: &str,
        keys: &[&Key],
        retention_days: Option<i64>,
    ) -> Engine<'_> {
        let settings = Settings {
            locale: mandate_card::LOCALE.to_owned(),
            keys: keys.iter().map(|key| key.known()).collect(),
            origin: None,
            answer_within: self.answer_within.get(),
            sees: self.sees.borrow().clone(),
            assurance: self.assurance,
            retention_days,
            uncounted: self.uncounted.borrow().clone(),
            worker: worker.to_owned(),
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
        if self.is_spent.get() {
            return None;
        }
        self.draws.set(self.draws.get() + 1);
        Some([self.draws.get(); 32])
    }

    fn public_key(&self) -> [u8; 32] {
        self.host.pk[..].try_into().unwrap()
    }

    fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        self.host.sk.sign(message, None)[..].try_into().ok()
    }

    fn commit(&self, moment: Moment, events: &[&str]) -> bool {
        let last = self.dies_after.get();
        let dies = matches!(moment, Moment::AfterCommit)
            && last.is_some_and(|last| events.contains(&last));
        if dies {
            self.dies_after.set(None);
        }
        !dies
    }
}

impl Adapters for Computer {
    fn manifest(&self, _: &str) -> Option<Json> {
        Some(self.manifest.clone())
    }

    fn ready(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn call(&self, call: &Call<'_>) -> Called {
        let during = self.during.take();
        if let Some(during) = during {
            during(self);
        }
        if let Some(said) = self.said.borrow_mut().pop_front() {
            return said;
        }
        self.writes.borrow_mut().push(call.params.clone());
        let receipt = format!(r#"{{"bytes":7,"digest":"{}"}}"#, raw_digest(b"made-up"));
        Called::Done(receipt.into_bytes())
    }

    fn find(&self, _: &Call<'_>) -> Found {
        Found::Unknown
    }
}

impl Model for Computer {
    fn infer(&self, request: &Json, model: &Json, _: Option<&str>, permit: &Permit) -> Asked {
        let leave = Leave {
            package: permit.package().to_owned(),
            binding: permit.binding().to_owned(),
            endpoint: permit.endpoint().to_owned(),
            max_class: permit.max_class(),
            mode: permit.mode().to_owned(),
            decision: permit.decision().map(str::to_owned),
        };
        let asked = (request.clone(), model.clone(), leave);
        self.asked.borrow_mut().push(asked);
        let during = self.during_request.take();
        if let Some(during) = during {
            during(self);
        }
        self.answers.borrow_mut().pop_front().unwrap_or(Asked::Lost)
    }

    fn wait(&self, ms: i64) -> bool {
        self.waits.borrow_mut().push(ms);
        self.now.set(self.now.get() + ms);
        let during = self.during_wait.take();
        if let Some(during) = during {
            during(self);
        }
        !self.dies_in_wait.take()
    }

    fn stays(&self, _: &Json) -> bool {
        !self.hands_on.get()
    }

    fn takes_up(&self, _: &Json) -> Result<(), String> {
        self.unfit.get().map_or(Ok(()), |why| Err(why.to_owned()))
    }

    fn sent(&self) -> Option<Sent> {
        self.left.borrow_mut().pop_front()
    }
}

impl Places for Computer {
    fn secret(&self, entry: &str) -> Option<String> {
        self.secret_reads.set(self.secret_reads.get() + 1);
        self.now.set(self.now.get() + self.opens_in.get());
        self.secrets.borrow().get(entry).cloned()
    }

    fn path(&self, name: &str) -> Option<String> {
        Some(format!("/made-up/{name}"))
    }
}

pub fn refused<T>(result: Result<T, Error>) -> String {
    match result {
        Ok(_) => "nothing refused it".to_owned(),
        Err(error) => error.reason().to_owned(),
    }
}

pub fn approve(engine: &mut Engine<'_>, package: &Package, binding: &Json, mode: &str, key: &Key) {
    approve_until(engine, package, binding, mode, key, Json::Null);
}

pub fn approve_until(
    engine: &mut Engine<'_>,
    package: &Package,
    binding: &Json,
    mode: &str,
    key: &Key,
    expires: Json,
) {
    let form = Form::Package {
        package,
        binding,
        mode,
    };
    let prepared = engine.prepare("ana", &form).unwrap();
    assert!(!prepared.card.is_empty());
    let mut record = prepared.record;
    let Json::Object(members) = &mut record else {
        panic!("{record:?}");
    };
    members.insert("expires".to_owned(), expires);
    let report = engine.decide(&key.sign(&record), None).unwrap();
    assert!(report.is_none());
}

pub fn start(
    engine: &mut Engine<'_>,
    package: &Package,
    binding: &Json,
    mode: &str,
    no: &str,
) -> Run {
    let input = json(&format!(r#"{{"no":"{no}"}}"#));
    engine
        .start(package, binding, &[], mode, &input)
        .map(|report| (report.run, report.state))
}

pub type Run = Result<(String, String), Error>;

pub fn journal(engine: &mut Engine<'_>, run: &str) -> Vec<Json> {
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

pub fn count(events: &[Json], kind: &str) -> usize {
    events.iter().filter(|e| text(e, "type") == kind).count()
}
