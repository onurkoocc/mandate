#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_compact::{KeyPair, Noise, Seed};
use mandate_ledger::{
    Access, BUSY_WAIT, Class, Error, Evidence, Grant, Host, Key, Ledger, Moment, Purpose, Run,
    Slot, State, Tx, base64url, digest, raw_digest,
};
use mandate_runtime::Json;
use sha2::{Digest, Sha256};

pub const T0: i64 = 1_798_704_000_000;
pub const FILE: &[u8] = b"made-up workbook FILEMARK\n";
const SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

pub fn sha(text: &str) -> [u8; 32] {
    Sha256::digest(text.as_bytes()).into()
}

fn pair(words: &str) -> KeyPair {
    KeyPair::from_seed(Seed::new(sha(words)))
}

fn spki(pair: &KeyPair) -> Vec<u8> {
    [&SPKI[..], &pair.pk[..]].concat()
}

/// A folder of its own that goes away with the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("mandate-ledger-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    pub fn db(&self) -> PathBuf {
        self.0.join("a.db")
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Fake {
    pair: KeyPair,
    draws: String,
    drawn: Cell<u64>,
    pub clock: Cell<i64>,
    pub real_time: bool,
    pub stop: RefCell<Option<(Moment, &'static str)>>,
}

impl Fake {
    pub fn new(draws: &str) -> Fake {
        Fake {
            pair: pair("made-up ledger key"),
            draws: draws.to_owned(),
            drawn: Cell::new(0),
            clock: Cell::new(T0),
            real_time: false,
            stop: RefCell::new(None),
        }
    }

    pub fn other_key(mut self) -> Fake {
        self.pair = pair("made-up other ledger key");
        self
    }

    pub fn real() -> Fake {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let mut host = Fake::new(&format!("{} {nanos}", std::process::id()));
        host.real_time = true;
        host
    }
}

impl Host for Fake {
    fn now(&self) -> i64 {
        if self.real_time {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            return i64::try_from(now.as_millis()).unwrap();
        }
        self.clock.set(self.clock.get() + 1000);
        self.clock.get()
    }

    fn random(&self) -> Option<[u8; 32]> {
        self.drawn.set(self.drawn.get() + 1);
        Some(sha(&format!("made-up {} {}", self.draws, self.drawn.get())))
    }

    fn public_key(&self) -> [u8; 32] {
        *self.pair.pk
    }

    fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        Some(*self.pair.sk.sign(message, None::<Noise>))
    }

    fn commit(&self, moment: Moment, events: &[&str]) -> bool {
        self.stop
            .borrow()
            .is_none_or(|(at, kind)| at != moment || !events.contains(&kind))
    }
}

pub fn json(text: &str) -> Json {
    Json::read(text.as_bytes()).unwrap_or_else(|fault| panic!("{fault}: {text}"))
}

pub fn get<'a>(value: &'a Json, name: &str) -> &'a Json {
    match value {
        Json::Object(members) => members.get(name).unwrap_or(&Json::Null),
        _ => &Json::Null,
    }
}

pub fn text<'a>(value: &'a Json, name: &str) -> &'a str {
    match get(value, name) {
        Json::Text(text) => text,
        _ => "",
    }
}

/// The package document and the program of the vectors.
pub fn package() -> (Json, Json) {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vectors/v1/journal/full.ndjson"
    );
    let bytes = std::fs::read(file).unwrap();
    let line = bytes.split(|b| *b == b'\n').nth(1).unwrap();
    let line = Json::read(line).unwrap();
    (
        get(&line, "document").clone(),
        get(&line, "program").clone(),
    )
}

const MEMBER: &str = "made-up member key";

pub fn member_key() -> String {
    raw_digest(&spki(&pair(MEMBER)))
}

pub fn binding() -> Json {
    let (document, _) = package();
    let key = member_key();
    json(&format!(
        r#"{{"format":"mandate/binding/1.0","model":null,"package":"{}","roles":{{"accounting":["{key}"],"mainBoss":["{key}"],"owner":["{key}"]}},"secrets":{{}}}}"#,
        digest(&document)
    ))
}

