//! The commands around a run, and what they never do.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::io::Write as _;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;
use std::process::Stdio;

use common::{Desk, get, list, text};
use mandate_files::{CellKind, Column, Language, Sheet, write_workbook};
use mandate_runtime::Json;

const TEST_RUN: [&str; 8] = [
    "run",
    "try/match-invoices.mdt",
    "--set",
    "month=2026-07",
    "--in",
    "invoices=try/invoices",
    "--in",
    "payments=try/payments.xlsx",
];
const NOTES: &str = r#"mandate @ 1.0
module office.notes @ 1.0
use adapters.csv.{write_new_csv}
use adapters.text.{read_text_folder}
use std.table.{ask_each, check, filter, infer_each, select}

role owner "Owner"
input notes: Folder "Notes"
output results: Folder "Results"
type Got = { no: Text }
contract There(r: Reading<Document, Got>) {
  accept no "The number is in the note" by static mentions(r.row.text, r.value.no)
}
workflow Notes() -> Receipt
  owner owner
  caps [fs.read(notes), fs.write_new(results), model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 100k, spend: 1.00 USD, asks: 5 }
{
  let d = read_text_folder(notes)
  ignore(d.rejected, "only text is there")
  let r = infer_each(d.rows, as: Got, give: x => x.text, prompt: "Give the number.")
  ignore(r.failed, "a person looks at those")
  let c = check(r.done, There)
  let a = ask_each(c.open, role: owner, answer: Bool, max: 5, question: o => "Leave {o.row.row.name} out?")
  ignore(a, "asked for the record")
  write_new_csv(results, "notes.csv", select(c.accepted, x => { no: x.value.no }))
}
"#;

fn error(json: &Json) -> &str {
    text(get(json, "error"), "reason")
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().mode() & 0o777
}

#[test]
fn the_example_runs_as_it_is_and_only_its_owner_can_read_the_data() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    assert_eq!(error(&desk.ends(3, &["new", "try"])), "output_exists");
    let done = desk.ok(&TEST_RUN);
    assert_eq!(text(&done, "state"), "succeeded", "{}", done.to_canonical());
    assert_eq!(
        std::fs::read_dir(desk.path("try/results")).unwrap().count(),
        0
    );
    let home = desk.folder.join("home");
    assert_eq!(mode(&home), 0o700);
    desk.ok(&["key", "new", "me"]);
    for file in ["ledger.db", "ledger.key", "members/me.key"] {
        assert_eq!(mode(&home.join(file)), 0o600, "{file}");
    }
    let key = home.join("members/me.key");
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
    desk.ok(&[
        "bind",
        "try/match-invoices.mdt",
        "--role",
        "accounting=me",
        "--out",
        "results=try/results",
    ]);
    let (code, screen) = desk.person(&["approve", "try/match-invoices.mdt"], &["yes"]);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("not_private"), "{screen}");
}

#[test]
fn a_file_that_does_not_fit_is_named_with_what_it_lacks() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    let run = |payments: &str| {
        let payments = format!("payments={payments}");
        let args = [&TEST_RUN[..7], &[payments.as_str()]].concat();
        let done = desk.ends(5, &args);
        let (_, said) = desk.says(&args);
        let detail = text(&done, "detail").to_owned();
        assert!(said.contains(&detail), "{said}");
        let id = text(&done, "run");
        desk.ok(&["export", id, "--out", &format!("{id}.ndjson")]);
        let export = std::fs::read_to_string(desk.path(&format!("{id}.ndjson"))).unwrap();
        for line in export.lines().filter(|line| line.contains("\"event\"")) {
            assert!(!line.contains("miss.xlsx"), "an event has data: {line}");
        }
        (text(&done, "reason").to_owned(), detail)
    };
    let sheet = |name: &str, label: &str| {
        let column = Column {
            field: "no".to_owned(),
            label: label.to_owned(),
            kind: CellKind::Text,
            optional: false,
        };
        let columns = [column];
        let sheet = Sheet {
            name,
            columns: &columns,
            rows: &[],
        };
        write_workbook(&[sheet], Language::En).unwrap()
    };
    desk.write("miss.xlsx", sheet("Payments", "Invoice no"));
    let (reason, detail) = run("miss.xlsx");
    assert_eq!(reason, "column_missing");
    for part in ["payments", "miss.xlsx", "Payments", "Paid", "Date"] {
        assert!(detail.contains(part), "{part}: {detail}");
    }
    desk.write("other.xlsx", sheet("July", "Invoice no"));
    let (reason, detail) = run("other.xlsx");
    assert_eq!(reason, "sheet_missing");
    assert!(detail.contains("other.xlsx") && detail.contains("July"));
    desk.write("list.csv", "Invoice no;Paid\r\n");
    let (reason, detail) = run("list.csv");
    assert_eq!(reason, "file_damaged");
    assert!(detail.contains("list.csv") && detail.contains("no Excel workbook"));
}

