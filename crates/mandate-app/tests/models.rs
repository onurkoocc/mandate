//! What leaves for a model, with the real program and made-up services of this
//! computer. No request can reach a real one: every address outside is reached
//! through a made-up proxy.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::time::{Duration, Instant};

use common::service::{DIGEST, Service, number};
use common::{Desk, NOTES, error, examined, get, list, model_at, notes, text, tool};
use mandate_runtime::Json;

const KEY: &str = "made-up-word";
const OUTSIDE: &str = "anthropic/claude-haiku-5-5";
const MODES: [&str; 4] = ["test", "dry_run", "supervised", "live"];
const RUN: [&str; 3] = ["run", "notes.mdt", "--mode"];

/// Two notes, a program that is locked to this computer, its owner and a key
/// in the environment.
fn desk() -> Desk {
    let mut desk = Desk::online();
    notes(&desk);
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    desk.ok(&["key", "new", "me"]);
    desk.env.push(("MADE_UP_KEY".to_owned(), KEY.to_owned()));
    for name in ["claude-haiku-5-5", "claude-sonnet-5-6"] {
        passed(&desk, "anthropic", name, "https://api.anthropic.com/v1");
    }
    desk
}

/// The model passed its exam on this computer.
fn passed(desk: &Desk, provider: &str, name: &str, at: &str) {
    let revision = match provider {
        "anthropic" => Some(name),
        "ollama" => Some(DIGEST),
        _ => None,
    };
    examined(desk, &model_at(provider, name, at, revision), None);
}

fn set(desk: &Desk, settings: &str) {
    std::fs::write(desk.folder.join("home/settings.json"), settings).unwrap();
}

/// Every address outside is reached through this proxy, and a class may go to
/// the service.
fn through(desk: &Desk, port: u16, classes: &str) {
    set(
        desk,
        &format!(
            r#"{{"model_classes":{classes},"network":{{"proxy":"http://127.0.0.1:{port}"}}}}"#
        ),
    );
}

fn bind<'a>(more: &[&'a str]) -> Vec<&'a str> {
    let first = [
        "bind",
        "notes.mdt",
        "--role",
        "owner=me",
        "--in",
        "notes=notes",
        "--out",
        "results=results",
    ];
    [&first, more].concat()
}

fn outside(model: &str) -> Vec<&str> {
    bind(&[
        "--model",
        model,
        "--secret",
        "model.anthropic=env:MADE_UP_KEY",
    ])
}

fn person(desk: &Desk, args: &[&str]) -> String {
    let (code, screen) = desk.person(args, &["yes"]);
    assert_eq!(code, 0, "{screen}");
    screen
}

fn message(json: &Json) -> &str {
    text(get(json, "error"), "message")
}

/// Starts in each mode and wants the same refusal.
fn refused_in_every_mode(desk: &Desk, reason: &str) {
    for mode in MODES {
        let refused = desk.ends(3, &[&RUN[..], &[mode]].concat());
        assert_eq!(error(&refused), reason, "{mode}");
    }
}

fn export(desk: &Desk, run: &str) -> String {
    let name = format!("{run}.ndjson");
    desk.ok(&[
        "export",
        run,
        "--out",
        &name,
        "--trust",
        &format!("{name}.trust"),
    ]);
    let export = std::fs::read(desk.path(&name)).unwrap();
    let trust = std::fs::read(desk.path(&format!("{name}.trust"))).unwrap();
    let trust = verify_journal::read(&trust).unwrap();
    let report = verify_journal::verify(&export, &trust);
    assert_eq!(verify_journal::exit_code(&report), 0, "{report}");
    String::from_utf8(export).unwrap()
}

