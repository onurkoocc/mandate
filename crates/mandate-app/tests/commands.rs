//! The commands around a run that need no person, on every system.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::io::Write as _;
use std::process::Stdio;

use common::{Desk, TEST_RUN, error, get, list, notes, text};
use mandate_files::{CellKind, Column, Language, Others, Sheet, write_workbook};
use mandate_runtime::Json;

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
            others: Others::default(),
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
fn a_damaged_ledger_is_said_with_what_to_do() {
    let desk = Desk::new();
    desk.ok(&["status"]);
    let ledger = desk.folder.join("home/ledger.db");
    let length = std::fs::read(&ledger).unwrap().len();
    std::fs::write(&ledger, vec![b'x'; length]).unwrap();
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

#[test]
fn recorded_answers_stand_for_the_model_and_a_waiting_run_can_be_cancelled() {
    let desk = Desk::new();
    notes(&desk);
    let test = ["run", "notes.mdt", "--in", "notes=notes"];
    assert_eq!(error(&desk.ends(3, &test)), "no_model");
    let test = [&test[..], &["--answers", "answers.json"]].concat();
    let rests = desk.ends(4, &test);
    assert_eq!(text(&rests, "state"), "waiting", "{}", rests.to_canonical());
    let id = text(&rests, "run");
    assert_eq!(error(&desk.ends(3, &["erase", id, "result"])), "run_order");
    assert_eq!(text(&desk.ends(5, &["cancel", id]), "state"), "cancelled");
    assert_eq!(error(&desk.ends(3, &["resume", id])), "run_ended");
    assert_eq!(error(&desk.ends(3, &["reconcile", id])), "not_reconcilable");
}

#[test]
fn without_a_person_at_a_terminal_nothing_is_approved_or_written() {
    let desk = Desk::new();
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
    let approve = desk.ends(3, &["approve", program]);
    assert_eq!(error(&approve), "no_terminal");
    for mode in ["supervised", "live"] {
        let run = ["run", program, "--mode", mode, "--set", "month=2026-07"];
        assert_eq!(error(&desk.ends(3, &run)), "package_not_approved", "{mode}");
    }
    let results = desk.path("try/results");
    assert_eq!(std::fs::read_dir(results).unwrap().count(), 0);
}
