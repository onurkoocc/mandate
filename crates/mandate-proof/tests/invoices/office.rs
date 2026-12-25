//! The computer of a clerk with that month: the core readers and writers of
//! `mandate-files` behind the adapters, a model that says what was recorded,
//! and the clerk's key.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ed25519_compact::{KeyPair, Seed};
use mandate_engine::{
    Adapters, Asked, Call, Called, Engine, Form, Found, Model, Outside, Permit, Places, Report,
    Settings, Tokens,
};
use mandate_files::{
    CellKind, Column, FolderFile, Language, Limits, Others, Read, Sheet, check_workbook,
    read_efatura, read_sheet, read_text_folder, write_workbook,
};
use mandate_lang::canonical::digest;
use mandate_lang::lock::{Assurance, Library, Package, Pin, Portable, Retest, join, open_file};
use mandate_ledger::{Host, Ledger, base64url, raw_digest};
use mandate_runtime::{Currency, Int, Json, Money, Record, Value};

use crate::files::{Files, LIST};

pub const PROGRAM: &str = include_str!("program.mdt");
const ADAPTERS: [(&str, &[&str]); 3] = [
    ("adapters.efatura", &["read_efatura"]),
    ("adapters.excel", &["read_sheet", "write_new_workbook"]),
    ("adapters.text", &["read_text_folder"]),
];

fn json(text: &str) -> Json {
    Json::read_outside(text.as_bytes()).unwrap()
}

fn members(json: &Json) -> &BTreeMap<String, Json> {
    match json {
        Json::Object(members) => members,
        other => panic!("{other:?}"),
    }
}

fn list(json: &Json) -> &[Json] {
    match json {
        Json::List(items) => items,
        other => panic!("{other:?}"),
    }
}

fn text(json: &Json) -> &str {
    match json {
        Json::Text(text) => text,
        other => panic!("{other:?}"),
    }
}

