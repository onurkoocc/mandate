//! What a person reads when something goes another way than planned: that it is
//! so, and that the next step it names works.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::service::{Service, exam};
use common::{Desk, TEST_RUN, error, get, list, notes, text};
use mandate_app::mcp::PAGE;
use mandate_files::{CellKind, Column, Language, Others, Sheet, write_workbook};
use mandate_runtime::{Json, Record, Value};

fn message(json: &Json) -> &str {
    text(get(json, "error"), "message")
}

/// The first program of the authoring page: of four shipments one slip agrees,
/// two differ and one is missing.
fn freight(desk: &Desk) -> String {
    let program = PAGE.split("```mandate\n").nth(1).unwrap();
    desk.write("freight.mdt", program.split("```").next().unwrap());
    let names = ["Tracking No", "Agreed Fee", "Weight"];
    let columns = names.map(|label| Column {
        field: label.to_lowercase().replace(' ', "_"),
        label: label.to_owned(),
        others: Others::default(),
        kind: CellKind::Text,
        optional: false,
    });
    let agreed = [
        ("TRK-1", "100,00"),
        ("TRK-2", "200,00"),
        ("TRK-3", "300,00"),
        ("TRK-4", "400,00"),
    ];
    let rows: Vec<Value> = agreed
        .iter()
        .map(|(code, fee)| {
            let cells = columns.iter().zip([*code, *fee, "10"]);
            let cells = cells.map(|(one, cell)| (one.field.clone(), Value::Text(cell.to_owned())));
            Value::Record(Record::new(cells).unwrap())
        })
        .collect();
    let sheet = Sheet {
        name: "Shipments",
        columns: &columns,
        rows: &rows,
    };
    desk.write(
        "shipments.xlsx",
        write_workbook(&[sheet], Language::En).unwrap(),
    );
    let slips = [
        ("TRK-1", "100,00", "100.00"),
        ("TRK-2", "250,00", "250.00"),
        ("TRK-3", "350,00", "350.00"),
    ];
    let mut answers = Vec::new();
    for (code, fee, amount) in slips {
        let slip = format!("Tracking number {code}, fee {fee} TRY");
        desk.write(&format!("slips/{code}.txt"), &slip);
        answers.push(format!(
            r#"{{"give":"{slip}","answer":{{"code":"{code}","fee":{{"amount":"{amount}","currency":"TRY"}}}}}}"#
        ));
    }
    let answers = answers.join(",");
    desk.write(
        "answers.json",
        format!(r#"{{"format":"mandate/recorded/1.0","answers":[{answers}]}}"#),
    );
    desk.ok(&["key", "new", "me"]);
    let run = [
        "run",
        "freight.mdt",
        "--set",
        "month=2026-07",
        "--in",
        "shipments=shipments.xlsx",
        "--in",
        "slips=slips",
        "--answers",
        "answers.json",
    ];
    let rests = desk.ends(4, &run);
    let run = text(&rests, "run").to_owned();
    for _ in 0..2 {
        let (_, screen) = desk.person(&["decide", &run], &["no such answer", ""]);
        let says = if screen.contains("TRK-2") {
            ["Pay", "yes"]
        } else {
            ["Dispute", "yes"]
        };
        let (code, screen) = desk.person(&["decide", &run], &says);
        assert!(code == 0 || code == 4, "{screen}");
    }
    assert_eq!(text(&desk.ok(&["status", &run]), "state"), "succeeded");
    run
}

#[test]
fn why_never_says_that_rules_accepted_a_row_which_a_person_decided() {
    let desk = Desk::new();
    let run = freight(&desk);
    let row = |sheet: &str, row: &str| {
        let args = ["why", run.as_str(), "--sheet", sheet, "--row", row];
        let json = list(&desk.ok(&args), "rows")[0].clone();
        (json, desk.says(&args).1)
    };
    let rule = |json: &Json, name: &str| {
        let mut rules = list(json, "rules").iter();
        let rule = rules.find(|one| text(one, "contract") == name);
        rule.map(|one| get(one, "passed").clone())
    };
    let alone = "No person looked at this row alone.";

    let (json, told) = row("To pay", "2");
    assert!(told.contains("TRK-1") && told.contains(alone), "{told}");
    assert_eq!(rule(&json, "SameFee"), Some(Json::Bool(true)));
    assert_eq!(get(&json, "accepted_by_rule_alone"), &Json::Bool(true));

    for (sheet, at, code) in [("To pay", "3", "TRK-2"), ("Disputed", "2", "TRK-3")] {
        let (json, told) = row(sheet, at);
        assert!(told.contains(code), "{told}");
        assert!(!told.contains(alone), "{told}");
        assert!(!told.contains("The rules accepted"), "{told}");
        assert!(
            told.contains("SameFee: The fee is the agreed one -- does not hold"),
            "{told}"
        );
        assert!(told.contains("me answered"), "{told}");
        assert_eq!(rule(&json, "SameFee"), Some(Json::Bool(false)), "{told}");
        assert_eq!(rule(&json, "OnSlip"), Some(Json::Bool(true)), "{told}");
        assert_eq!(get(&json, "accepted_by_rule_alone"), &Json::Bool(false));
    }

    let (json, told) = row("No slip", "2");
    assert!(told.contains("No contract accepted this row"), "{told}");
    assert_eq!(get(&json, "accepted_by_rule_alone"), &Json::Bool(false));
}

const PAID: &str = r#"mandate @ 1.0
module office.paid @ 1.0
use adapters.csv.{read_csv}
use adapters.excel.{sheet, write_new_workbook}
use std.table.{ask_each, match_exact, select, sum}

role clerk "Clerk"
input invoices: File "Invoices"
input payments: File "Payments"
input remarks: File "Remarks"
output results: Folder "Results"
type Invoice = { no: Text "No", amount: Money<TRY> "Amount" }
type Payment = { no: Text "No", paid: Money<TRY> "Paid" }
type Remark = { no: Text "No", word: Text "Word" }
type Line = { no: Text "No", paid: Money<TRY> "Paid" }
type Choice = enum { pay "Pay", hold "Hold" }
contract Same(i: Invoice, p: Payment) {
  accept amount "The amounts agree" by static i.amount == p.paid
}
contract Free(i: Invoice, r: Remark) {
  accept free "No remark is against it" by static r.word == i.no
}
contract Small(rows: Table<Line>) {
  accept total "The total is small" by static sum(rows, r => r.paid) <= 1000.00 TRY
  accept seen "The clerk agrees" by human.approve(role: clerk)
}
workflow Paid(month: Month) -> Receipt
  owner clerk
  caps [fs.read(invoices), fs.read(payments), fs.read(remarks), fs.write_new(results)]
  budget { time: 5m, asks: 6 }
{
  let i = read_csv(invoices, as: Invoice)
  let p = read_csv(payments, as: Payment)
  let r = read_csv(remarks, as: Remark)
  ignore(i.rejected + p.rejected + r.rejected, "made up")
  let m = match_exact(i.rows, p.rows, left_key: x => x.no, right_key: x => x.no, accept: Same)
  ignore(m.only_left, "made up")
  ignore(m.only_right, "made up")
  ignore(m.ambiguous, "made up")
  let rows = select(m.matched, x => Line { no: x.left.no, paid: x.right.paid })
  STEP
  write_new_workbook(results, "paid-{month}.xlsx", [sheet("Paid", rows)])
}
"#;
const OF_PART: &str = r#"let n = match_exact(i.rows, r.rows, left_key: x => x.no, right_key: x => x.no, accept: Free)
  ignore(n.matched, "made up")
  ignore(n.only_left, "made up")
  ignore(n.only_right, "made up")
  let a = ask_each(n.ambiguous, role: clerk, answer: Choice, max: 5, question: o => "Pay {o.key}?")
  ignore(a, "made up")"#;
const OF_NO_ROW: &str = r#"let a = ask(role: clerk, question: "Is A-1 right?", answer: Bool)
  if not a { stop "it is not right" }
  ignore(r.rows, "made up")"#;
const OF_ALL: &str = r#"verify rows against Small(rows)
  ignore(r.rows, "made up")"#;

/// Two paid invoices, of which one has a remark, and what a person says at
/// this step of the program.
fn paid(desk: &Desk, step: &str, says: &[&str]) -> String {
    paid_by(desk, &PAID.replace("STEP", step), says)
}

fn paid_by(desk: &Desk, program: &str, says: &[&str]) -> String {
    desk.write("paid.mdt", program);
    desk.write("invoices.csv", "No;Amount\nA-1;100,00\nB-2;50,00\n");
    desk.write("payments.csv", "No;Paid\nA-1;100,00\nB-2;50,00\n");
    desk.write("remarks.csv", "No;Word\nB-2;hold it\n");
    desk.ok(&["key", "new", "me"]);
    let run = ["run", "paid.mdt", "--set", "month=2026-07"];
    let inputs = [
        "--in",
        "invoices=invoices.csv",
        "--in",
        "payments=payments.csv",
        "--in",
        "remarks=remarks.csv",
    ];
    let rests = desk.ends(4, &[&run[..], &inputs].concat());
    let run = text(&rests, "run").to_owned();
    let (code, screen) = desk.person(&["decide", &run], says);
    assert_eq!(code, 0, "{screen}");
    run
}

/// What `why` says of a row: as text, whether rules alone accepted it, and
/// each rule with what it was about.
fn told(desk: &Desk, run: &str, row: &str) -> (String, Json, Vec<[String; 2]>) {
    let args = ["why", run, "--sheet", "Paid", "--row", row];
    let json = list(&desk.ok(&args), "rows")[0].clone();
    let rules = list(&json, "rules").iter();
    let rules = rules.map(|one| ["contract", "about"].map(|name| text(one, name).to_owned()));
    let alone = get(&json, "accepted_by_rule_alone").clone();
    (desk.says(&args).1, alone, rules.collect())
}

fn rule(contract: &str, about: &str) -> [String; 2] {
    [contract.to_owned(), about.to_owned()]
}

const ALONE: &str = "No person looked at this row alone.";

#[test]
fn why_shows_a_rule_and_a_question_that_share_only_a_part_with_the_row() {
    let desk = Desk::new();
    let run = paid(&desk, OF_PART, &["Hold", "yes"]);
    let (said, alone, rules) = told(&desk, &run, "3");
    assert_eq!(alone, Json::Bool(false), "{said}");
    assert!(!said.contains(ALONE), "{said}");
    for part in [
        "Not every rule held",
        "Same: The amounts agree -- holds\n",
        "Free: No remark is against it -- does not hold, for a part of it together with something else",
        "me answered: \"Hold\" to the question: Pay B-2?",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let both = [rule("Same", "row"), rule("Free", "part_and_others")];
    assert_eq!(rules, both);
    let (said, alone, rules) = told(&desk, &run, "2");
    assert_eq!(alone, Json::Bool(true), "{said}");
    assert!(said.contains(ALONE), "{said}");
    assert_eq!(rules, [rule("Same", "row")]);
}

const OF_REMARK: &str = r#"let n = match_exact(i.rows, r.rows, left_key: x => x.no, right_key: x => x.no)
  ignore(n.ambiguous, "made up")
  ignore(n.only_left, "made up")
  ignore(n.only_right, "made up")
  let a = ask_each(n.matched, role: clerk, answer: Choice, max: 5, question: o => "Pay {o.left.no}?")
  ignore(a, "made up")"#;

#[test]
fn why_names_a_question_about_a_part_of_a_row_whose_rules_all_hold() {
    let desk = Desk::new();
    let run = paid(&desk, OF_REMARK, &["Hold", "yes"]);
    let (said, alone, rules) = told(&desk, &run, "3");
    assert_eq!(alone, Json::Bool(false), "{said}");
    assert!(!said.contains(ALONE), "{said}");
    let asked = "The rules accepted it. A person was asked about a part of it together with something else; see below.";
    assert!(said.contains(asked), "{said}");
    assert_eq!(rules, [rule("Same", "row")]);
    let (said, alone, _) = told(&desk, &run, "2");
    assert_eq!(alone, Json::Bool(true), "{said}");
}

#[test]
fn why_says_which_rules_looked_at_a_part_and_which_at_all_of_a_row() {
    let own = r#"let own = check(i.rows, Own)
  ignore(own.accepted, "made up")
  ignore(own.open, "made up")
  "#;
    let sent = r#"let sent = check(p.rows, Sent)
  ignore(sent.accepted, "made up")
  ignore(sent.open, "made up")
  "#;
    let contracts = r#"contract Own(i: Invoice) {
  accept own "The invoice is small" by static i.amount <= 100.00 TRY
}
contract Sent(p: Payment) {
  accept sent "The payment is small" by static p.paid <= 100.00 TRY
}
workflow Paid("#;
    let small = rule("Small", "row_and_others");
    for (steps, wanted, rules) in [
        (
            own.to_owned(),
            "  The rules about this row alone looked at a part of what it comes from, not at all of it. Another rule looked at all of it, together with other rows.",
            vec![rule("Own", "row"), small.clone()],
        ),
        (
            format!("{own}{sent}"),
            "  The rules accepted each part of what it comes from; none that is about this row alone looked at all of it.",
            vec![rule("Own", "row"), rule("Sent", "row"), small.clone()],
        ),
        (
            String::new(),
            "  No contract accepted this row alone; the steps of the program made it.",
            vec![small.clone()],
        ),
    ] {
        let program = PAID
            .replace(", accept: Same", "")
            .replace("workflow Paid(", contracts)
            .replace("{ask_each, ", "{ask_each, check, ")
            .replace("STEP", &format!("{steps}{OF_ALL}"));
        let desk = Desk::new();
        let run = paid_by(&desk, &program, &["yes"]);
        let (said, alone, found) = told(&desk, &run, "2");
        assert!(said.contains(wanted), "{wanted}: {said}");
        assert!(!said.contains("These rules"), "{said}");
        assert_eq!(alone, Json::Bool(false), "{said}");
        assert_eq!(found, rules, "{said}");
    }
}

#[test]
fn why_says_that_a_rule_that_names_no_row_may_be_about_this_one() {
    let few = r#"contract Few(n: Int) {
  accept few "There are few" by static n <= 9
}
workflow Paid("#;
    let step = format!("verify len(rows) against Few(len(rows))\n  {OF_NO_ROW}");
    let program = PAID
        .replace(", accept: Same", "")
        .replace("workflow Paid(", few)
        .replace("STEP", &step);
    let desk = Desk::new();
    let run = paid_by(&desk, &program, &["yes", "yes"]);
    let (said, alone, rules) = told(&desk, &run, "2");
    for part in [
        "It is not known that a contract accepted this row;",
        "A rule that names no row held; it may be about this one.",
        "Few: There are few -- holds, for something that names no row",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("No contract accepted"), "{said}");
    assert_eq!(alone, Json::Bool(false), "{said}");
    assert_eq!(rules, [rule("Few", "no_row")]);
}

#[test]
fn why_says_that_a_person_answered_a_question_that_names_no_row() {
    let desk = Desk::new();
    let run = paid(&desk, OF_NO_ROW, &["yes", "yes"]);
    let (said, alone, _) = told(&desk, &run, "2");
    assert_eq!(alone, Json::Bool(false), "{said}");
    assert!(!said.contains(ALONE), "{said}");
    assert!(said.contains("a question that names no row"), "{said}");
    assert!(said.contains("to the question: Is A-1 right?"), "{said}");
}

#[test]
fn why_shows_a_contract_that_held_over_the_whole_table() {
    let desk = Desk::new();
    let run = paid(&desk, OF_ALL, &["yes"]);
    let (said, alone, rules) = told(&desk, &run, "2");
    assert_eq!(alone, Json::Bool(false), "{said}");
    let small = "Small: The total is small -- holds, for this row together with others";
    assert!(said.contains(small), "{said}");
    assert!(
        said.contains("asked about it together with other rows"),
        "{said}"
    );
    let both = [rule("Same", "row"), rule("Small", "row_and_others")];
    assert_eq!(rules, both);
}

#[test]
#[cfg(target_os = "linux")]
fn a_tick_in_a_halt_says_that_it_erased_what_is_past_its_time() {
    let mut desk = Desk::new();
    let settings = desk.folder.join("home/settings.json");
    std::fs::write(settings, r#"{"retention_days":1}"#).unwrap();
    let run = paid(&desk, OF_ALL, &["yes"]);
    desk.ok(&["halt"]);
    desk.outside("LATER_SECONDS", "172800");
    let (code, said) = desk.says(&["tick"]);
    assert_eq!(code, 0, "{said}");
    for part in ["Erased stored values of 1 run,", "no run went on"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("nothing was done"), "{said}");
    let again = desk.ok(&["replay", &run]);
    assert_eq!(get(&again, "complete"), &Json::Bool(false));
    let (_, said) = desk.says(&["tick"]);
    assert!(!said.contains("Erased"), "{said}");
}

#[test]
fn a_lost_ledger_has_a_way_on_that_loses_nothing() {
    let desk = Desk::new();
    let home = desk.folder.join("home");
    std::fs::remove_file(home.join("ledger.db")).unwrap();
    for args in [
        &["ledger", "new", "--plain"][..],
        &["ledger", "new"],
        &["status"],
        &["halt"],
    ] {
        let refused = desk.ends(6, args);
        assert_eq!(error(&refused), "lost_ledger", "{args:?}");
        let told = message(&refused);
        assert!(told.contains("ove the whole data folder"), "{told}");
        assert!(told.contains(home.to_str().unwrap()), "{told}");
        assert!(told.contains("ledger new"), "{told}");
    }
    assert!(home.join("ledger.key").exists());
    std::fs::rename(&home, desk.folder.join("old")).unwrap();
    desk.ok(&["ledger", "new", "--plain"]);
    desk.ok(&["status"]);
}

#[test]
fn an_export_that_is_refused_leaves_no_file() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    let done = desk.ok(&TEST_RUN);
    let run = text(&done, "run");
    desk.write("t0.json", "made up");
    let export = |trust: &str| {
        let args = ["export", run, "--out", "run.ndjson", "--trust", trust];
        desk.json(&args)
    };
    let (code, refused) = export("t0.json");
    assert_eq!((code, error(&refused)), (3, "output_exists"));
    assert!(!desk.path("run.ndjson").exists());
    let (code, _) = export("nowhere/t1.json");
    assert_eq!(code, 6);
    assert!(!desk.path("run.ndjson").exists());
    let (code, _) = export("run.ndjson");
    assert_eq!(code, 2);
    assert!(!desk.path("run.ndjson").exists());
    assert_eq!(export("t1.json").0, 0);
    let (code, _) = export("t2.json");
    assert_eq!(code, 3);
    assert!(desk.path("run.ndjson").exists() && !desk.path("t2.json").exists());
    let kept = std::fs::read(desk.path("t0.json")).unwrap();
    assert_eq!(kept, b"made up");
}

#[test]
fn a_halt_refuses_an_answer_and_a_resume_and_ends_no_run() {
    let desk = Desk::new();
    notes(&desk);
    desk.ok(&["key", "new", "me"]);
    let test = [
        "run",
        "notes.mdt",
        "--in",
        "notes=notes",
        "--answers",
        "answers.json",
    ];
    let rests = desk.ends(4, &test);
    let run = text(&rests, "run");
    let (_, said) = desk.says(&["halt"]);
    assert!(said.contains("wait"), "{said}");
    for command in ["resume", "decide", "reconcile"] {
        assert_eq!(error(&desk.ends(3, &[command, run])), "halted", "{command}");
    }
    let (code, screen) = desk.person(&["decide", run], &["yes", "yes"]);
    assert_eq!(code, 3, "{screen}");
    assert!(
        !screen.contains("yes ") && screen.contains("lift"),
        "{screen}"
    );
    let (code, said) = desk.says(&["tick"]);
    assert_eq!(code, 0, "{said}");
    for part in ["Everything is halted", "no run went on"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("Erased"), "{said}");
    assert!(!said.contains("Done what"), "{said}");
    let halted = desk.ok(&["tick"]);
    assert_eq!(get(&halted, "halted"), &Json::Bool(true));
    assert_eq!(text(&desk.ok(&["status", run]), "state"), "waiting");
    desk.ok(&["lift"]);
    let (_, said) = desk.says(&["tick"]);
    assert!(said.contains("Done what was due."), "{said}");
    let (code, screen) = desk.person(&["decide", run], &["yes", "yes"]);
    assert_eq!(code, 0, "{screen}");
}

#[test]
fn an_answer_of_a_model_that_cannot_be_used_is_said_to_be_one() {
    let desk = Desk::new();
    notes(&desk);
    for answer in [
        r#""this is no answer""#,
        r#"{"no":5}"#,
        r#"{"other":"A-1"}"#,
        r#"{"no":null}"#,
        "{}",
    ] {
        desk.write(
            "answers.json",
            format!(
                r#"{{"format":"mandate/recorded/1.0","answers":[
                {{"give":"The number is A-1.","answer":{answer}}},
                {{"give":"The number is B-1.","answer":{{"no":"B-1"}}}}]}}"#
            ),
        );
        let run = ["run", "notes.mdt", "--in", "notes=notes"];
        let done = desk.ok(&[&run[..], &["--answers", "answers.json"]].concat());
        let notes = get(&done, "notes").to_canonical();
        assert!(notes.contains("1 row without an answer"), "{notes}");
        assert!(notes.contains("The model"), "{answer}: {notes}");
        assert!(notes.contains("put aside"), "{answer}: {notes}");
        for wrong in ["Answer again", "report it", "parameter"] {
            assert!(!notes.contains(wrong), "{answer}: {notes}");
        }
    }
}

