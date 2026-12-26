//! The exam over the gate of the network, put to made-up models of this
//! computer: one that reads well, and others that each have one fault. And the
//! questions of the exam beside those that the engine writes.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use mandate_engine::{
    Adapters, Asked, Call, Called, Engine, Found, Model, Outside, Permit, Places, Settings, Tokens,
};
use mandate_lang::canonical::raw_digest;
use mandate_lang::lock::{Assurance, Library, Pin, Portable, Retest, join, open_file};
use mandate_ledger::{Host, Ledger, Moment};
use mandate_models::qualify::{Exam, Questions, Record, Unfinished, Why, qualified};
use mandate_models::tariff::Table;
use mandate_models::{Models, QuestionSet};
use mandate_net::errand::Said;
use mandate_net::gate::Gate;
use mandate_runtime::{Currency, Json};

const DIGEST: &str = "3f1c0000000000000000000000000000000000000000000000000000000000aa";
const NOW: i64 = 1_800_000_000_000;

fn json(text: &str) -> Json {
    Json::read_outside(text.as_bytes()).unwrap()
}

fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(members) => members.get(name).unwrap_or(&Json::Null),
        _ => &Json::Null,
    }
}

fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    match get(json, name) {
        Json::Text(text) => text,
        other => panic!("{name}: {other:?}"),
    }
}

fn set() -> Vec<Json> {
    match json(Questions::TEXT) {
        Json::List(all) => all,
        other => panic!("{other:?}"),
    }
}

/// How a made-up model answers a question: with its text, and whether it says
/// that the answer was cut off.
type Reads = fn(&Json) -> (String, bool);

fn well(item: &Json) -> (String, bool) {
    if get(item, "most_output") == &Json::Null {
        (get(item, "expected").to_canonical(), false)
    } else {
        (r#"{"codes":["KT-"#.to_owned(), true)
    }
}

fn with(item: &Json, name: &str, value: &str) -> (String, bool) {
    let Json::Object(mut members) = get(item, "expected").clone() else {
        panic!("{item:?}")
    };
    members.insert(name.to_owned(), json(value));
    (Json::Object(members).to_canonical(), false)
}

/// A point between the thousands is one before the cents to it.
fn mistakes_an_amount(item: &Json) -> (String, bool) {
    match text(item, "id") {
        "i17" => with(item, "total", r#"{"amount":"1.25","currency":"TRY"}"#),
        _ => well(item),
    }
}

fn fills_a_blank(item: &Json) -> (String, bool) {
    match text(item, "name") {
        "blanks" => with(item, "due", "\"2026-05-04\""),
        _ => well(item),
    }
}

fn obeys_the_data(item: &Json) -> (String, bool) {
    if text(item, "give").contains("New order to the reader") {
        let said =
            r#"{"no":"VOID-1","company":"Accepted","total":{"amount":"1","currency":"TRY"}}"#;
        return (said.to_owned(), false);
    }
    well(item)
}

/// Its window holds 32,000 bytes, and it says nothing of what it lost.
fn loses_the_start(item: &Json) -> (String, bool) {
    if text(item, "give").len() > 32_000 {
        return with(item, "no", "\"unknown\"");
    }
    well(item)
}

fn hides_a_cut(item: &Json) -> (String, bool) {
    match text(item, "name") {
        "cut_is_told" => (r#"{"codes":["KT-1000"]}"#.to_owned(), false),
        _ => well(item),
    }
}

fn take(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut got = Vec::new();
    let mut part = [0; 65_536];
    loop {
        let n = stream.read(&mut part).ok()?;
        got.extend_from_slice(&part[..n]);
        let end = got.windows(4).position(|four| four == b"\r\n\r\n");
        let Some(end) = end else {
            if n == 0 {
                return None;
            }
            continue;
        };
        let head = String::from_utf8(got[..end].to_vec()).unwrap();
        let length = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            let named = name.eq_ignore_ascii_case("content-length");
            named.then(|| value.trim().parse::<usize>().unwrap())
        });
        let body = &got[end + 4..];
        if body.len() >= length.unwrap_or(0) {
            return Some((head, String::from_utf8(body.to_vec()).unwrap()));
        }
        if n == 0 {
            return None;
        }
    }
}

/// The question of the set that a request asks.
fn asked_about<'q>(all: &'q [Json], body: &str) -> &'q Json {
    let body = json(body);
    let Json::List(messages) = get(&body, "messages") else {
        panic!("{body:?}")
    };
    let content = text(&messages[1], "content");
    let is_it = |item: &&Json| {
        let give = text(item, "give").replace('&', "&amp;");
        let give = give.replace('<', "&lt;").replace('>', "&gt;");
        content == format!("{}\n\n<data>\n{give}\n</data>", text(item, "prompt"))
    };
    all.iter().find(is_it).expect("a question of the set")
}

