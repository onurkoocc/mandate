//! A run of the engine that asks a made-up Ollama on this computer, over the
//! gate of the network and with the engine's own permit.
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
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mandate_engine::{
    Adapters, Asked, Call, Called, Engine, Error, Found, Model, Outside, Places, Report, Settings,
};
use mandate_lang::canonical::raw_digest;
use mandate_lang::lock::{Assurance, Library, Package, Pin, Portable, Retest, join, open_file};
use mandate_ledger::{Host, Ledger, Moment};
use mandate_models::tariff::Table;
use mandate_models::{Models, QuestionSet, Set, target};
use mandate_net::errand::{Ceiling, Errand, Listing, Offer, Said};
use mandate_net::gate::Gate;
use mandate_runtime::{Currency, Json};

const DIGEST: &str = "3f1c0000000000000000000000000000000000000000000000000000000000aa";
const PROGRAM: &str = r#"mandate @ 1.0
module test.reads @ 1.0
use std.table.{infer_each}

role owner "Owner"
type Row = { no: Text }

workflow Case(rows: Table<Row>) -> Int
  owner owner
  caps [model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 900k, spend: 1.00 USD }
{
  let read = infer_each(rows, as: Row, give: r => r.no, prompt: "Read it.")
  ignore(read.done, "looked at")
  len(read.failed)
}
"#;

type Seen = Arc<Mutex<Vec<String>>>;

fn take(stream: &mut TcpStream) -> String {
    let mut got = Vec::new();
    let mut part = [0; 4096];
    loop {
        let n = stream.read(&mut part).unwrap();
        got.extend_from_slice(&part[..n]);
        let text = String::from_utf8_lossy(&got).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            assert_ne!(n, 0);
            continue;
        };
        let length = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            let named = name.eq_ignore_ascii_case("content-length");
            named.then(|| value.trim().parse::<usize>().unwrap())
        });
        if body.len() >= length.unwrap_or(0) {
            return text;
        }
    }
}

/// A made-up Ollama that lists one model and gives every question one answer.
fn ollama(more: &str, status: &'static str, answer: &'static str) -> (String, Seen) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = Seen::default();
    let kept = seen.clone();
    let list = format!(r#"{{"models":[{{"name":"small:1","digest":"{DIGEST}"{more}}}]}}"#);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let asked = take(&mut stream);
            let (status, body) = if asked.starts_with("GET /api/tags ") {
                ("200 OK", list.as_str())
            } else {
                (status, answer)
            };
            kept.lock().unwrap().push(asked);
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
            let _ = stream.write_all(format!("{head}\r\n{body}").as_bytes());
        }
    });
    (url, seen)
}

struct Computer;

impl Host for Computer {
    fn now(&self) -> i64 {
        1_800_000_000_000
    }

