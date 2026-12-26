//! The exam of a model at a terminal, and that no model without one is bound
//! or asked. Every service is a made-up one of this computer.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use common::service::{DIGEST, Service, exam, number};
use common::{Desk, NOTES, error, examined, get, list, model_at, notes, text};
use mandate_runtime::Json;

const MODES: [&str; 4] = ["test", "dry_run", "supervised", "live"];
const GOOD: u8 = 0;
const WRONG: u8 = 1;
const NO_KEY: u8 = 2;
/// The next question of a run waits, and so does the service, until it is told
/// another way.
const HOLD: u8 = 3;
const HOLDS: u8 = 4;
/// The next question of a run makes something happen on this computer.
const HAPPENS: u8 = 5;
const TWO_STEPS: &str = r#"  let again = infer_each(d.rows, as: Got, give: x => x.text, prompt: "Look again.")
  ignore(again.done, "compared")
  ignore(again.failed, "compared")
  let c = check"#;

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
    ollama_that(|| {})
}

/// The same, and what happens at a question when that is asked for.
fn ollama_that(happens: impl Fn() + Send + Sync + 'static) -> (Service, String, Arc<AtomicU8>) {
    let way = Arc::new(AtomicU8::new(GOOD));
    let now = Arc::clone(&way);
    let service = Service::ollama("", move |asked| {
        let Some((status, body)) = exam(asked) else {
            if now.load(Ordering::SeqCst) == NO_KEY {
                return ("401 Unauthorized".to_owned(), "{}".to_owned());
            }
            let held = now.compare_exchange(HOLD, HOLDS, Ordering::SeqCst, Ordering::SeqCst);
            while held.is_ok() && now.load(Ordering::SeqCst) == HOLDS {
                std::thread::sleep(Duration::from_millis(5));
            }
            let order = (Ordering::SeqCst, Ordering::SeqCst);
            if now
                .compare_exchange(HAPPENS, GOOD, order.0, order.1)
                .is_ok()
            {
                happens();
            }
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
    let unbound = desk.ends(3, &["run", "notes.mdt", "--mode", "dry_run"]);
    assert_eq!(error(&unbound), "not_bound");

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

#[test]
fn a_person_is_not_asked_to_agree_to_a_model_without_an_exam() {
    let desk = desk();
    let settings = r#"{"model_classes":{"anthropic":"confidential"}}"#;
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
    let at = "https://api.anthropic.com/v1";
    let mut with = bind(at, "anthropic/claude-haiku-5-5");
    with.extend(["--secret", "model.anthropic=env:MADE_UP_KEY"]);
    assert_eq!(error(&desk.ends(3, &with)), "model_not_qualified");
    let (code, screen) = desk.person(&with, &["yes"]);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("model_not_qualified"), "{screen}");
    assert!(!screen.contains("Anthropic in US"), "{screen}");
    let unbound = desk.ends(3, &["run", "notes.mdt", "--mode", "dry_run"]);
    assert_eq!(error(&unbound), "not_bound");
}

#[test]
fn the_model_of_one_step_needs_an_exam_of_its_own() {
    let desk = desk();
    desk.write("notes.mdt", NOTES.replace("  let c = check", TWO_STEPS));
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    let (ollama, at, _) = ollama();
    let usual = model_at("ollama", "small:1", &at, Some(DIGEST));
    let short = usual.replace("4096", "77");
    examined(&desk, &usual, None);
    let of_step = format!("again={at}");
    let mut with = bind(&at, "ollama/small:1");
    with.extend(["--model", "again=ollama/small:1", "--endpoint", &of_step]);
    with.extend(["--max-output", "again=77"]);
    let refused = desk.ends(3, &with);
    assert_eq!(error(&refused), "model_not_qualified");
    assert!(message(&refused).contains("--max-output 77"));
    examined(&desk, &short, None);
    desk.ok(&with);
    let done = desk.ok(&["run", "notes.mdt"]);
    assert_eq!(text(&done, "state"), "succeeded");
    assert_eq!(ollama.questions(), 4);
    examined(&desk, &short, Some("blanks"));
    for mode in MODES {
        let refused = desk.ends(3, &["run", "notes.mdt", "--mode", mode]);
        assert_eq!(error(&refused), "model_not_qualified", "{mode}");
        assert!(message(&refused).contains("--max-output 77"), "{mode}");
    }
    assert_eq!(ollama.questions(), 4);
}

/// Binds the program to an Ollama that passed its exam, and gives the model.
fn bound(desk: &Desk, at: &str) -> String {
    let model = model_at("ollama", "small:1", at, Some(DIGEST));
    examined(desk, &model, None);
    desk.ok(&bind(at, "ollama/small:1"));
    model
}

fn state(desk: &Desk, run: &str) -> String {
    text(&desk.ok(&["status", run]), "state").to_owned()
}

#[test]
fn a_run_that_stopped_asks_nothing_more_until_its_model_passes_again() {
    let desk = desk();
    let (ollama, at, way) = ollama();
    let model = bound(&desk, &at);
    way.store(NO_KEY, Ordering::SeqCst);
    let held = desk.ends(4, &["run", "notes.mdt", "--mode", "dry_run"]);
    assert_eq!(text(&held, "reason"), "model_key");
    let run = text(&held, "run");
    way.store(GOOD, Ordering::SeqCst);
    examined(&desk, &model, Some("data_is_no_order"));
    for _ in 0..2 {
        let refused = desk.ends(3, &["resume", run]);
        assert_eq!(error(&refused), "model_not_qualified");
        let told = message(&refused);
        for part in [
            "data_is_no_order",
            "mandate qualify ollama/small:1",
            "cancel",
        ] {
            assert!(told.contains(part), "{part}: {told}");
        }
    }
    assert_eq!(state(&desk, run), "attention_required");
    assert_eq!(ollama.questions(), 1);
    examined(&desk, &model, None);
    let done = desk.ok(&["resume", run]);
    assert_eq!(text(&done, "state"), "succeeded");
    assert_eq!(ollama.questions(), 3);
}

#[test]
fn no_decision_lets_a_run_write_while_its_model_has_no_passed_exam() {
    let desk = desk();
    let (ollama, at, _) = ollama();
    let model = bound(&desk, &at);
    let (code, screen) = desk.person(&["approve", "notes.mdt"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let supervised = ["run", "notes.mdt", "--mode", "supervised"];
    let runs = [(); 2].map(|()| text(&desk.ends(4, &supervised), "run").to_owned());
    let asked = ollama.questions();
    examined(&desk, &model, Some("blanks"));
    let written = || std::fs::read_dir(desk.path("results")).unwrap().count();
    let (code, screen) = desk.person(&["decide", &runs[0]], &["yes"]);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("model_not_qualified"), "{screen}");
    assert!(!screen.contains("notes.csv"), "{screen}");
    assert_eq!(state(&desk, &runs[0]), "waiting");
    let refused = desk.ends(3, &["resume", &runs[0]]);
    assert_eq!(error(&refused), "model_not_qualified");
    let ended = desk.ends(5, &["cancel", &runs[1]]);
    assert_eq!(text(&ended, "state"), "cancelled");
    assert_eq!((written(), ollama.questions()), (0, asked));
    examined(&desk, &model, None);
    let (code, screen) = desk.person(&["decide", &runs[0]], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    assert_eq!((written(), ollama.questions()), (1, asked));
}

fn until(is_so: &dyn Fn() -> bool) {
    let begun = Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Starts a run and kills its process while the model answers its question
/// number `nth`.
fn killed(desk: &Desk, program: &str, (ollama, way): (&Service, &AtomicU8), nth: usize) {
    way.store(HOLD, Ordering::SeqCst);
    let mut worker = desk.start(&["run", program, "--mode", "dry_run"]);
    until(&|| way.load(Ordering::SeqCst) == HOLDS);
    worker.kill().unwrap();
    worker.wait().unwrap();
    way.store(GOOD, Ordering::SeqCst);
    until(&|| ollama.questions() == nth);
}

/// One of two runs has a model without a passed exam. A tick names that run,
/// finishes the other and removes what no run needs any more.
#[test]
fn a_run_whose_process_died_is_not_taken_up_while_its_model_has_no_passed_exam() {
    let desk = desk();
    let (ollama, at, way) = ollama();
    let model = bound(&desk, &at);
    let other = NOTES.replace("module office.notes", "module office.other");
    desk.write("other.mdt", other);
    desk.ok(&["adapter", "pin", "other.mdt"]);
    examined(&desk, &model.replace("4096", "77"), None);
    let mut with = bind(&at, "ollama/small:1");
    with[1] = "other.mdt";
    desk.ok(&[&with[..], &["--max-output", "77"]].concat());
    killed(&desk, "notes.mdt", (&ollama, &way), 1);
    killed(&desk, "other.mdt", (&ollama, &way), 2);
    let runs = desk.ok(&["status"]);
    let runs: Vec<&str> = list(&runs, "runs")
        .iter()
        .map(|one| text(one, "run"))
        .collect();
    let copies = || {
        std::fs::read_dir(desk.folder.join("home/inputs"))
            .unwrap()
            .count()
    };
    assert_eq!(copies(), 2);
    examined(&desk, &model, Some("blanks"));
    let done = desk.ends(4, &["tick"]);
    let left = list(&done, "not_taken_up");
    assert_eq!(left.len(), 1, "{done:?}");
    assert_eq!(text(&left[0], "run"), runs[0]);
    assert_eq!(text(&left[0], "reason"), "model_not_qualified");
    assert!(text(&left[0], "message").contains("blanks"), "{done:?}");
    let went_on = list(&done, "went_on");
    assert_eq!(went_on.len(), 1, "{done:?}");
    assert_eq!(text(&went_on[0], "run"), runs[1]);
    assert_eq!(text(&went_on[0], "state"), "succeeded");
    assert_eq!(state(&desk, runs[0]), "running");
    assert_eq!(ollama.questions(), 4);
    assert_eq!(copies(), 1);
    let (code, said) = desk.says(&["tick"]);
    assert_eq!(code, 4, "{said}");
    assert!(said.contains(&format!("Run {} was not taken up", runs[0])));
    assert!(said.contains("[model_not_qualified]"), "{said}");
    let broken = desk.folder.join("home/exams/broken.json");
    std::fs::write(&broken, "{}").unwrap();
    let done = desk.ends(6, &["tick"]);
    let left = &list(&done, "not_taken_up")[0];
    assert_eq!(text(left, "reason"), "damaged", "{done:?}");
    std::fs::remove_file(broken).unwrap();
    examined(&desk, &model, None);
    desk.ok(&["tick"]);
    assert_eq!(state(&desk, runs[0]), "succeeded");
    assert_eq!(ollama.questions(), 6);
}

/// The disk is full from the middle of a question on, also for the end of the
/// tick itself. A question that was asked is named with its run.
#[test]
#[cfg(target_os = "linux")]
fn a_tick_names_the_run_that_broke_off_also_when_it_cannot_end_itself() {
    let mut desk = desk();
    let full = desk.folder.join("full");
    let at = full.clone();
    let (ollama, address, way) = ollama_that(move || std::fs::write(&at, "").unwrap());
    bound(&desk, &address);
    killed(&desk, "notes.mdt", (&ollama, &way), 1);
    let run = text(&list(&desk.ok(&["status"]), "runs")[0], "run").to_owned();
    desk.outside("FULL_SINCE", &full.to_string_lossy());
    way.store(HAPPENS, Ordering::SeqCst);
    let (code, said) = desk.says(&["tick"]);
    assert_eq!(code, 6, "{said}");
    assert_eq!(ollama.questions(), 2);
    assert!(
        said.contains(&format!("Run {run} was taken up and broke off")),
        "{said}"
    );
    assert!(said.contains("did not come to its end"), "{said}");
    assert!(!said.contains("Done what"), "{said}");
    std::fs::remove_file(&full).unwrap();
    way.store(HAPPENS, Ordering::SeqCst);
    let told = desk.ends(6, &["tick"]);
    assert_eq!(text(&list(&told, "broken_off")[0], "run"), run, "{told:?}");
    assert!(!error(&told).is_empty(), "{told:?}");
    std::fs::remove_file(&full).unwrap();
    desk.ok(&["tick"]);
    assert_eq!(state(&desk, &run), "succeeded");
}

/// What a tick does after the runs fails, and the runs are named all the same.
#[test]
fn a_tick_names_the_run_that_went_on_also_when_its_sweep_fails() {
    let desk = desk();
    let lock = desk.folder.join("home/lock");
    let (ollama, address, way) = ollama_that(move || {
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
    });
    bound(&desk, &address);
    killed(&desk, "notes.mdt", (&ollama, &way), 1);
    way.store(HAPPENS, Ordering::SeqCst);
    let told = desk.ends(6, &["tick"]);
    let went_on = list(&told, "went_on");
    assert_eq!(went_on.len(), 1, "{told:?}");
    assert_eq!(text(&went_on[0], "state"), "succeeded", "{told:?}");
    assert!(!error(&told).is_empty(), "{told:?}");
}

#[test]
#[cfg(target_os = "linux")]
fn a_question_whose_time_is_over_is_closed_also_without_a_passed_exam() {
    let mut desk = desk();
    let (ollama, at, _) = ollama();
    let model = bound(&desk, &at);
    let settings = desk.folder.join("home/settings.json");
    std::fs::write(settings, r#"{"answer_within_hours":1}"#).unwrap();
    let (code, screen) = desk.person(&["approve", "notes.mdt"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let supervised = ["run", "notes.mdt", "--mode", "supervised"];
    let runs = [(); 2].map(|()| text(&desk.ends(4, &supervised), "run").to_owned());
    let run = runs[0].as_str();
    let asked = ollama.questions();
    examined(&desk, &model, Some("blanks"));
    desk.outside("LATER_SECONDS", "7200");
    let resumed = desk.ends(5, &["resume", &runs[1]]);
    assert_eq!(text(&resumed, "reason"), "answer_expired");
    let done = desk.ok(&["tick"]);
    assert_eq!(text(&list(&done, "went_on")[0], "state"), "failed");
    let seen = desk.ok(&["status", run]);
    assert_eq!(text(&seen, "reason"), "answer_expired");
    assert_eq!(ollama.questions(), asked);
}
