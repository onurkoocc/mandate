//! The exam of a model at a terminal, and that no model without one is bound
//! or asked. Every service is a made-up one of this computer.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use common::service::{DIGEST, Service, exam, number};
use common::{Desk, error, examined, get, model_at, notes, text};
use mandate_runtime::Json;

const MODES: [&str; 4] = ["test", "dry_run", "supervised", "live"];
const GOOD: u8 = 0;
const WRONG: u8 = 1;
const NO_KEY: u8 = 2;

fn desk() -> Desk {
    let mut desk = Desk::online();
    notes(&desk);
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    desk.ok(&["key", "new", "me"]);
    desk.env
        .push(("MADE_UP_KEY".to_owned(), "made-up-word".to_owned()));
    desk
}

/// An Ollama that sits the exam in one of these ways, and its address.
fn ollama() -> (Service, String, Arc<AtomicU8>) {
    let way = Arc::new(AtomicU8::new(GOOD));
    let now = Arc::clone(&way);
    let service = Service::ollama("", move |asked| {
        let Some((status, body)) = exam(asked) else {
            return number(asked);
        };
        match now.load(Ordering::SeqCst) {
            GOOD => (status, body),
            WRONG => (status, body.replace("DN-2041", "DN-2014")),
            _ => ("401 Unauthorized".to_owned(), "{}".to_owned()),
        }
    });
    let at = format!("http://127.0.0.1:{}/v1", service.port);
    (service, at, way)
}

fn bind<'a>(at: &'a str, model: &'a str) -> Vec<&'a str> {
    vec![
        "bind",
        "notes.mdt",
        "--role",
        "owner=me",
        "--in",
        "notes=notes",
        "--out",
        "results=results",
        "--model",
        model,
        "--endpoint",
        at,
    ]
}

fn message(json: &Json) -> &str {
    text(get(json, "error"), "message")
}

#[test]
fn a_model_is_bound_only_after_it_passed_its_exam_in_front_of_a_person() {
    let desk = desk();
    let (ollama, at, _) = ollama();
    let with = bind(&at, "ollama/small:1");
    let refused = desk.ends(3, &with);
    assert_eq!(error(&refused), "model_not_qualified");
    let next = format!("mandate qualify ollama/small:1 --endpoint {at}");
    assert!(message(&refused).contains(&next), "{}", message(&refused));

    let qualify = ["qualify", "ollama/small:1", "--endpoint", &at];
    assert_eq!(error(&desk.ends(3, &qualify)), "no_terminal");
    assert_eq!(ollama.questions(), 0);
    let (code, screen) = desk.person(&qualify, &["yes"]);
    assert_eq!(code, 0, "{screen}");
    for part in ["72", "432", at.as_str(), "made-up", "passed"] {
        assert!(screen.contains(part), "{part}: {screen}");
    }
    assert_eq!(ollama.questions(), 72);
    desk.ok(&with);
    let done = desk.ok(&["run", "notes.mdt"]);
    assert_eq!(text(&done, "state"), "succeeded");
    assert_eq!(ollama.questions(), 74);
}

#[test]
fn a_person_who_does_not_agree_sends_nothing() {
    let desk = desk();
    let (ollama, at, _) = ollama();
    let qualify = ["qualify", "ollama/small:1", "--endpoint", &at];
    let (code, _) = desk.person(&qualify, &["no"]);
    assert_eq!(code, 3);
    assert_eq!(ollama.questions(), 0);
}