pub fn trust(ledger: &Ledger<'_>) -> Json {
    json(&format!(
        r#"{{"format":"mandate/trust/1.0","ledger":"{}","ledger_keys":[{{"key":"{}","public_key":"{}"}}],"member_keys":[{{"alg":"ed25519","key":"{}","member":"member_one","protection":"software","public_key":"{}","roles":["owner","accounting","mainBoss"],"rp_id":null,"until":null}}]}}"#,
        ledger.id(),
        ledger.key(),
        ledger.public_key(),
        member_key(),
        base64url(&spki(&pair(MEMBER))),
    ))
}

/// The verifier that shares no code with this crate has to say yes.
pub fn assert_verified(ledger: &Ledger<'_>, export: &[u8]) {
    let trust = trust(ledger).to_canonical();
    let trust = verify_journal::read(trust.as_bytes()).unwrap();
    let report = verify_journal::verify(export, &trust);
    assert_eq!(verify_journal::exit_code(&report), 0, "{report:?}");
}

pub fn accepted(mode: &str, input: &Slot, manifest: &Slot, retention: &str) -> Json {
    let (document, _) = package();
    json(&format!(
        r#"{{"assurance":{{"retest":"stop","sample_rows":10,"supervised_runs":3}},"binding":"{}","features":[],"input":{},"limits":{{"asks":5,"seconds":1800,"spend":{{"USD":"2"}},"tokens":200000}},"manifest":{},"mode":"{mode}","owner":"owner","package":"{}","retention_days":{retention},"trigger":"manual","workflow":"MatchInvoices"}}"#,
        digest(&binding()),
        input.json().to_canonical(),
        manifest.json().to_canonical(),
        digest(&document),
    ))
}

