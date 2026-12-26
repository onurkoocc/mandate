//! The key store of the system with the real program: the ledger that is
//! sealed under a key in it, and the secrets that a person puts there.
//!
//! The ignored tests need a real key store: they run on Windows, and on Linux
//! through `tests/key-store.sh`, a step of the job `test`.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{Desk, TEST_RUN, error, get, text};
use mandate_runtime::Json;

fn message(json: &Json) -> &str {
    text(get(json, "error"), "message")
}

/// The files of the data folder that hold a word as it is.
fn holding(desk: &Desk, word: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(desk.folder.join("home")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            if bytes
                .windows(word.len())
                .any(|part| part == word.as_bytes())
            {
                found.push(path.to_string_lossy().into_owned());
            }
        }
    }
    found
}

#[test]
#[cfg(target_os = "linux")]
fn without_a_key_store_only_a_word_of_the_person_makes_a_plain_ledger() {
    let desk = Desk::bare();
    for _ in 0..2 {
        let refused = desk.ends(6, &["status"]);
        assert_eq!(error(&refused), "vault_unavailable");
        assert!(message(&refused).contains("ledger new --plain"));
    }
    assert!(!desk.folder.join("home/ledger.key").exists());
    desk.ends(2, &["ledger"]);
    desk.ends(2, &["ledger", "remove"]);
    desk.ends(2, &["ledger", "new", "--plain=yes"]);
    let made = desk.ok(&["ledger", "new", "--plain"]);
    assert_eq!(get(&made, "encrypted"), &Json::Bool(false));
    desk.ok(&["status"]);
    let again = desk.ends(3, &["ledger", "new", "--plain"]);
    assert_eq!(error(&again), "ledger_exists");
}

#[test]
fn a_secret_is_typed_by_a_person_and_is_no_argument() {
    let desk = Desk::bare();
    let refused = desk.ends(3, &["secret", "set", "erp"]);
    assert_eq!(error(&refused), "no_terminal");
    let (code, said) = desk.says(&["secret", "set", "erp", "made-up-word"]);
    assert_eq!(code, 2, "{said}");
    assert!(!said.contains("made-up-word"), "{said}");
    let (code, said) = desk.says(&["secret", "set", "erp=made-up-word"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("[vault_name]"), "{said}");
    assert!(!said.contains("made-up-word"), "{said}");
}

#[test]
#[cfg(target_os = "linux")]
fn a_typed_secret_is_not_shown_and_a_missing_key_store_is_named() {
    let desk = Desk::bare();
    let set = ["secret", "set", "erp"];
    for (typed, code, reason) in [
        ("made-up-word", 6, "[vault_unavailable]"),
        ("\u{3}", 3, "[left]"),
        ("", 3, "[vault_value]"),
        ("made-up-word\u{1b}[A", 3, "[secret_form]"),
    ] {
        let (found, screen) = desk.person(&set, &[typed]);
        assert_eq!(found, code, "{typed:?}: {screen}");
        assert!(screen.contains(reason), "{typed:?}: {screen}");
        assert!(!screen.contains("made-up-word"), "{screen}");
        assert!(!screen.contains("--plain"), "{screen}");
    }
}

#[test]
fn a_secret_has_a_place_in_the_key_store_by_a_name_that_it_can_hold() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    desk.ok(&["key", "new", "me"]);
    let help = desk.says(&["help"]).1;
    assert!(help.contains("secret set NAME") && help.contains("vault:NAME"));
    let secret = "adapters.csv.TOKEN=vault:erp";
    let program = "try/match-invoices.mdt";
    let bind = [
        "bind",
        program,
        "--role",
        "accounting=me",
        "--secret",
        secret,
    ];
    let refused = desk.ends(2, &bind);
    assert!(message(&refused).contains("No adapter of the program asks"));
}