#[test]
fn what_a_reader_noted_stands_in_the_result_of_a_run_and_in_its_status() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    let folder = std::fs::read_dir(desk.path("try/invoices")).unwrap();
    let file = folder.map(|one| one.unwrap().path()).next().unwrap();
    let day = "  <cbc:IssueDate>";
    let invoice = std::fs::read_to_string(&file).unwrap();
    let noted = invoice.replacen(day, &format!("  <cbc:Note>Made up.</cbc:Note>\n{day}"), 1);
    assert_ne!(invoice, noted);
    std::fs::write(&file, noted).unwrap();
    let place = file.file_name().unwrap().to_str().unwrap();
    let told = format!("invoices: there are remarks: {place}");
    let done = desk.ok(&TEST_RUN);
    let again = desk.ok(&["status", text(&done, "run")]);
    for one in [&done, &again] {
        let notes = list(one, "notes");
        let has = |note: &Json| note == &Json::Text(told.clone());
        assert!(notes.iter().any(has), "{notes:?}");
    }
}

#[test]
fn a_trial_shows_the_file_and_what_it_could_not_read() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    let (code, said) = desk.says(&TEST_RUN);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("The file would be invoices-2026-07.xlsx"));
    assert!(said.contains("  Paid: "), "{said}");
    std::fs::create_dir(desk.path("wrong")).unwrap();
    for n in 0..3 {
        desk.write(&format!("wrong/{n}.txt"), "no invoice");
    }
    let mut args = TEST_RUN;
    args[5] = "invoices=wrong";
    let (code, said) = desk.says(&args);
    assert_eq!(code, 0, "{said}");
    assert!(
        said.contains("invoices: 0 rows read, 3 unreadable; 0.txt: "),
        "{said}"
    );
    assert!(said.contains("  Unreadable: 3 rows"), "{said}");
    let done = desk.ok(&args);
    let sheets = list(&list(&done, "would_write")[0], "sheets");
    let last = sheets.last().unwrap();
    assert_eq!(get(last, "rows"), &Json::Number("3".to_owned()));
}

