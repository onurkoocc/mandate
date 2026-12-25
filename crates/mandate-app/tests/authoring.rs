//! The authoring tools through the program itself.
#![cfg(not(target_family = "wasm"))]
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::io::Write as _;
use std::process::Stdio;

use common::{Desk, get, text};
use mandate_app::mcp::PAGE;
use mandate_runtime::Json;

const START: &str = r#"{"id":0,"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"made-up","version":"1"}}}"#;
const PROGRAM: &str = r#"mandate @ 1.0
module office.notes @ 1.0
use std.table.{check, infer_each, select}
use adapters.csv.{read_csv, write_new_csv}
role clerk "Clerk"
input notes: File "Notes"
output reports: Folder "Results"
type Note = { note: Text "Note" }
type Found = { code: Text }
contract IsThere(e: Reading<Note, Found>) {
  accept code "The code is in the note" by static mentions(e.row.note, e.value.code)
}
workflow Notes(day: Date) -> Receipt
  owner clerk
  caps [fs.read(notes), fs.write_new(reports), model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 100k, spend: 1.00 USD }
{
  let n = read_csv(notes, as: Note)
  let read = infer_each(n.rows, as: Found, give: r => r.note, prompt: "Write the code.")
  let ok = check(read.done, IsThere)
  if len(n.rejected) + len(read.failed) + len(ok.open) > 0 { stop "a note is not read" }
  write_new_csv(reports, "codes-{day}.csv", select(ok.accepted, e => e.value))
}
"#;

fn words(all: &[(&str, &str)]) -> Json {
    let all = all.iter();
    Json::Object(
        all.map(|(name, text)| ((*name).to_owned(), Json::Text((*text).to_owned())))
            .collect(),
    )
}

fn call(desk: &Desk, tool: &str, arguments: Json) -> (bool, Json) {
    let object = |all: Vec<(&str, Json)>| {
        let all = all.into_iter();
        Json::Object(all.map(|(name, one)| (name.to_owned(), one)).collect())
    };
    let word = |text: &str| Json::Text(text.to_owned());
    let params = object(vec![("arguments", arguments), ("name", word(tool))]);
    let request = object(vec![
        ("id", Json::Number("1".to_owned())),
        ("jsonrpc", word("2.0")),
        ("method", word("tools/call")),
        ("params", params),
    ]);
    let mut server = desk
        .command(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    writeln!(input, "{START}\n{}", request.to_canonical()).unwrap();
    drop(input);
    let output = server.wait_with_output().unwrap();
    assert!(output.status.success());
    let output = String::from_utf8(output.stdout).unwrap();
    let answer = Json::read(output.lines().last().unwrap().as_bytes()).unwrap();
    let result = get(&answer, "result");
    let is_error = get(result, "isError") == &Json::Bool(true);
    (!is_error, get(result, "structuredContent").clone())
}

#[test]
fn the_examples_of_the_page_are_saved_and_locked() {
    let desk = Desk::new();
    for (name, part) in ["freight", "claims"]
        .iter()
        .zip(PAGE.split("```mandate\n").skip(1))
    {
        let program = part.split("```").next().unwrap();
        let (is_done, said) = call(
            &desk,
            "save",
            words(&[("name", name), ("program", program)]),
        );
        assert!(is_done, "{said:?}");
        desk.ok(&["hash", text(&said, "file")]);
    }
}

#[test]
fn a_model_tests_with_samples_and_recorded_answers() {
    let desk = Desk::new();
    let saved = words(&[("name", "notes"), ("program", PROGRAM)]);
    assert!(call(&desk, "save", saved).0);
    desk.write("samples/notes.csv", "Note\ncode A-1 came\ncode B-2 came\n");
    let answers = |second: &str| {
        format!(
            r#"{{"format":"mandate/recorded/1.0","answers":[{{"give":"code A-1 came","answer":{{"code":"A-1"}}}},{{"give":"code B-2 came","answer":{{"code":"{second}"}}}}]}}"#
        )
    };
    desk.write("samples/right.json", answers("B-2"));
    desk.write("samples/wrong.json", answers("B-3"));
    let test = |answers: &str| {
        let arguments = BTreeMap::from([
            ("file".to_owned(), Json::Text("notes.mdt".to_owned())),
            ("answers".to_owned(), Json::Text(answers.to_owned())),
            ("parameters".to_owned(), words(&[("day", "2026-12-31")])),
            (
                "samples".to_owned(),
                words(&[("notes", "samples/notes.csv")]),
            ),
        ]);
        call(&desk, "test", Json::Object(arguments))
    };
    let (is_done, right) = test("samples/right.json");
    assert!(is_done, "{right:?}");
    assert_eq!(text(&right, "state"), "succeeded", "{right:?}");
    let (is_done, wrong) = test("samples/wrong.json");
    assert!(is_done, "{wrong:?}");
    assert_eq!(text(&wrong, "state"), "failed");
    assert_eq!(text(&wrong, "reason"), "stopped");
    let (is_done, status) = call(&desk, "status", words(&[("run", text(&right, "run"))]));
    assert!(is_done);
    assert!(!status.to_canonical().contains("A-1"));
}