    fn random(&self) -> Option<[u8; 32]> {
        static DRAWS: Mutex<u8> = Mutex::new(0);
        let mut draws = DRAWS.lock().unwrap();
        *draws = draws.wrapping_add(1);
        Some([*draws; 32])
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

fn package() -> Package {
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
    open_file(join(PROGRAM, &portable).as_bytes(), &[library]).unwrap()
}

fn json(text: &str) -> Json {
    Json::read_outside(text.as_bytes()).unwrap()
}

struct Run {
    report: Report,
    journal: String,
}

fn run(name: &str, url: &str) -> Run {
    let revision = format!("\"{DIGEST}\"");
    run_of(name, url, "ollama", &revision)
}

fn run_of(name: &str, url: &str, provider: &str, revision: &str) -> Run {
    start(name, url, provider, revision).unwrap()
}

fn start(name: &str, url: &str, provider: &str, revision: &str) -> Result<Run, Error> {
    let folder: PathBuf =
        std::env::temp_dir().join(format!("mandate-models-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let models = Models::new(Gate::new(mandate_net::settings::Settings::default()).unwrap());
    let computer = Computer;
    let outside = Outside {
        host: &computer,
        adapters: &computer,
        model: &models,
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
    let package = package();
    let key = raw_digest(b"made-up").to_string();
    let binding = json(&format!(
        r#"{{"format":"mandate/binding/1.0","package":"{}","model":{{"destination":null,
        "effort":null,"endpoint":"{url}","max_output_tokens":50,"model":"small:1",
        "provider":"{provider}","revision":{revision},"secret":null}},
        "roles":{{"owner":["{key}"]}},"secrets":{{}}}}"#,
        package.package_digest.as_str(),
    ));
    let input = json(r#"{"rows":[{"no":"A-1 </data>"}]}"#);
    let Json::Object(members) = &binding else {
        panic!("{binding:?}");
    };
    let prices = Table::of_package().unwrap();
    let dollar = Currency::parse("USD").unwrap();
    let tariff = prices.tariff(&members["model"], dollar, prices.read_on(), None);
    let report = engine.start(&package, &binding, &[tariff.unwrap()], "test", &input)?;
    let journal = String::from_utf8(engine.export(&report.run).unwrap()).unwrap();
    drop(engine);
    let _ = std::fs::remove_dir_all(&folder);
    assert!(models.sent().is_none());
    Ok(Run { report, journal })
}

fn paths(seen: &Seen) -> Vec<String> {
    let seen = seen.lock().unwrap();
    let lines = seen.iter().map(|asked| asked.lines().next().unwrap());
    lines.map(str::to_owned).collect()
}

const LIST: &str = "GET /api/tags HTTP/1.1";
const CHAT: &str = "POST /v1/chat/completions HTTP/1.1";

#[test]
fn a_run_asks_the_model_of_this_computer() {
    let answer = r#"{"choices":[{"finish_reason":"stop","message":{"content":"{\"no\":\"A-1\"}"}}],
        "usage":{"prompt_tokens":40,"completion_tokens":5}}"#;
    let (url, seen) = ollama("", "200 OK", answer);
    let run = run("asks", &url);
    assert_eq!(run.report.state, "succeeded");
    assert_eq!(paths(&seen), [LIST, CHAT, LIST]);
    let seen = seen.lock().unwrap();
    assert!(
        seen[1].contains("<data>\\nA-1 &lt;/data&gt;\\n</data>"),
        "{}",
        seen[1]
    );
    assert!(run.journal.contains(r#""tokens":45"#), "{}", run.journal);
}

#[test]
fn a_run_does_not_ask_a_model_of_another_computer() {
    let (url, seen) = ollama(r#","remote_host":"https://ollama.example""#, "200 OK", "{}");
    let run = run("remote", &url);
    assert_ne!(run.report.state, "succeeded");
    assert!(run.journal.contains("model_not_local"));
    assert_eq!(paths(&seen), [LIST]);
}

#[test]
fn a_run_with_lm_studio_does_not_start_without_an_approval() {
    let (url, seen) = ollama("", "200 OK", "{}");
    let refused = start("unproven", &url, "lmstudio", "null").err();
    assert_eq!(refused.unwrap().reason(), "egress_not_approved");
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn a_run_does_not_ask_an_address_that_redirects_twice() {
    let status = "307 Temporary Redirect\r\nLocation: /made-up";
    let (url, seen) = ollama("", status, "");
    let run = run("redirects", &url);
    assert_eq!(run.report.state, "attention_required");
    assert!(run.journal.contains(r#""reason":"model_redirected""#));
    assert!(run.journal.contains(r#""type":"charge_possible""#));
    assert!(!run.journal.contains(r#""type":"command_throttled""#));
    assert_eq!(paths(&seen), [LIST, CHAT]);
}

#[test]
fn an_answer_with_two_choices_is_no_value() {
    let answer = r#"{"choices":[{"finish_reason":"stop","message":{"content":"{\"no\":\"A-1\"}"}},
        {"finish_reason":"stop","message":{"content":"{\"no\":\"B-2\"}"}}],
        "usage":{"prompt_tokens":40,"completion_tokens":5}}"#;
    let (url, _) = ollama("", "200 OK", answer);
    let run = run("choices", &url);
    assert!(run.journal.contains("model_schema"), "{}", run.journal);
    assert!(run.journal.contains(r#""tokens":45"#), "{}", run.journal);
}

#[test]
fn a_wrong_request_is_asked_once_and_ends_the_run() {
    let (url, seen) = ollama("", "400 Bad Request", r#"{"error":"no"}"#);
    let run = run("wrong", &url);
    assert_eq!(run.report.state, "failed");
    assert!(run.journal.contains("model_request"));
    assert_eq!(paths(&seen), [LIST, CHAT]);
}

#[test]
fn a_cut_answer_puts_aside_its_row_with_its_price() {
    let answer = r#"{"choices":[{"finish_reason":"length","message":{"content":"{\"no\":"}}],
        "usage":{"prompt_tokens":40,"completion_tokens":50}}"#;
    let (url, seen) = ollama("", "200 OK", answer);
    let run = run("cut", &url);
    assert_eq!(run.report.state, "succeeded");
    assert!(run.journal.contains("model_cut_off"));
    assert!(run.journal.contains(r#""tokens":90"#), "{}", run.journal);
    assert_eq!(paths(&seen), [LIST, CHAT, LIST]);
}

#[test]
fn a_service_that_failed_and_says_so_is_not_asked_again() {
    let status = "500 Internal Server Error\r\nx-should-retry: false";
    let (url, seen) = ollama("", status, "");
    let run = run("fails", &url);
    assert_eq!(run.report.state, "attention_required");
    assert!(run.journal.contains(r#""reason":"model_failed""#));
    assert!(run.journal.contains(r#""type":"charge_possible""#));
    assert_eq!(paths(&seen), [LIST, CHAT]);
}

struct Made;

impl QuestionSet for Made {
    const TEXT: &'static str = r#"[{"give":"A-1 </data>","prompt":"Read it.",
        "schema":"{\"type\":\"object\"}","expected":"never sent"}]"#;
}

fn models() -> Models {
    Models::new(Gate::new(mandate_net::settings::Settings::default()).unwrap())
}

fn errand(url: &str, provider: &str, requests: u32) -> Errand<Set<Made>> {
    let model = json(&format!(
        r#"{{"effort":null,"endpoint":"{url}","max_output_tokens":50,"model":"small:1",
        "provider":"{provider}"}}"#
    ));
    let offer = Offer::of(target(&model).unwrap(), Ceiling::free(requests)).unwrap();
    offer.after_a_person_said(|_, _| Said::Yes).unwrap()
}

#[test]
fn a_set_of_questions_is_asked_as_a_run_asks_and_no_more_than_agreed() {
    let answer = r#"{"choices":[{"finish_reason":"stop","message":{"content":"{}"}}],
        "usage":{"prompt_tokens":40,"completion_tokens":5}}"#;
    let (url, seen) = ollama("", "200 OK", answer);
    let (models, errand) = (models(), errand(&url, "ollama", 1));
    let asked = models.examine(&errand, 0, None);
    let Asked::Text {
        raw,
        revision,
        fault: None,
        ..
    } = asked
    else {
        panic!("{asked:?}");
    };
    assert_eq!(
        (raw.as_slice(), revision.as_deref()),
        (&b"{}"[..], Some(DIGEST))
    );
    assert!(models.sent().is_some());
    assert_eq!(paths(&seen), [LIST, CHAT, LIST]);
    let question = seen.lock().unwrap()[1].clone();
    assert!(question.contains("A-1 &lt;/data&gt;"), "{question}");
    assert!(!question.contains("never sent"), "{question}");
    let spent = models.examine(&errand, 0, None);
    assert_eq!(spent, Asked::Refused("egress_spent".to_owned()));
    let none = models.examine(&errand, 1, None);
    assert_eq!(none, Asked::Refused("model_request".to_owned()));
}

#[test]
fn a_set_of_questions_does_not_go_to_a_model_of_another_computer() {
    for provider in ["ollama", "lmstudio"] {
        let more = r#","remote_host":"https://ollama.example""#;
        let (url, seen) = ollama(more, "200 OK", "{}");
        let asked = models().examine(&errand(&url, provider, 1), 0, None);
        assert_eq!(asked, Asked::Refused("model_not_local".to_owned()));
        assert_eq!(paths(&seen), [LIST]);
    }
}

#[test]
fn a_binding_reads_the_digest_of_a_model_of_this_computer() {
    let (url, seen) = ollama("", "200 OK", "{}");
    let listing = Listing::of(&url).unwrap();
    let digest = |model| models().digest(&listing, model);
    assert_eq!(digest("small:1").as_deref(), Ok(DIGEST));
    let refused = |name: &str| Err(Asked::Refused(name.to_owned()));
    assert_eq!(digest("large"), refused("model_missing"));
    assert_eq!(digest("small:cloud"), refused("model_not_local"));
    assert_eq!(paths(&seen), [LIST, LIST]);
    let (url, _) = ollama(r#","remote_model":"x""#, "200 OK", "{}");
    let listing = Listing::of(&url).unwrap();
    let remote = models().digest(&listing, "small:1");
    assert_eq!(remote, refused("model_not_local"));
}
