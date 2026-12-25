//! A month that people finished, done again by a program: how the result lies
//! beside their table, and that a changed model writes nothing before a person
//! saw what it does differently. Every model is a made-up one of this computer.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::service::{DIGEST, Service, says};
use common::{Desk, error, examined, get, list, model_at, text, tool};
use mandate_runtime::Json;

const SECOND: &str = "7a2b0000000000000000000000000000000000000000000000000000000000bb";
const PROGRAM: &str = r#"mandate @ 1.0
module office.bills @ 1.0
use adapters.csv.{write_new_csv}
use adapters.text.{read_text_folder}
use std.table.{ask_each, check, filter, infer_each, select}

role owner "Owner"
input bills: Folder "Bills"
output results: Folder "Results"
type Got = { total: Money<TRY> }
type Line = { file: Text "File", total: Money<TRY> "Total", currency: Text "Currency" }
contract There(r: Reading<Document, Got>) {
  accept total "The total is in the bill" by static mentions(r.row.text, r.value.total)
}
workflow Bills(month: Month) -> Receipt
  owner owner
  caps [fs.read(bills), fs.write_new(results), model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 100k, spend: 1.00 USD, asks: 5 }
{
  let d = read_text_folder(bills)
  ignore(d.rejected, "only text is there")
  let r = infer_each(d.rows, as: Got, give: x => x.text, prompt: "Give the total.")
  ignore(r.failed, "a person looks at those")
  let c = check(r.done, There)
  let a = ask_each(c.open, role: owner, answer: Bool, max: 5, question: o => "Leave {o.row.row.name} out?")
  ignore(a, "asked for the record")
  write_new_csv(results, "bills-{month}.csv", select(c.accepted, x => Line { file: x.row.name, total: x.value.total, currency: "TRY" }))
}
"#;
const MAP: &str = r#"{
  "mandate_map": "1",
  "units": { "bill": { "form": "file", "endings": [".txt"], "counts": true } },
  "sets": { "done": "match", "open": "ask" },
  "links": false,
  "key": {
    "sets": { "OK": "done", "ASK": "open" },
    "tables": [{
      "set_column": "Set",
      "units": [{ "column": "Bill", "of": ["bill"] }],
      "values": [{ "name": "total", "unit": "bill", "column": "Amount", "as": "money", "currency": "Currency" }]
    }]
  },
  "result": {
    "tables": [{
      "set": "done",
      "units": [{ "column": "File", "of": ["bill"] }],
      "values": [{ "name": "total", "unit": "bill", "column": "Total", "as": "money", "currency": "Currency" }]
    }]
  }
}"#;
const KEY: &str = "Set;Bill;Amount;Currency\nOK;a.txt;120,00;TRY\nOK;b.txt;240,00;TRY\n";
const REHEARSE: [&str; 6] = [
    "rehearse",
    "bills.mdt",
    "--key",
    "finished.csv",
    "--map",
    "map.json",
];
const MONTH: [&str; 2] = ["--set", "month=2026-07"];
const SUPERVISED: [&str; 6] = [
    "run",
    "bills.mdt",
    "--mode",
    "supervised",
    "--set",
    "month=2026-07",
];

/// A program that reads two bills, and the table that people made of them.
fn desk() -> Desk {
    let desk = Desk::online();
    desk.write("bills.mdt", PROGRAM);
    desk.write("bills/a.txt", "Bill a. Net 100,00 TRY. Total 120,00 TRY.");
    desk.write("bills/b.txt", "Bill b. Net 200,00 TRY. Total 240,00 TRY.");
    desk.write("finished.csv", KEY);
    desk.write("map.json", MAP);
    desk.write("results/old.csv", "stays\n");
    desk.ok(&["adapter", "pin", "bills.mdt"]);
    desk.ok(&["key", "new", "me"]);
    desk
}