#[test]
fn a_folder_that_cannot_be_written_is_the_reason_of_the_run() {
    let desk = Desk::new();
    approved(&desk);
    let results = desk.path("try/results");
    let id = supervised(&desk);
    std::fs::set_permissions(&results, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::write(results.join("probe"), "").is_ok() {
        return;
    }
    let (code, screen) = desk.person(&["decide", &id], &["yes"]);
    assert_eq!(code, 5, "{screen}");
    assert!(screen.contains("[no_permission]"), "{screen}");
    let status = desk.ok(&["status", &id]);
    let folder = results.to_string_lossy();
    assert!(text(&status, "detail").contains(&*folder), "{screen}");
    std::fs::set_permissions(&results, std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
fn a_question_whose_time_is_over_is_not_shown_and_the_next_step_is_said() {
    let mut desk = Desk::new();
    approved(&desk);
    let settings = desk.folder.join("home/settings.json");
    std::fs::write(settings, r#"{"answer_within_hours":1}"#).unwrap();
    let id = supervised(&desk);
    desk.outside("LATER_SECONDS", "7200");
    let (_, said) = desk.says(&["waits"]);
    assert!(said.contains("tick"), "{said}");
    assert!(!said.contains("decide"), "{said}");
    assert!(desk.says(&["status", &id]).1.contains("Run: tick"));
    let (code, screen) = desk.person(&["decide", &id], &[]);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("`tick`"), "{screen}");
    assert!(!screen.contains("type: yes"), "{screen}");
    desk.ok(&["tick"]);
    let done = desk.ok(&["status", &id]);
    assert_eq!(text(&done, "reason"), "answer_expired");
}

#[test]
#[cfg(target_os = "linux")]
fn after_a_death_in_a_write_the_folder_is_looked_at() {
    let mut desk = Desk::new();
    let program = approved(&desk);
    let id = supervised(&desk);
    let (code, screen) = desk.person(&["decide", &id], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    desk.outside("KILL_AT_RENAME", "/writes/");
    let live = ["run", program, "--mode", "live", "--set", "month=2026-08"];
    assert_eq!(desk.output(&live).status.code(), None);
    desk.env.clear();
    let runs = desk.ok(&["status"]);
    let id = text(list(&runs, "runs").last().unwrap(), "run").to_owned();
    desk.ends(4, &["resume", &id]);
    let (code, screen) = desk.person(&["decide", &id], &["not_applied"]);
    let folder = desk.path("try/results");
    let found = format!(
        "invoices-2026-08.xlsx in {} is not there. It was not written.",
        folder.display()
    );
    assert!(screen.contains(&found), "{screen}");
    assert_eq!(code, 0, "{screen}");
    assert!(folder.join("invoices-2026-08.xlsx").exists());
}

#[test]
fn a_signer_sees_the_folders_and_a_name_cannot_steer_the_terminal() {
    let desk = Desk::new();
    let program = approved(&desk);
    let folder = desk.path("evil").to_string_lossy().into_owned();
    std::fs::create_dir(&folder).unwrap();
    let args = [
        "run",
        program,
        "--mode",
        "supervised",
        "--set",
        "month=2026-07",
    ];
    let rests = desk.ends(4, &[&args[..], &["--out", "results=evil"]].concat());
    let (_, screen) = desk.person(&["decide", text(&rests, "run")], &["later"]);
    assert!(
        screen.contains(&format!("into Results: {folder}")),
        "{screen}"
    );
    let (_, screen) = desk.person(&["approve", program], &["later"]);
    let bound = desk.path("try/results");
    assert!(screen.contains(&format!("into Results: {}", bound.display())));

    let name = "try/invoices/\u{1b}]0;PWN\u{7}.xml";
    std::os::unix::fs::symlink("/dev/null", desk.path(name)).unwrap();
    let (code, said) = desk.says(&TEST_RUN);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("PWN") && !said.contains('\u{1b}'), "{said:?}");
}

#[test]
fn a_model_that_starts_a_program_learns_no_name_of_a_bound_place() {
    let desk = Desk::new();
    let program = approved(&desk);
    let start = |wanted: &str| {
        let said = model(&desk, "start", MONTH);
        assert!(said.contains(wanted), "{said}");
        for data in [
            "Ayse",
            "payments.xlsx",
            "results",
            &*desk.folder.to_string_lossy(),
        ] {
            assert!(!said.contains(data), "{data}: {said}");
        }
    };
    let telling = desk.path("try/invoices/Ayse Yilmaz.xml");
    std::os::unix::fs::symlink("/dev/null", &telling).unwrap();
    start("(link)");
    std::fs::remove_file(&telling).unwrap();
    std::fs::rename(desk.path("try/results"), desk.path("try/moved")).unwrap();
    start("(output_folder)");
    std::fs::rename(desk.path("try/moved"), desk.path("try/results")).unwrap();
    std::fs::remove_file(desk.path("try/payments.xlsx")).unwrap();
    start("(missing_input)");
    let _ = program;
}

#[test]
fn the_example_goes_live_after_a_supervised_run_and_replaces_no_file() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    desk.ok(&["key", "new", "me"]);
    let program = "try/match-invoices.mdt";
    desk.ok(&[
        "bind",
        program,
        "--role",
        "accounting=me",
        "--in",
        "invoices=try/invoices",
        "--in",
        "payments=try/payments.xlsx",
        "--out",
        "results=try/results",
    ]);
    let run = |mode: &str, month: &str| {
        let month = format!("month={month}");
        desk.json(&["run", program, "--mode", mode, "--set", &month])
    };
    assert_eq!(run("dry_run", "2026-07").0, 0);
    let (code, screen) = desk.person(&["approve", program, "--mode", "live"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let (code, refused) = run("live", "2026-07");
    assert_eq!((code, error(&refused)), (3, "supervised_runs_missing"));

    let (code, rests) = run("supervised", "2026-07");
    assert_eq!(code, 4, "{}", rests.to_canonical());
    let id = text(&rests, "run");
    let (code, screen) = desk.person(&["decide", id], &["no"]);
    assert_eq!(code, 5, "{screen}");
    assert_eq!(
        std::fs::read_dir(desk.path("try/results")).unwrap().count(),
        0
    );
    let (_, rests) = run("supervised", "2026-07");
    let (code, screen) = desk.person(&["decide", text(&rests, "run")], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("invoices-2026-07.xlsx"), "{screen}");

    let (code, live) = run("live", "2026-08");
    assert_eq!(code, 0, "{}", live.to_canonical());
    assert_eq!(
        text(&list(&live, "files")[0], "file"),
        "invoices-2026-08.xlsx"
    );
    let file = desk.path("try/results/invoices-2026-08.xlsx");
    let before = std::fs::read(&file).unwrap();
    let (code, taken) = run("live", "2026-08");
    assert_eq!(code, 5, "{}", taken.to_canonical());
    assert_eq!(text(&taken, "reason"), "output_exists");
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn a_program_is_looked_at_printed_and_locked() {
    let desk = Desk::new();
    desk.write("a.mdt", include_str!("../src/example/match-invoices.mdt"));
    let hash = desk.ok(&["hash", "a.mdt"]);
    assert_eq!(get(&hash, "package"), &Json::Null);
    let ir = desk.ok(&["ir", "a.mdt"]).to_canonical();
    desk.write("a.json", &ir);
    assert_eq!(
        text(&desk.ok(&["hash", "a.json"]), "program"),
        text(&hash, "program")
    );
    let printed = desk.ok(&["fmt", "a.json"]);
    desk.write("b.mdt", text(&printed, "text"));
    assert_eq!(
        text(&desk.ok(&["hash", "b.mdt"]), "program"),
        text(&hash, "program")
    );
    assert_eq!(
        get(&desk.ok(&["adapter", "pin", "a.mdt"]), "changed"),
        &Json::Bool(true)
    );
    assert_eq!(
        get(&desk.ok(&["adapter", "pin", "a.mdt"]), "changed"),
        &Json::Bool(false)
    );
    let locked = desk.ok(&["hash", "a.mdt"]);
    assert!(text(&locked, "package").starts_with("sha256:"));

    desk.write("bad.mdt", "mandate @ 1.0\nmodule a.b @ 1.0\nworkflow {");
    let bad = desk.ends(1, &["check", "bad.mdt"]);
    let problem = &list(&bad, "problems")[0];
    assert_eq!(get(problem, "line"), &Json::Number("3".to_owned()));
    let rules = desk.ok(&["explain", "run_ended"]);
    assert!(!text(&rules, "message").is_empty());
    assert!(!list(&desk.ok(&["explain", "set_unused"]), "rules").is_empty());
    desk.ends(3, &["explain", "made_up_reason"]);
    for reason in ["not_applied", "declined", "expired", "storage_error"] {
        let said = desk.ok(&["explain", reason]);
        assert!(!text(&said, "message").is_empty(), "{reason}");
    }
    desk.ends(2, &["run"]);
    desk.ends(2, &["status", "--yes"]);
    desk.ends(2, &["approve-all"]);
}

#[test]
fn a_lost_ledger_is_not_replaced_by_an_empty_one() {
    let desk = Desk::new();
    desk.ok(&["status"]);
    std::fs::remove_file(desk.folder.join("home/ledger.db")).unwrap();
    assert_eq!(error(&desk.ends(6, &["status"])), "lost_ledger");
}

#[test]
fn a_damaged_or_readable_ledger_is_said_with_what_to_do() {
    let desk = Desk::new();
    desk.ok(&["status"]);
    let ledger = desk.folder.join("home/ledger.db");
    let whole = std::fs::read(&ledger).unwrap();
    std::fs::set_permissions(&ledger, std::fs::Permissions::from_mode(0o644)).unwrap();
    let (code, said) = desk.says(&["status"]);
    assert_eq!(code, 6, "{said}");
    assert!(said.contains("chmod 600"), "{said}");
    std::fs::set_permissions(&ledger, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&ledger, vec![b'x'; whole.len()]).unwrap();
    let (code, said) = desk.says(&["status"]);
    assert_eq!(code, 6, "{said}");
    assert!(said.contains("from a backup"), "{said}");
}

#[test]
fn a_halt_holds_until_it_is_lifted() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    desk.ok(&["halt"]);
    assert_eq!(error(&desk.ends(3, &TEST_RUN)), "halted");
    assert_eq!(get(&desk.ok(&["status"]), "halted"), &Json::Bool(true));
    desk.ok(&["lift"]);
    desk.ok(&TEST_RUN);
    desk.ok(&["tick"]);
    assert_eq!(
        std::fs::read_dir(desk.folder.join("home/inputs"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn recorded_answers_stand_for_the_model_and_a_person_answers_erases_and_cancels() {
    let desk = Desk::new();
    desk.write("notes.mdt", NOTES);
    desk.write("notes/a.txt", "The number is A-1.");
    desk.write("notes/b.txt", "The number is B-1.");
    std::fs::create_dir(desk.path("results")).unwrap();
    desk.write(
        "answers.json",
        r#"{"format":"mandate/recorded/1.0","answers":[
            {"give":"The number is A-1.","answer":{"no":"A-1"}},
            {"give":"The number is B-1.","answer":"{\"no\":\"C-1\"}"}]}"#,
    );
    desk.ok(&["key", "new", "me"]);
    let test = ["run", "notes.mdt", "--in", "notes=notes"];
    assert_eq!(error(&desk.ends(3, &test)), "no_model");
    let test = [&test[..], &["--answers", "answers.json"]].concat();
    let rests = desk.ends(4, &test);
    assert_eq!(text(&rests, "state"), "waiting", "{}", rests.to_canonical());
    let id = text(&rests, "run");
    let (code, screen) = desk.person(&["decide", id], &["perhaps"]);
    assert_eq!(code, 3, "{screen}");
    let (code, screen) = desk.person(&["decide", id], &["yes", "yes"]);
    assert!(screen.contains("Leave b.txt out?"), "{screen}");
    assert_eq!(code, 0, "{screen}");
    let left = std::fs::read_dir(desk.path("results")).unwrap().count();
    assert_eq!(left, 0, "a test writes nothing");
    desk.ok(&["replay", id]);
    for (code, purpose, wanted) in [
        (2, "privacy", "decision_payload"),
        (3, "receipt", "It holds: "),
    ] {
        let (found, said) = desk.says(&["erase", id, purpose]);
        assert_eq!(found, code, "{said}");
        assert!(said.contains(wanted), "{said}");
    }
    let (code, screen) = desk.person(&["erase", id, "result"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let replayed = desk.ok(&["replay", id]);
    assert_eq!(get(&replayed, "complete"), &Json::Bool(false));

    let other = desk.ends(4, &test);
    let id = text(&other, "run");
    assert_eq!(error(&desk.ends(3, &["erase", id, "result"])), "run_order");
    assert_eq!(text(&desk.ends(5, &["cancel", id]), "state"), "cancelled");
    assert_eq!(error(&desk.ends(3, &["resume", id])), "run_ended");
    assert_eq!(error(&desk.ends(3, &["reconcile", id])), "not_reconcilable");
}

/// The example, bound and approved for live runs.
fn approved(desk: &Desk) -> &'static str {
    let program = "try/match-invoices.mdt";
    desk.ok(&["new", "try"]);
    desk.ok(&["key", "new", "me"]);
    desk.ok(&[
        "bind",
        program,
        "--role",
        "accounting=me",
        "--in",
        "invoices=try/invoices",
        "--in",
        "payments=try/payments.xlsx",
        "--out",
        "results=try/results",
    ]);
    let (code, screen) = desk.person(&["approve", program, "--mode", "live"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    program
}

/// A run of the approved example that waits for its write.
fn supervised(desk: &Desk) -> String {
    let rests = desk.ends(
        4,
        &[
            "run",
            "try/match-invoices.mdt",
            "--mode",
            "supervised",
            "--set",
            "month=2026-07",
        ],
    );
    text(&rests, "run").to_owned()
}

const MONTH: &str = r#"{"file":"match-invoices.mdt","parameters":{"month":"2026-07"}}"#;

/// What the server of the folder `try` answers to one call of a model.
fn model(desk: &Desk, tool: &str, arguments: &str) -> String {
    let start = r#"{"id":1,"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"made-up","version":"1"}}}"#;
    let call = format!(
        r#"{{"id":2,"jsonrpc":"2.0","method":"tools/call","params":{{"arguments":{arguments},"name":"{tool}"}}}}"#
    );
    let mut server = desk
        .command(&["mcp", "try"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    writeln!(input, "{start}\n{call}").unwrap();
    drop(input);
    let said = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
    let answer = said.lines().find(|line| line.contains("\"id\":2,"));
    answer.unwrap().to_owned()
}

#[test]
fn a_model_tests_a_program_but_approves_none() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    let call = |id: u32, tool: &str, arguments: &str| {
        format!(
            r#"{{"id":{id},"jsonrpc":"2.0","method":"tools/call","params":{{"arguments":{arguments},"name":"{tool}"}}}}"#
        )
    };
    let start = r#"{"id":1,"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"made-up","version":"1"}}}"#;
    let month = r#""file":"match-invoices.mdt","parameters":{"month":"2026-07"}"#;
    let samples = r#""samples":{"invoices":"invoices","payments":"payments.xlsx"}"#;
    let lines = [
        start.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        call(2, "test", &format!("{{{month},{samples}}}")),
        call(3, "start", &format!("{{{month}}}")),
        call(4, "approve", "{}"),
        call(5, "status", "{}"),
    ];
    let mut server = desk
        .command(&["mcp", "try"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    writeln!(input, "{}", lines.join("\n")).unwrap();
    drop(input);
    let output = server.wait_with_output().unwrap();
    let said = String::from_utf8(output.stdout).unwrap();
    let answer = |id: u32| {
        let wanted = format!("\"id\":{id},");
        said.lines().find(|line| line.contains(&wanted)).unwrap()
    };
    assert!(answer(2).contains("succeeded"), "{said}");
    assert!(answer(3).contains("not_bound"), "{said}");
    assert!(answer(4).contains("There is no tool"), "{said}");
    assert!(!said.contains("ORN2026"), "a model saw data of a run");
}

const ADAPTER: &str = r#"#!/usr/bin/python3
import json, os, sys, time
def tool(name, needed):
    return {"name": name, "inputSchema": INPUT, "outputSchema": {"type": "object"}}
INPUT = {"type": "object", "properties": {"input": {"type": "string"}, "path": {"type": "string"}}}
open("OUT.started", "w").close()
for line in sys.stdin:
    asked = json.loads(line)
    if "id" not in asked:
        continue
    method = asked["method"]
    if method == "tools/call":
        path = asked["params"]["arguments"]["path"]
        with open("OUT", "w") as out:
            out.write(f"{os.getpid()} {os.environ['TOKEN'] == 'made-up-token'} {len(open(path).read())}")
        time.sleep(600)
    result = {"tools": [tool("read_csv", ["input"])]}
    result.update({"resultType": "complete", "ttlMs": 0, "cacheScope": "private"})
    result["supportedVersions"] = ["2026-07-28"]
    result["capabilities"] = {"tools": {}}
    print(json.dumps({"jsonrpc": "2.0", "id": asked["id"], "result": result}), flush=True)
"#;

#[test]
#[cfg(target_os = "linux")]
fn an_adapter_ends_with_its_worker_and_its_secret_is_never_shown() {
    let desk = Desk::new();
    let out = desk.path("out.txt");
    let adapter = ADAPTER.replace("OUT", &out.to_string_lossy());
    desk.write("adapter.py", &adapter);
    let digest = mandate_lang::canonical::raw_digest(adapter.as_bytes());
    let target = format!(
        r#"{{"bytes":{},"digest":"{}"}}"#,
        adapter.len(),
        digest.as_str()
    );
    let system = format!("linux-{}", std::env::consts::ARCH);
    let input =
        r#"{"type":"object","properties":{"input":{"type":"string"},"path":{"type":"string"}}}"#;
    desk.write(
        "adapter.json",
        format!(
            r#"{{"format":"mandate/adapter/1.0","name":"adapters.csv","version":"2.0.0","targets":{{"{system}":{target}}},"operations":{{"read_csv":{{"effect":"read_only","retry":"read_only","key":null,"reconcile":null,"touches":["input"],"input_schema":{input},"output_schema":{{"type":"object"}},"time_ms":600000,"output_bytes":1000}}}},"destinations":[],"secrets":["TOKEN"],"isolation":"defined"}}"#
        ),
    );
    desk.write(
        "count.mdt",
        "mandate @ 1.0\nmodule office.count @ 1.0\nuse adapters.csv.{read_csv}\nrole owner \"Owner\"\ninput list: File \"List\"\ntype Row = { no: Text }\nworkflow Count() -> Int\n  owner owner\n  caps [fs.read(list)]\n  budget { time: 5m }\n{\n  let r = read_csv(list, as: Row)\n  ignore(r.rejected, \"counted elsewhere\")\n  len(r.rows)\n}\n",
    );
    desk.write("list.csv", "no\r\nA-1\r\n");
    desk.ok(&[
        "adapter",
        "pin",
        "--manifest",
        "adapter.json",
        "--program",
        "adapter.py",
    ]);
    desk.ok(&["adapter", "pin", "count.mdt"]);
    desk.ok(&["key", "new", "me"]);
    let bind = [
        "bind",
        "count.mdt",
        "--role",
        "owner=me",
        "--in",
        "list=list.csv",
    ];
    let missing = desk.ends(2, &bind);
    assert!(text(get(&missing, "error"), "message").contains("adapters.csv.TOKEN"));
    let secret = desk.path("token");
    std::fs::write(&secret, "made-up-token\n").unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
    let place = format!("adapters.csv.TOKEN=file:{}", secret.display());
    let bound = desk.ok(&[&bind[..], &["--secret", &place]].concat());
    let started = desk.path("out.txt.started");
    let refused = desk.ends(3, &["run", "count.mdt", "--mode", "supervised"]);
    assert_eq!(error(&refused), "package_not_approved");
    std::fs::create_dir(desk.path("try")).unwrap();
    std::fs::copy(desk.path("count.mdt"), desk.path("try/count.mdt")).unwrap();
    desk.write("try/list.csv", "no\r\nA-1\r\n");
    let sample = r#"{"file":"count.mdt","samples":{"list":"list.csv"}}"#;
    let said = model(&desk, "test", sample);
    assert!(said.contains("adapter_outside"), "{said}");
    assert!(!started.exists(), "the adapter ran before an approval");
    let rights = |mode| std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(mode));
    rights(0o644).unwrap();
    let (code, said) = desk.says(&["run", "count.mdt", "--mode", "dry_run"]);
    assert_eq!(code, 3, "{said}");
    for part in ["TOKEN", "adapters.csv", "other accounts can read", "chmod"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("made-up-token"));
    rights(0o600).unwrap();
    let verified = desk.ok(&["adapter", "verify", "count.mdt"]);
    let mut worker = desk.start(&["run", "count.mdt", "--mode", "dry_run"]);
    let begun = std::time::Instant::now();
    let said = loop {
        let said = std::fs::read_to_string(&out).unwrap_or_default();
        if said.split(' ').count() == 3 {
            break said;
        }
        assert!(begun.elapsed().as_secs() < 60, "the adapter was not called");
        assert!(worker.try_wait().unwrap().is_none(), "the run ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let (pid, rest) = said.split_once(' ').unwrap();
    assert_eq!(rest, "True 7");
    assert!(common::is_alive(pid));
    worker.kill().unwrap();
    worker.wait().unwrap();
    let begun = std::time::Instant::now();
    while common::is_alive(pid) {
        assert!(
            begun.elapsed().as_secs() < 20,
            "the adapter outlived its worker"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let shown = [bound, verified, desk.ok(&["status"])].map(|json| json.to_canonical());
    assert!(!shown.concat().contains("made-up-token"));
    for name in ["secrets.json", "ledger.db"] {
        let kept = std::fs::read(desk.folder.join("home").join(name)).unwrap();
        assert!(!String::from_utf8_lossy(&kept).contains("made-up-token"));
    }
}
