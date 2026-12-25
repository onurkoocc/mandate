#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use mandate_lang::compile_text;
use mandate_lang::library::LIBRARIES;
use mandate_runtime::Json;

use super::lines::{self, Line};
use super::{Desk, INSTRUCTIONS, PAGE, Refused, Server, Start, Test, object, text, word};

const LEGACY: &str = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"made-up","version":"1.5"}}}"#;
const PROGRAM: &str = r#"mandate @ 1.0
module test.small @ 1.0
use adapters.csv.{read_csv, write_new_csv}
role clerk "Clerk"
input list: File "List" class internal
output out: Folder "Results"
type Row = { no: Text }
workflow Small(day: Date, rate: Dec, limit: Option<Money<TRY>>) -> Receipt
  owner clerk
  caps [fs.read(list), fs.write_new(out)]
  budget { time: 5m }
{
  let r = read_csv(list, as: Row)
  ignore(r.rejected, "only a test")
  write_new_csv(out, "a.csv", r.rows)
}
"#;

#[derive(Default)]
struct Made {
    states: Vec<&'static str>,
    tests: Vec<Test>,
    starts: Vec<Start>,
    locked: Vec<Option<PathBuf>>,
}

impl Desk for Made {
    fn lock(&mut self, program: &str, previous: Option<&Path>) -> Result<String, Refused> {
        self.locked.push(previous.map(Path::to_path_buf));
        Ok(format!("{program}--- mandate portable 1.0\n{{}}\n"))
    }

    fn test(&mut self, test: &Test) -> Result<Json, Refused> {
        self.tests.push(test.clone());
        Ok(object([("state", word("succeeded"))]))
    }

    fn start(&mut self, start: &Start) -> Result<Json, Refused> {
        self.starts.push(start.clone());
        Err(Refused::new(
            "package_not_approved",
            "A person has to approve this program first.",
        ))
    }

    fn status(&mut self, run: &str) -> Result<Json, Refused> {
        if run != "r1" {
            return Err(Refused::new("unknown_run", "There is no such run."));
        }
        let state = if self.states.len() > 1 {
            self.states.remove(0)
        } else {
            self.states[0]
        };
        Ok(object([("run", word(run)), ("state", word(state))]))
    }

    fn runs(&mut self) -> Result<Json, Refused> {
        Ok(Json::List(Vec::new()))
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let name = format!("mandate-mcp-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn files(&self) -> Vec<String> {
        let all = fs::read_dir(&self.0).unwrap();
        let mut all: Vec<_> = all
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn talk(desk: &mut Made, folder: &Folder, input: &[u8]) -> Vec<Json> {
    let mut output = Vec::new();
    let mut server = Server::new(desk, &folder.0).unwrap();
    server.serve(&mut &input[..], &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    let answers = output
        .lines()
        .map(|line| Json::read_outside(line.as_bytes()));
    answers.map(|answer| answer.unwrap()).collect()
}

fn at<'j>(json: &'j Json, path: &str) -> &'j Json {
    path.split('/').fold(json, |json, name| match json {
        Json::Object(all) => all
            .get(name)
            .unwrap_or_else(|| panic!("{name} in {json:?}")),
        Json::List(all) => &all[name.parse::<usize>().unwrap()],
        other => panic!("{name} in {other:?}"),
    })
}

fn said<'j>(json: &'j Json, path: &str) -> &'j str {
    match at(json, path) {
        Json::Text(text) | Json::Number(text) => text,
        other => panic!("{other:?}"),
    }
}

fn call(desk: &mut Made, folder: &Folder, tool: &str, arguments: Json) -> Json {
    let params = object([("arguments", arguments), ("name", word(tool))]);
    let request = object([
        ("id", Json::Number("1".to_owned())),
        ("jsonrpc", word("2.0")),
        ("method", word("tools/call")),
        ("params", params),
    ]);
    let input = format!("{LEGACY}\n{}\n", request.to_canonical());
    talk(desk, folder, input.as_bytes()).pop().unwrap()
}

fn done(answer: &Json) -> &Json {
    assert_eq!(
        at(answer, "result/isError"),
        &Json::Bool(false),
        "{answer:?}"
    );
    at(answer, "result/structuredContent")
}

fn reason(answer: &Json) -> &str {
    assert_eq!(
        at(answer, "result/isError"),
        &Json::Bool(true),
        "{answer:?}"
    );
    said(answer, "result/structuredContent/reason")
}

fn examples() -> Vec<&'static str> {
    let parts = PAGE.split("```mandate\n").skip(1);
    parts
        .map(|part| part.split("```").next().unwrap())
        .collect()
}

#[test]
fn every_example_of_the_page_compiles() {
    let examples = examples();
    assert_eq!(examples.len(), 2);
    assert_eq!(PAGE.matches("```").count(), 4, "a block that is no example");
    for example in examples {
        if let Err(problems) = compile_text(example.as_bytes()) {
            panic!("{problems:#?}");
        }
    }
}