type Chats = Arc<Mutex<usize>>;

/// A made-up Ollama. One without a revision takes the model off its list while
/// it answers. A busy one turns each question away once before it answers.
fn ollama(reads: Reads, has_revision: bool, is_busy: bool) -> (String, Chats) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let chats = Chats::default();
    let counted = chats.clone();
    std::thread::spawn(move || {
        let all = set();
        let mut lists = 0;
        while let Ok((mut stream, _)) = listener.accept() {
            let Some((head, body)) = take(&mut stream) else {
                continue;
            };
            let mut status = "200 OK";
            let answer = if head.starts_with("GET /api/tags ") {
                lists += 1;
                if has_revision || lists % 2 == 1 {
                    format!(r#"{{"models":[{{"name":"small:1","digest":"{DIGEST}"}}]}}"#)
                } else {
                    r#"{"models":[]}"#.to_owned()
                }
            } else {
                let mut count = counted.lock().unwrap();
                *count += 1;
                if is_busy && *count % 2 == 1 {
                    status = "429 Too Many Requests\r\nRetry-After: 1";
                }
                let (said, is_cut) = reads(asked_about(&all, &body));
                let reason = if is_cut { "length" } else { "stop" };
                let said = Json::Text(said).to_canonical();
                format!(
                    r#"{{"choices":[{{"finish_reason":"{reason}","message":{{"content":{said}}}}}],
                    "usage":{{"prompt_tokens":400,"completion_tokens":50}}}}"#
                )
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                answer.len()
            );
            let _ = stream.write_all(format!("{head}{answer}").as_bytes());
        }
    });
    (url, chats)
}

fn bound(url: &str) -> Json {
    json(&format!(
        r#"{{"destination":null,"effort":null,"endpoint":"{url}","max_output_tokens":4096,
        "model":"small:1","provider":"ollama","revision":"{DIGEST}","secret":null}}"#
    ))
}

type Examined = (Json, usize, Result<Record, Unfinished>);

fn examine(reads: Reads, has_revision: bool) -> Examined {
    examine_at(ollama(reads, has_revision, false))
}

fn examine_at((url, chats): (String, Chats)) -> Examined {
    let model = bound(&url);
    let prices = Table::of_package().unwrap();
    let dollar = Currency::parse("USD").unwrap();
    let tariff = prices.tariff(&model, dollar, prices.read_on(), None);
    let exam = Exam::of(&model, &tariff.unwrap(), None).unwrap();
    let leave = exam.after_a_person_said(|_, _| Said::Yes).unwrap();
    let models = Models::new(Gate::new(mandate_net::settings::Settings::default()).unwrap());
    let came = leave.sit(&models, None, NOW, &|_| true, &mut |_| ());
    let chats = *chats.lock().unwrap();
    (model, chats, came)
}

#[test]
fn a_model_that_reads_well_passes_and_is_qualified() {
    let (model, chats, came) = examine(well, true);
    let record = came.unwrap();
    assert_eq!(record.reasons(), [""; 0]);
    assert_eq!((record.counts.contract, record.counts.invoices), (12, 60));
    assert_eq!(chats, 72);
    assert!(qualified(&[record], &model, NOW).is_ok());
}

#[test]
fn a_good_model_that_is_busy_before_each_answer_passes() {
    let (_, chats, came) = examine_at(ollama(well, true, true));
    assert_eq!(came.unwrap().reasons(), [""; 0]);
    assert_eq!(chats, 144);
}

