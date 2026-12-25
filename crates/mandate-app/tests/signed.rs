//! What needs a person at a terminal, or somebody else who can read a file.
//! `Desk::person` plays the terminal, on Windows with a pseudo console.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::io::Write as _;
use std::process::Stdio;

use common::{Desk, TEST_RUN, error, get, link, list, notes, seal, share, text};
use mandate_runtime::Json;

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::MetadataExt as _;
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
    desk.ok(&["key", "new", "me"]);
    #[cfg(unix)]
    assert_eq!(mode(&home), 0o700);
    #[cfg(unix)]
    for file in ["ledger.db", "ledger.key", "members/me.key"] {
        assert_eq!(mode(&home.join(file)), 0o600, "{file}");
    }
    let key = home.join("members/me.key");
    share(&key, true);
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
    assert!(screen.contains(HOW), "{screen}");
    share(&key, false);
    let (code, screen) = desk.person(&["approve", "try/match-invoices.mdt"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
}

/// The tool that a refusal names.
const HOW: &str = if cfg!(windows) { "icacls" } else { "chmod 600" };

/// A folder that other accounts can read, and that Mandate did not make.
#[test]
fn a_data_folder_that_others_can_read_is_refused() {
    let desk = Desk::bare();
    let home = desk.folder.join("home");
    std::fs::create_dir(&home).unwrap();
    share(&home, true);
    let (code, said) = desk.says(&["status"]);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("not_private"), "{said}");
    assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
}

#[test]
fn a_folder_that_cannot_be_written_is_the_reason_of_the_run() {
    let desk = Desk::new();
    approved(&desk);
    let results = desk.path("try/results");
    let id = supervised(&desk);
    seal(&results, true);
    if std::fs::write(results.join("probe"), "").is_ok() {
        return;
    }
    let (code, screen) = desk.person(&["decide", &id], &["yes"]);
    assert_eq!(code, 5, "{screen}");
    assert!(screen.contains("[no_permission]"), "{screen}");
    let status = desk.ok(&["status", &id]);
    let folder = results.to_string_lossy();
    assert!(text(&status, "detail").contains(&*folder), "{screen}");
    seal(&results, false);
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

    if cfg!(windows) {
        return;
    }
    let name = "try/invoices/\u{1b}]0;PWN\u{7}.xml";
    assert!(link(&desk.path(name)));
    let (code, said) = desk.says(&TEST_RUN);
    assert_eq!(code, 3, "{said}");
    assert!(said.contains("PWN") && !said.contains('\u{1b}'), "{said:?}");
}

#[test]
fn an_answer_is_signed_in_the_letters_that_were_typed() {
    let desk = Desk::new();
    notes(&desk);
    let program = common::NOTES.replace("answer: Bool", "answer: Text");
    desk.write("notes.mdt", program.replace("Leave {o", "Çıksın mı: {o"));
    desk.ok(&["key", "new", "me"]);
    let test = ["run", "notes.mdt", "--in", "notes=notes"];
    let rests = desk.ends(4, &[&test[..], &["--answers", "answers.json"]].concat());
    let id = text(&rests, "run");
    let typed = "Hayır, şu ığüöç kalsın — €";
    let (code, screen) = desk.person(&["decide", id], &[typed, "yes"]);
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("Çıksın mı: b.txt out?"), "{screen}");
    assert!(screen.contains(typed), "{screen}");
    desk.ok(&["export", id, "--out", "run.ndjson"]);
    let export = std::fs::read_to_string(desk.path("run.ndjson")).unwrap();
    assert!(export.contains(typed));
}

#[test]
#[cfg(windows)]
fn ctrl_c_at_the_last_question_decides_nothing() {
    let desk = Desk::new();
    desk.ok(&["new", "try"]);
    desk.ok(&["key", "new", "me"]);
    let program = "try/match-invoices.mdt";
    let bind = ["bind", program, "--role", "accounting=me"];
    desk.ok(&[&bind[..], &["--out", "results=try/results"]].concat());
    let (code, screen) = desk.person(&["approve", program], &["\u{3}"]);
    assert_ne!(code, 0, "{screen}");
    let run = [&TEST_RUN[..], &["--mode", "supervised"]].concat();
    assert_eq!(error(&desk.ends(3, &run)), "package_not_approved");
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
    if link(&telling) {
        start("(link)");
        std::fs::remove_file(&telling).unwrap();
    }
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
fn a_readable_ledger_is_refused_with_what_to_do() {
    let desk = Desk::new();
    desk.ok(&["status"]);
    let ledger = desk.folder.join("home/ledger.db");
    share(&ledger, true);
    let (code, said) = desk.says(&["status"]);
    assert_eq!(code, 6, "{said}");
    assert!(said.contains(HOW), "{said}");
}

#[test]
fn recorded_answers_stand_for_the_model_and_a_person_answers_and_erases() {
    let desk = Desk::new();
    notes(&desk);
    desk.ok(&["key", "new", "me"]);
    let test = ["run", "notes.mdt", "--in", "notes=notes"];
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

#[cfg(target_os = "linux")]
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
    share(&secret, false);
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
    share(&secret, true);
    let (code, said) = desk.says(&["run", "count.mdt", "--mode", "dry_run"]);
    assert_eq!(code, 3, "{said}");
    for part in ["TOKEN", "adapters.csv", "other accounts can read", "chmod"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("made-up-token"));
    share(&secret, false);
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