#[test]
fn a_wrong_network_setting_is_said_without_the_password_in_it() {
    let desk = Desk::new();
    let settings = desk.folder.join("home/settings.json");
    let set = |text: &str| std::fs::write(&settings, text).unwrap();
    set(r#"{"network":{"proxy":"http://me:made-up-word@proxy.example:1"}}"#);
    let (code, said) = desk.says(&["status"]);
    assert_eq!(code, 6, "{said}");
    assert!(
        said.contains("proxy") && said.contains("[settings]"),
        "{said}"
    );
    assert!(!said.contains("made-up-word"), "{said}");
    set(r#"{"network":{"proxy":"script","private_hosts":["models.example"]}}"#);
    desk.ok(&["status"]);
}

#[test]
#[cfg_attr(not(windows), ignore = "needs a key store that is unlocked")]
fn with_a_key_store_the_ledger_is_sealed_and_a_lost_key_loses_no_event() {
    let desk = Desk::with_keys();
    let (code, said) = desk.says(&["status"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("no copy"), "{said}");
    desk.ok(&["new", "try"]);
    let done = desk.ok(&TEST_RUN);
    assert_eq!(text(&done, "state"), "succeeded", "{}", done.to_canonical());
    let run = text(&done, "run");
    assert_eq!(holding(&desk, "ORN2026"), Vec::<String>::new());
    desk.ok(&["export", run, "--out", "a.ndjson", "--trust", "trust.json"]);
    let verified = |file: &str| {
        let export = std::fs::read(desk.path(file)).unwrap();
        let trust = std::fs::read(desk.path("trust.json")).unwrap();
        let trust = verify_journal::read(&trust).unwrap();
        let report = verify_journal::verify(&export, &trust);
        assert_eq!(verify_journal::exit_code(&report), 0, "{report}");
        String::from_utf8(export).unwrap()
    };
    assert!(verified("a.ndjson").contains("ORN2026"));
    desk.ok(&["replay", run]);

    let vault = mandate_vault::system(std::env::var_os).unwrap();
    let entry = desk.ledger_entry().unwrap();
    assert!(vault.delete(&entry).unwrap(), "the key of the ledger");
    assert_eq!(
        text(&desk.ok(&["status", run]), "state"),
        "succeeded",
        "the events are there"
    );
    assert!(desk.says(&["status"]).1.contains("payload_key_lost"));
    assert_eq!(error(&desk.ends(6, &TEST_RUN)), "payload_key_lost");
    assert_eq!(error(&desk.ends(6, &["replay", run])), "payload_key_lost");
    let trust = std::fs::read(desk.path("trust.json")).unwrap();
    std::fs::remove_file(desk.path("trust.json")).unwrap();
    let export = ["export", run, "--out", "b.ndjson", "--trust", "trust.json"];
    let told = desk.ok(&export);
    assert_eq!(std::fs::read(desk.path("trust.json")).unwrap(), trust);
    assert_eq!(get(&told, "withheld"), &Json::Bool(true));
    let export = verified("b.ndjson");
    assert!(!export.contains("ORN2026") && export.contains("\"withheld\""));
    assert!(!export.contains("\"erased\""));
}

#[test]
#[cfg_attr(not(windows), ignore = "needs a key store that is unlocked")]
fn with_a_key_store_a_typed_secret_is_kept_there_alone() {
    let desk = Desk::with_keys();
    let name = format!("test-{}", std::process::id());
    let entry = format!("mandate/secret/{name}");
    let vault = mandate_vault::system(std::env::var_os).unwrap();
    for value in ["made-up-word", "başka-söz"] {
        let (code, screen) = desk.person(&["secret", "set", &name], &[value]);
        assert_eq!(code, 0, "{screen}");
        assert!(!screen.contains(value), "{screen}");
        for entry in ["ADAPTER.NAME", "model.PROVIDER"] {
            let place = format!("--secret {entry}=vault:{name}");
            assert!(screen.contains(&place), "{screen}");
        }
        let kept = vault.get(&entry).unwrap().unwrap();
        assert_eq!(kept.expose(), value.as_bytes());
        assert_eq!(holding(&desk, value), Vec::<String>::new());
    }
    vault.delete(&entry).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs a key store that is unlocked"]
fn with_a_key_store_that_is_away_or_lost_its_key_runs_are_seen_and_stopped() {
    for is_lost in [false, true] {
        let mut desk = Desk::with_keys();
        common::notes(&desk);
        desk.ok(&["adapter", "pin", "notes.mdt"]);
        let test = ["run", "notes.mdt", "--mode", "test"];
        let more = ["--in", "notes=notes", "--answers", "answers.json"];
        let test = [&test[..], &more].concat();
        let waits = desk.ends(4, &test);
        let run = text(&waits, "run");
        if is_lost {
            let vault = mandate_vault::system(std::env::var_os).unwrap();
            assert!(vault.delete(&desk.ledger_entry().unwrap()).unwrap());
        } else {
            let away = "unix:path=/made-up/bus".to_owned();
            desk.env.push(("DBUS_SESSION_BUS_ADDRESS".to_owned(), away));
            assert_eq!(error(&desk.ends(6, &test)), "vault_unavailable");
        }
        assert_eq!(text(&desk.ok(&["status", run]), "state"), "waiting");
        assert!(desk.says(&["waits"]).1.contains(run));
        desk.ok(&["halt"]);
        assert!(desk.says(&["status"]).1.contains("halted"));
        let (_, said) = desk.says(&["cancel", run]);
        assert!(said.contains("asked to stop"), "{said}");
        assert_eq!(
            error(&desk.ends(3, &["cancel", "run_made_up"])),
            "unknown_run"
        );
        if !is_lost {
            desk.env.pop();
            desk.ok(&["lift"]);
            desk.json(&["cancel", run]);
            assert_eq!(text(&desk.ok(&["status", run]), "state"), "cancelled");
        }
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs a key store that is locked, and nobody to unlock it"]
fn with_a_locked_key_store_no_ledger_is_made() {
    let desk = Desk::with_keys();
    assert_eq!(error(&desk.ends(6, &["status"])), "vault_locked");
    assert!(!desk.folder.join("home/ledger.key").exists());
}
