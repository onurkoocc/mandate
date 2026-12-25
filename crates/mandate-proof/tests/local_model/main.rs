//! The month of the pattern `invoice-payment`, with invoices on paper that a
//! model of this computer reads: the product, an Ollama and no network.
//!
//! The Ollama is made up. `a_real_ollama_does_the_job` asks a real one, whose
//! address and model stand in `MANDATE_OLLAMA` and `MANDATE_OLLAMA_MODEL`.
//!
//! The network is taken away on Linux. Windows has no terminal for these
//! tests, so none of them runs there.
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "a test fails by a panic"
)]

mod desk;
mod ollama;
mod pages;
mod program;

use desk::{Desk, text};
use ollama::Ollama;
use pages::{PAGES, Page, payments};

use mandate_files::tr_checks::{valid_iban, valid_vkn};

const PROGRAM: &str = "p/invoice-payment.mdt";

/// The files of the pattern with the pages, and the program locked and bound
/// to a model.
fn bound(endpoint: &str, model: &str) -> Desk {
    let desk = Desk::new();
    desk.ends(0, &["new", "--pattern", "invoice-payment", "p"]);
    let pattern = std::fs::read_to_string(desk.path(PROGRAM)).unwrap();
    std::fs::write(desk.path(PROGRAM), program::with_paper(&pattern)).unwrap();
    let list = desk.path("p/payments.xlsx");
    std::fs::write(&list, payments(&std::fs::read(&list).unwrap())).unwrap();
    std::fs::create_dir(desk.path("p/papers")).unwrap();
    for page in &PAGES {
        std::fs::write(desk.path(&format!("p/papers/{}.txt", page.no)), page.text()).unwrap();
    }
    desk.settings(r#"{"network":{"limits":{"answer_seconds":3600}}}"#);
    desk.ends(0, &["adapter", "pin", PROGRAM]);
    desk.ends(0, &["check", PROGRAM]);
    desk.ends(0, &["key", "new", "me"]);
    let model = format!("ollama/{model}");
    let of = ["--endpoint", endpoint, "--effort", "none"];
    if desk.knows("qualify") {
        let (code, screen) = desk.person(&[&["qualify", &model], &of[..]].concat(), "yes");
        assert_eq!(code, 0, "{screen}");
    }
    let bind = [
        "bind",
        PROGRAM,
        "--role",
        "accounting=me",
        "--in",
        "invoices=p/invoices",
        "--in",
        "payments=p/payments.xlsx",
        "--in",
        "known=p/known-remarks.csv",
        "--in",
        "papers=p/papers",
        "--out",
        "results=p/results",
        "--model",
        &model,
    ];
    desk.ends(0, &[&bind[..], &of].concat());
    desk
}

/// Each command came to the Ollama and tried nothing else.
fn stayed(desk: &Desk, ollama: &Ollama) {
    if cfg!(target_os = "linux") {
        let here = format!("here 127.0.0.1 {}", ollama.port);
        assert_eq!(desk.connections(), vec![here; ollama.connections()]);
    }
}

#[test]
fn no_number_of_a_page_is_one_of_a_real_company() {
    for page in &PAGES {
        assert!(!valid_vkn(page.vkn()), "{}", page.vkn());
        assert!(!valid_iban(page.iban().unwrap_or_default()));
    }
}

#[test]
fn a_model_here_reads_the_pages_before_anybody_approves() {
    let ollama = Ollama::new(Page::answer);
    let desk = bound(&ollama.endpoint(), "small:1");
    let run = [
        "run",
        PROGRAM,
        "--mode",
        "dry_run",
        "--set",
        "month=2026-07",
    ];
    let waits = desk.ends(4, &run);
    assert_eq!(text(&waits, "state"), "waiting");
    assert_eq!(ollama.pages(), PAGES.map(|page| page.no));
    stayed(&desk, &ollama);
}

mod whole {
    use std::collections::BTreeMap;

    use mandate_files::CellKind;
    use mandate_runtime::Currency;

    use super::*;
    use pages::cells;

    const SHEETS: [&str; 4] = ["Matched", "To ask", "Only invoice", "Only payment"];

    /// What the program wrote about the pages.
    struct Written {
        /// The sheets that each number stands on.
        sheets: BTreeMap<String, Vec<&'static str>>,
        /// The amounts of the matched numbers.
        matched: BTreeMap<String, String>,
        /// The files of the pages that were not read.
        not_read: Vec<String>,
    }

    impl Written {
        fn of(workbook: &[u8]) -> Written {
            let mut sheets: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
            for sheet in SHEETS {
                for no in cells(workbook, sheet, "Invoice no", CellKind::Text) {
                    sheets.entry(no).or_default().push(sheet);
                }
            }
            let lira = CellKind::Money(Currency::parse("TRY").unwrap());
            let due = cells(workbook, "Matched", "To be paid", lira);
            let matched = cells(workbook, "Matched", "Invoice no", CellKind::Text);
            let parties = cells(workbook, "To ask", "Other party", CellKind::Text);
            let not_read = parties.into_iter().filter(|name| name.ends_with(".txt"));
            Written {
                sheets,
                matched: matched.into_iter().zip(due).collect(),
                not_read: not_read.collect(),
            }
        }

        /// A page that came to another end than it should, although nobody is
        /// asked about it.
        fn silent(&self) -> Vec<&'static str> {
            let is_silent = |page: &&Page| {
                let sheets = self.sheets.get(page.no).cloned().unwrap_or_default();
                let is_asked = sheets == ["To ask"] || self.is_not_read(page);
                let is_right = sheets == [page.sheet]
                    && (page.sheet != "Matched" || self.matched[page.no] == page.total());
                !is_right && !(is_asked && sheets.iter().all(|sheet| *sheet == "To ask"))
            };
            PAGES.iter().filter(is_silent).map(|page| page.no).collect()
        }

        fn is_not_read(&self, page: &Page) -> bool {
            self.not_read.contains(&format!("{}.txt", page.no))
        }
    }

    fn person(desk: &Desk, args: &[&str], words: &str, code: i32) -> String {
        let (found, screen) = desk.person(args, words);
        assert_eq!(found, code, "{screen}");
        screen
    }

    /// The whole month: approved, run, answered, written, exported and
    /// verified.
    fn job(desk: &Desk) -> Written {
        let card = person(desk, &["approve", PROGRAM], "yes", 0);
        assert!(card.contains("Ollama on this computer"), "{card}");
        let run = [
            "run",
            PROGRAM,
            "--mode",
            "supervised",
            "--set",
            "month=2026-07",
        ];
        let run = text(&desk.ends(4, &run), "run").to_owned();
        person(desk, &["decide", &run], "ordinary,yes", 4);
        person(desk, &["decide", &run], "yes", 4);
        person(desk, &["decide", &run], "yes", 0);
        assert_eq!(text(&desk.ends(0, &["status", &run]), "state"), "succeeded");
        desk.ends(
            0,
            &[
                "export",
                &run,
                "--out",
                "run.ndjson",
                "--trust",
                "trust.json",
            ],
        );
        let trust = std::fs::read(desk.path("trust.json")).unwrap();
        let trust = verify_journal::read(&trust).unwrap();
        let export = std::fs::read(desk.path("run.ndjson")).unwrap();
        let report = verify_journal::verify(&export, &trust);
        assert_eq!(verify_journal::exit_code(&report), 0, "{report}");
        let workbook = desk.path("p/results/invoice-payment-2026-07.xlsx");
        Written::of(&std::fs::read(workbook).unwrap())
    }

    #[test]
    fn a_month_with_pages_is_done_with_a_model_here_and_no_network() {
        let ollama = Ollama::new(Page::answer);
        let desk = bound(&ollama.endpoint(), "small:1");
        let written = job(&desk);
        assert_eq!(written.silent(), [""; 0]);
        assert_eq!(written.not_read, [""; 0]);
        assert_eq!(written.sheets["ORN2026000000001"], ["Matched"]);
        assert_eq!(ollama.pages(), PAGES.map(|page| page.no));
        stayed(&desk, &ollama);
    }

    #[test]
    fn a_page_that_the_model_reads_wrongly_is_asked_about() {
        let ollama = Ollama::new(|page| match page.no {
            "KGT2026000000011" => page.answer().replace("1500.6", "150.6"),
            "KGT2026000000012" => page.answer().replace("57600", "0"),
            "KGT2026000000016" => page.answer().replace("9999936316", "9999936361"),
            _ => page.answer(),
        });
        let written = job(&bound(&ollama.endpoint(), "small:1"));
        assert_eq!(written.silent(), [""; 0]);
        let wrong = [11, 12, 16].map(|n| format!("KGT20260000000{n}.txt"));
        assert_eq!(written.not_read, wrong);
    }

    #[test]
    #[ignore = "needs a real Ollama"]
    fn a_real_ollama_does_the_job() {
        let of = |name| std::env::var(name).unwrap();
        let desk = bound(&of("MANDATE_OLLAMA"), &of("MANDATE_OLLAMA_MODEL"));
        let begun = std::time::Instant::now();
        let written = job(&desk);
        println!("{} seconds", begun.elapsed().as_secs());
        for page in &PAGES {
            let sheets = written.sheets.get(page.no);
            let is_read = !written.is_not_read(page);
            println!(
                "{}: belongs on {:?}, stands on {sheets:?}, read {is_read}",
                page.no, page.sheet
            );
        }
        println!("connections: {:?}", desk.connections());
        assert!(
            desk.connections()
                .iter()
                .all(|one| one.starts_with("here "))
        );
        assert_eq!(written.silent(), [""; 0]);
    }
}

