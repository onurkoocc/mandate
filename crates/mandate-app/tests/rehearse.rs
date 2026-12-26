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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::service::{DIGEST, Service, exam, says};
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
    prepared(Desk::online())
}

fn prepared(desk: Desk) -> Desk {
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
    is_closed: Arc<AtomicBool>,
    /// What happens at the next question.
    next: Arc<Mutex<Option<Act>>>,
}

type Act = Box<dyn FnMut() + Send>;

/// Kills the process of a rehearsed run of this data folder.
#[cfg(target_os = "linux")]
fn kill_run(folder: &Path) {
    let folder = folder.to_string_lossy().into_owned();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let read = |name: &str| {
            let bytes = std::fs::read(entry.path().join(name)).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        if read("cmdline").contains("run-of-a-rehearsal") && read("environ").contains(&folder) {
            let pid = entry.file_name().to_string_lossy().parse().unwrap();
            let pid = nix::unistd::Pid::from_raw(pid);
            nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL).unwrap();
        }
    }
}

fn changing(desk: &Desk) -> Changing {
    let is_changed = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&is_changed);
    let is_closed = Arc::new(AtomicBool::new(false));
    let closed = Arc::clone(&is_closed);
    let next: Arc<Mutex<Option<Act>>> = Arc::default();
    let happens = Arc::clone(&next);
    let service = Service::new(move |asked| {
        let is_changed = now.load(Ordering::SeqCst);
        if asked.starts_with("GET /api/tags ") {
            let digest = if is_changed { SECOND } else { DIGEST };
            let list = format!(r#"{{"models":[{{"name":"small:1","digest":"{digest}"}}]}}"#);
            return ("200 OK".to_owned(), list);
        }
        if closed.load(Ordering::SeqCst) {
            return ("401 Unauthorized".to_owned(), "{}".to_owned());
        }
        let act = happens.lock().unwrap().take();
        if let Some(mut act) = act {
            act();
        }
        exam(asked).unwrap_or_else(|| total(asked, is_changed))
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
        is_closed,
        next,
    }
}

impl Changing {
    fn at_the_next_question(&self, act: impl FnMut() + Send + 'static) {
        *self.next.lock().unwrap() = Some(Box::new(act));
    }

    fn change(&self) {
        self.is_changed.store(true, Ordering::SeqCst);
    }

    fn change_back(&self) {
        self.is_changed.store(false, Ordering::SeqCst);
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
    changed(&desk());
}

/// The same with the ledger that a person gets who asks for nothing else.
#[test]
#[cfg_attr(not(windows), ignore = "needs a key store that is unlocked")]
fn a_changed_model_is_examined_read_and_signed_with_a_sealed_ledger() {
    changed(&prepared(Desk::sealed()));
}

/// From the exam of a changed model in front of a person to a file that it
/// wrote and a verified export.
fn changed(desk: &Desk) {
    let model = in_use(desk);
    model.change();
    let short = [&model.bind()[..], &["--max-output", "2048"]].concat();
    assert_eq!(error(&desk.ends(3, &short)), "model_not_qualified");
    let qualify = ["qualify", "ollama/small:1", "--endpoint", &model.at];
    let qualify = [&qualify[..], &["--max-output", "2048"]].concat();
    person(desk, &qualify, &["yes"]);
    let (code, said) = desk.says(&short);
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
    assert_eq!(code, 4, "{screen}");
    not_yet("before a person said that they saw it");

    let screen = person(desk, &["rehearse", "bills.mdt"], &["yes"]);
    assert!(screen.contains("b.txt"), "{screen}");
    assert!(
        screen.contains("240 TRY") && screen.contains("200 TRY"),
        "{screen}"
    );
    let refused = desk.ends(3, &SUPERVISED);
    assert_eq!(error(&refused), "package_not_approved");
    person(desk, &["approve", "bills.mdt"], &["yes"]);
    let waits = desk.ends(4, &SUPERVISED);
    assert_eq!(text(&waits, "state"), "waiting");
    let names = std::fs::read_dir(desk.path("results")).unwrap().count();
    assert_eq!(names, 1);
    let run = text(&waits, "run");
    person(desk, &["decide", run], &["yes"]);
    let file = std::fs::read_to_string(desk.path("results/bills-2026-07.csv")).unwrap();
    assert!(file.contains("b.txt") && file.contains("200"), "{file}");
    desk.ok(&["export", run, "--out", "run.ndjson", "--trust", "t.json"]);
    let read = |name: &str| std::fs::read(desk.path(name)).unwrap();
    let trust = verify_journal::read(&read("t.json")).unwrap();
    let report = verify_journal::verify(&read("run.ndjson"), &trust);
    assert_eq!(verify_journal::exit_code(&report), 0, "{report}");
    assert_eq!(desk.ledger_shows("Bill b. Net"), !desk.is_sealed());
}

/// The length of an answer, the effort and the model of one step alone: each
/// makes another model of it.
#[test]
fn a_model_that_is_asked_in_another_way_writes_nothing_before_a_person_read_it() {
    let desk = desk();
    let more = "  let again = infer_each(d.rows, as: Got, give: x => x.text, prompt: \"Look again.\")\n  \
        ignore(again.done, \"compared\")\n  ignore(again.failed, \"compared\")\n  let c = check";
    desk.write("bills.mdt", PROGRAM.replace("  let c = check", more));
    desk.ok(&["adapter", "pin", "bills.mdt"]);
    let model = in_use(&desk);
    let of_step = format!("again={}", model.at);
    let step = ["--model", "again=ollama/small:1", "--endpoint", &of_step];
    let short = [&step[..], &["--max-output", "again=2048"]].concat();
    let shorter = [&step[..], &["--max-output", "again=1024"]].concat();
    let usual = model_at("ollama", "small:1", &model.at, Some(DIGEST));
    for (from, to) in [
        ("4096", "2048"),
        ("4096", "1024"),
        (r#""effort":null"#, r#""effort":"low""#),
    ] {
        examined(&desk, &usual.replace(from, to), None);
    }
    let bound = |more: &[&str]| {
        desk.ok(&[&model.bind()[..], more].concat());
    };
    let refused = |more: &[&str]| {
        bound(more);
        let refused = desk.ends(3, &SUPERVISED);
        assert_eq!(error(&refused), "retest_needed", "{more:?}");
    };
    let writes = || assert_eq!(text(&desk.ends(4, &SUPERVISED), "state"), "waiting");
    for more in [
        &["--max-output", "2048"][..],
        &["--effort", "low"],
        &short[..],
    ] {
        refused(more);
        bound(&[]);
        writes();
    }
    bound(&short);
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    writes();
    refused(&shorter);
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

/// Two models of a service that names no version.
fn studio(desk: &Desk) -> (Service, String) {
    studio_that(desk, |_| {})
}

/// The same, and what else happens at each question.
fn studio_that(desk: &Desk, happens: impl Fn(&str) + Send + Sync + 'static) -> (Service, String) {
    let studio = Service::new(move |asked| {
        if asked.starts_with("GET ") {
            return ("404 Not Found".to_owned(), "{}".to_owned());
        }
        happens(asked);
        total(asked, asked.contains("\"second\""))
    });
    let at = format!("http://127.0.0.1:{}/v1", studio.port);
    for name in ["first", "second"] {
        examined(desk, &model_at("lmstudio", name, &at, None), None);
    }
    let settings = r#"{"model_classes":{"lmstudio":"confidential"}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    (studio, at)
}

#[test]
fn a_model_outside_is_tried_after_one_signature_and_writes_after_another() {
    let desk = desk();
    let (_studio, at) = studio(&desk);
    let to = |name| with(&["--model", name, "--endpoint", &at]);
    person(&desk, &to("lmstudio/first"), &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    first(&desk);
    desk.ends(4, &SUPERVISED);

    person(&desk, &to("lmstudio/second"), &["yes"]);
    let refused = desk.ends(3, &["rehearse", "bills.mdt"]);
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
    let refused = desk.ends(5, &args);
    assert_eq!(error(&refused), "not_compared");
    assert!(!refused.to_canonical().contains("finished.csv, row"));
    let (code, screen) = desk.person(&args, &[]);
    assert_eq!(code, 5, "{screen}");
    assert!(screen.contains("finished.csv, row 4"), "{screen}");
}

#[test]
fn a_run_that_a_wrong_map_cannot_compare_is_named_and_not_asked_again() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    desk.write("map.json", MAP.replace(r#""Set""#, r#""Group""#));
    let refused = desk.ends(5, &[&REHEARSE[..], &MONTH].concat());
    assert_eq!(error(&refused), "not_compared");
    let runs = desk.ok(&["status"]);
    let run = text(&list(&runs, "runs")[0], "run");
    let next = format!("rehearse bills.mdt --run {run} --key finished.csv --map map.json");
    let told = text(get(&refused, "error"), "message");
    assert!(told.contains(&next), "{told}");
    desk.write("map.json", MAP);
    desk.ends(4, &next.split(' ').collect::<Vec<_>>());
    assert_eq!(model.service.questions(), 2);
    assert_eq!(list(&desk.ok(&["status"]), "runs").len(), 1);
}

/// The commands that stand on lines of their own.
fn printed(said: &str) -> Vec<String> {
    let lines = said.lines().map(str::trim);
    let lines = lines.filter(|line| line.starts_with("mandate rehearse "));
    lines.map(str::to_owned).collect()
}

/// Copies the commands, which show the numbers and ask no model.
fn copied(desk: &Desk, model: &Changing, said: &str, count: usize) {
    let lines = printed(said);
    assert_eq!(lines.len(), count, "{said}");
    let asked = model.service.questions();
    for line in &lines {
        let (code, shown) = desk.copied(line);
        assert_eq!(code, 4, "{line}: {shown}");
        assert!(shown.contains("in your table"), "{line}: {shown}");
    }
    assert_eq!(model.service.questions(), asked);
}

#[test]
fn a_command_that_a_rehearsal_prints_works_in_the_shell_as_it_stands() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    let names = [
        ("bills.mdt", "my bills.mdt"),
        ("finished.csv", "it's $done/my table.csv"),
        ("map.json", "a map.json"),
    ];
    for (from, to) in names {
        desk.write(to, std::fs::read(desk.path(from)).unwrap());
    }
    let [program, key, map] = names.map(|(_, to)| to);
    let args = ["rehearse", program, "--key", key, "--map", map];
    let args = [&args[..], &MONTH].concat();
    let (code, screen) = desk.person(&args, &["no"]);
    assert_eq!(code, 4, "{screen}");
    copied(&desk, &model, &screen, 1);
    assert!(screen.contains("--run"), "{screen}");
    let (_, said) = desk.says(&args);
    copied(&desk, &model, &said, 1);

    desk.write(map, MAP.replace(r#""Set""#, r#""Group""#));
    let (code, said) = desk.says(&args);
    assert_eq!(code, 5, "{said}");
    desk.write(map, MAP);
    copied(&desk, &model, &said, 1);
}

#[test]
fn a_run_with_two_files_prints_a_command_for_each() {
    let desk = desk();
    let write = "  write_new_csv(results, \"bills-{month}.csv\"";
    let line = PROGRAM
        .lines()
        .find(|line| line.starts_with(write))
        .unwrap();
    let second = line.replace("bills-", "again-");
    desk.write(
        "bills.mdt",
        PROGRAM.replace(line, &format!("{second}\n{line}")),
    );
    desk.ok(&["adapter", "pin", "bills.mdt"]);
    let model = changing(&desk);
    desk.ok(&model.bind());
    let (code, said) = desk.says(&[&REHEARSE[..], &MONTH].concat());
    assert_eq!(code, 5, "{said}");
    copied(&desk, &model, &said, 2);
}

#[test]
#[cfg(target_os = "linux")]
fn a_rehearsal_that_is_cut_off_names_its_run_and_a_way_on_that_works() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    for (args, nth) in [(&args[..], 0), (&["rehearse", "bills.mdt"][..], 1)] {
        let folder = desk.folder.clone();
        model.at_the_next_question(move || kill_run(&folder));
        let (code, said) = desk.says(args);
        assert_eq!(code, 6, "{said}");
        let runs = runs_of(&desk);
        assert_eq!(runs.len(), nth + 1, "{said}");
        let run = runs[nth].as_str();
        assert!(
            said.contains(&format!("The run {run} is running.")),
            "{said}"
        );
        assert!(said.contains(&format!("resume {run}")), "{said}");
        desk.ok(&["resume", run]);
        copied(&desk, &model, &said, 1);
        person(&desk, &["rehearse", "bills.mdt", "--run", run], &["yes"]);
    }
    let (_, said) = desk.says(&["explain", "rehearsal_cut_off"]);
    assert!(said.contains("without `--set`"), "{said}");
}

#[test]
fn a_person_who_leaves_after_something_was_said_is_not_told_that_nothing_was() {
    let desk = desk();
    let model = changing(&desk);
    model.change();
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let noted = "What you noted before that is kept";
    let end = if cfg!(windows) { "\u{1a}" } else { "\u{4}" };
    for says in [&["share", "no"][..], &["key", "1", "key", end]] {
        let (code, screen) = desk.person(&args, says);
        assert_eq!(code, 4, "{screen}");
        assert!(screen.contains(noted), "{says:?}: {screen}");
        assert!(!screen.contains("Nothing was decided"), "{screen}");
    }
    let month = kept(&desk).remove(0);
    assert_eq!(get(&month, "blind"), &Json::Bool(false));
    assert_eq!(get(&month, "key_wrong"), &Json::Number("1".to_owned()));
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);

    desk.ends(4, &[&REHEARSE[..], &["--set", "month=2026-08"]].concat());
    model.change_back();
    desk.ok(&model.bind());
    let (code, screen) = desk.person(&["rehearse", "bills.mdt"], &["yes", "no"]);
    assert_eq!(code, 4, "{screen}");
    assert!(screen.contains("You have read the month"), "{screen}");
    assert!(!screen.contains("Nothing was decided"), "{screen}");
    assert!(!screen.contains(noted), "{screen}");
}

fn runs_of(desk: &Desk) -> Vec<String> {
    let runs = desk.ok(&["status"]);
    let runs = list(&runs, "runs").iter();
    runs.map(|one| text(one, "run").to_owned()).collect()
}

#[test]
fn a_rehearsal_that_a_person_leaves_names_its_run_and_asks_no_model_again() {
    let desk = desk();
    let model = changing(&desk);
    model.change();
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let (code, screen) = desk.person(&args, &["key", "1", "no"]);
    assert_eq!(code, 4, "{screen}");
    assert!(screen.contains("What you noted before"), "{screen}");
    assert!(!screen.contains("Nothing was decided"), "{screen}");
    let run = runs_of(&desk).remove(0);
    let next = format!("rehearse bills.mdt --run {run} --key finished.csv --map map.json");
    assert!(screen.contains(&next), "{screen}");
    let again: Vec<&str> = next.split(' ').collect();
    let (code, screen) = desk.person(&again, &["no"]);
    assert_eq!(code, 4, "{screen}");
    assert!(!screen.contains("What you noted"), "{screen}");
    assert!(screen.contains(&next), "{screen}");
    person(&desk, &again, &["yes"]);
    assert_eq!(model.service.questions(), 2);
    assert_eq!(runs_of(&desk).len(), 1);
}

#[test]
fn a_person_who_leaves_the_first_of_two_months_is_told_the_run_of_each() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    for month in ["month=2026-06", "month=2026-07"] {
        desk.ends(4, &[&REHEARSE[..], &["--set", month]].concat());
    }
    model.change();
    desk.ok(&model.bind());
    let (code, screen) = desk.person(&["rehearse", "bills.mdt"], &["no"]);
    assert_eq!(code, 4, "{screen}");
    let asked = model.service.questions();
    let runs = runs_of(&desk);
    assert_eq!(runs.len(), 4);
    for run in &runs[2..] {
        assert!(
            screen.contains(&format!("rehearse bills.mdt --run {run}")),
            "{screen}"
        );
        person(&desk, &["rehearse", "bills.mdt", "--run", run], &["yes"]);
    }
    assert_eq!(model.service.questions(), asked);
}

#[test]
fn kept_months_end_with_the_code_of_what_came_of_them() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    let of = |month: &'static str| [&REHEARSE[..], &["--set", month]].concat();
    person(&desk, &of("month=2026-06"), &["yes"]);
    desk.write("bills/c.txt", "Bill c. Net 200,00 TRY. Total 240,00 TRY.");
    person(&desk, &of("month=2026-07"), &["yes"]);
    std::fs::remove_file(desk.path("bills/c.txt")).unwrap();
    let asked = model.service.questions();
    let small = model_at("ollama", "small:1", &model.at, Some(DIGEST));
    examined(&desk, &small, Some("blanks"));
    let refused = desk.ends(3, &["rehearse", "bills.mdt"]);
    for month in list(&refused, "months") {
        assert_eq!(text(month, "error"), "model_not_qualified");
    }
    assert_eq!(model.service.questions(), asked);
    examined(&desk, &small, None);

    let version = |name: &str, from: &str, to: &str| {
        assert!(PROGRAM.contains(from));
        desk.write(name, PROGRAM.replacen(from, to, 1));
        desk.ok(&["adapter", "pin", name]);
        let mut bind = model.bind();
        bind[1] = name;
        desk.ok(&bind);
    };
    let read = "  let r = infer_each";
    let few = format!("  if len(d.rows) < 3 {{ stop \"too few\" }}\n{read}");
    version("few.mdt", read, &few);
    let done = desk.ends(5, &["rehearse", "few.mdt"]);
    let failed = list(&done, "months").iter();
    let failed: Vec<&Json> = failed
        .filter(|month| get(month, "shown") == &Json::Bool(false) && has(month, "error"))
        .collect();
    assert_eq!(failed.len(), 1, "{done:?}");
    let told = text(failed[0], "message");
    assert!(
        runs_of(&desk).iter().any(|run| told.contains(run.as_str())),
        "{told}"
    );
    let mut alone = of("month=2026-08");
    alone[1] = "few.mdt";
    let failed = desk.ends(5, &alone);
    let run = runs_of(&desk).pop().unwrap();
    let told = text(get(&failed, "error"), "message");
    assert!(told.contains(&format!("The run {run} failed")), "{told}");

    let (total, sum) = (r#"total: Money<TRY> "Total""#, r#"total: Money<TRY> "Sum""#);
    version("sum.mdt", total, sum);
    let done = desk.ends(5, &["rehearse", "sum.mdt"]);
    for month in list(&done, "months") {
        assert_eq!(text(month, "error"), "not_compared", "{done:?}");
        assert!(text(month, "message").contains("--run"), "{done:?}");
    }
    desk.write("wrong.json", MAP.replace(r#""Set""#, r#""Group""#));
    let run = runs_of(&desk).remove(0);
    let mut laid = [&REHEARSE[..], &["--run", &run]].concat();
    laid[5] = "wrong.json";
    assert_eq!(error(&desk.ends(5, &laid)), "not_compared");
}

/// A halt ends the run of the first month as cancelled, and refuses the second
/// one, which has a lower code.
#[test]
fn a_later_month_that_is_refused_does_not_lower_the_code() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    for month in ["month=2026-06", "month=2026-07"] {
        desk.ends(4, &[&REHEARSE[..], &["--set", month]].concat());
    }
    person(&desk, &["rehearse", "bills.mdt"], &["yes", "yes"]);
    let mut halt = desk.command(&["halt"]);
    model.at_the_next_question(move || {
        assert!(halt.output().unwrap().status.success());
    });
    let done = desk.ends(5, &["rehearse", "bills.mdt"]);
    let months = list(&done, "months");
    assert_eq!(months.len(), 2, "{done:?}");
    assert!(text(&months[0], "message").contains("failed"), "{done:?}");
    assert_eq!(text(&months[1], "error"), "halted", "{done:?}");
}

fn has(json: &Json, name: &str) -> bool {
    matches!(json, Json::Object(all) if all.contains_key(name))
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

#[test]
fn a_signature_from_before_the_reading_counts_for_no_binding_and_no_version() {
    let desk = desk();
    desk.ok(&["key", "new", "two"]);
    let (_studio, at) = studio(&desk);
    let to = |name| with(&["--model", name, "--endpoint", &at]);
    let mut other = to("lmstudio/second");
    other[3] = "owner=two";
    let later = PROGRAM.replace("Give the", "Find the");
    desk.write("later.mdt", later);
    desk.ok(&["adapter", "pin", "later.mdt"]);
    let mut version = to("lmstudio/second");
    version[1] = "later.mdt";

    person(&desk, &to("lmstudio/first"), &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    first(&desk);
    desk.ends(4, &SUPERVISED);

    person(&desk, &version, &["yes"]);
    person(&desk, &["approve", "later.mdt"], &["yes"]);
    person(&desk, &other, &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    person(&desk, &to("lmstudio/second"), &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    let done = desk.ends(4, &["rehearse", "bills.mdt"]);
    let run = text(&list(&done, "months")[0], "run").to_owned();
    person(&desk, &to("lmstudio/first"), &["yes"]);
    person(&desk, &["rehearse", "bills.mdt", "--run", &run], &["yes"]);

    let refused = |program: &str| {
        let mut run = SUPERVISED;
        run[1] = program;
        error(&desk.ends(3, &run)).to_owned()
    };
    person(&desk, &to("lmstudio/second"), &["yes"]);
    assert_eq!(refused("bills.mdt"), "sign_again");
    person(&desk, &other, &["yes"]);
    assert_eq!(refused("bills.mdt"), "sign_again");
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);

    let mut old = to("lmstudio/first");
    old[1] = "later.mdt";
    person(&desk, &old, &["yes"]);
    assert_eq!(refused("later.mdt"), "retest_needed");
}

/// The member who signed after the reading loses the key in the middle of a run.
/// The signature from before it, of a member who still has theirs, does not take
/// its place.
#[test]
fn a_run_goes_on_with_no_signature_from_before_the_reading() {
    let desk = desk();
    desk.ok(&["key", "new", "two"]);
    let member = desk.folder.join("home/members/two.json");
    let is_leaving = Arc::new(AtomicBool::new(false));
    let leaves = Arc::clone(&is_leaving);
    let gone = member.clone();
    let (studio, at) = studio_that(&desk, move |_| {
        if leaves.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(&gone);
        }
    });
    let to = |name, program| {
        let mut to = with(&["--model", name, "--endpoint", &at, "--role", "owner=two"]);
        to[1] = program;
        to
    };
    let sign = |program, member| {
        person(&desk, &["approve", program, "--as", member], &["yes"]);
    };
    let mut other_run = SUPERVISED;
    other_run[1] = "other.mdt";
    desk.write(
        "other.mdt",
        PROGRAM.replace("module office.bills", "module office.other"),
    );
    desk.ok(&["adapter", "pin", "other.mdt"]);
    person(&desk, &to("lmstudio/second", "other.mdt"), &["yes"]);
    sign("other.mdt", "me");

    person(&desk, &to("lmstudio/first", "bills.mdt"), &["yes"]);
    sign("bills.mdt", "me");
    first(&desk);
    desk.ends(4, &SUPERVISED);
    person(&desk, &to("lmstudio/second", "bills.mdt"), &["yes"]);
    sign("bills.mdt", "me");
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    sign("bills.mdt", "two");
    is_leaving.store(true, Ordering::SeqCst);
    let held = desk.ends(4, &SUPERVISED);
    assert_eq!(text(&held, "reason"), "egress_not_approved");
    assert!(!member.exists());
    let asked = studio.questions();
    let held = desk.ends(4, &["resume", text(&held, "run")]);
    assert_eq!(text(&held, "reason"), "egress_not_approved");
    assert_eq!(studio.questions(), asked);

    sign("bills.mdt", "me");
    let gone_on = desk.ends(4, &["resume", text(&held, "run")]);
    assert_eq!(text(&gone_on, "state"), "waiting");
    assert_eq!(studio.questions(), asked + 1);
    let other = desk.ends(4, &other_run);
    assert_eq!(text(&other, "state"), "waiting");
}

#[test]
fn a_version_writes_with_a_changed_model_only_after_it_did_every_month_itself() {
    let desk = desk();
    let model = in_use(&desk);
    desk.write("later.mdt", PROGRAM.replace("Give the", "Find the"));
    desk.ok(&["adapter", "pin", "later.mdt"]);
    let mut later = model.bind();
    later[1] = "later.mdt";
    model.change();
    desk.ok(&later);
    person(&desk, &["rehearse", "later.mdt"], &["yes"]);
    desk.ok(&model.bind());
    assert_eq!(error(&desk.ends(3, &SUPERVISED)), "retest_needed");
    let refused = desk.ends(3, &["approve", "bills.mdt"]);
    assert_eq!(error(&refused), "retest_needed");
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
}

#[test]
fn every_kept_month_is_read_before_a_changed_model_writes() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    for month in ["month=2026-06", "month=2026-07"] {
        desk.ends(4, &[&REHEARSE[..], &["--set", month]].concat());
    }
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
    model.change();
    desk.ok(&model.bind());
    let (code, screen) = desk.person(&["rehearse", "bills.mdt"], &["yes", "no"]);
    assert_eq!(code, 4, "{screen}");
    assert_eq!(error(&desk.ends(3, &SUPERVISED)), "retest_needed");
    let refused = desk.ends(3, &["approve", "bills.mdt"]);
    assert_eq!(error(&refused), "retest_needed");
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
}

#[test]
fn a_live_run_needs_a_signature_for_live_after_the_reading() {
    let desk = desk();
    let settings = r#"{"assurance":{"retest":"stop","sample_rows":0,"supervised_runs":1}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    let model = changing(&desk);
    desk.ok(&model.bind());
    first(&desk);
    let live = ["approve", "bills.mdt", "--mode", "live"];
    person(&desk, &live, &["yes"]);
    let run = desk.ends(4, &SUPERVISED);
    person(&desk, &["decide", text(&run, "run")], &["yes"]);
    model.is_closed.store(true, Ordering::SeqCst);
    let mut early = SUPERVISED;
    early[3] = "live";
    early[5] = "month=2026-02";
    let early = desk.ends(4, &early);
    assert_eq!(text(&early, "state"), "attention_required");
    let go_on = ["resume", text(&early, "run")];
    model.is_closed.store(false, Ordering::SeqCst);
    model.change();
    desk.ok(&model.bind());
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
    model.change_back();
    desk.ok(&model.bind());
    person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    let run = [
        "run",
        "bills.mdt",
        "--mode",
        "live",
        "--set",
        "month=2026-03",
    ];
    assert_eq!(error(&desk.ends(3, &run)), "sign_again");
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    assert_eq!(error(&desk.ends(3, &run)), "sign_again");
    assert!(!desk.path("results/bills-2026-03.csv").exists());
    let asked = model.service.questions();
    assert_eq!(error(&desk.ends(3, &go_on)), "sign_again");
    assert_eq!(model.service.questions(), asked);
    assert!(!desk.path("results/bills-2026-02.csv").exists());
    person(&desk, &live, &["yes"]);
    assert_eq!(text(&desk.ok(&go_on), "state"), "succeeded");
    assert!(desk.path("results/bills-2026-02.csv").exists());
    let (_, went) = desk.json(&run);
    assert_eq!(error(&went), "", "{}", went.to_canonical());
}

#[test]
fn no_copy_of_the_finished_table_reaches_a_run() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let copy = desk.path("bills/c.txt");
    desk.write("bills/c.txt", KEY);
    assert_eq!(error(&desk.ends(3, &args)), "key_in_input");
    std::fs::remove_file(&copy).unwrap();
    std::fs::hard_link(desk.path("finished.csv"), &copy).unwrap();
    assert_eq!(error(&desk.ends(3, &args)), "key_in_input");
    assert_eq!(model.service.questions(), 0);
    assert_eq!(list(&desk.ok(&["status"]), "runs").len(), 0);
}

#[test]
fn what_the_used_model_did_is_shown_also_when_nobody_read_it_then() {
    let desk = desk();
    desk.write("finished.csv", KEY.replace("240,00", ""));
    let model = changing(&desk);
    desk.ok(&model.bind());
    desk.ends(4, &[&REHEARSE[..], &MONTH].concat());
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
    model.change();
    desk.ok(&model.bind());
    desk.ends(4, &["rehearse", "bills.mdt"]);
    let screen = person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    for part in ["What changed", "240 TRY", "200 TRY", "no person has read"] {
        assert!(screen.contains(part), "{part}: {screen}");
    }
}

/// Recorded answers with the totals of the first model.
fn answers(desk: &Desk) {
    let one = |name: &str| std::fs::read_to_string(desk.path(name)).unwrap();
    let answers = [("bills/a.txt", "120.00"), ("bills/b.txt", "240.00")].map(|(name, amount)| {
        format!(
            r#"{{"give":"{}","answer":{{"total":{{"amount":"{amount}","currency":"TRY"}}}}}}"#,
            one(name)
        )
    });
    let all = answers.join(",");
    let all = format!(r#"{{"format":"mandate/recorded/1.0","answers":[{all}]}}"#);
    desk.write("answers.json", all);
}

#[test]
fn recorded_answers_are_no_model_that_a_person_knows() {
    let desk = desk();
    answers(&desk);
    let model = in_use(&desk);
    let recorded = [&REHEARSE[..], &MONTH, &["--answers", "answers.json"]].concat();
    person(&desk, &recorded, &["yes"]);
    assert_eq!(text(&desk.ends(4, &SUPERVISED), "state"), "waiting");
    model.change();
    desk.ok(&model.bind());
    let screen = person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    assert!(screen.contains("before 240 TRY, now 200 TRY"), "{screen}");
}

#[test]
fn a_month_that_the_used_model_never_did_says_so() {
    let desk = desk();
    answers(&desk);
    let model = changing(&desk);
    desk.ok(&model.bind());
    person(&desk, &["approve", "bills.mdt"], &["yes"]);
    desk.ends(4, &SUPERVISED);
    let recorded = [&REHEARSE[..], &MONTH, &["--answers", "answers.json"]].concat();
    person(&desk, &recorded, &["yes"]);
    model.change();
    desk.ok(&model.bind());
    let screen = person(&desk, &["rehearse", "bills.mdt"], &["yes"]);
    assert!(screen.contains("No result of small:1"), "{screen}");
}

#[test]
fn a_rehearsal_that_waits_tells_the_next_step_alone() {
    let desk = desk();
    desk.write("bills/b.txt", "Bill b. Net 200,00 TRY.");
    let model = changing(&desk);
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let waits = desk.ends(4, &args);
    let month = &list(&waits, "months")[0];
    assert!(text(month, "next").contains("--run"), "{month:?}");
    assert_eq!(get(&waits, "next"), &Json::Null);
    let (_, said) = desk.says(&args);
    assert!(!said.contains("A person reads"), "{said}");
}

#[test]
fn the_numbers_tell_questions_unjudged_units_and_rows_without_a_unit() {
    let desk = desk();
    let model = changing(&desk);
    desk.ok(&model.bind());
    let more = "ASK;b.txt;240,00;TRY\nOK;;999,00;TRY\n";
    desk.write("finished.csv", KEY.replace("OK;b.txt;240,00;TRY\n", more));
    let screen = first(&desk);
    for part in [
        "It leaves 1 to a person, and the result leaves 0 of these to a person too",
        "1 row of your table and 0 rows of the result name no unit",
    ] {
        assert!(screen.contains(part), "{part}: {screen}");
    }
    let numbers = get(&kept(&desk)[0], "numbers").clone();
    assert_eq!(
        get(&numbers, "other_rows_of_key"),
        &Json::Number("1".to_owned())
    );
    let map = MAP.replace(r#""open": "ask""#, r#""open": "ask", "none": "open""#);
    desk.write(
        "map.json",
        map.replace(r#""ASK": "open""#, r#""ASK": "open", "NO": "none""#),
    );
    desk.write("finished.csv", KEY.replace("OK;b.txt", "NO;b.txt"));
    let screen = first(&desk);
    assert!(
        screen.contains("Not judged in your table: 1 unit."),
        "{screen}"
    );
}

#[test]
fn a_person_reads_whether_their_table_was_noted_as_wrong() {
    let desk = desk();
    let model = changing(&desk);
    model.change();
    desk.ok(&model.bind());
    let args = [&REHEARSE[..], &MONTH].concat();
    let screen = person(&desk, &args, &["key", "9", "key", "1", "yes"]);
    assert!(
        screen.contains("Nothing was noted: there is no difference 9"),
        "{screen}"
    );
    assert!(
        screen.contains("Noted: your table is wrong in 1. other value, bill b.txt"),
        "{screen}"
    );
}