#[test]
fn a_model_that_fails_is_refused_by_the_name_of_its_fault_and_the_failures_are_counted() {
    let desk = desk();
    let (_ollama, at, way) = ollama();
    let with = bind(&at, "ollama/small:1");
    let qualify = ["qualify", "ollama/small:1", "--endpoint", &at];
    way.store(WRONG, Ordering::SeqCst);
    let (code, screen) = desk.person(&qualify, &["yes"]);
    assert_eq!(code, 5, "{screen}");
    assert!(screen.contains("words_and_counts"), "{screen}");
    assert!(screen.contains("delivery note"), "{screen}");
    let refused = desk.ends(3, &with);
    assert_eq!(error(&refused), "model_not_qualified");
    assert!(message(&refused).contains("words_and_counts"));

    way.store(NO_KEY, Ordering::SeqCst);
    let (code, screen) = desk.person(&qualify, &["yes"]);
    assert_eq!(code, 5, "{screen}");
    assert!(screen.contains("model_key"), "{screen}");
    assert!(screen.contains("came to no result"), "{screen}");
    assert_eq!(error(&desk.ends(3, &with)), "model_not_qualified");

    way.store(GOOD, Ordering::SeqCst);
    let (code, screen) = desk.person(&qualify, &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let counted = "failed 1 exam before this one, and 1 ended without a result";
    assert!(screen.contains(counted), "{screen}");
    let (code, said) = desk.says(&with);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains(counted), "{said}");
    let (_, said) = desk.says(&["card", "notes.mdt"]);
    assert!(said.contains(counted), "{said}");
    let (_, said) = desk.says(&["run", "notes.mdt"]);
    assert!(said.contains(counted), "{said}");
}

#[test]
fn a_bound_model_whose_exam_no_longer_counts_is_asked_in_no_mode() {
    let desk = desk();
    let (ollama, at, _) = ollama();
    let model = model_at("ollama", "small:1", &at, Some(DIGEST));
    examined(&desk, &model, None);
    desk.ok(&bind(&at, "ollama/small:1"));
    let (code, screen) = desk.person(&["approve", "notes.mdt", "--mode", "live"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    examined(&desk, &model, Some("blanks"));
    for mode in MODES {
        let refused = desk.ends(3, &["run", "notes.mdt", "--mode", mode]);
        assert_eq!(error(&refused), "model_not_qualified", "{mode}");
        assert!(message(&refused).contains("blanks"), "{mode}");
    }
    assert_eq!(ollama.questions(), 0);
    assert_eq!(common::list(&desk.ok(&["status"]), "runs").len(), 0);
}

#[test]
fn a_service_outside_needs_a_limit_and_an_exam_without_an_end_is_no_result() {
    let desk = desk();
    let proxy = Service::proxy();
    let settings = format!(
        r#"{{"network":{{"proxy":"http://127.0.0.1:{}"}}}}"#,
        proxy.port
    );
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    let mut qualify = vec![
        "qualify",
        "anthropic/claude-haiku-5-5",
        "--secret",
        "model.anthropic=env:MADE_UP_KEY",
    ];
    let refused = desk.ends(2, &qualify);
    assert!(message(&refused).contains("--limit"), "{refused:?}");
    assert!(message(&refused).contains("USD"), "{refused:?}");
    qualify.extend(["--limit", "0.01 USD"]);
    let refused = desk.ends(2, &qualify);
    assert!(message(&refused).contains("at most"), "{refused:?}");
    *qualify.last_mut().unwrap() = "20.00 USD";
    let (code, screen) = desk.person(&qualify, &["yes"]);
    assert_eq!(code, 5, "{screen}");
    for part in ["Anthropic", "US", "20 USD", "proxy_refused"] {
        assert!(screen.contains(part), "{part}: {screen}");
    }
    assert!(!proxy.lines().is_empty());
}

#[test]
fn the_revision_that_was_examined_is_the_one_that_is_bound() {
    let desk = desk();
    let settings = r#"{"model_classes":{"anthropic":"confidential"}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    let at = "https://api.anthropic.com/v1";
    let name = "claude-haiku-5-5";
    let mut with = bind(at, "anthropic/claude-haiku-5-5");
    with.extend(["--secret", "model.anthropic=env:MADE_UP_KEY"]);
    let model = model_at("anthropic", name, at, Some("made-up-revision"));
    examined(&desk, &model, None);
    let (code, screen) = desk.person(&with, &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let (_, card) = desk.says(&["card", "notes.mdt"]);
    assert!(card.contains("Exactly made-up-revision."), "{card}");
}