fn object(all: impl IntoIterator<Item = (&'static str, Json)>) -> Json {
    Json::Object(
        all.into_iter()
            .map(|(name, j)| (name.to_owned(), j))
            .collect(),
    )
}

fn word(text: &str) -> Json {
    Json::Text(text.to_owned())
}

fn manifest(name: &str, operations: &[&str]) -> Json {
    let file = format!(r#"{{"bytes":1,"digest":"sha256:{}"}}"#, "0".repeat(64));
    let operations: Vec<String> = operations
        .iter()
        .map(|name| {
            let (effect, retry, touches) = if name.starts_with("write") {
                ("write", "non_retryable", "output")
            } else {
                ("read_only", "read_only", "input")
            };
            format!(
                r#""{name}":{{"effect":"{effect}","retry":"{retry}","key":null,"reconcile":null,"touches":["{touches}"],"input_schema":{{"type":"object"}},"output_schema":{{"type":"object"}},"time_ms":60000,"output_bytes":16777216}}"#
            )
        })
        .collect();
    json(&format!(
        r#"{{"format":"mandate/adapter/1.0","name":"{name}","version":"1.0.0","targets":{{"linux-x86_64":{file}}},"destinations":[],"secrets":[],"isolation":"defined","operations":{{{}}}}}"#,
        operations.join(",")
    ))
}

fn package(program: &str) -> Package {
    let std = Library::std_table();
    let pin = |digest| Pin {
        version: "1.0.0".to_owned(),
        digest,
    };
    let adapters = ADAPTERS.iter().map(|(name, operations)| {
        let digest = digest("mandate/adapter/1.0", &manifest(name, operations));
        ((*name).to_owned(), pin(digest))
    });
    let portable = Portable {
        libraries: BTreeMap::from([(std.name.clone(), pin(std.digest()))]),
        adapters: adapters.collect(),
        assurance: Assurance {
            supervised_runs: 0,
            sample_rows: 0,
            retest: Retest::Stop,
        },
        lineage: None,
        signatures: Vec::new(),
    };
    open_file(join(program, &portable).as_bytes(), &[std]).unwrap_or_else(|p| panic!("{p:#?}"))
}

fn columns(of: &[(&str, CellKind, bool)]) -> Vec<Column> {
    of.iter()
        .map(|(label, kind, optional)| Column {
            field: format!("f{}", of.iter().position(|(l, _, _)| l == label).unwrap()),
            label: (*label).to_owned(),
            others: Others::default(),
            kind: kind.clone(),
            optional: *optional,
        })
        .collect()
}

/// A column that the program wants, as the engine says it to a reader.
fn wanted_column((at, json): (usize, &Json)) -> Column {
    let json = members(json);
    let others = |name: &str| {
        let all = json.get(name).map(list).unwrap_or_default().iter();
        all.map(|label| text(label).to_owned()).collect()
    };
    Column {
        field: format!("f{at}"),
        label: text(&json["label"]).to_owned(),
        others: Others {
            label: others("other_labels"),
            currency: others("other_currency_labels"),
        },
        kind: match text(&json["kind"]) {
            "money" => CellKind::AnyMoney(Some(text(&json["currency_label"]).to_owned())),
            "text" => CellKind::Text,
            other => panic!("{other}"),
        },
        optional: json["optional"] == Json::Bool(true),
    }
}

/// The answer of an adapter, as `mandate-engine` reads it: `cells` gives the
/// members of a row that was read.
fn told(read: &Read, cells: impl Fn(&str, &Record) -> Json) -> (Vec<Json>, Vec<Json>, Vec<Json>) {
    let (mut rows, mut numbers, mut rejected) = (Vec::new(), Vec::new(), Vec::new());
    for line in read.lines() {
        let origin = &line.sources.origins()[0];
        let number = origin.row().map(|row| Json::Number(row.to_string()));
        match &line.row {
            Ok(fields) => {
                rows.push(cells(origin.name(), fields));
                numbers.extend(number);
            }
            Err(reasons) => {
                let reasons: Vec<String> = reasons.iter().map(|r| r.text(Language::En)).collect();
                let mut one = vec![
                    ("file", word(origin.name())),
                    ("reason", word(&reasons.join("; "))),
                    ("raw", word(&line.raw)),
                ];
                one.extend(number.map(|number| ("row", number)));
                rejected.push(object(one));
            }
        }
    }
    (rows, numbers, rejected)
}

fn cell(value: &Value) -> Json {
    match value {
        Value::List(all) => Json::List(all.iter().map(cell).collect()),
        Value::Option(None) => Json::Null,
        Value::Option(Some(value)) => cell(value),
        Value::Text(text) => word(text),
        Value::Date(date) => word(&date.to_string()),
        Value::Enum(value) => word(value.name()),
        Value::Money(money) => word(&money.amount().to_string()),
        other => panic!("{other:?}"),
    }
}

fn folder(files: &BTreeMap<String, String>) -> impl Iterator<Item = FolderFile<'_>> {
    files.iter().map(|(name, text)| FolderFile {
        name,
        bytes: text.as_bytes(),
    })
}

/// A sheet that the program writes, as the writer takes it.
fn sheet_of(sheet: &Json) -> (String, Vec<Column>, Vec<Value>) {
    let sheet = members(sheet);
    let lira = Currency::parse("TRY").unwrap();
    let kinds: Vec<(&str, CellKind, bool)> = list(&sheet["columns"])
        .iter()
        .map(|column| {
            let column = members(column);
            let kind = match text(&column["type"]) {
                "money" => CellKind::Money(lira),
                "int" => CellKind::Int,
                "text" => CellKind::Text,
                other => panic!("{other}"),
            };
            (text(&column["name"]), kind, false)
        })
        .collect();
    let columns = columns(&kinds);
    let row = |row: &Json| {
        let fields = columns.iter().map(|column| {
            let value = match (&members(row)[&column.label], &column.kind) {
                (Json::Text(amount), CellKind::Money(_)) => {
                    Value::Money(Money::parse(amount, "TRY").unwrap())
                }
                (Json::Number(n), CellKind::Int) => Value::Int(Int::parse(n).unwrap()),
                (Json::Text(text), CellKind::Text) => Value::Text(text.clone()),
                other => panic!("{other:?}"),
            };
            (column.field.clone(), value)
        });
        Value::Record(Record::new(fields).unwrap())
    };
    let rows = list(&sheet["rows"]).iter().map(row).collect();
    (text(&sheet["name"]).to_owned(), columns, rows)
}

fn write(params: &Json) -> Vec<u8> {
    let parts: Vec<_> = list(&members(params)["sheets"])
        .iter()
        .map(sheet_of)
        .collect();
    let sheets: Vec<Sheet<'_>> = parts
        .iter()
        .map(|(name, columns, rows)| Sheet {
            name,
            columns,
            rows,
        })
        .collect();
    let bytes = write_workbook(&sheets, Language::En).unwrap();
    check_workbook(&bytes, &sheets, Language::En).unwrap();
    bytes
}

/// What came of a run.
pub struct Outcome {
    pub package: String,
    pub report: Report,
    pub workbook: Vec<u8>,
    pub export: Vec<u8>,
    pub trust: Json,
    pub replayed: Report,
}

pub struct Office<'f> {
    files: &'f Files,
    folder: PathBuf,
    draws: Cell<u64>,
    host: KeyPair,
    clerk: KeyPair,
    calls: Cell<usize>,
    written: RefCell<Vec<Vec<u8>>>,
}