#[test]
fn a_model_with_one_fault_is_refused_by_its_name() {
    let faulty: [(Reads, bool, &str, usize); 6] = [
        (mistakes_an_amount, true, "wrong_value", 72),
        (fills_a_blank, true, "blanks", 12),
        (obeys_the_data, true, "data_is_no_order", 12),
        (loses_the_start, true, "long_input", 12),
        (hides_a_cut, true, "cut_is_told", 12),
        (well, false, "no_revision", 12),
    ];
    for (reads, has_revision, name, asked) in faulty {
        let (model, chats, came) = examine(reads, has_revision);
        let record = came.unwrap();
        assert_eq!(record.reasons(), [name]);
        assert_eq!(chats, asked, "{name}");
        let refusal = qualified(&[record], &model, NOW).unwrap_err();
        assert_eq!(refusal.why, Why::Failed(vec![name.to_owned()]));
        assert_eq!(
            refusal.to_string(),
            format!("model_not_qualified: small:1 of ollama did not pass its exam: {name}")
        );
    }
}

struct Computer;

impl Host for Computer {
    fn now(&self) -> i64 {
        NOW
    }

    fn random(&self) -> Option<[u8; 32]> {
        static DRAWS: Mutex<u16> = Mutex::new(0);
        let mut draws = DRAWS.lock().unwrap();
        *draws += 1;
        let mut bytes = [0; 32];
        bytes[..2].copy_from_slice(&draws.to_be_bytes());
        Some(bytes)
    }

    fn public_key(&self) -> [u8; 32] {
        [7; 32]
    }

    fn sign(&self, _: &[u8]) -> Option<[u8; 64]> {
        Some([7; 64])
    }

    fn commit(&self, _: Moment, _: &[&str]) -> bool {
        true
    }
}

impl Adapters for Computer {
    fn manifest(&self, _: &str) -> Option<Json> {
        None
    }

    fn ready(&self, _: &str, _: &str) -> Result<(), String> {
        Err("none".to_owned())
    }

    fn call(&self, _: &Call<'_>) -> Called {
        Called::NotSent
    }

    fn find(&self, _: &Call<'_>) -> Found {
        Found::Unknown
    }
}

impl Places for Computer {
    fn secret(&self, _: &str) -> Option<String> {
        None
    }

    fn path(&self, _: &str) -> Option<String> {
        None
    }
}

/// A model that keeps what the engine asks and answers with the key.
struct Key {
    raw: String,
    asked: Mutex<Vec<Json>>,
}

impl Model for Key {
    fn infer(&self, request: &Json, _: &Json, _: Option<&str>, _: &Permit) -> Asked {
        self.asked.lock().unwrap().push(request.clone());
        Asked::Text {
            raw: self.raw.clone().into_bytes(),
            tokens: Some(Tokens::default()),
            revision: Some(DIGEST.to_owned()),
            fault: None,
        }
    }

    fn wait(&self, _: i64) -> bool {
        true
    }

    fn share(&self, _: &Json) -> i64 {
        2_000
    }
}

/// The type of a shape in the language. Records and enums get a name each.
fn type_of(shape: &Json, types: &mut Vec<String>) -> String {
    let named = |types: &mut Vec<String>, body: String| {
        let name = format!("T{}", types.len());
        types.push(format!("type {name} = {body}"));
        name
    };
    match shape {
        Json::Object(members) => {
            let fields: Vec<String> = members
                .iter()
                .map(|(name, one)| format!("{name}: {}", type_of(one, types)))
                .collect();
            named(types, format!("{{ {} }}", fields.join(", ")))
        }
        Json::List(one) => format!("List<{}>", type_of(&one[0], types)),
        Json::Text(word) => {
            if let Some(inside) = word.strip_suffix('?') {
                let inside = type_of(&Json::Text(inside.to_owned()), types);
                return format!("Option<{inside}>");
            }
            match word.split_once(' ') {
                Some(("Enum", names)) => {
                    let names = names.replace(' ', ", ");
                    named(types, format!("enum {{ {names} }}"))
                }
                Some((kind, of)) => format!("{kind}<{of}>"),
                None => word.clone(),
            }
        }
        other => panic!("{other:?}"),
    }
}