#[test]
fn every_first_page_names_the_ledger_for_a_computer_without_a_key_store() {
    let desk = Desk::new();
    desk.ok(&["new", "example"]);
    let mut pages = vec![
        include_str!("../../../README.md").to_owned(),
        std::fs::read_to_string(desk.path("example/README.md")).unwrap(),
    ];
    for name in ["invoice-payment", "two-tables", "question-list"] {
        desk.ok(&["new", "--pattern", name, name]);
        let page = desk.path(name).join("README.md");
        pages.push(std::fs::read_to_string(page).unwrap());
    }
    for page in pages {
        let ledger = page.find("mandate ledger new --plain");
        let first = page.find("mandate key new");
        assert!(ledger.is_some() && ledger < first, "{page}");
    }
}

#[test]
fn a_rate_with_a_comma_is_answered_with_the_right_way_to_write_it() {
    let desk = Desk::new();
    let more = ["--day", "2026-12-25", "--from", "TCMB 2026/245"];
    let refused = desk.ends(2, &[&["rate", "43,10"][..], &more].concat());
    assert!(message(&refused).contains("point"), "{refused:?}");
    assert!(message(&refused).contains("rate 43.10"), "{refused:?}");
    let refused = desk.ends(2, &["rate", "1.043,10"]);
    assert!(message(&refused).contains("rate 1043.10"), "{refused:?}");
}