#[cfg(target_os = "linux")]
mod guard {
    use std::path::Path;

    use super::*;
    use desk::guarded;

    /// An address that is kept for examples and belongs to nobody.
    const AWAY: &str = "192.0.2.1";

    #[test]
    fn the_guard_lets_nothing_out() {
        let folder = std::env::temp_dir().join(format!("mandate-guard-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let ollama = Ollama::new(Page::answer);
        let tries = format!(
            "import socket\ndef go(f):\n  try: f(); print('went')\n  except PermissionError: print('refused')\n  except OSError as e: print('no name')\ndef to(host, port, family=socket.AF_INET): socket.socket(family).connect((host, port))\ngo(lambda: to('127.0.0.1', {}))\ngo(lambda: to('{AWAY}', 80))\ngo(lambda: to('::ffff:{AWAY}', 80, socket.AF_INET6))\ngo(lambda: socket.socket(type=socket.SOCK_DGRAM))\ngo(lambda: to('name.example', 80))",
            ollama.port
        );
        let log = folder.join("log");
        let output = guarded(&log, Path::new("python3"))
            .args(["-c", &tries])
            .output();
        let output = output.unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            said.lines().collect::<Vec<_>>(),
            ["went", "refused", "refused", "refused", "no name"],
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let told = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let first = format!(
            "here 127.0.0.1 {}\naway {AWAY} 80\naway {AWAY} 80\ndatagram\n",
            ollama.port
        );
        assert!(told.starts_with(&first), "{told}");
    }
}