#[test]
fn the_page_names_every_function_and_stays_short() {
    for (library, functions) in LIBRARIES {
        assert!(PAGE.contains(library), "{library}");
        for function in functions {
            let is_there = ["`{}`", "{}("].map(|form| PAGE.contains(&form.replace("{}", function)));
            assert!(is_there.contains(&true), "{function}");
        }
    }
    assert!(PAGE.len() < 16_000);
}

#[test]
fn an_older_client_opens_a_session_and_a_new_one_names_its_version() {
    let folder = Folder::new();
    let list = r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#;
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let input = format!("{list}\n\n{LEGACY}\r\n{note}\n{list}");
    let answers = talk(&mut Made::default(), &folder, input.as_bytes());
    assert_eq!(answers.len(), 3);
    assert_eq!(said(&answers[0], "error/code"), "-32022");
    assert_eq!(said(&answers[0], "error/data/supported/0"), "2026-07-28");
    assert_eq!(said(&answers[1], "result/protocolVersion"), "2025-06-18");
    assert_eq!(said(&answers[2], "id"), "a");
    assert_eq!(said(&answers[2], "result/tools/0/name"), "spec");
    assert_eq!(text(at(&answers[2], "result"), "resultType"), None);

    let new = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#;
    let other = new.replace("2026-07-28", "2031-01-01");
    let discover = r#"{"jsonrpc":"2.0","id":8,"method":"server/discover"}"#;
    let input = format!("{discover}\n{new}\n{other}\n");
    let answers = talk(&mut Made::default(), &folder, input.as_bytes());
    assert_eq!(
        said(&answers[0], "result/supportedVersions/4"),
        "2024-11-05"
    );
    assert_eq!(said(&answers[1], "result/resultType"), "complete");
    assert_eq!(said(&answers[1], "result/cacheScope"), "public");
    let meta = at(&answers[1], "result/_meta");
    let Json::Object(meta) = meta else {
        panic!("{meta:?}")
    };
    assert_eq!(
        said(&meta["io.modelcontextprotocol/serverInfo"], "name"),
        "mandate"
    );
    assert_eq!(said(&answers[2], "error/data/requested"), "2031-01-01");
}

#[test]
fn a_line_that_is_no_request_gets_its_error_and_the_next_one_is_read() {
    let folder = Folder::new();
    let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
    let long = "x".repeat(lines::MOST + 1);
    let deep = "[".repeat(100_000);
    let input = format!(
        "{LEGACY}\n{{\n[]\n{{\"id\":3,\"method\":\"ping\"}}\n{{\"jsonrpc\":\"2.0\",\"id\":[],\"method\":\"ping\"}}\n{long}\n{deep}\n{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"resources/list\"}}\n{ping}\n"
    );
    let mut input = input.into_bytes();
    input.extend_from_slice(b"\xff\n");
    let answers = talk(&mut Made::default(), &folder, &input);
    let codes: Vec<_> = answers
        .iter()
        .map(|answer| match answer {
            Json::Object(all) if all.contains_key("error") => said(answer, "error/code"),
            _ => "ok",
        })
        .collect();
    assert_eq!(
        codes,
        [
            "ok", "-32700", "-32600", "-32600", "-32600", "-32600", "-32700", "-32601", "ok",
            "-32700"
        ]
    );
}

#[test]
fn a_long_line_is_not_kept() {
    let mut input = &b"abcd\nabcde\n\nab"[..];
    let mut all = Vec::new();
    while let Some(line) = lines::next(&mut input, 4).unwrap() {
        all.push(line);
    }
    let bytes = |text: &str| Line::Bytes(text.as_bytes().to_vec());
    assert_eq!(
        all,
        [bytes("abcd"), Line::TooLong(5), bytes(""), bytes("ab")]
    );
}

#[test]
fn no_tool_decides_and_the_server_says_so() {
    let folder = Folder::new();
    let mut desk = Made::default();
    let names: Vec<_> = super::tools::list_names();
    assert_eq!(
        names,
        ["spec", "check", "save", "test", "start", "watch", "status"]
    );
    for asked in [
        "approve",
        "decline",
        "decide",
        "answer",
        "bind",
        "key_new",
        "secret",
        "reconcile",
        "erase",
        "lift",
        "",
    ] {
        let answer = call(&mut desk, &folder, asked, object([]));
        assert_eq!(said(&answer, "error/code"), "-32602");
        let told = said(&answer, "error/message");
        assert!(
            told.contains("a person does that in their own terminal"),
            "{told}"
        );
    }
    assert!(INSTRUCTIONS.contains("No tool here approves"));
    assert!(PAGE.contains("No tool does that for them"));
    for extra in ["approve", "decision", "yes"] {
        let arguments = Json::Object(
            [
                ("file".to_owned(), word("a.mdt")),
                (extra.to_owned(), Json::Bool(true)),
            ]
            .into(),
        );
        assert_eq!(
            reason(&call(&mut desk, &folder, "start", arguments)),
            "arguments"
        );
    }
    assert!(desk.starts.is_empty());
}

