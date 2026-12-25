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
    desk.ends(2, &["run"]);
    desk.ends(2, &["status", "--yes"]);
    desk.ends(2, &["approve-all"]);
}

#[test]
fn a_lost_ledger_is_not_replaced_by_an_empty_one() {
    let desk = Desk::new();
    desk.ok(&["status"]);
    std::fs::remove_file(desk.folder.join("home/ledger.db")).unwrap();
    assert_eq!(error(&desk.ends(3, &["status"])), "lost_ledger");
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
    let (code, screen) = desk.person(&["erase", id, "result"], &["yes"]);
    assert_eq!(code, 0, "{screen}");
    let replayed = desk.ok(&["replay", id]);
    assert_eq!(get(&replayed, "complete"), &Json::Bool(false));

    let other = desk.ends(4, &test);
    let id = text(&other, "run");
    assert_eq!(text(&desk.ends(5, &["cancel", id]), "state"), "cancelled");
    assert_eq!(error(&desk.ends(3, &["resume", id])), "run_ended");
    assert_eq!(error(&desk.ends(3, &["reconcile", id])), "not_reconcilable");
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
