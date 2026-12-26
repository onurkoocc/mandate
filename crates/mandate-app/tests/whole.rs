//! The whole way of a program on one computer: written, checked, bound,
//! approved by a person at a terminal, run, killed, resumed, exported and
//! verified. The network is off and no model is asked.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::time::{Duration, Instant};

use common::{Desk, get, invoice, list, payments, text};
use mandate_files::{CellKind, Column, Limits, Others, read_sheet};
use mandate_runtime::Json;

const PROGRAM: &str = include_str!("../src/example/match-invoices.mdt");
const INVOICES: usize = 1500;

fn number(n: usize) -> String {
    format!("ORN2026{n:09}")
}

/// Invoices of 120 TRY each. The second is paid with another amount, the
/// third not at all, and one payment has no invoice.
fn prepared(desk: &Desk) {
    let mut paid = Vec::new();
    for n in 1..=INVOICES {
        let xml = invoice(&number(n), "100.00", "20.00", "120.00");
        desk.write(&format!("invoices/{}.xml", number(n)), xml);
        match n {
            2 => paid.push((number(n), "119.00")),
            3 => {}
            _ => paid.push((number(n), "120.00")),
        }
    }
    paid.push(("ORN2026999999999".to_owned(), "45.00"));
    desk.write("payments.xlsx", payments(&paid));
    desk.write("match.mdt", PROGRAM);
    std::fs::create_dir(desk.path("results")).unwrap();
}

fn rows(desk: &Desk, file: &str, sheet: &str, label: &str) -> usize {
    let bytes = std::fs::read(desk.path(file)).unwrap();
    let column = Column {
        field: "c0".to_owned(),
        label: label.to_owned(),
        others: Others::default(),
        kind: CellKind::Text,
        optional: false,
    };
    let read = read_sheet(
        &bytes,
        "made",
        file,
        Some(sheet),
        &[column],
        &Limits::default(),
    );
    let read = read.unwrap();
    assert!(read.lines().iter().all(|line| line.row.is_ok()));
    read.lines().len()
}

#[test]
#[cfg(target_os = "linux")]
fn a_command_of_these_tests_that_tries_a_connection_is_ended_at_once() {
    use std::os::unix::process::ExitStatusExt as _;
    let tried = |family: &str| {
        let script = format!(
            "import socket\ntry: socket.socket(socket.{family})\nexcept OSError: print('ignored')"
        );
        let output = common::offline("python3").args(["-c", &script]).output();
        let output = output.unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        (output.status.signal(), said)
    };
    for family in ["AF_INET", "AF_INET6"] {
        assert_eq!(tried(family), (Some(common::TRIED), String::new()));
    }
    assert_eq!(tried("AF_UNIX"), (None, "ignored\n".to_owned()));
}

#[test]
fn a_program_goes_from_a_file_to_a_verified_export_through_a_kill() {
    let desk = Desk::new();
    prepared(&desk);
    desk.ok(&["status"]);
    desk.ok(&["check", "match.mdt"]);
    let asks_more = r#"{"assurance":{"retest":"stop","sample_rows":3,"supervised_runs":1}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), asks_more).unwrap();
    desk.ok(&["key", "new", "ayse"]);
    desk.ok(&["adapter", "pin", "match.mdt"]);
    desk.ok(&["adapter", "verify", "match.mdt"]);
    desk.ok(&[
        "bind",
        "match.mdt",
        "--role",
        "accounting=ayse",
        "--in",
        "invoices=invoices",
        "--in",
        "payments=payments.xlsx",
        "--out",
        "results=results",
    ]);
    let run = [
        "run",
        "match.mdt",
        "--mode",
        "supervised",
        "--set",
        "month=2026-07",
    ];
    let refused = desk.ends(3, &run);
    assert_eq!(
        text(get(&refused, "error"), "reason"),
        "package_not_approved"
    );
    let refused = desk.ends(3, &["approve", "match.mdt"]);
    assert_eq!(text(get(&refused, "error"), "reason"), "no_terminal");

    let card = desk.ok(&["card", "match.mdt"]);
    assert!(text(&card, "card").contains("Protection of your key: software."));
    let (code, screen) = desk.person(&["approve", "match.mdt"], &["nothing"]);
    assert_eq!(code, 3, "{screen}");
    desk.ends(3, &run);
    let (code, screen) = desk.person(&["approve", "match.mdt"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    for line in text(&card, "card").lines() {
        assert!(screen.contains(line), "the screen lacks {line:?}");
    }

    let mut worker = desk.start(&run);
    let begun = Instant::now();
    let id = loop {
        let runs = desk.ok(&["status"]);
        match list(&runs, "runs").last() {
            Some(run) if text(run, "state") != "accepted" => {
                assert_eq!(
                    text(run, "state"),
                    "running",
                    "the run ended before the kill"
                );
                break text(run, "run").to_owned();
            }
            _ => {}
        }
        assert!(begun.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(5));
    };
    worker.kill().unwrap();
    worker.wait().unwrap();
    assert_eq!(text(&desk.ok(&["status", &id]), "state"), "running");
    assert_eq!(std::fs::read_dir(desk.path("results")).unwrap().count(), 0);

    std::fs::remove_file(desk.path("payments.xlsx")).unwrap();
    let rests = desk.ends(4, &["resume", &id]);
    assert_eq!(text(&rests, "state"), "waiting");
    let mut asked = 0;
    while !list(&desk.ok(&["waits"]), "waits").is_empty() {
        asked += 1;
        assert!(asked < 4);
        let (code, screen) = desk.person(&["decide", &id], &["yes"]);
        assert!(code == 0 || code == 4, "{code} {screen}");
    }
    let done = desk.ok(&["status", &id]);
    assert_eq!(text(&done, "state"), "succeeded", "{}", done.to_canonical());
    let file = "results/invoices-2026-07.xlsx";
    assert_eq!(rows(&desk, file, "Paid", "Invoice no"), INVOICES - 2);
    assert_eq!(rows(&desk, file, "Differs", "Invoice no"), 1);
    assert_eq!(rows(&desk, file, "Not paid", "Invoice no"), 1);
    assert_eq!(rows(&desk, file, "No invoice", "Invoice no"), 1);

    assert_eq!(
        get(&desk.ok(&["replay", &id]), "complete"),
        &Json::Bool(true)
    );
    desk.ok(&[
        "export",
        &id,
        "--out",
        "run.ndjson",
        "--trust",
        "trust.json",
    ]);
    let export = std::fs::read(desk.path("run.ndjson")).unwrap();
    let trust = std::fs::read(desk.path("trust.json")).unwrap();
    let trust = verify_journal::read(&trust).unwrap();
    let report = verify_journal::verify(&export, &trust);
    assert_eq!(verify_journal::exit_code(&report), 0, "{report}");
    let export = String::from_utf8(export).unwrap();
    assert!(export.contains("\"worker_gone\""), "nobody took over");
    for asks in ["\"infer\"", "map_started", "tariff_recorded"] {
        assert!(!export.contains(asks), "a model was asked: {asks}");
    }
    let changed = export.replacen("ORN2026000000001", "ORN2026000000007", 1);
    let report = verify_journal::verify(changed.as_bytes(), &trust);
    assert_eq!(verify_journal::exit_code(&report), 1);
}
