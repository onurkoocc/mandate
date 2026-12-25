//! What adapters and models answer, and an engine that waits for a decision.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ed25519_compact::{KeyPair, Seed};
use mandate_engine::seam::{Approval, Ask, Core, Infer, Proof, Read, Stop, Verdict};
use mandate_engine::{
    Adapters, Asked, Call, Called, Engine, Form, Found, Model, Outside, Permit, Places, Settings,
    eval,
};
use mandate_host::adapter::answer_in;
use mandate_lang::compile_text;
use mandate_lang::lock::{Assurance, Portable, Retest, join, open_file};
use mandate_ledger::{Host, Ledger, base64url, raw_digest};
use mandate_runtime::{Json, Value};

use crate::harness::{file, fuzz, same};

#[test]
fn the_lines_of_an_adapter_are_read_alike_in_any_pieces() {
    let seeds: Vec<Vec<u8>> = [
        "{\"id\":7,\"jsonrpc\":\"2.0\",\"result\":{\"structuredContent\":{\"bytes\":1},\"resultType\":\"complete\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\",\"params\":{\"level\":\"info\"}}\r\n{\"id\":7,\"jsonrpc\":\"2.0\",\"error\":{\"code\":-32603,\"message\":\"no\"}}\n",
        "{\"id\":7,\"jsonrpc\":\"2.0\",\"result\":{\"isError\":true,\"structuredContent\":{\"fault\":\"full\",\"status\":\"not_applied\"}}}\n{\"jsonrpc\":\"2.0\",\"method\":\"a\"}\n",
    ]
    .map(|lines| lines.as_bytes().to_vec())
    .into();
    fuzz("adapter_lines", &seeds, |input| {
        let whole = answer_in([input], 7);
        let size = 1 + input.len() % 13;
        same(
            "the lines in pieces",
            &answer_in(input.chunks(size), 7),
            &whole,
        )?;
        same(
            "the lines byte by byte",
            answer_in(input.chunks(1), 7),
            whole,
        )
    });
}

/// Gives what an outsider said to a reader of the evaluator, and holds the
/// value it makes: it is one that the journal can store and read again.
fn hold(fit: &dyn Fn(&[u8]) -> Result<Value, String>, input: &[u8]) -> Result<(), String> {
    let first = fit(input);
    same("a second reading", fit(input), first.clone())?;
    match first {
        Ok(value) => {
            let text = value.to_canonical();
            let again = Json::read_canonical(text.as_bytes()).map_err(|e| e.to_string())?;
            let again = Value::from_json(&again).map(|value| value.to_canonical());
            same("the stored value", again, Ok(text))
        }
        Err(reason) if reason.is_empty() => Err("no reason".to_owned()),
        Err(_) => Ok(()),
    }
}

/// A core that damages each answer, and then gives the right one.
struct Hostile(BTreeMap<&'static str, &'static str>);

impl Core for Hostile {
    fn read(&mut self, read: &Read<'_>) -> Result<Value, Stop> {
        let Json::Object(params) = &read.params else {
            panic!("no parameters");
        };
        let Some(Json::Text(input)) = params.get("input") else {
            panic!("no input");
        };
        let right = self.0[input.as_str()];
        let target = format!("answer_{input}");
        fuzz(&target, &[right.as_bytes().to_vec()], |bytes| {
            hold(read.fit, bytes)
        });
        Ok((read.fit)(right.as_bytes()).unwrap())
    }

    fn infer(&mut self, infer: &Infer<'_>) -> Result<Vec<Result<Value, String>>, Stop> {
        let right = self.0["model"];
        fuzz("answer_model", &[right.as_bytes().to_vec()], |bytes| {
            hold(infer.fit, bytes)
        });
        assert!(
            (infer.fit)(right.as_bytes()).is_ok(),
            "{:?}",
            (infer.fit)(right.as_bytes())
        );
        Err(Stop::fault("seen"))
    }

    fn ask(&mut self, _: &[Ask]) -> Result<Vec<Value>, Stop> {
        Err(Stop::fault("seen"))
    }

    fn prove(&mut self, command: &str, proofs: &[Proof]) -> Result<Vec<String>, Stop> {
        Ok((0..proofs.len())
            .map(|i| format!("{command}#{i}"))
            .collect())
    }