#[test]
fn spec_gives_the_page() {
    let answer = call(&mut Made::default(), &Folder::new(), "spec", object([]));
    assert_eq!(said(&answer, "result/content/0/text"), PAGE);
}

#[test]
fn check_says_where_each_problem_is_and_what_to_change() {
    let folder = Folder::new();
    let mut desk = Made::default();
    let good = call(
        &mut desk,
        &folder,
        "check",
        object([("program", word(PROGRAM))]),
    );
    let good = done(&good);
    assert_eq!(at(good, "ok"), &Json::Bool(true));
    assert_eq!(said(good, "owner"), "clerk");
    assert_eq!(said(good, "inputs/0/class"), "internal");
    assert_eq!(said(good, "parameters/limit"), "Option<Money<TRY>>");
    assert_eq!(said(good, "ignored/0/reason"), "only a test");

    let bad = PROGRAM
        .replace("as: Row", "as: Rows")
        .replace("owner clerk", "owner boss");
    let bad = call(
        &mut desk,
        &folder,
        "check",
        object([("program", word(&bad))]),
    );
    let bad = done(&bad);
    assert_eq!(at(bad, "ok"), &Json::Bool(false));
    let Json::List(problems) = at(bad, "problems") else {
        panic!("{bad:?}")
    };
    assert_eq!(problems.len(), 2, "{problems:?}");
    let lines: Vec<_> = problems.iter().map(|one| said(one, "line")).collect();
    assert_eq!(lines, ["9", "13"]);
    for problem in problems {
        assert!(!said(problem, "change").is_empty());
        assert!(!said(problem, "text").is_empty());
    }
    let both = call(&mut desk, &folder, "check", object([]));
    assert_eq!(reason(&both), "arguments");
    assert!(folder.files().is_empty());
}

#[test]
fn save_never_changes_a_file_that_is_there() {
    let folder = Folder::new();
    let mut desk = Made::default();
    let save = |desk: &mut Made, program: &str| {
        let arguments = object([("name", word("small")), ("program", word(program))]);
        call(desk, &folder, "save", arguments)
    };
    assert_eq!(said(done(&save(&mut desk, PROGRAM)), "file"), "small.mdt");
    let first = fs::read(folder.0.join("small.mdt")).unwrap();
    assert!(first.starts_with(PROGRAM.as_bytes()));
    let same = save(&mut desk, PROGRAM);
    assert_eq!(at(done(&same), "saved"), &Json::Bool(false));

    let next = PROGRAM.replace("a.csv", "b.csv");
    let second = save(&mut desk, &next);
    assert_eq!(said(done(&second), "file"), "small-v2.mdt");
    assert_eq!(said(done(&second), "previous"), "small.mdt");
    assert_eq!(fs::read(folder.0.join("small.mdt")).unwrap(), first);
    assert_eq!(folder.files(), ["small-v2.mdt", "small.mdt"]);
    let before = desk.locked.last().unwrap().as_ref().unwrap();
    assert!(before.ends_with("small.mdt"));
    fs::remove_file(folder.0.join("small.mdt")).unwrap();
    assert_eq!(
        said(done(&save(&mut desk, PROGRAM)), "file"),
        "small-v3.mdt"
    );
}

#[test]
fn save_takes_only_a_program_without_problems_under_a_plain_name() {
    let folder = Folder::new();
    let mut desk = Made::default();
    for name in [
        "", "../a", "a/b", "A", "nul", "com1", ".a", "a.b", "a b", "/etc/a", "c:a",
    ] {
        let arguments = object([("name", word(name)), ("program", word(PROGRAM))]);
        let answer = call(&mut desk, &folder, "save", arguments);
        assert_eq!(reason(&answer), "file_name", "{name}");
    }
    let trailer = format!("{PROGRAM}--- mandate portable 1.0\n{{}}\n");
    let broken = PROGRAM.replace("owner clerk", "owner boss");
    for (program, why) in [
        (trailer.as_str(), "trailer"),
        (broken.as_str(), "has_problems"),
        ("{}", "not_text"),
    ] {
        let arguments = object([("name", word("a")), ("program", word(program))]);
        let answer = call(&mut desk, &folder, "save", arguments);
        assert_eq!(reason(&answer), why);
    }
    assert!(folder.files().is_empty());
}