#[test]
fn nothing_leaves_in_any_mode_before_a_card_with_this_program_and_binding_is_signed() {
    let desk = desk();
    let proxy = Service::proxy();
    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    let screen = person(&desk, &outside(OUTSIDE));
    for part in [
        "Anthropic",
        "US",
        "https://api.anthropic.com/v1",
        "anywhere",
    ] {
        assert!(screen.contains(part), "{part}: {screen}");
    }
    let card = desk.says(&["card", "notes.mdt"]).1;
    for part in [
        "claude-haiku-5-5 from anthropic, at https://api.anthropic.com/v1",
        "Data goes to Anthropic in US.",
        "not even to count its tokens",
        "One answer has at most 4096 tokens.",
        "It uses the secret model.anthropic of this computer.",
    ] {
        assert!(card.contains(part), "{part}: {card}");
    }
    refused_in_every_mode(&desk, "egress_not_approved");
    assert_eq!(proxy.lines(), [""; 0]);

    person(&desk, &["approve", "notes.mdt"]);
    let tried = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    assert_eq!(text(&tried, "reason"), "proxy_refused");
    assert_eq!(proxy.lines(), ["CONNECT api.anthropic.com:443 HTTP/1.1"]);
    let journal = export(&desk, text(&tried, "run"));
    assert!(journal.contains(r#""type":"egress_approved""#));
    assert!(!journal.contains(KEY));

    person(&desk, &outside("anthropic/claude-sonnet-5-6"));
    refused_in_every_mode(&desk, "egress_not_approved");
    desk.write("notes.mdt", NOTES.replace("Give the", "Find the"));
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    person(&desk, &outside(OUTSIDE));
    refused_in_every_mode(&desk, "egress_not_approved");
    assert_eq!(proxy.lines().len(), 1);
}

#[test]
fn a_class_goes_outside_only_where_the_settings_let_it() {
    let desk = desk();
    let proxy = Service::proxy();
    for classes in ["{}", r#"{"anthropic":"internal","openai":"confidential"}"#] {
        through(&desk, proxy.port, classes);
        let refused = desk.ends(3, &outside(OUTSIDE));
        assert_eq!(error(&refused), "egress_class");
        assert!(message(&refused).contains("model_classes"));
    }
    for wrong in [
        r#"{"made_up":"public"}"#,
        r#"{"ollama":"public"}"#,
        r#"{"anthropic":"restricted"}"#,
        r#"["anthropic"]"#,
    ] {
        through(&desk, proxy.port, wrong);
        assert_eq!(error(&desk.ends(6, &["status"])), "settings", "{wrong}");
    }
    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    let refused = desk.ends(3, &outside(OUTSIDE));
    assert_eq!(
        error(&refused),
        "no_terminal",
        "a person sees where it goes"
    );
    person(&desk, &outside(OUTSIDE));
    person(&desk, &["approve", "notes.mdt"]);
    through(&desk, proxy.port, "{}");
    for mode in ["test", "dry_run", "supervised"] {
        let refused = desk.ends(3, &[&RUN[..], &[mode]].concat());
        assert_eq!(error(&refused), "egress_class", "{mode}");
    }
    assert_eq!(proxy.lines(), [""; 0]);

    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    let waits = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    through(&desk, proxy.port, "{}");
    let waits = desk.ends(4, &["resume", text(&waits, "run")]);
    assert_eq!(text(&waits, "reason"), "egress_class");
    assert_eq!(proxy.lines().len(), 1);
}

#[test]
fn a_wrong_target_is_said_before_anything_is_bound() {
    let desk = desk();
    let every = r#"{"model_classes":{"anthropic":"confidential","openai":"confidential","qwen":"confidential","kimi":"confidential"}}"#;
    set(&desk, every);
    for (more, part) in [
        (&["--model", "made-up/small"][..], "anthropic"),
        (&["--model", "small"], "PROVIDER/MODEL"),
        (&["--model", "anthropic/small"], "claude-haiku-5-5"),
        (
            &["--model", "openai/gpt-6-luna"],
            "https://eu.api.openai.com/v1",
        ),
        (
            &["--model", OUTSIDE, "--endpoint", "https://models.example"],
            "https://api.anthropic.com/v1",
        ),
        (&["--model", "kimi/kimi-k3"], "--country"),
        (
            &["--model", "kimi/kimi-k3", "--country", "Turkey"],
            "two capitals",
        ),
        (&["--model", OUTSIDE, "--effort", "made-up"], "medium"),
        (&["--model", OUTSIDE, "--max-output", "0"], "--max-output"),
        (&["--model", OUTSIDE], "--secret model.anthropic="),
        (&["--model", "again=ollama/small:1"], "again"),
        (&["--effort", "low"], "--model"),
        (
            &["--model", OUTSIDE, "--answers", "answers.json"],
            "--answers",
        ),
    ] {
        let refused = desk.ends(2, &bind(more));
        assert!(
            message(&refused).contains(part),
            "{more:?}: {}",
            message(&refused)
        );
    }
    let refused = desk.ends(3, &["run", "notes.mdt", "--mode", "dry_run"]);
    assert_eq!(error(&refused), "not_bound");
}

#[test]
fn an_ollama_of_this_computer_reads_without_an_approval_by_its_digest() {
    let desk = desk();
    let ollama = Service::ollama("", number);
    let at = format!("http://127.0.0.1:{}/v1", ollama.port);
    passed(&desk, "ollama", "small:1", &at);
    let with = bind(&["--model", "ollama/small:1", "--endpoint", &at]);
    desk.ok(&with);
    assert_eq!(ollama.lines(), ["GET /api/tags HTTP/1.1"]);
    let done = desk.ok(&[&RUN[..], &["test"]].concat());
    assert_eq!(text(&done, "state"), "succeeded", "{}", done.to_canonical());
    assert_eq!(ollama.questions(), 2);
    let card = desk.says(&["card", "notes.mdt"]).1;
    assert!(card.contains(&format!("Exactly {DIGEST}.")), "{card}");
    assert!(card.contains("Ollama on this computer"), "{card}");
    assert!(!card.contains("It runs on this computer"), "{card}");
    let supervised = desk.ends(3, &[&RUN[..], &["supervised"]].concat());
    assert_eq!(error(&supervised), "package_not_approved");
    assert_eq!(ollama.questions(), 2);
}

#[test]
fn an_ollama_that_is_away_or_hands_on_to_a_cloud_is_not_bound() {
    let desk = desk();
    let cloud = Service::ollama(r#","remote_host":"https://ollama.example""#, number);
    let at = format!("http://127.0.0.1:{}/v1", cloud.port);
    let with = bind(&["--model", "ollama/small:1", "--endpoint", &at]);
    assert_eq!(error(&desk.ends(3, &with)), "model_not_local");
    let with = bind(&["--model", "ollama/other:1", "--endpoint", &at]);
    assert_eq!(error(&desk.ends(3, &with)), "model_missing");
    let with = bind(&[
        "--model",
        "ollama/small:1",
        "--endpoint",
        "http://127.0.0.1:1/v1",
    ]);
    assert_eq!(error(&desk.ends(3, &with)), "unreachable");
    assert_eq!(cloud.questions(), 0);
}

#[test]
fn lm_studio_is_treated_like_a_service_outside() {
    let desk = desk();
    let studio = Service::new(|asked| {
        if asked.starts_with("GET ") {
            ("404 Not Found".to_owned(), "{}".to_owned())
        } else {
            number(asked)
        }
    });
    let at = format!("http://127.0.0.1:{}/v1", studio.port);
    passed(&desk, "lmstudio", "small", &at);
    let with = bind(&["--model", "lmstudio/small", "--endpoint", &at]);
    assert_eq!(error(&desk.ends(3, &with)), "egress_class");
    set(&desk, r#"{"model_classes":{"lmstudio":"confidential"}}"#);
    let screen = person(&desk, &with);
    assert!(screen.contains("LM Link"), "{screen}");
    let card = desk.says(&["card", "notes.mdt"]).1;
    assert!(card.contains("Nobody can see here whether"), "{card}");
    assert!(!card.contains("It runs on this computer"), "{card}");
    refused_in_every_mode(&desk, "egress_not_approved");
    assert_eq!(studio.lines(), [""; 0]);
    person(&desk, &["approve", "notes.mdt"]);
    let done = desk.ok(&[&RUN[..], &["dry_run"]].concat());
    assert_eq!(text(&done, "state"), "succeeded", "{}", done.to_canonical());
    assert_eq!(studio.questions(), 2);
}

#[test]
fn an_ollama_under_the_name_of_lm_studio_is_not_asked() {
    let desk = desk();
    let cloud = Service::ollama(r#","remote_host":"https://ollama.example""#, number);
    let at = format!("http://127.0.0.1:{}/v1", cloud.port);
    passed(&desk, "lmstudio", "small:1", &at);
    set(&desk, r#"{"model_classes":{"lmstudio":"confidential"}}"#);
    person(
        &desk,
        &bind(&["--model", "lmstudio/small:1", "--endpoint", &at]),
    );
    person(&desk, &["approve", "notes.mdt"]);
    let refused = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    assert_eq!(text(&refused, "reason"), "model_not_local");
    assert_eq!(cloud.questions(), 0);
    let run = text(&refused, "run");
    let (_, said) = desk.says(&["status", run]);
    assert!(
        said.contains(&format!("end it with: cancel {run}")),
        "{said}"
    );
    assert!(!said.contains("resume"), "{said}");
}

/// An LM Studio that is bound and approved, with what it answers.
fn studio(
    desk: &Desk,
    answers: impl Fn(&str) -> (String, String) + Send + Sync + 'static,
) -> Service {
    let studio = Service::new(move |asked| {
        if asked.starts_with("GET ") {
            ("404 Not Found".to_owned(), "{}".to_owned())
        } else {
            answers(asked)
        }
    });
    let at = format!("http://127.0.0.1:{}/v1", studio.port);
    passed(desk, "lmstudio", "small", &at);
    set(desk, r#"{"model_classes":{"lmstudio":"confidential"}}"#);
    person(
        desk,
        &bind(&["--model", "lmstudio/small", "--endpoint", &at]),
    );
    person(desk, &["approve", "notes.mdt"]);
    studio
}

/// Takes all roles from the member.
fn without_roles(member: &std::path::Path) {
    let mut record = Json::read(&std::fs::read(member).unwrap()).unwrap();
    let Json::Object(all) = &mut record else {
        panic!("{record:?}");
    };
    all.insert("roles".to_owned(), Json::List(Vec::new()));
    std::fs::write(member, record.to_canonical()).unwrap();
}

#[test]
fn a_test_invents_no_role_for_who_approved_a_live_model() {
    let desk = desk();
    let studio = studio(&desk, number);
    without_roles(&desk.folder.join("home/members/me.json"));
    refused_in_every_mode(&desk, "egress_not_approved");
    assert_eq!(studio.lines(), [""; 0]);
}

#[test]
fn a_member_who_loses_the_role_or_the_key_ends_the_questions_of_a_run() {
    for is_gone in [false, true] {
        let desk = desk();
        let member = desk.folder.join("home/members/me.json");
        let studio = studio(&desk, move |asked| {
            if is_gone {
                let _ = std::fs::remove_file(&member);
            } else {
                without_roles(&member);
            }
            number(asked)
        });
        let held = desk.ends(4, &[&RUN[..], &["test"]].concat());
        assert_eq!(text(&held, "reason"), "egress_not_approved");
        assert_eq!(studio.questions(), 1, "{is_gone}");
        let held = desk.json(&["resume", text(&held, "run")]).1;
        assert!(held.to_canonical().contains("egress_not_approved"));
        assert_eq!(studio.questions(), 1, "{is_gone}");
    }
}

#[test]
fn a_run_asks_its_model_no_more_once_the_program_is_bound_to_another() {
    let desk = desk();
    let proxy = Service::proxy();
    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    person(&desk, &outside(OUTSIDE));
    person(&desk, &["approve", "notes.mdt"]);
    let held = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    let run = text(&held, "run");
    desk.ends(4, &["resume", run]);
    assert_eq!(proxy.lines().len(), 2, "the same binding goes on");
    person(&desk, &outside("anthropic/claude-sonnet-5-6"));
    let held = desk.ends(4, &["resume", run]);
    assert_eq!(text(&held, "reason"), "egress_not_approved");
    assert!(held.to_canonical().contains("bound anew"));
    assert_eq!(proxy.lines().len(), 2);
}

#[test]
fn a_model_that_is_away_is_not_taken_for_recorded_answers() {
    let desk = desk();
    let gone = studio(&desk, number).port;
    let at = "http://127.0.0.1:1/v1";
    passed(&desk, "lmstudio", "small", at);
    assert_ne!(gone, 1);
    person(
        &desk,
        &bind(&["--model", "lmstudio/small", "--endpoint", at]),
    );
    person(&desk, &["approve", "notes.mdt"]);
    let held = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    assert_eq!(text(&held, "reason"), "unreachable");
    let (_, said) = desk.says(&["status", text(&held, "run")]);
    assert!(said.contains("Nothing was sent"), "{said}");
    assert!(
        said.contains("resume") && !said.contains("recorded"),
        "{said}"
    );
}

#[test]
fn a_model_that_stays_busy_is_not_taken_for_recorded_answers() {
    let desk = desk();
    let _busy = studio(&desk, |_| ("503 Busy".to_owned(), "{}".to_owned()));
    let held = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    assert_eq!(text(&held, "reason"), "model_unavailable");
    let (_, said) = desk.says(&["status", text(&held, "run")]);
    assert!(
        said.contains("resume") && !said.contains("recorded"),
        "{said}"
    );
}

#[test]
fn an_answer_that_was_cut_off_is_counted_with_what_to_do() {
    let desk = desk();
    let _studio = studio(&desk, |asked| {
        let (status, body) = number(asked);
        let is_first = asked.contains("A-1");
        let end = if is_first { "length" } else { "stop" };
        (status, body.replace("\"stop\"", &format!("\"{end}\"")))
    });
    let (_, said) = desk.says(&[&RUN[..], &["dry_run"]].concat());
    assert!(said.contains("1 row without an answer"), "{said}");
    assert!(said.contains("[model_cut_off]"), "{said}");
    assert!(said.contains("--max-output"), "{said}");
}

#[test]
fn a_key_with_a_space_is_refused_before_the_service_is_asked() {
    let mut desk = desk();
    let proxy = Service::proxy();
    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    person(&desk, &outside(OUTSIDE));
    person(&desk, &["approve", "notes.mdt"]);
    for wrong in ["made-up-word ", "made up", "s\u{f6}z"] {
        desk.env.pop();
        desk.env.push(("MADE_UP_KEY".to_owned(), wrong.to_owned()));
        for mode in &MODES[..3] {
            let refused = desk.ends(3, &[&RUN[..], &[*mode]].concat());
            assert_eq!(error(&refused), "missing_secret", "{mode}");
            assert!(message(&refused).contains("space"), "{refused:?}");
        }
    }
    assert_eq!(proxy.lines(), [""; 0]);
}

#[test]
fn a_refusal_gives_the_whole_file_that_lets_a_class_go() {
    let desk = desk();
    let file = desk.folder.join("home").join("settings.json");
    set(&desk, r#"{"retention_days":30}"#);
    let refused = desk.ends(3, &outside(OUTSIDE));
    let told = message(&refused);
    assert!(told.contains(&*file.to_string_lossy()), "{told}");
    let whole = &told[told.find('{').unwrap()..];
    assert!(whole.contains("retention_days"), "{told}");
    set(&desk, &format!("\u{feff}{whole}"));
    person(&desk, &outside(OUTSIDE));

    set(&desk, "{\n  \"retention_days\": 30,\n}");
    let refused = desk.ends(6, &["status"]);
    assert_eq!(error(&refused), "settings");
    let told = message(&refused);
    assert!(told.contains("line 3"), "{told}");
    assert!(told.contains(&*file.to_string_lossy()), "{told}");
}

#[test]
fn each_step_has_its_own_model_on_the_card_and_in_the_run() {
    let desk = desk();
    let more = "  let again = infer_each(d.rows, as: Got, give: x => x.text, prompt: \"Look again.\")\n  \
        ignore(again.done, \"compared\")\n  ignore(again.failed, \"compared\")\n  let c = check";
    desk.write("notes.mdt", NOTES.replace("  let c = check", more));
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    let (one, two) = (Service::ollama("", number), Service::ollama("", number));
    let first = format!("http://127.0.0.1:{}/v1", one.port);
    let second = format!("again=http://127.0.0.1:{}/v1", two.port);
    passed(&desk, "ollama", "small:1", &first);
    let again = model_at("ollama", "small:1", &second[6..], Some(DIGEST));
    examined(&desk, &again.replace("4096", "77"), None);
    desk.ok(&bind(&[
        "--model",
        "ollama/small:1",
        "--endpoint",
        &first,
        "--model",
        "again=ollama/small:1",
        "--endpoint",
        &second,
        "--max-output",
        "again=77",
    ]));
    let card = desk.says(&["card", "notes.mdt"]).1;
    let (of_first, of_again) = card.split_once("The step again asks").unwrap();
    assert!(
        of_first.contains(&first) && of_first.contains("Give the number."),
        "{card}"
    );
    assert!(
        of_again.contains(second.trim_start_matches("again=")),
        "{card}"
    );
    assert!(of_again.contains("Look again.") && of_again.contains("at most 77 tokens"));
    person(&desk, &["approve", "notes.mdt"]);
    let done = desk.ends(4, &[&RUN[..], &["supervised"]].concat());
    assert_eq!(text(&done, "state"), "waiting", "{}", done.to_canonical());
    assert_eq!((one.questions(), two.questions()), (2, 2));
    let refused = desk.ends(2, &bind(&["--model", "again=ollama/small:1"]));
    assert!(
        message(&refused).contains("the other steps"),
        "{}",
        message(&refused)
    );
}

#[test]
fn the_class_is_held_for_the_model_of_one_step_too() {
    let desk = desk();
    let more = "  let again = infer_each(d.rows, as: Got, give: x => x.text, prompt: \"Look again.\")\n  \
        ignore(again.done, \"compared\")\n  ignore(again.failed, \"compared\")\n  let c = check";
    desk.write("notes.mdt", NOTES.replace("  let c = check", more));
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    let ollama = Service::ollama("", number);
    let studio = Service::new(number);
    let here = format!("http://127.0.0.1:{}/v1", ollama.port);
    let away = format!("http://127.0.0.1:{}/v1", studio.port);
    passed(&desk, "ollama", "small:1", &here);
    passed(&desk, "lmstudio", "small", &away);
    let of_step = format!("again={away}");
    let usual = ["--model", "ollama/small:1", "--endpoint", &here];
    let step = ["--model", "again=lmstudio/small", "--endpoint", &of_step];
    set(&desk, r#"{"model_classes":{"lmstudio":"confidential"}}"#);
    person(&desk, &bind(&[usual, step].concat()));
    person(&desk, &["approve", "notes.mdt"]);
    set(&desk, "{}");
    for mode in &MODES[..3] {
        let refused = desk.ends(3, &[&RUN[..], &[*mode]].concat());
        assert_eq!(error(&refused), "egress_class", "{mode}");
    }
    assert_eq!((ollama.questions(), studio.questions()), (0, 0));
}

#[test]
fn no_tool_of_a_model_reaches_a_model() {
    let desk = desk();
    let ollama = Service::ollama("", number);
    let at = format!("http://127.0.0.1:{}/v1", ollama.port);
    passed(&desk, "ollama", "small:1", &at);
    desk.ok(&bind(&["--model", "ollama/small:1", "--endpoint", &at]));
    person(&desk, &["approve", "notes.mdt"]);
    for (name, arguments) in [
        (
            "test",
            r#"{"file":"notes.mdt","samples":{"notes":"notes"}}"#,
        ),
        ("start", r#"{"file":"notes.mdt"}"#),
    ] {
        let said = tool(&desk, ".", name, arguments);
        assert!(said.contains("model_outside"), "{said}");
    }
    assert_eq!(ollama.questions(), 0);
    assert_eq!(list(&desk.ok(&["status"]), "runs").len(), 0);
}

#[test]
fn a_run_that_waits_for_a_busy_model_is_cancelled_from_another_process() {
    let desk = desk();
    let ollama = Service::ollama("", |_| {
        ("503 Busy\r\nretry-after: 55".to_owned(), "{}".to_owned())
    });
    let at = format!("http://127.0.0.1:{}/v1", ollama.port);
    passed(&desk, "ollama", "small:1", &at);
    desk.ok(&bind(&["--model", "ollama/small:1", "--endpoint", &at]));
    let mut run = desk.start(&[&RUN[..], &["dry_run"]].concat());
    let begun = Instant::now();
    let running = |begun: Instant, what: &str| {
        assert!(begun.elapsed().as_secs() < 30, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    };
    while ollama.questions() == 0 {
        running(begun, "no question came");
    }
    let runs = desk.ok(&["status"]);
    let id = text(&list(&runs, "runs")[0], "run").to_owned();
    let _ = desk.json(&["cancel", &id]);
    let begun = Instant::now();
    while run.try_wait().unwrap().is_none() {
        running(begun, "the run still waits");
    }
    assert_eq!(text(&desk.ok(&["status", &id]), "state"), "cancelled");
    assert_eq!(ollama.questions(), 1);
}

#[test]
fn a_new_price_needs_no_new_signature_and_stands_in_the_next_run() {
    let desk = desk();
    let proxy = Service::proxy();
    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    desk.write("notes.mdt", NOTES.replace("1.00 USD", "90.00 TRY"));
    desk.ok(&["adapter", "pin", "notes.mdt"]);
    person(&desk, &outside(OUTSIDE));
    let card = desk.says(&["card", "notes.mdt"]).1;
    assert!(
        card.contains("counted here in TRY is an estimate"),
        "{card}"
    );
    person(&desk, &["approve", "notes.mdt"]);
    let dry = [&RUN[..], &["dry_run"]].concat();
    assert_eq!(error(&desk.ends(3, &dry)), "rate_missing");
    let day = today(0);
    desk.ok(&["rate", "50", "--day", &today(8), "--from", "made up"]);
    assert_eq!(error(&desk.ends(3, &dry)), "rate_old");
    assert_eq!(proxy.lines(), [""; 0]);
    let mut bands = Vec::new();
    for lira in ["50", "60"] {
        desk.ok(&["rate", lira, "--day", &day, "--from", "made up"]);
        let tried = desk.ends(4, &dry);
        let notes = get(&tried, "notes").to_canonical();
        assert!(notes.contains(&format!("1 USD = {lira} TRY")), "{notes}");
        let journal = export(&desk, text(&tried, "run"));
        let tariff = journal
            .lines()
            .find(|line| line.contains("mandate/tariff/1.0"));
        bands.push(
            tariff
                .unwrap()
                .split("\"bands\"")
                .nth(1)
                .unwrap()
                .to_owned(),
        );
    }
    assert_ne!(bands[0], bands[1]);
    let wrong = desk.ends(2, &["rate", "0", "--day", &day, "--from", "x"]);
    assert_eq!(error(&wrong), "usage");
    let refused = desk.ends(3, &["rate", "notes.mdt"]);
    assert_eq!(error(&refused), "rate_file");
}

/// The day so many days ago.
fn today(ago: u64) -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let days = since.unwrap().as_secs() / 86_400 - ago;
    let first = mandate_runtime::Date::parse("1970-01-01").unwrap();
    let days = mandate_runtime::Int::from_outside(&days.to_string()).unwrap();
    first.add_days(days).unwrap().to_string()
}

#[test]
#[cfg(target_os = "linux")]
fn old_prices_are_said_when_a_program_is_bound_and_run() {
    let mut desk = desk();
    let proxy = Service::proxy();
    through(&desk, proxy.port, r#"{"anthropic":"confidential"}"#);
    let screen = person(&desk, &outside(OUTSIDE));
    assert!(!screen.contains("may have changed"), "{screen}");
    let key = desk.env.clone();
    desk.outside("LATER_SECONDS", &(400 * 86_400).to_string());
    desk.env.extend(key);
    let screen = person(&desk, &outside(OUTSIDE));
    assert!(screen.contains("may have changed"), "{screen}");
    let screen = person(&desk, &["approve", "notes.mdt"]);
    assert!(screen.contains("may have changed"), "{screen}");
    let tried = desk.ends(4, &[&RUN[..], &["dry_run"]].concat());
    assert!(
        get(&tried, "notes")
            .to_canonical()
            .contains("may have changed")
    );
}

#[cfg(target_os = "linux")]
struct Child(std::process::Child);

#[cfg(target_os = "linux")]
impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A service with TLS behind a proxy, once it has written its port into the
/// folder.
#[cfg(target_os = "linux")]
fn serve(folder: &std::path::Path, answer: &str) -> Child {
    std::fs::create_dir(folder).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/service.py");
    let service = std::process::Command::new("python3")
        .arg(script)
        .arg(folder)
        .args(["api.anthropic.com", answer])
        .spawn();
    let service = Child(service.unwrap());
    let begun = Instant::now();
    while !folder.join("port").exists() {
        assert!(begun.elapsed().as_secs() < 30, "the service did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    service
}

/// Every address outside is reached through this service, whose root is known.
#[cfg(target_os = "linux")]
fn through_tls(desk: &Desk, port: u16, root: &str) {
    let network =
        format!(r#"{{"proxy":"http://127.0.0.1:{port}","roots":[{{"digest":"{root}"}}]}}"#);
    let classes = r#"{"anthropic":"confidential"}"#;
    set(
        desk,
        &format!(r#"{{"model_classes":{classes},"network":{network}}}"#),
    );
}

#[test]
#[cfg(target_os = "linux")]
fn a_key_that_comes_back_in_an_answer_is_not_stored() {
    for value in ["KEY", "\\\\u006dade-up-word"] {
        let desk = desk();
        let folder = desk.folder.join("service");
        let answer = format!(
            r#"{{"model":"claude-haiku-5-5","stop_reason":"end_turn","content":[{{"type":"text","text":"{{\"no\":\"{value}\"}}"}}],"usage":{{"input_tokens":40,"output_tokens":5}}}}"#
        );
        let _service = serve(&folder, &answer);
        let file = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
        through_tls(&desk, file("port").parse().unwrap(), &file("root"));
        person(&desk, &outside(OUTSIDE));
        person(&desk, &["approve", "notes.mdt"]);
        let (_, done) = desk.json(&[&RUN[..], &["dry_run"]].concat());
        assert_eq!(file("asked").matches("POST /v1/messages").count(), 2);
        let journal = export(&desk, text(&done, "run"));
        let shown = [done.to_canonical(), journal].concat();
        assert!(!shown.contains(KEY), "{shown}");
        assert!(shown.contains("gave the key back"), "{shown}");
    }
}

#[test]
#[cfg(target_os = "linux")]
fn a_service_over_tls_reads_and_its_key_is_found_nowhere() {
    let desk = desk();
    let folder = desk.folder.join("service");
    let answer = r#"{"model":"claude-haiku-5-5","id":"KEY","KEY":"KEY","stop_reason":"end_turn","content":[{"type":"text","text":"{\"no\":\"A-1\"}"}],"usage":{"input_tokens":40,"output_tokens":5}}"#;
    let _service = serve(&folder, answer);
    let file = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
    let port = file("port").parse().unwrap();
    through(&desk, port, r#"{"anthropic":"confidential"}"#);
    let bound = person(&desk, &outside(OUTSIDE));
    let signed = person(&desk, &["approve", "notes.mdt"]);
    assert_eq!(file("asked"), "");

    let dry = [&RUN[..], &["dry_run"]].concat();
    let refused = desk.ends(4, &dry);
    assert_eq!(text(&refused, "reason"), "tls_private_root");
    let said = refused.to_canonical();
    assert!(said.contains(&file("root")), "{said}");
    assert_eq!(file("asked"), "CONNECT api.anthropic.com:443 HTTP/1.1\n");

    through_tls(&desk, port, &file("root"));
    let done = desk.ok(&dry);
    assert_eq!(text(&done, "state"), "succeeded", "{}", done.to_canonical());
    assert!(
        get(&done, "notes")
            .to_canonical()
            .contains("can read what is sent")
    );
    let asked = file("asked");
    assert!(asked.contains("POST /v1/messages") && asked.contains(KEY));
    assert!(!asked.contains("count_tokens"));
    let journal = export(&desk, text(&done, "run"));
    assert!(journal.contains(r#""private_root":true"#));
    let shown = [bound, signed, said, done.to_canonical(), journal].concat();
    assert!(!shown.contains(KEY), "{shown}");
    let mut folders = vec![desk.folder.join("home")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let mut parts = bytes.windows(KEY.len());
            assert!(!parts.any(|part| part == KEY.as_bytes()), "{path:?}");
        }
    }
}