/// Reads the total, or the net amount of the second bill when it is changed.
fn total(asked: &str, is_changed: bool) -> (String, String) {
    let amount = match (asked.contains("Bill a"), is_changed) {
        (true, _) => "120.00",
        (false, false) => "240.00",
        (false, true) => "200.00",
    };
    let said = format!(r#"{{"total":{{"amount":"{amount}","currency":"TRY"}}}}"#);
    says(&said, "stop")
}

/// An Ollama whose model is another one from the moment that this says so.
struct Changing {
    service: Service,
    at: String,
    is_changed: Arc<AtomicBool>,
}

fn changing(desk: &Desk) -> Changing {
    let is_changed = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&is_changed);
    let service = Service::new(move |asked| {
        let is_changed = now.load(Ordering::SeqCst);
        if asked.starts_with("GET /api/tags ") {
            let digest = if is_changed { SECOND } else { DIGEST };
            let list = format!(r#"{{"models":[{{"name":"small:1","digest":"{digest}"}}]}}"#);
            return ("200 OK".to_owned(), list);
        }
        total(asked, is_changed)
    });
    let at = format!("http://127.0.0.1:{}/v1", service.port);
    for digest in [DIGEST, SECOND] {
        let model = model_at("ollama", "small:1", &at, Some(digest));
        examined(desk, &model, None);
    }
    Changing {
        service,
        at,
        is_changed,
    }
}

impl Changing {
    fn change(&self) {
        self.is_changed.store(true, Ordering::SeqCst);
    }

    fn bind(&self) -> Vec<&str> {
        with(&["--model", "ollama/small:1", "--endpoint", &self.at])
    }
}

fn with<'a>(more: &[&'a str]) -> Vec<&'a str> {
    let first = [
        "bind",
        "bills.mdt",
        "--role",
        "owner=me",
        "--in",
        "bills=bills",
        "--out",
        "results=results",
    ];
    [&first, more].concat()
}

fn person(desk: &Desk, args: &[&str], says: &[&str]) -> String {
    let (code, screen) = desk.person(args, says);
    assert_eq!(code, 0, "{screen}");
    screen
}

fn first(desk: &Desk) -> String {
    person(desk, &[&REHEARSE[..], &MONTH].concat(), &["yes"])
}

/// A program that was rehearsed and used with the first model.
fn in_use(desk: &Desk) -> Changing {
    let model = changing(desk);
    desk.ok(&model.bind());
    first(desk);
    person(desk, &["approve", "bills.mdt"], &["yes"]);
    let run = desk.ends(4, &SUPERVISED);
    desk.ok_or_failed(&["cancel", text(&run, "run")]);
    model
}

trait Loose {
    fn ok_or_failed(&self, args: &[&str]);
}

impl Loose for Desk {
    /// A run that is cancelled ends with the code of a run that did not
    /// succeed.
    fn ok_or_failed(&self, args: &[&str]) {
        let (code, json) = self.json(args);
        assert!(matches!(code, 0 | 5), "{}", json.to_canonical());
    }
}

/// Every file below a folder with its bytes.
fn all_of(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path, bytes);
            }
        }
    }
    out
}

/// The planned files that the samples of this computer keep.
fn planned(desk: &Desk) -> Vec<Vec<u8>> {
    let all = all_of(&desk.folder.join("home/samples")).into_iter();
    all.filter(|(path, _)| path.file_name().unwrap() == "result")
        .map(|(_, bytes)| bytes)
        .collect()
}