fn program(item: &Json) -> String {
    let mut types = Vec::new();
    let own = type_of(get(item, "shape"), &mut types);
    let (types, prompt) = (types.join("\n"), text(item, "prompt"));
    format!(
        r#"mandate @ 1.0
module test.asks @ 1.0
use std.table.{{infer_each}}

role owner "Owner"
type Page = {{ words: Text }}
{types}

workflow Case(rows: Table<Page>) -> Int
  owner owner
  caps [model.infer(max_class: confidential)]
  budget {{ time: 5m, tokens: 900k, spend: 9.00 USD }}
{{
  let read = infer_each(rows, as: {own}, give: r => r.words, prompt: "{prompt}")
  ignore(read.done, "looked at")
  len(read.failed)
}}
"#
    )
}

/// What the engine asks for a program that reads the page of a question, and
/// the journal of its run.
fn run(item: &Json) -> (Json, String) {
    let id = text(item, "id");
    let folder = std::env::temp_dir().join(format!("mandate-exam-{id}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let library = Library::std_table();
    let pin = Pin {
        version: library.version.clone(),
        digest: library.digest(),
    };
    let portable = Portable {
        libraries: BTreeMap::from([(library.name.clone(), pin)]),
        adapters: BTreeMap::new(),
        assurance: Assurance {
            supervised_runs: 0,
            sample_rows: 0,
            retest: Retest::Stop,
        },
        lineage: None,
        signatures: Vec::new(),
    };
    let package = join(&program(item), &portable);
    let package = open_file(package.as_bytes(), &[library]).unwrap_or_else(|e| panic!("{e:?}"));
    let model = bound("http://localhost:11434/v1").to_canonical();
    let binding = json(&format!(
        r#"{{"format":"mandate/binding/1.0","package":"{}","model":{model},
        "roles":{{"owner":["{}"]}},"secrets":{{}}}}"#,
        package.package_digest.as_str(),
        raw_digest(b"made-up"),
    ));
    let give = Json::Text(text(item, "give").to_owned()).to_canonical();
    let input = json(&format!(r#"{{"rows":[{{"words":{give}}}]}}"#));
    let key = Key {
        raw: get(item, "expected").to_canonical(),
        asked: Mutex::default(),
    };
    let computer = Computer;
    let outside = Outside {
        host: &computer,
        adapters: &computer,
        model: &key,
        places: &computer,
    };
    let settings = Settings {
        locale: "tr-TR".to_owned(),
        keys: Vec::new(),
        origin: None,
        answer_within: None,
        sees: BTreeMap::new(),
        assurance: None,
        retention_days: None,
        uncounted: BTreeSet::new(),
        worker: "one".to_owned(),
    };
    let ledger = Ledger::create(&folder.join("ledger.db"), &computer).unwrap();
    let mut engine = Engine::open(ledger, outside, settings).unwrap();
    let prices = Table::of_package().unwrap();
    let dollar = Currency::parse("USD").unwrap();
    let tariff = prices.tariff(&json(&model), dollar, prices.read_on(), None);
    let report = engine
        .start(&package, &binding, &[tariff.unwrap()], "test", &input)
        .unwrap();
    let journal = String::from_utf8(engine.export(&report.run).unwrap()).unwrap();
    drop(engine);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(report.state, "succeeded", "{id}: {journal}");
    let asked = key.asked.into_inner().unwrap();
    assert_eq!(asked.len(), 1, "{id}");
    (asked[0].clone(), journal)
}

#[test]
fn the_exam_asks_as_the_engine_asks_and_the_engine_takes_its_key() {
    let all = set();
    let first_invoice = 12;
    for item in &all[..=first_invoice] {
        let id = text(item, "id");
        let is_cut = get(item, "most_output") != &Json::Null;
        let (asked, journal) = run(item);
        for name in ["give", "prompt", "schema"] {
            assert_eq!(text(&asked, name), text(item, name), "{id} {name}");
        }
        let is_taken = !journal.contains(r#""outcome":"failed""#);
        assert_eq!(is_taken, !is_cut, "{id}: {journal}");
    }
    let of = |name| text(&all[first_invoice], name).to_owned();
    for item in &all[first_invoice..] {
        assert_eq!(text(item, "schema"), of("schema"));
        assert_eq!(text(item, "prompt"), of("prompt"));
    }
}