    fn approve(&mut self, _: &Approval) -> Result<Verdict, Stop> {
        Err(Stop::fault("seen"))
    }
}

fn run(program: &str, input: &str, answers: BTreeMap<&'static str, &'static str>) {
    let (reading, checked) = compile_text(program.as_bytes()).unwrap_or_else(|p| panic!("{p:#?}"));
    let input = eval::bind(&reading.program, &Json::read(input.as_bytes()).unwrap()).unwrap();
    let ended = eval::run(&reading.program, &checked, &input, &mut Hostile(answers));
    match ended {
        Ok(_) => {}
        Err(Stop::Fault(fault)) => assert_eq!(fault.name, "seen"),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn what_an_adapter_answers_is_a_value_or_refused() {
    let answers = BTreeMap::from([
        (
            "claims",
            r#"{"file":"claims.csv","columns":["Claim no","Day","Amount","Unit","Share","Person","Urgent"],"numbers":[2,3],"rows":[{"Claim no":"C00001","Day":"2026-12-21","Amount":"120","Unit":"TRY","Share":"0.5","Person":"1234567890","Urgent":"false"},{"Claim no":"C00002","Day":"2026-11-02","Amount":"100","Unit":"USD","Share":null,"Person":null,"Urgent":"true"}],"rejected":[{"row":4,"reason":"no amount","raw":"C00003 | x"}]}"#,
        ),
        (
            "rates",
            r#"{"file":"rates.csv","rows":[{"Unit":"TRY","Month":"2026-12","Rate":"1"},{"Unit":"USD","Month":"2026-11","Rate":"2"}]}"#,
        ),
        (
            "notes",
            r#"{"texts":{"a.txt":"about C00001"},"rejected":[{"file":"b.pdf","reason":"a picture","raw":""}]}"#,
        ),
        (
            "invoices",
            r#"{"rows":[{"file":"i.xml","invoice_no":"I1","kind":"refund","issue_date":"2026-12-01","seller_vkn":"1234567890","seller_name":"S","iban":null,"buyer_vkn":"1234567891","buyer_name":"B","ettn":"f47ac10b-58cc-4372-a567-0e02b2c3d479","withheld":"0","remarks":["Made up."],"currency":"TRY","net":"1","vat":"0.2","total":"1.2"},{"file":"j.xml"}]}"#,
        ),
    ]);
    let input = r#"{"budget":null,"today":{"$date":"2026-12-25"}}"#;
    run(&file("vectors/v1/ir/tour.mdt"), input, answers);
}

const ASKING: &str = r#"mandate @ 1.0
module test.fuzz @ 1.0
use adapters.text.{read_text_folder}
use std.table.{infer_each}

role owner "Owner"
input papers: Folder "Papers" class internal
type Kind = enum { sale "Sale", refund "Refund" }
type Paper = {
  no: Text where len(no) > 1, date: Date, month: Month, kind: Kind, paid: Bool, count: Int, share: Dec,
  iban: Option<Text>, unit: Currency, lines: List<Money<TRY>>, total: Money<TRY>, rate: Money,
}

workflow Read() -> Int
  owner owner
  caps [fs.read(papers), model.infer(max_class: internal)]
  budget { time: 5m, tokens: 900k, spend: 1.00 USD }
{
  let pages = read_text_folder(papers)
  let answers = infer_each(pages.rows, as: Paper, give: d => d.text, prompt: "Read the paper.")
  ignore(pages.rejected, "a test")
  ignore(answers.failed, "a test")
  len(answers.done)
}
"#;

#[test]
fn what_a_model_answers_is_a_value_or_puts_its_row_aside() {
    let answers = BTreeMap::from([
        ("papers", r#"{"texts":{"a.txt":"about C00001"}}"#),
        (
            "model",
            r#"{"no":"A-1","date":"2026-12-25","month":"2026-12","kind":"refund","paid":true,"count":3,"share":"0.5","iban":null,"unit":"EUR","lines":[{"amount":"1.20","currency":"TRY"}],"total":{"amount":"1.20","currency":"TRY"},"rate":{"amount":"2","currency":"USD"}}"#,
        ),
    ]);
    run(ASKING, "{}", answers);
}

const PROGRAM: &str = r#"mandate @ 1.0
module test.fuzz @ 1.0

role owner "Owner"

workflow Case(no: Int) -> Int
  owner owner
  caps []
  budget { time: 5m }
{
  no + 1
}
"#;

/// A made-up computer whose owner is asked to approve a package.
pub struct Desk {
    folder: PathBuf,
    draws: Cell<u64>,
    host: KeyPair,
    owner: KeyPair,
}

impl Desk {
    pub fn new(name: &str) -> Desk {
        let folder = format!("mandate-proof-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        Desk {
            folder,
            draws: Cell::new(0),
            host: KeyPair::from_seed(Seed::new([9; 32])),
            owner: KeyPair::from_seed(Seed::new([1; 32])),
        }
    }

    pub fn key(&self) -> Vec<u8> {
        let head = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        [&head[..], &self.owner.pk[..]].concat()
    }

    pub fn engine(&self) -> Engine<'_> {
        self.engine_with(Outside {
            host: self,
            adapters: self,
            model: self,
            places: self,
        })
    }

    pub fn engine_with<'a>(&'a self, outside: Outside<'a>) -> Engine<'a> {
        let der = self.key();
        let known = format!(
            r#"{{"alg":"ed25519","key":"{}","member":"ana","protection":"software","public_key":"{}","roles":["owner"],"rp_id":null,"until":null}}"#,
            raw_digest(&der),
            base64url(&der)
        );
        let settings = Settings {
            locale: mandate_card::LOCALE.to_owned(),
            keys: vec![Json::read(known.as_bytes()).unwrap()],
            origin: None,
            answer_within: None,
            sees: BTreeMap::new(),
            assurance: None,
            retention_days: None,
            uncounted: BTreeSet::new(),
            worker: "one".to_owned(),
        };
        let ledger = Ledger::create(&self.folder.join("ledger.db"), self).unwrap();
        Engine::open(ledger, outside, settings).unwrap()
    }

    /// The approval of the package, signed by its owner and not yet given.
    pub fn signed(&self, engine: &mut Engine<'_>) -> Json {
        let portable = Portable {
            libraries: BTreeMap::new(),
            adapters: BTreeMap::new(),
            assurance: Assurance {
                supervised_runs: 0,
                sample_rows: 0,
                retest: Retest::Stop,
            },
            lineage: None,
            signatures: Vec::new(),
        };
        let package = open_file(join(PROGRAM, &portable).as_bytes(), &[]);
        let package = package.unwrap_or_else(|p| panic!("{p:#?}"));
        let binding = format!(
            r#"{{"format":"mandate/binding/1.0","package":"{}","model":null,"roles":{{"owner":["{}"]}},"secrets":{{}}}}"#,
            package.package_digest.as_str(),
            raw_digest(&self.key())
        );
        let binding = Json::read(binding.as_bytes()).unwrap();
        let form = Form::Package {
            package: &package,
            binding: &binding,
            mode: "live",
        };
        let record = engine.prepare("ana", &form).unwrap().record;
        let message = format!("mandate/decision/1.0\n{}", record.to_canonical());
        let sig = base64url(&self.owner.sk.sign(message.as_bytes(), None)[..]);
        let envelope = format!(
            r#"{{"record":{},"signature":{{"alg":"ed25519","sig":"{sig}"}}}}"#,
            record.to_canonical()
        );
        Json::read(envelope.as_bytes()).unwrap()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Host for Desk {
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

impl Adapters for Desk {
    fn manifest(&self, _: &str) -> Option<Json> {
        None
    }

    fn ready(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn call(&self, _: &Call<'_>) -> Called {
        panic!("no adapter is called")
    }

    fn find(&self, _: &Call<'_>) -> Found {
        Found::Unknown
    }
}

impl Model for Desk {
    fn infer(&self, _: &Json, _: &Json, _: Option<&str>, _: &Permit) -> Asked {
        panic!("no model is asked")
    }

    fn wait(&self, _: i64) -> bool {
        panic!("nothing is waited for")
    }
}

impl Places for Desk {
    fn secret(&self, _: &str) -> Option<String> {
        None
    }

    fn path(&self, _: &str) -> Option<String> {
        None
    }
}