#[test]
fn a_changed_model_writes_nothing_before_its_difference_was_shown_and_signed() {
    let desk = desk();
    let model = in_use(&desk);
    model.change();
    let (code, said) = desk.says(&model.bind());
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("rehearse bills.mdt"), "{said}");

    let not_yet = |what: &str| {
        for mode in ["supervised", "live"] {
            let mut run = SUPERVISED;
            run[3] = mode;
            assert_eq!(error(&desk.ends(3, &run)), "retest_needed", "{what} {mode}");
        }
        let refused = desk.ends(3, &["approve", "bills.mdt"]);
        assert_eq!(error(&refused), "retest_needed", "{what}");
    };
    not_yet("before the sample was done again");
    let hidden = desk.ends(4, &["rehearse", "bills.mdt"]);
    let (_, said) = desk.says(&["rehearse", "bills.mdt"]);
    for told in [hidden.to_canonical(), said] {
        for part in ["b.txt", "240 TRY", "200 TRY"] {
            assert!(!told.contains(part), "{part}: {told}");
        }
        assert!(told.contains("terminal"), "{told}");
    }
    assert_eq!(
        get(&list(&hidden, "months")[0], "shown"),
        &Json::Bool(false)
    );
    not_yet("before a person saw it");
    let (code, screen) = desk.person(&["rehearse", "bills.mdt"], &["no"]);
    assert_eq!(code, 3, "{screen}");
    not_yet("before a person said that they saw it");

    let screen = person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    assert!(screen.contains("b.txt"), "{screen}");
    assert!(
        screen.contains("240 TRY") && screen.contains("200 TRY"),
        "{screen}"
    );
    let refused = desk.ends(3, &SUPERVISED);
    assert_eq!(error(&refused), "package_not_approved");
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    assert_eq!(text(&desk.ends(4, &SUPERVISED), "state"), "waiting");
    let names = std::fs::read_dir(desk.path("results")).unwrap().count();
    assert_eq!(names, 1);
}

#[test]
fn a_changed_model_is_not_bound_where_no_month_is_kept() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
    model.change();
    let refused = desk.ends(3, &model.bind());
    assert_eq!(error(&refused), "sample_missing");
    let (_, card) = desk.says(&["card", "bills.mdt"]);
    assert!(card.contains(&format!("Exactly {DIGEST}.")), "{card}");
    desk.write("bills.mdt", PROGRAM.replace("Give the", "Find the"));
    desk.ok(&["adapter", "pin", "bills.mdt"]);
    assert_eq!(error(&desk.ends(3, &model.bind())), "sample_missing");
}

#[test]
fn an_earlier_run_gives_the_month_that_a_changed_model_needs() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    let run = desk.ends(4, &SUPERVISED);
    let run = text(&run, "run");
    let early = [&REHEARSE[..], &["--run", run]].concat();
    assert_eq!(error(&desk.ends(3, &early)), "run_not_done");
    person(&desk, &["decide", run], &["yes"]);
    model.change();
    person(&desk, &early, &["yes"]);
    desk.ok(&model.bind());
    assert_eq!(error(&desk.ends(3, &SUPERVISED)), "retest_needed");
}