#[test]
fn a_model_of_this_computer_takes_no_secret() {
    let desk = Desk::online();
    notes(&desk);
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    desk.ok(&["key", "new", "me"]);
    let ollama = Service::ollama("", |asked| exam(asked).unwrap());
    let at = format!("http://127.0.0.1:{}/v1", ollama.port);
    let secret = ["--secret", "model.ollama=env:MADE_UP_KEY"];
    let of_model = ["--endpoint", at.as_str()];
    let bind = [
        "bind",
        "notes.mdt",
        "--role",
        "owner=me",
        "--model",
        "ollama/small:1",
    ];
    let bind = [&bind[..], &of_model, &secret].concat();
    let qualify = [&["qualify", "ollama/small:1"][..], &of_model].concat();
    for args in [&bind, &[&qualify[..], &secret].concat()] {
        let refused = desk.ends(2, args);
        assert!(message(&refused).contains("needs no key"), "{refused:?}");
    }
    assert!(!desk.folder.join("home/secrets.json").exists());
    let before = r#"{"model.ollama":"env:MADE_UP_KEY"}"#;
    std::fs::write(desk.folder.join("home/secrets.json"), before).unwrap();
    let (code, screen) = desk.person(&qualify, &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/v1", free.local_addr().unwrap());
    drop(free);
    let nowhere = ["qualify", "ollama/small:1", "--endpoint", &at];
    let (code, screen) = desk.person(&nowhere, &["yes"]);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("[unreachable]"), "{screen}");
    assert!(!screen.contains("bind"), "{screen}");
}

