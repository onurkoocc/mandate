//! Where a refusal points and what it says.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "a test fails by a panic"
)]

use mandate_lang::lock::open_file;
use mandate_lang::{Position, Problem, compile_ir, compile_text, read_text};

const SMALL: &str = r#"mandate @ 1.0
module office.small @ 1.0
use adapters.csv.{read_csv, write_new_csv}
use std.table.{filter, sum}
role clerk "Clerk"
input list: File "List"
output out: Folder "Out"
type Row = { no: Text, day: Date }
workflow Small() -> Receipt
  owner clerk
  caps [fs.read(list), fs.write_new(out)]
  budget { time: 5m }
{
  let t = read_csv(list, as: Row)
  ignore(t.rejected, "none expected")
  write_new_csv(out, "a.csv", filter(t.rows, r => r.no != ""))
}
"#;

fn problem(text: &str) -> Problem {
    compile_text(text.as_bytes()).unwrap_err().remove(0)
}

fn at(line: usize, column: usize) -> Position {
    Position::Line { line, column }
}

#[test]
fn a_text_is_refused_at_its_line_and_character() {
    compile_text(SMALL.as_bytes()).unwrap();
    for (from, to, reason, position) in [
        ("sum}", "sum, filter}", "duplicate_name", at(4, 29)),
        ("role clerk", "role Clerk", "wrong_shape", at(5, 6)),
        ("\"List\"", "\"Çığ\" secret", "syntax", at(6, 24)),
        ("5m", "5", "syntax", at(12, 18)),
        ("  let t", "  5 let t", "dropped_value", at(14, 3)),
        ("\"\")", "1 / 2)", "syntax", at(16, 61)),
        ("\"a.csv\"", "\"\\q\"", "escape", at(16, 23)),
        ("\"a.csv\"", "\"a.csv", "syntax", at(16, 62)),
    ] {
        let got = problem(&SMALL.replacen(from, to, 1));
        assert_eq!((got.reason, &got.position), (reason, &position), "{got:?}");
    }
}

#[test]
fn an_older_text_is_told_the_release() {
    for text in [
        "",
        "component a.b { }",
        "mandate @ 0.8\nmodule a.b @ 1.0 & %",
        "// mandate @ 1.0\nlanguage 0.8",
        "mandate @ 1.0.0",
        "mandates @ 1.0",
    ] {
        let got = problem(text);
        assert_eq!(got.reason, "unsupported_language", "{text}");
        assert!(got.message.contains("release 1.0.0"), "{}", got.message);
    }
    assert_eq!(problem("mandate @ 0.8").name.as_deref(), Some("0.8"));
}

#[test]
fn a_value_of_the_ir_is_named_by_its_path() {
    let program = read_text(SMALL.as_bytes()).unwrap().program;
    let ir = mandate_lang::to_json(&program).to_canonical();
    for (from, to, reason, path) in [
        (
            "\"format\":",
            "\"format\":1,\"x\":",
            "unsupported_format",
            "format",
        ),
        (
            r#""op":"text","value":"""#,
            r#""op":"text","value":4"#,
            "wrong_shape",
            "defs.Small.body.result.args[2].args[1].body.right.value",
        ),
        (
            r#""do":"ignore""#,
            r#""do":"skip""#,
            "unknown_step",
            "defs.Small.body.steps[1]",
        ),
        (
            r#""name":"no""#,
            r#""name":"No""#,
            "wrong_shape",
            "defs.Row.fields[0].name",
        ),
    ] {
        assert!(ir.contains(from), "{from} in {ir}");
        let got = compile_ir(ir.replacen(from, to, 1).as_bytes()).unwrap_err();
        let expected = Position::Member(path.to_owned());
        assert_eq!((got[0].reason, &got[0].position), (reason, &expected));
    }
    let cut = compile_ir(&ir.as_bytes()[..40]).unwrap_err().remove(0);
    assert_eq!((cut.reason, cut.position), ("syntax", at(1, 41)));
}

#[test]
fn a_file_is_refused_at_its_line_or_at_a_member_of_its_portable_part() {
    let file = |rest: &str| {
        let text = format!("{SMALL}--- mandate portable 1.0\n{rest}");
        open_file(text.as_bytes(), &[]).unwrap_err().remove(0)
    };
    let got = file("{\"a\":}\n");
    assert_eq!((got.reason, got.position), ("syntax", at(19, 6)));
    let got = file("{\"format\":\"mandate/portable/1.1\"}\n");
    let expected = Position::Member("format".to_owned());
    assert_eq!((got.reason, got.position), ("unsupported_format", expected));
}

#[test]
fn a_use_that_is_never_called_is_named() {
    let (reading, _) = compile_text(SMALL.as_bytes()).unwrap();
    let dropped: Vec<_> = reading.dropped.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(dropped, ["sum"]);
    let unknown = problem(&SMALL.replace("sum}", "summ}"));
    assert_eq!(unknown.reason, "unknown_import");
}
