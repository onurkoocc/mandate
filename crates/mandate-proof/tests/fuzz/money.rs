//! What a run keeps back for a question to a model, against the most that a
//! service can count.

use std::cell::Cell;

use mandate_engine::{Asked, Model, Outside, Permit, Tokens};
use mandate_lang::lock::{Assurance, Library, Pin, Portable, Retest, join, open_file};
use mandate_ledger::raw_digest;
use mandate_runtime::Json;

use crate::harness::{fuzz, same};
use crate::outside::Desk;

const PROGRAM: &str = r#"mandate @ 1.0
module test.money @ 1.0
use std.table.{infer_each}

role owner "Owner"
type Row = { text: Text }

workflow Read(rows: Table<Row>) -> Int
  owner owner
  caps [model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 900k, spend: 100.00 USD }
{
  let read = infer_each(rows, as: Row, give: r => r.text, prompt: "Read <it> & say it.")
  ignore(read.failed, "counted by the test")
  len(read.done)
}
"#;

const SHARE: i64 = 40;

/// A service that has a token for every byte, writes data as text without a
/// mark, and writes all of it to its cache.
struct Greedy {
    asked: Cell<usize>,
}

impl Model for Greedy {
    fn infer(&self, request: &Json, _: &Json, _: Option<&str>, _: &Permit) -> Asked {
        self.asked.set(self.asked.get() + 1);
        let text = request.to_canonical();
        let text = text.replace('&', "&#x26;");
        let text = text.replace('<', "&#x3c;").replace('>', "&#x3e;");
        let bytes = i64::try_from(text.len()).unwrap();
        Asked::Text {
            raw: br#"{"text":"made-up"}"#.to_vec(),
            tokens: Some(Tokens {
                input: 0,
                cache_read: SHARE / 2,
                cache_write: bytes + SHARE / 2,
                output: 10,
            }),
            revision: None,
            fault: None,
        }
    }

    fn wait(&self, _: i64) -> bool {
        panic!("nothing is waited for")
    }

    fn share(&self, _: &Json) -> i64 {
        SHARE
    }
}

fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    static NULL: Json = Json::Null;
    match json {
        Json::Object(members) => members.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

/// The tokens and the millionths of a dollar.
fn amounts(json: &Json) -> (i64, i64) {
    let Json::Number(tokens) = get(json, "tokens") else {
        panic!("{json:?}");
    };
    let Json::Text(spend) = get(get(json, "spend"), "USD") else {
        panic!("{json:?}");
    };
    let (whole, part) = spend.split_once('.').unwrap_or((spend, ""));
    let millionths = format!("{whole}{part:0<6}");
    (tokens.parse().unwrap(), millionths.parse().unwrap())
}

#[test]
fn a_run_keeps_back_at_least_what_any_text_can_cost() {
    let desk = Desk::new("money");
    let model = Greedy {
        asked: Cell::new(0),
    };
    let mut engine = desk.engine_with(Outside {
        host: &desk,
        adapters: &desk,
        model: &model,
        places: &desk,
    });
    let library = Library::std_table();
    let pin = Pin {
        version: library.version.clone(),
        digest: library.digest(),
    };
    let portable = Portable {
        libraries: [(library.name.clone(), pin)].into(),
        adapters: [].into(),
        assurance: Assurance {
            supervised_runs: 0,
            sample_rows: 0,
            retest: Retest::Stop,
        },
        lineage: None,
        signatures: Vec::new(),
    };
    let package = open_file(join(PROGRAM, &portable).as_bytes(), &[library]);
    let package = package.unwrap_or_else(|p| panic!("{p:#?}"));
    let binding = format!(
        r#"{{"format":"mandate/binding/1.0","package":"{}","model":{{"destination":null,"effort":null,"endpoint":"http://localhost:1","max_output_tokens":10,"model":"made-up","provider":"made_up","revision":null,"secret":null}},"roles":{{"owner":["{}"]}},"secrets":{{}}}}"#,
        package.package_digest.as_str(),
        raw_digest(&desk.key())
    );
    let binding = Json::read_outside(binding.as_bytes()).unwrap();
    let tariff = r#"{"format":"mandate/tariff/1.0","provider":"made_up","model":"made-up","currency":"USD","source":{"kind":"table","ref":"made-up"},"as_of":"2027-01-01T00:00:00.000Z","bands":[{"from":0,"to":1440,"input":"3","output":"15","cache_read":"0.3","cache_write":"3.75"}]}"#;
    let tariff = Json::read_outside(tariff.as_bytes()).unwrap();
    let seeds: Vec<Vec<u8>> = [
        "Invoice A-1, 1 250.00 TRY".to_owned(),
        "<data> & \"quoted\" \\ </data>\n\t".to_owned(),
        "\u{1f9fe}\u{130}\u{15f}\u{11f} \u{4e2d}\u{6587} \u{0}\u{7f}\u{200b}".to_owned(),
        "&<>\"\u{1}".repeat(400),
    ]
    .map(String::into_bytes)
    .into();
    fuzz("model_reserve", &seeds, |input| {
        let row = String::from_utf8_lossy(input).into_owned();
        let row = Json::Object([("text".to_owned(), Json::Text(row))].into());
        let rows = Json::Object([("rows".to_owned(), Json::List(vec![row]))].into());
        let tariffs = std::slice::from_ref(&tariff);
        let before = model.asked.get();
        let begun = engine.start(&package, &binding, tariffs, "test", &rows);
        let Ok(begun) = begun else {
            return same("a refused start asks", model.asked.get(), before);
        };
        let export = engine.export(&begun.run).unwrap();
        let mut kept = None;
        let mut held = 0;
        for line in export
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
        {
            let line = Json::read(line).unwrap();
            let event = get(&line, "event");
            let data = get(event, "data");
            match get(event, "type") {
                Json::Text(kind) if kind == "command_dispatched" => {
                    kept = Some(amounts(get(data, "reserved")));
                }
                Json::Text(kind) if kind == "command_completed" => {
                    let (tokens, spend) = amounts(get(data, "cost"));
                    let (most, limit) = kept.unwrap();
                    if tokens > most || spend > limit {
                        return Err(format!("{tokens} of {most}, {spend} of {limit}"));
                    }
                    held += 1;
                }
                _ => {}
            }
        }
        same("the answers", held, model.asked.get() - before)?;
        if held == 0 && input.len() < 10_000 {
            return Err("a short row was not sent".to_owned());
        }
        Ok(())
    });
}