#[test]
fn a_cancel_that_could_not_end_a_run_says_how_to_end_it() {
    let desk = Desk::new();
    notes(&desk);
    let test = ["run", "notes.mdt", "--in", "notes=notes"];
    let rests = desk.ends(4, &[&test[..], &["--answers", "answers.json"]].concat());
    let run = text(&rests, "run");
    let settings = desk.folder.join("home/settings.json");
    std::fs::write(&settings, "{").unwrap();
    let again = format!("cancel {run}");
    let refused = desk.ends(6, &["cancel", run]);
    assert!(message(&refused).contains(&again), "{refused:?}");
    std::fs::remove_file(&settings).unwrap();
    let seen = desk.ok(&["status", run]);
    assert!(text(&seen, "next").contains(&again), "{seen:?}");
    let (_, said) = desk.says(&["waits"]);
    assert!(said.contains(&again), "{said}");
    assert!(!said.contains("decide "), "{said}");
    assert_eq!(text(&desk.ends(5, &["cancel", run]), "state"), "cancelled");
}

#[test]
fn what_a_verifier_and_a_lock_refuse_is_explained_to_an_office_reader() {
    let desk = Desk::new();
    let (code, said) = desk.says(&["explain", "seal_invalid"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("verify-journal"), "{said}");
    assert!(said.contains("Do not rely on"), "{said}");
    desk.ok(&["new", "try"]);
    let file = desk.path("try/match-invoices.mdt");
    let program = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{program}\nmore\n")).unwrap();
    let (code, said) = desk.says(&["check", "try/match-invoices.mdt"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("Remove what stands after"), "{said}");
    let (_, said) = desk.says(&["explain", "trailer"]);
    assert!(said.contains("Remove what stands after"), "{said}");
}

#[test]
fn a_missing_file_or_folder_is_named_with_the_next_step() {
    let desk = Desk::new();
    let (code, said) = desk.says(&["check", "nothing.mdt"]);
    assert_eq!(code, 6, "{said}");
    assert!(said.contains("nothing.mdt"), "{said}");
    assert!(said.contains("Look at the name"), "{said}");
    assert!(!said.contains("os error"), "{said}");
    desk.ok(&["new", "try"]);
    desk.ok(&["key", "new", "me"]);
    let bind = [
        "bind",
        "try/match-invoices.mdt",
        "--role",
        "accounting=me",
        "--out",
        "results=nowhere",
    ];
    let (code, said) = desk.says(&bind);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("is not there yet"), "{said}");
}

#[test]
fn the_notes_of_a_run_count_a_file_once_and_name_an_empty_folder() {
    let desk = Desk::new();
    desk.ok(&["new", "--pattern", "invoice-payment", "p"]);
    let run = [
        "run",
        "p/invoice-payment.mdt",
        "--set",
        "month=2026-07",
        "--in",
        "payments=p/payments.xlsx",
        "--in",
        "known=p/known-remarks.csv",
        "--in",
    ];
    let rests = desk.ends(4, &[&run[..], &["invoices=p/invoices"]].concat());
    let notes = get(&rests, "notes").to_canonical();
    assert!(
        notes.contains("invoices: 5 rows read, 0 unreadable"),
        "{notes}"
    );
    assert!(!notes.contains("invoices: 0 rows read"), "{notes}");
    assert!(notes.contains("1 unreadable"), "{notes}");

    std::fs::create_dir(desk.path("empty")).unwrap();
    desk.ok(&["new", "try"]);
    let mut args = TEST_RUN;
    args[5] = "invoices=empty";
    let done = desk.ok(&args);
    let notes = get(&done, "notes").to_canonical();
    assert!(
        notes.contains("invoices: nothing is there to read"),
        "{notes}"
    );
}