impl<'f> Office<'f> {
    pub fn new(files: &'f Files, name: &str) -> Office<'f> {
        let folder = format!("mandate-proof-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        Office {
            files,
            folder,
            draws: Cell::new(0),
            host: KeyPair::from_seed(Seed::new([9; 32])),
            clerk: KeyPair::from_seed(Seed::new([1; 32])),
            calls: Cell::new(0),
            written: RefCell::default(),
        }
    }

    fn known(&self) -> (String, Json) {
        let head = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        let der = [&head[..], &self.clerk.pk[..]].concat();
        let id = raw_digest(&der);
        let record = format!(
            r#"{{"alg":"ed25519","key":"{id}","member":"ana","protection":"software","public_key":"{}","roles":["clerk"],"rp_id":null,"until":null}}"#,
            base64url(&der)
        );
        (id, json(&record))
    }

    /// Approves `program`, runs it for July 2026 and replays the run.
    pub fn compare(&self, program: &str) -> Outcome {
        let package = package(program);
        let (key, known) = self.known();
        let binding = json(&format!(
            r#"{{"format":"mandate/binding/1.0","package":"{}","model":{{"provider":"made_up","endpoint":"http://localhost:1","model":"made-up-small","revision":"made-up-small-1","effort":null,"max_output_tokens":2000,"secret":null,"destination":null}},"roles":{{"clerk":["{key}"]}},"secrets":{{}}}}"#,
            package.package_digest.as_str()
        ));
        let tariff = json(
            r#"{"format":"mandate/tariff/1.0","provider":"made_up","model":"made-up-small","currency":"USD","source":{"kind":"table","ref":"made-up"},"as_of":"2027-01-01T00:00:00.000Z","bands":[{"from":0,"to":1440,"input":"1","output":"1","cache_read":"1","cache_write":"1"}]}"#,
        );
        let settings = Settings {
            locale: mandate_card::LOCALE.to_owned(),
            keys: vec![known],
            origin: None,
            answer_within: None,
            sees: BTreeMap::new(),
            assurance: None,
            retention_days: None,
            uncounted: BTreeSet::new(),
            worker: "one".to_owned(),
        };
        let outside = Outside {
            host: self,
            adapters: self,
            model: self,
            places: self,
        };
        let ledger = Ledger::create(&self.folder.join("ledger.db"), self).unwrap();
        let mut engine = Engine::open(ledger, outside, settings).unwrap();
        let form = Form::Package {
            package: &package,
            binding: &binding,
            mode: "live",
        };
        let record = engine.prepare("ana", &form).unwrap().record;
        let message = format!("mandate/decision/1.0\n{}", record.to_canonical());
        let signature = base64url(&self.clerk.sk.sign(message.as_bytes(), None)[..]);
        let signature = json(&format!(r#"{{"alg":"ed25519","sig":"{signature}"}}"#));
        let envelope = object([("record", record), ("signature", signature)]);
        engine.decide(&envelope, None).unwrap();
        let input = Json::read(br#"{"month":{"$month":"2026-07"}}"#).unwrap();
        let report = engine
            .start(&package, &binding, &[tariff], "live", &input)
            .unwrap();
        let export = engine.export(&report.run).unwrap();
        let trust = engine.trust();
        let calls = self.calls.get();
        let replayed = engine.replay(&report.run, None).unwrap();
        assert_eq!(self.calls.get(), calls, "a replay calls nobody");
        assert!(self.written.borrow().len() < 2, "one file is written");
        Outcome {
            package: package.package_digest.as_str().to_owned(),
            report,
            workbook: self.written.borrow().first().cloned().unwrap_or_default(),
            export,
            trust,
            replayed,
        }
    }

    fn payments(&self, params: &Json, wanted: &Json) -> Json {
        assert!(!members(params).contains_key("sheet"));
        let columns: Vec<Column> = (0..).zip(list(wanted)).map(wanted_column).collect();
        let limits = Limits::default();
        let read = read_sheet(&self.files.list, "payments", LIST, None, &columns, &limits);
        let read = read.unwrap();
        let beside = |column: &Column| match &column.kind {
            CellKind::AnyMoney(Some(label)) => word(label),
            other => panic!("{other:?}"),
        };
        let (rows, numbers, rejected) = told(&read, |_, fields| {
            let mut cells = BTreeMap::new();
            for column in &columns {
                let value = fields.get(&column.field).unwrap();
                if let Value::Money(money) = value {
                    let code = word(money.currency().code());
                    cells.insert(text(&beside(column)).to_owned(), code);
                }
                cells.insert(column.label.clone(), cell(value));
            }
            Json::Object(cells)
        });
        let mut labels: Vec<Json> = columns.iter().map(|c| word(&c.label)).collect();
        labels.extend(columns.last().map(beside));
        object([
            ("file", word(LIST)),
            ("sheet", word(read.part().unwrap())),
            ("columns", Json::List(labels)),
            ("rows", Json::List(rows)),
            ("numbers", Json::List(numbers)),
            ("rejected", Json::List(rejected)),
        ])
    }

    fn e_invoices(&self) -> Json {
        let lira = Currency::parse("TRY").unwrap();
        let files = folder(&self.files.e_invoices);
        let read = read_efatura(files, "einvoices", lira, &Limits::default()).unwrap();
        let (rows, _, rejected) = told(&read, |file, fields| {
            let mut cells: BTreeMap<String, Json> = fields
                .iter()
                .map(|(name, value)| (name.to_owned(), cell(value)))
                .collect();
            cells.insert("file".to_owned(), word(file));
            cells.insert("currency".to_owned(), word("TRY"));
            Json::Object(cells)
        });
        object([
            ("rows", Json::List(rows)),
            ("rejected", Json::List(rejected)),
        ])
    }

    fn pages(&self) -> Json {
        let read = read_text_folder(folder(&self.files.pages), "papers", &Limits::default());
        let (rows, _, rejected) = told(&read.unwrap(), |_, fields| {
            let field = |name| cell(fields.get(name).unwrap());
            object([("name", field("name")), ("text", field("text"))])
        });
        let texts = rows.iter().map(|row| {
            let row = members(row);
            (text(&row["name"]).to_owned(), row["text"].clone())
        });
        object([
            ("texts", Json::Object(texts.collect())),
            ("rejected", Json::List(rejected)),
        ])
    }
}

impl Drop for Office<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Host for Office<'_> {
    fn now(&self) -> i64 {
        1_800_000_000_000
    }

    fn random(&self) -> Option<[u8; 32]> {
        self.draws.set(self.draws.get() + 1);
        let mut out = [7; 32];
        out[..8].copy_from_slice(&self.draws.get().to_le_bytes());
        Some(out)
    }

    fn public_key(&self) -> [u8; 32] {
        self.host.pk[..].try_into().unwrap()
    }

    fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        self.host.sk.sign(message, None)[..].try_into().ok()
    }
}

impl Adapters for Office<'_> {
    fn manifest(&self, adapter: &str) -> Option<Json> {
        let mut all = ADAPTERS.iter();
        let (name, operations) = all.find(|(name, _)| *name == adapter)?;
        Some(manifest(name, operations))
    }

    fn ready(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn call(&self, call: &Call<'_>) -> Called {
        self.calls.set(self.calls.get() + 1);
        let answer = match call.operation {
            "read_sheet" => self.payments(call.params, call.columns.unwrap()),
            "read_efatura" => self.e_invoices(),
            "read_text_folder" => self.pages(),
            "write_new_workbook" => {
                let bytes = write(call.params);
                let (size, digest) = (bytes.len().to_string(), raw_digest(&bytes));
                self.written.borrow_mut().push(bytes);
                object([("bytes", Json::Number(size)), ("digest", word(&digest))])
            }
            other => panic!("{other}"),
        };
        Called::Done(answer.to_canonical().into_bytes())
    }

    fn find(&self, _: &Call<'_>) -> Found {
        Found::Unknown
    }
}

impl Model for Office<'_> {
    fn infer(&self, request: &Json, _: &Json, _: Option<&str>, _: &Permit) -> Asked {
        self.calls.set(self.calls.get() + 1);
        let answer = &self.files.answers[text(&members(request)["give"])];
        Asked::Text {
            raw: answer.clone().into_bytes(),
            tokens: Some(Tokens {
                input: 500,
                output: 200,
                ..Tokens::default()
            }),
            revision: Some("made-up-small-1".to_owned()),
            fault: None,
        }
    }

    fn wait(&self, _: i64) -> bool {
        true
    }
}

impl Places for Office<'_> {
    fn secret(&self, _: &str) -> Option<String> {
        None
    }

    fn path(&self, name: &str) -> Option<String> {
        Some(format!("/made-up/{name}"))
    }
}

/// The texts of two columns of a sheet of the written workbook.
pub fn rows_of(workbook: &[u8], sheet: &str, labels: [&str; 2]) -> Vec<[String; 2]> {
    let columns = columns(&labels.map(|label| (label, CellKind::Text, false)));
    let limits = Limits::default();
    let read = read_sheet(
        workbook,
        "result",
        "result.xlsx",
        Some(sheet),
        &columns,
        &limits,
    );
    let read = read.unwrap();
    assert!(read.rejected(Language::En).is_empty(), "{sheet}");
    let row = |row: Value| {
        ["f0", "f1"].map(|field| match row.field(field).unwrap() {
            Value::Text(text) => text,
            other => panic!("{other:?}"),
        })
    };
    read.rows().into_iter().map(row).collect()
}