#[test]
fn a_model_outside_is_tried_after_one_signature_and_writes_after_another() {
    let desk = desk();
    let studio = Service::new(|asked| {
        if asked.starts_with("GET ") {
            return ("404 Not Found".to_owned(), "{}".to_owned());
        }
        total(asked, asked.contains("\"second\""))
    });
    let at = format!("http://127.0.0.1:{}/v1", studio.port);
    for name in ["first", "second"] {
        examined(&desk, &model_at("lmstudio", name, &at, None), None);
    }
    let settings = r#"{"model_classes":{"lmstudio":"confidential"}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    let to = |name| with(&["--model", name, "--endpoint", &at]);
    person(&desk, &to("lmstudio/first"), &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    first(&desk);
    desk.ends(4, &SUPERVISED);

    person(&desk, &to("lmstudio/second"), &["yes"]);
    let refused = desk.ends(4, &["rehearse", "bills.mdt"]);
    assert!(refused.to_canonical().contains("egress_not_approved"));
    let refused = desk.ends(3, &["approve", "bills.mdt", "--mode", "live"]);
    assert_eq!(error(&refused), "retest_needed");
    let screen = person(&desk, &["approve", "bills.mdt"], &["yes"]);
    assert!(screen.contains("sign again"), "{screen}");
    assert_eq!(error(&desk.ends(3, &SUPERVISED)), "retest_needed");
    let screen = person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    assert!(screen.contains("200 TRY"), "{screen}");
    assert_eq!(error(&desk.ends(3, &SUPERVISED)), "sign_again");
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    assert_eq!(text(&desk.ends(4, &SUPERVISED), "state"), "waiting");
}

#[test]
fn with_auto_the_months_are_done_again_by_themselves_and_nothing_else_is() {
    let desk = desk();
    let settings = r#"{"assurance":{"retest":"auto","sample_rows":0,"supervised_runs":1}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    let auto = desk.path("bills.mdt");
    let whole = std::fs::read_to_string(&auto).unwrap();
    std::fs::write(
        &auto,
        whole.replace("\"retest\":\"stop\"", "\"retest\":\"auto\""),
    )
    .unwrap();
    let model = in_use(&desk);
    let before = model.service.questions();
    model.change();
    let (code, said) = desk.says(&model.bind());
    assert_eq!(code, 0, "{said}");
    assert_eq!(model.service.questions(), before + 2, "{said}");
    assert!(!said.contains("b.txt"), "{said}");
    assert_eq!(error(&desk.ends(3, &SUPERVISED)), "retest_needed");
    let screen = person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    assert!(screen.contains("200 TRY"), "{screen}");
    assert_eq!(
        model.service.questions(),
        before + 2,
        "it is not done twice"
    );
}

#[test]
fn the_table_of_the_people_reaches_no_run() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    first(&desk);
    let one = planned(&desk);
    assert_eq!(one.len(), 1);
    let other = KEY
        .replace("240,00", "999,00")
        .replace("OK;a.txt", "ASK;a.txt");
    desk.write("finished.csv", other);
    first(&desk);
    assert_eq!(planned(&desk), one);

    desk.write("finished.csv", KEY);
    desk.write("bills/finished.csv", KEY);
    let mut inside = REHEARSE;
    inside[3] = "bills/finished.csv";
    let before = model.service.questions();
    let refused = desk.ends(3, &[&inside[..], &MONTH].concat());
    assert_eq!(error(&refused), "key_in_input");
    assert_eq!(model.service.questions(), before);
    let refused = desk.ends(3, &[&REHEARSE[..], &MONTH].concat());
    assert_eq!(error(&refused), "key_in_input", "a copy of it is one too");
}

/// Which file each process opened, and which program with which first word it
/// was.
#[test]
#[cfg(target_os = "linux")]
fn no_process_that_runs_opens_the_table_of_the_people() {
    let mut desk = desk();
    let model = changing(&desk);
    let log = desk.folder.join("opened");
    desk.outside("OPENED", &log.to_string_lossy());
    desk.ok(&model.bind());
    first(&desk);
    model.change();
    desk.ok(&model.bind());
    std::fs::remove_file(desk.path("finished.csv")).unwrap();
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    let log = std::fs::read_to_string(log).unwrap();
    let is_key = |line: &&str| line.ends_with("/finished.csv") || line.ends_with("/key");
    let runs: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("run-of-a-rehearsal"))
        .collect();
    assert!(runs.iter().any(|line| line.contains("ledger.db")), "{log}");
    assert!(!runs.iter().any(is_key), "{log}");
    assert!(log.lines().any(|line| is_key(&line)), "{log}");
    assert_eq!(model.service.questions(), 4);
}

#[test]
fn a_shadow_leaves_the_folder_as_it_is_and_lies_beside_the_finished_month() {
    let desk = desk();
    let model = changing(&desk);
    model.change();
    desk.ok(&model.bind());
    let before = all_of(&desk.path("results"));
    let dry = [&["run", "bills.mdt", "--mode", "dry_run"][..], &MONTH].concat();
    let done = desk.ok(&dry);
    assert_eq!(all_of(&desk.path("results")), before);
    desk.ok(&["tick"]);
    let shadow = [&REHEARSE[..], &["--run", text(&done, "run")]].concat();
    let screen = person(&desk, &shadow, &["yes"]);
    assert!(screen.contains("b.txt"), "{screen}");
    assert!(screen.contains("silent"), "{screen}");
    assert_eq!(all_of(&desk.path("results")), before);
    assert_eq!(model.service.questions(), 2);
    let (_, card) = desk.says(&["card", "bills.mdt"]);
    assert!(card.contains("1 silent error"), "{card}");
    assert!(card.contains("No signature covers"), "{card}");

    desk.write("bills/a.txt", "Bill a. Net 1,00 TRY. Total 120,00 TRY.");
    let month = text(&kept(&desk)[0], "month").to_owned();
    assert_eq!(
        error(&desk.ends(3, &["sample", "forget", &month])),
        "no_terminal"
    );
    person(&desk, &["sample", "forget", &month], &["yes"]);
    let screen = person(&desk, &shadow, &["yes"]);
    assert!(screen.contains("is not kept"), "{screen}");
    assert_eq!(kept(&desk).len(), 0);
}