pub fn accept(tx: &mut Tx<'_>, mode: &str, retention: &str) -> Result<String, Error> {
    let (document, program) = package();
    let input = json(r#"{"month":{"$month":"2026-11"},"who":"INPUTMARK"}"#);
    let input = tx.keep(Purpose::Input, Class::Confidential, &input)?;
    let manifest =
        json(r#"{"paths":{"invoices":"C:/made-up/invoices","reports":"C:/made-up/reports"}}"#);
    let manifest = tx.keep(Purpose::Manifest, Class::Confidential, &manifest)?;
    tx.keep_binding(&binding())?;
    tx.accept(
        &document,
        &program,
        accepted(mode, &input, &manifest, retention),
    )
}

pub fn card(tx: &mut Tx<'_>, words: &str) -> Result<Json, Error> {
    let slot = tx.keep(
        Purpose::Card,
        Class::Confidential,
        &Json::Text(words.to_owned()),
    )?;
    Ok(json(&format!(
        r#"{{"hidden":0,"locale":"tr-TR","template":"{}","text":{}}}"#,
        raw_digest(b"made-up template"),
        slot.json().to_canonical()
    )))
}

pub struct Signed<'a> {
    pub kind: &'a str,
    pub role: &'a str,
    pub subject: &'a str,
    pub terms: &'a str,
    pub payload: Option<&'a str>,
    pub expires: Option<&'a str>,
    pub question: Option<(&'a Run, &'a str)>,
    pub card: &'a Json,
}

pub fn quoted(text: Option<&str>) -> String {
    text.map_or("null".to_owned(), |text| format!("\"{text}\""))
}

pub fn envelope(tx: &Tx<'_>, ledger: &str, one: &Signed<'_>) -> Json {
    let (document, _) = package();
    let (package, binding) = (digest(&document), digest(&binding()));
    let has_package = one.kind != "erase";
    let run = one.question.map(|(run, _)| run);
    let shown = one.card;
    let record = json(&format!(
        r#"{{"at":"{}","binding":{},"command":{},"expires":{},"features":[],"format":"mandate/decision/1.0","key":"{}","kind":"{}","ledger":"{ledger}","member":"member_one","nonce":"{}","package":{},"payload":{},"revision":{},"role":"{}","run":{},"shown":{{"locale":"{}","template":"{}","text":"{}"}},"subject":"{}","terms":{}}}"#,
        tx.at(),
        quoted(has_package.then_some(&binding)),
        quoted(one.question.map(|(_, command)| command)),
        quoted(one.expires),
        member_key(),
        one.kind,
        &raw_digest(format!("{} {} {}", one.kind, one.subject, tx.at()).as_bytes())[7..],
        quoted(has_package.then_some(&package)),
        quoted(one.payload),
        run.map_or("null".to_owned(), |run| run.revision().to_string()),
        one.role,
        quoted(run.map(Run::id)),
        text(shown, "locale"),
        text(shown, "template"),
        text(get(shown, "text"), "commit"),
        one.subject,
        one.terms,
    ));
    let message = format!("mandate/decision/1.0\n{}", record.to_canonical());
    let sig = pair(MEMBER).sk.sign(message, None::<Noise>);
    let envelope = BTreeMap::from([
        ("record".to_owned(), record),
        (
            "signature".to_owned(),
            json(&format!(
                r#"{{"alg":"ed25519","sig":"{}"}}"#,
                base64url(&sig[..])
            )),
        ),
    ]);
    Json::Object(envelope)
}

/// 400 tokens of input at this price are 0.002 USD.
const TARIFF: &str = r#"{"as_of":"2026-11-01T00:00:00.000Z","bands":[{"cache_read":"0","cache_write":"0","from":0,"input":"5","output":"0","to":1440}],"currency":"USD","format":"mandate/tariff/1.0","model":"made-up","provider":"made_up","source":{"kind":"table","ref":"made-up"}}"#;

pub fn price(tx: &mut Tx<'_>, run: &str) -> Result<String, Error> {
    let tariff = tx.keep(Purpose::Tariff, Class::Internal, &json(TARIFF))?;
    let data = format!(r#"{{"tariff":{}}}"#, tariff.json().to_canonical());
    tx.append(run, "tariff_recorded", json(&data))
}

pub fn approve(tx: &mut Tx<'_>, ledger: &str, run: &str, mode: &str) -> Result<String, Error> {
    let card = card(tx, "Kargo fişlerini eşleştirir. CARDMARK")?;
    let (document, _) = package();
    let one = Signed {
        kind: "approve_package",
        role: "owner",
        subject: &digest(&document),
        terms: &format!(r#"{{"mode":"{mode}"}}"#),
        payload: None,
        expires: None,
        question: None,
        card: &card,
    };
    let signed = envelope(tx, ledger, &one);
    let id = tx.keep_decision(&signed, |_| Ok(()))?;
    use_approval(tx, run, &id, mode, &card)?;
    Ok(id)
}

pub fn use_approval(
    tx: &mut Tx<'_>,
    run: &str,
    id: &str,
    mode: &str,
    card: &Json,
) -> Result<String, Error> {
    let card = card.to_canonical();
    tx.append(
        run,
        "package_approved",
        json(&format!(
            r#"{{"card":{card},"decision":"{id}","mode":"{mode}","origin":null}}"#
        )),
    )
}

pub fn erase_by_request(
    ledger: &mut Ledger<'_>,
    commits: &[&str],
    runs: &[&str],
) -> Result<(), Error> {
    let id = ledger.id().to_owned();
    ledger.write(|tx| {
        let mut sorted = commits.to_vec();
        sorted.sort_unstable();
        let names: Vec<String> = sorted.iter().map(|c| quoted(Some(c))).collect();
        let statement = json(&format!(
            r#"{{"commits":[{}],"format":"mandate/erasure/1.0","ledger":"{id}"}}"#,
            names.join(",")
        ));
        let card = card(tx, "Yükler silinecek.")?;
        let one = Signed {
            kind: "erase",
            role: "owner",
            subject: &digest(&statement),
            terms: "null",
            payload: None,
            expires: None,
            question: None,
            card: &card,
        };
        let signed = envelope(tx, &id, &one);
        let decision = tx.keep_decision(&signed, |_| Ok(()))?;
        let grants: Vec<Grant<'_>> = runs
            .iter()
            .map(|run| Grant {
                run,
                decision: Some(&decision),
                card: Some(&card),
                origin: None,
            })
            .collect();
        tx.erase(commits, &grants)
    })
}

fn slot(tx: &mut Tx<'_>, of: Purpose, value: &str) -> Result<String, Error> {
    let slot = tx.keep(of, Class::Confidential, &json(value))?;
    Ok(slot.json().to_canonical())
}

fn has(tx: &mut Tx<'_>, run: &str, kind: &str, command: &str) -> Result<bool, Error> {
    let events = tx.events(run, 0)?;
    Ok(events
        .iter()
        .any(|(e, _)| text(e, "type") == kind && text(get(e, "data"), "command") == command))
}

fn count_of(tx: &mut Tx<'_>, run: &str, kind: &str, command: &str) -> Result<usize, Error> {
    let events = tx.events(run, 0)?;
    Ok(events
        .iter()
        .filter(|(e, _)| text(e, "type") == kind && text(get(e, "data"), "command") == command)
        .count())
}

/// Brings the only run of a ledger to its end from wherever it is, one
/// transaction after the other, as a worker does after a crash. `said` hears
/// the hash of each event once its commit is answered, and `send` is the call
/// to the outside.
pub fn drive(
    ledger: &mut Ledger<'_>,
    mut said: impl FnMut(&str),
    mut send: impl FnMut(&str),
) -> Result<String, Error> {
    let id = ledger.id().to_owned();
    let me = format!("worker {}", std::process::id());
    let known = ledger.read(|tx| tx.runs(None))?.first().cloned();
    let run = match known {
        Some(known) => known.run,
        None => ledger.write(|tx| accept(tx, "live", "null"))?,
    };
    let run = run.as_str();
    if !ledger.read(|tx| has(tx, run, "package_approved", ""))? {
        ledger.write(|tx| {
            approve(tx, &id, run, "live")?;
            price(tx, run)
        })?;
    }
    let state = ledger.read(|tx| Ok(tx.run(run)?.state()))?;
    if state.is_end() {
        return Ok(run.to_owned());
    }
    let reason = if state == State::Accepted {
        "start"
    } else {
        "takeover"
    };
    let fence = ledger.write(|tx| tx.acquire(run, &me, reason, 0))?;
    loop {
        let hash = ledger.write_held(run, fence, |tx| step(tx, &id, run, fence))?;
        match hash {
            Next::Said(hash) => said(&hash),
            Next::Send => {
                let key =
                    ledger.read(|tx| Ok(tx.idempotency("made-up", "fs.write_new", "sonuc")))?;
                send(&key);
                let hash = ledger.write_held(run, fence, |tx| {
                    let value = format!(
                        r#"{{"$receipt":{{"bytes":26,"digest":"{}","file":"sonuc.xlsx","output":"reports"}}}}"#,
                        raw_digest(FILE)
                    );
                    let receipt = slot(tx, Purpose::Receipt, &value)?;
                    let visit = tx.run(run)?.actions()["/write"].visits;
                    tx.append(
                        run,
                        "action_confirmed",
                        json(&format!(
                            r#"{{"command":"/write","receipt":{receipt},"visit":{visit}}}"#
                        )),
                    )
                })?;
                said(&hash);
            }
            Next::End => return Ok(run.to_owned()),
        }
    }
}

enum Next {
    Said(String),
    Send,
    End,
}

fn step(tx: &mut Tx<'_>, ledger: &str, run: &str, fence: i64) -> Result<Next, Error> {
    let now = tx.run(run)?.clone();
    let say = |tx: &mut Tx<'_>, kind: &str, data: &str| {
        Ok(Next::Said(tx.append(run, kind, json(data))?))
    };
    match now.state() {
        State::Accepted => return say(tx, "run_running", "{}"),
        State::Waiting => {
            let wait = &now.waits()["/ask"];
            if !wait.open {
                return say(tx, "run_running", "{}");
            }
            let shown = card(tx, "F-2 için ne yapılsın?")?;
            let words = shown.to_canonical();
            tx.append(
                run,
                "card_shown",
                json(&format!(r#"{{"card":{words},"command":"/ask"}}"#)),
            )?;
            let payload = tx.keep(
                Purpose::DecisionPayload,
                Class::Confidential,
                &json(r#"{"$enum":"Choice.pay"}"#),
            )?;
            let one = Signed {
                kind: "answer",
                role: "accounting",
                subject: &wait.hash,
                terms: "null",
                payload: Some(&payload.commit),
                expires: None,
                question: Some((&now, "/ask")),
                card: &shown,
            };
            let signed = envelope(tx, ledger, &one);
            let decision = tx.keep_decision(&signed, |_| Ok(()))?;
            let payload = payload.json().to_canonical();
            return say(
                tx,
                "decision_received",
                &format!(
                    r#"{{"command":"/ask","decision":"{decision}","origin":null,"payload":{payload}}}"#
                ),
            );
        }
        State::Running => {}
        _ => return Ok(Next::End),
    }
    let reserved = r#"{"spend":{"USD":"0.01"},"tokens":2000}"#;
    let attempts = count_of(tx, run, "command_dispatched", "/read")?;
    if !has(tx, run, "command_completed", "/read")? {
        if attempts > count_of(tx, run, "charge_possible", "/read")? {
            if attempts == 1 && tx.lease(run)?.is_some_and(|lease| lease.fence > 1) {
                let data = format!(r#"{{"attempt":1,"command":"/read","reserved":{reserved}}}"#);
                return say(tx, "charge_possible", &data);
            }
            let result = slot(
                tx,
                Purpose::Result,
                r#"{"total":{"$currency":"TRY","$money":"1250"}}"#,
            )?;
            let data = format!(
                r#"{{"attempt":{attempts},"command":"/read","cost":{{"by_kind":{{"cache_read":2,"cache_write":0,"input":400,"output":10}},"spend":{{"USD":"0.002"}},"tokens":412}},"fault":null,"outcome":"succeeded","result":{result}}}"#
            );
            return say(tx, "command_completed", &data);
        }
        let request = slot(
            tx,
            Purpose::Request,
            r#"{"give":"REQUESTMARK","model":"made-up","prompt":"made-up","provider":"made_up","schema":{},"step":"one"}"#,
        )?;
        let attempt = attempts + 1;
        let data = format!(
            r#"{{"attempt":{attempt},"command":"/read","kind":"infer","request":{request},"reserved":{reserved}}}"#
        );
        return say(tx, "command_dispatched", &data);
    }
    if !now.waits().contains_key("/ask") {
        let request = slot(tx, Purpose::Request, r#"{"question":"F-2"}"#)?;
        tx.append(
            run,
            "wait_opened",
            json(&format!(
                r#"{{"about":null,"action":null,"command":"/ask","deadline":null,"kind":"answer","request":{request},"role":"accounting"}}"#
            )),
        )?;
        return say(tx, "run_waiting", r#"{"waits":["/ask"]}"#);
    }
    if !has(tx, run, "evidence_recorded", "/check[0]")? {
        let subject = json(r#"{"invoice":"F-1"}"#);
        let subject = tx.keep(Purpose::Subject, Class::Confidential, &subject)?;
        let one = Evidence {
            command: "/check[0]",
            contract: "SameAmount",
            criterion: "amount",
            by_person: false,
            passed: true,
            subject: &subject,
            detail: None,
            decision: None,
        };
        tx.prove(run, &one)?;
        return Ok(Next::Said(tx.run(run)?.head().to_owned()));
    }
    let operation = tx.operation("made-up", "fs.write_new", "sonuc");
    let Some(action) = now.actions().get("/write") else {
        let params = slot(tx, Purpose::Params, r#"{"file":"sonuc.xlsx","rows":1}"#)?;
        let claim =
            format!(r#"{{"command":"/write","operation":"{operation}","params":{params}}}"#);
        tx.append(run, "operation_claimed", json(&claim))?;
        let file = tx.keep_file(Class::Confidential, FILE, true)?;
        let file = file.json().to_canonical();
        let adapter = raw_digest(b"made-up adapter");
        let data = format!(
            r#"{{"adapter":"{adapter}","command":"/write","effect":"fs.write_new","evidence":[],"files":[{file}],"irreversible":false,"operation":"{operation}","params":{params},"retry":"idempotent"}}"#
        );
        return say(tx, "action_prepared", &data);
    };
    if action.authorizations.is_empty() {
        let expires = mandate_ledger::time_text(tx.now() + 900_000)?;
        let data = format!(
            r#"{{"by":"policy","command":"/write","decision":null,"expires":"{expires}"}}"#
        );
        return say(tx, "action_authorized", &data);
    }
    if !action.done {
        let visit = action.visits + 1;
        let data = format!(r#"{{"command":"/write","fence":{fence},"visit":{visit}}}"#);
        tx.append(run, "action_committed", json(&data))?;
        return Ok(Next::Send);
    }
    let result = slot(tx, Purpose::Result, "null")?;
    let output = tx.keep_file(Class::Confidential, FILE, false)?;
    let output = output.json().to_canonical();
    say(
        tx,
        "run_succeeded",
        &format!(r#"{{"outputs":[{output}],"result":{result}}}"#),
    )
}

/// The file that stands for the entry of a ledger in a key store.
pub fn key_file(db: &Path, id: &str) -> PathBuf {
    db.with_file_name(format!("{id}.key"))
}

pub fn kept(db: &Path, id: &str) -> Key {
    Key::new(&std::fs::read(key_file(db, id)).unwrap()).unwrap()
}

/// Makes a sealed ledger or opens the one that is there, as a process does
/// that may have died before or have others beside it.
pub fn enter<'h>(db: &Path, host: &'h Fake) -> Result<Ledger<'h>, Error> {
    loop {
        match Ledger::standing(db) {
            Ok(found) => {
                assert!(found.sealed);
                let key = kept(db, &found.id);
                return Ledger::open_as(db, host, Access::Key(&key), BUSY_WAIT);
            }
            Err(Error::NoLedger) => {}
            Err(error) => return Err(error),
        }
        let made = Ledger::create_sealed(db, host, |id, key| {
            std::fs::write(key_file(db, id), key.expose()).unwrap();
            Ok(kept(db, id))
        });
        match made {
            Err(Error::LedgerExists) => {}
            made => return made,
        }
    }
}

/// A sealed ledger with one run that has succeeded.
pub fn finished_sealed<'h>(db: &Path, host: &'h Fake) -> (Ledger<'h>, String, Key) {
    let mut ledger = enter(db, host).unwrap();
    let run = drive(&mut ledger, |_| {}, |_| {}).unwrap();
    let key = kept(db, ledger.id());
    (ledger, run, key)
}

/// A ledger with one run that has succeeded.
pub fn finished<'h>(db: &Path, host: &'h Fake) -> (Ledger<'h>, String) {
    let mut ledger = Ledger::create(db, host).unwrap();
    let run = drive(&mut ledger, |_| {}, |_| {}).unwrap();
    (ledger, run)
}

pub fn commit_of(ledger: &mut Ledger<'_>, run: &str, kind: &str, member: &str) -> String {
    let events = ledger.read(|tx| tx.events(run, 0)).unwrap();
    let (event, _) = events
        .iter()
        .find(|(event, _)| text(event, "type") == kind)
        .unwrap();
    text(get(get(event, "data"), member), "commit").to_owned()
}

pub fn holds(path: &Path, words: &[u8]) -> bool {
    std::fs::read(path).is_ok_and(|bytes| bytes.windows(words.len()).any(|w| w == words))
}