#[test]
fn a_path_stays_in_the_folder_and_off_hidden_files() {
    let folder = Folder::new();
    fs::write(folder.0.join("small.mdt"), PROGRAM).unwrap();
    fs::write(folder.0.join(".hidden"), "made-up").unwrap();
    fs::create_dir(folder.0.join("samples")).unwrap();
    fs::write(folder.0.join("samples/list.csv"), "no\n1\n").unwrap();
    let bad = [
        "../x",
        "/etc/passwd",
        ".hidden",
        "samples/../small.mdt",
        "",
        "C:\\x",
    ];
    #[cfg(unix)]
    {
        let outside = Folder::new();
        std::os::unix::fs::symlink(&outside.0, folder.0.join("link")).unwrap();
        std::os::unix::fs::symlink(folder.0.join(".hidden"), folder.0.join("seen")).unwrap();
        let mut desk = Made::default();
        for path in ["seen", "link"] {
            assert_eq!(reason(&test(&mut desk, &folder, path)), "outside_folder");
        }
    }
    fn test(desk: &mut Made, folder: &Folder, path: &str) -> Json {
        let parameters = object([
            ("day", word("2026-12-31")),
            ("limit", word("750.00 TRY")),
            ("rate", Json::Number("0.50".to_owned())),
        ]);
        let arguments = object([
            ("file", word("small.mdt")),
            ("parameters", parameters),
            ("samples", object([("list", word(path))])),
        ]);
        call(desk, folder, "test", arguments)
    }
    let mut desk = Made::default();
    for path in bad {
        let answer = test(&mut desk, &folder, path);
        assert_eq!(reason(&answer), "outside_folder", "{path}");
    }
    assert_eq!(
        reason(&test(&mut desk, &folder, "samples/no.csv")),
        "missing_file"
    );
    let parameters = object([
        ("day", word("2026-12-31")),
        ("limit", Json::Null),
        ("rate", word("1")),
    ]);
    let none = object([("file", word("small.mdt")), ("parameters", parameters)]);
    let answer = call(&mut desk, &folder, "test", none);
    assert_eq!(reason(&answer), "samples");
    assert!(desk.tests.is_empty());
    let answer = test(&mut desk, &folder, "samples/list.csv");
    assert_eq!(said(done(&answer), "state"), "succeeded");
    assert!(desk.tests[0].samples["list"].ends_with("list.csv"));
    assert_eq!(
        desk.tests[0].parameters.to_canonical(),
        r#"{"day":{"$date":"2026-12-31"},"limit":{"$some":{"$currency":"TRY","$money":"750"}},"rate":{"$dec":"0.5"}}"#
    );
}

#[test]
fn start_passes_on_that_a_person_has_to_approve() {
    let folder = Folder::new();
    fs::write(folder.0.join("small.mdt"), PROGRAM).unwrap();
    let mut desk = Made::default();
    let start = |desk: &mut Made, day: Json| {
        let limit = ("limit", Json::Null);
        let parameters = object([("day", day), limit, ("rate", word("0.5"))]);
        let arguments = object([("file", word("small.mdt")), ("parameters", parameters)]);
        call(desk, &folder, "start", arguments)
    };
    let answer = start(&mut desk, word("2026-12-31"));
    assert_eq!(reason(&answer), "package_not_approved");
    assert_eq!(desk.starts[0].mode, "supervised");
    let answer = start(&mut desk, word("31.12.2026"));
    assert_eq!(reason(&answer), "parameters");
    assert!(said(&answer, "result/content/0/text").contains("2026-12-31"));
    let test = object([("file", word("small.mdt")), ("mode", word("test"))]);
    assert_eq!(
        reason(&call(&mut desk, &folder, "start", test)),
        "arguments"
    );
    assert_eq!(desk.starts.len(), 1);
}

#[test]
fn watch_waits_for_news_and_no_longer() {
    let folder = Folder::new();
    let mut desk = Made {
        states: vec!["running", "running", "waiting"],
        ..Made::default()
    };
    let run = |more: Vec<(&str, Json)>| {
        let all = more.into_iter().chain([("run", word("r1"))]);
        Json::Object(all.map(|(name, value)| (name.to_owned(), value)).collect())
    };
    let answer = call(&mut desk, &folder, "watch", run(Vec::new()));
    assert_eq!(said(done(&answer), "state"), "waiting");
    let none = Json::Number("0".to_owned());
    let known = run(vec![("state", word("waiting")), ("seconds", none)]);
    let answer = call(&mut desk, &folder, "watch", known);
    assert_eq!(said(done(&answer), "state"), "waiting");
    let other = call(&mut desk, &folder, "status", object([("run", word("no"))]));
    assert_eq!(reason(&other), "unknown_run");
    let all = call(&mut desk, &folder, "status", object([]));
    assert_eq!(at(done(&all), "runs"), &Json::List(Vec::new()));
}