fn kept(desk: &Desk) -> Vec<Json> {
    list(&desk.ok(&["sample", "list"]), "months").to_vec()
}

#[test]
fn a_model_that_writes_programs_gets_numbers_and_no_difference() {
    let desk = desk();
    let model = changing(&desk);
    model.change();
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let numbers = desk.ends(4, &args);
    let month = &list(&numbers, "months")[0];
    assert_eq!(
        get(get(month, "numbers"), "silent"),
        &Json::Number("1".to_owned())
    );
    let run = text(month, "run").to_owned();
    let (_, said) = desk.says(&args);
    let mut told = vec![numbers.to_canonical(), said];
    told.push(desk.ok(&["sample", "list"]).to_canonical());
    for (name, arguments) in [
        ("status", format!(r#"{{"run":"{run}"}}"#)),
        ("start", r#"{"file":"bills.mdt"}"#.to_owned()),
    ] {
        told.push(tool(&desk, ".", name, &arguments));
    }
    for one in &told {
        for part in ["b.txt", "240 TRY", "200 TRY", "other_value/"] {
            assert!(!one.contains(part), "{part}: {one}");
        }
    }
    desk.write("finished.csv", format!("{KEY}OK;secret-word.txt;x;TRY\n"));
    let refused = desk.ends(3, &args);
    assert_eq!(error(&refused), "not_compared");
    assert!(!refused.to_canonical().contains("finished.csv, row"));
    let (code, screen) = desk.person(&args, &[]);
    assert_eq!(code, 3);
    assert!(screen.contains("finished.csv, row 4"), "{screen}");
}

#[test]
fn a_person_can_say_that_their_table_is_wrong_and_every_attempt_is_counted() {
    let desk = desk();
    let model = changing(&desk);
    model.change();
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let screen = person(&desk, &args, &["key", "1", "share", "yes"]);
    assert!(screen.contains("attempt 1"), "{screen}");
    assert!(
        screen.contains("\"mandate_map\""),
        "a person reads the map: {screen}"
    );
    let month = kept(&desk).remove(0);
    assert_eq!(get(&month, "key_wrong"), &Json::Number("1".to_owned()));
    assert_eq!(get(&month, "blind"), &Json::Bool(false));
    let screen = person(&desk, &args, &["yes"]);
    assert!(screen.contains("attempt 2"), "{screen}");
    assert!(screen.contains("not blind"), "{screen}");
    let month = kept(&desk).remove(0);
    assert_eq!(get(&month, "key_wrong"), &Json::Number("1".to_owned()));
    let (_, card) = desk.says(&["card", "bills.mdt"]);
    assert!(card.contains("attempt 2"), "{card}");
}

#[test]
fn what_could_not_be_compared_stands_beside_the_errors() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    desk.write("finished.csv", KEY.replace("240,00", ""));
    let screen = first(&desk);
    assert!(screen.contains("0 silent errors"), "{screen}");
    assert!(screen.contains("1 could not be compared"), "{screen}");
    assert!(screen.contains("No upper limit"), "{screen}");
    desk.write("finished.csv", KEY);
    let screen = first(&desk);
    assert!(screen.contains("At most 100.00 %"), "{screen}");
}
