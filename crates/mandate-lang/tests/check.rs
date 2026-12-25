//! What the checks accept and refuse: the vectors, the run cases, both
//! spellings of a program, and programs made to exhaust the check.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "a test fails by a panic"
)]

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use mandate_lang::{Refusal, check, compile_ir, compile_text, read_ir, read_text};
use mandate_runtime::Json;
use mandate_testkit::path;

fn file(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn member<'a>(json: &'a Json, name: &str) -> Option<&'a Json> {
    match json {
        Json::Object(members) => members.get(name),
        _ => None,
    }
}

fn text(json: Option<&Json>) -> Option<&str> {
    match json {
        Some(Json::Text(text)) => Some(text),
        _ => None,
    }
}

fn items(json: Option<&Json>) -> &[Json] {
    match json {
        Some(Json::List(items)) => items,
        _ => panic!("a list expected"),
    }
}

fn from_ir(bytes: &[u8]) -> Result<(), Vec<Refusal>> {
    let program = read_ir(bytes).map_err(|refusal| vec![refusal])?;
    check(&program).map(|_| ())
}

fn from_text(bytes: &[u8]) -> Result<(), Vec<Refusal>> {
    let reading = read_text(bytes).map_err(|refusal| vec![refusal])?;
    check(&reading.program).map(|_| ())
}

fn reason(result: &Result<(), Vec<Refusal>>) -> Option<&'static str> {
    result.as_ref().err().map(|refusals| refusals[0].reason)
}

/// The same program, read from its text and from its IR.
fn both(source: &str) -> Result<(), Vec<Refusal>> {
    let written = from_text(source.as_bytes());
    if let Ok(reading) = read_text(source.as_bytes()) {
        let ir = mandate_lang::to_json(&reading.program).to_canonical();
        let read = from_ir(ir.as_bytes());
        assert_eq!(reason(&written), reason(&read), "text and IR of\n{source}");
    }
    written
}

#[test]
fn every_program_vector() {
    let vectors = file(&path("vectors/v1/ir/programs.json"));
    let vectors = Json::read(&vectors).unwrap();
    let mut different = Vec::new();
    let cases = items(member(&vectors, "cases"));
    for case in cases {
        let mut program = member(case, "program").unwrap().to_canonical();
        if let Some(Json::Number(padding)) = member(case, "padding") {
            program.push_str(&" ".repeat(padding.parse().unwrap()));
        }
        let result = from_ir(program.as_bytes());
        if reason(&result) != text(member(case, "refused")) {
            different.push((text(member(case, "name")), result));
        }
    }
    assert!(cases.len() > 100);
    assert!(different.is_empty(), "{different:#?}");
}

#[test]
fn every_text_vector() {
    let vectors = file(&path("vectors/v1/ir/texts.json"));
    let vectors = Json::read(&vectors).unwrap();
    let mut different = Vec::new();
    for case in items(member(&vectors, "cases")) {
        let Some(source) = text(member(case, "text")) else {
            continue;
        };
        let result = both(source);
        if reason(&result) != text(member(case, "refused")) {
            different.push((text(member(case, "name")), result));
        }
    }
    assert!(different.is_empty(), "{different:#?}");
}

#[test]
fn every_program_of_the_run_cases() {
    let root = path("conformance/run");
    let mut different = Vec::new();
    let mut count = 0;
    for entry in std::fs::read_dir(root).unwrap() {
        let folder = entry.unwrap().path();
        if !folder.is_dir() {
            continue;
        }
        let case = Json::read(&file(&folder.join("case.json"))).unwrap();
        let steps = items(member(&case, "steps"));
        let refused = |action: &str, program: Option<&str>| {
            steps
                .iter()
                .filter(|step| text(member(step, "do")) == Some(action))
                .filter(|step| text(member(step, "program")) == program)
                .find_map(|step| text(member(step, "expect").and_then(|e| member(e, "refused"))))
        };
        let mut compare = |name: &str, wanted: Option<&str>| {
            let path = folder.join(name);
            if path.exists() {
                count += 1;
                let result = if name.ends_with(".json") {
                    from_ir(&file(&path))
                } else {
                    from_text(&file(&path))
                };
                if reason(&result) != wanted {
                    different.push((path, result));
                }
            }
        };
        compare("program.mdt", refused("check", None));
        compare("program.ir.json", refused("start", Some("ir")));
        compare("other.mdt", None);
    }
    assert!(count > 150, "{count} programs");
    assert!(different.is_empty(), "{different:#?}");
}

const HEAD: &str = r#"mandate @ 1.0
module office.made @ 1.0
use std.table.{all, any, ask_each, check, desc, filter, first, group, infer_each, match_exact, max, min, select, sort, sum, unique}
use adapters.csv.{read_csv, write_new_csv}
use adapters.excel.{sheet, write_new_workbook}
use adapters.text.{read_text_folder}
role clerk "Clerk"
input notes: Folder "Notes" class internal
input list: File "List"
input secret: File "Secret" class restricted
output out: Folder "Out"
type Way = enum { pay, wait }
type Row = { no: Text, n: Int, price: Money<TRY>, note: Option<Text> }
type Small = { no: Text, n: Dec }
type Checked = { no: Text, n: Int where n > 0 }
type Got = { no: Text, n: Int, way: Way }
contract Found(e: Reading<Document, Got>) { accept no "It is there" by static mentions(e.row.text, e.value.no) }
contract Same(r: Row, g: Got) { accept n "The numbers agree" by static r.n == g.n }
contract Positive(n: Int) { accept n "It is above zero" by static n > 0 }
fn big(n: Int) -> Bool { n > 10 }
fn copy(g: Got) -> Got { Got { ...g, way: Way.pay } }
"#;

/// A program that reads nothing.
fn pure(params: &str, returns: &str, body: &str) -> String {
    format!(
        "{HEAD}workflow Made({params}) -> {returns}\n owner clerk caps [] budget {{ time: 1m }}\n{{\n{body}\n}}\n"
    )
}

/// A program with rows that a model wrote.
fn model(body: &str) -> String {
    let caps = "fs.read(notes), model.infer(max_class: internal)";
    format!(
        "{HEAD}workflow Made(rows: Table<Row>) -> Int\n owner clerk caps [{caps}] budget {{ time: 1m, tokens: 1k, spend: 1 USD }}\n{{\n let d = read_text_folder(notes)\n ignore(d.rejected, \"none\")\n let r = infer_each(d.rows, as: Got, give: x => x.text, prompt: \"Read.\")\n ignore(r.failed, \"none\")\n{body}\n}}\n"
    )
}

/// Refused with this reason, first of all at this piece of the text.
fn refused(source: &str, reason: &str, at: &str) {
    match both(source) {
        Ok(()) => panic!("accepted, not {reason}:\n{source}"),
        Err(refusals) => {
            let first = &refusals[0];
            assert_eq!(first.reason, reason, "{refusals:#?}\n{source}");
            let place = &source[usize::try_from(first.at.0).unwrap()..];
            assert!(
                place.starts_with(at),
                "{reason} stands at {:?} and not at {at:?}\n{source}",
                place.chars().take(30).collect::<String>()
            );
            assert!(first.message.ends_with('.'), "{}", first.message);
        }
    }
}

fn accepted(source: &str) {
    if let Err(refusals) = both(source) {
        panic!("{refusals:#?}\n{source}");
    }
}

#[test]
fn values_of_one_type() {
    for (params, returns, body) in [
        ("n: Int", "Dec", "n"),
        ("n: Int", "Dec", "if n > 1 { n } else { 0.5 }"),
        ("n: Int", "List<Dec>", "[n, 0.5]"),
        ("n: Int", "Option<Dec>", "Some(n)"),
        ("n: Int, d: Dec", "Bool", "n == d and n < d and d in [n, d]"),
        (
            "m: Money, t: Money<TRY>",
            "Money<TRY>",
            "if m == t { m } else { m + t }",
        ),
        ("m: Money<TRY>, u: Money<USD>", "Bool", "m == u"),
        ("o: Option<Dec>", "Dec", "or_else(o, 1)"),
        (
            "o: Option<Text>",
            "Text",
            "switch o { Some(v) => v, None => stop \"none\" }",
        ),
        ("t: Table<Row>", "List<Row>", "t + []"),
        (
            "t: Table<Row>",
            "Option<Int>",
            "max(filter(t, r => is_some(r.note)), r => r.n)",
        ),
        (
            "t: Table<Row>",
            "List<SourceRef>",
            "select(t, r => r.source)",
        ),
        (
            "t: Table<Row>",
            "Int",
            "len(group(t, by: r => { a: r.no, b: r.n }, as: (k, g) => { a: k.a, b: len(g) }))",
        ),
        (
            "t: Table<Row>",
            "Table<Row>",
            "sort(t, r => r.no, desc(r => r.price))",
        ),
        (
            "n: Int",
            "Way",
            "if n > 1 { Way.pay } else if n > 0 { Way.wait } else { stop \"no\" }",
        ),
        ("r: Row", "Small", "Small { ...r }"),
        ("r: Row", "Text", "{ ...r, n: \"one\" }.n"),
        ("n: Int", "Checked", "Checked { no: \"a\", n: n }"),
    ] {
        accepted(&pure(params, returns, body));
    }
}

#[test]
fn values_of_two_types() {
    for (params, returns, body, reason, at) in [
        ("d: Dec", "Int", "d", "type_error", "d\n"),
        ("d: Dec", "List<Int>", "[1, d]", "type_error", "d]"),
        ("n: Int", "Int", "len([n, \"a\"])", "type_error", "\"a\""),
        (
            "n: Int",
            "Int",
            "if n { 1 } else { 2 }",
            "type_error",
            "n {",
        ),
        ("n: List<Int>", "List<Dec>", "n", "type_error", "n\n"),
        ("n: Int", "Text", "\"{[n]}\"", "type_error", "[n]"),
        ("o: Option<Int>", "Bool", "o == None", "type_error", ""),
        ("o: Option<Int>", "Bool", "o in []", "type_error", ""),
        ("n: Int", "Bool", "is_some(n)", "type_error", "n)"),
        ("n: Int", "Int", "must(n, \"a\")", "type_error", "n,"),
        (
            "m: Money<TRY>, u: Money<USD>",
            "Money",
            "m - u",
            "type_error",
            "",
        ),
        (
            "m: Money<TRY>, u: Money<USD>",
            "Dec",
            "ratio(m, u, 2, down)",
            "type_error",
            "",
        ),
        ("t: Text", "Text", "-t", "type_error", "t\n"),
        ("t: Text", "Int", "t.n", "type_error", ""),
        ("r: Row", "Int", "r.nn", "unknown_record_field", ""),
        ("r: Row", "Small", "{ ...r }", "type_error", "{ ...r"),
        (
            "r: Row",
            "Small",
            "Small { no: r.no }",
            "missing_record_field",
            "Small {",
        ),
        (
            "r: Row",
            "Int",
            "{ ...r, ...r }.n",
            "duplicate_record_field",
            "{ ...r",
        ),
        (
            "r: Row",
            "Int",
            "{ ...r, source: 1 }.n",
            "reserved_field",
            "source",
        ),
        ("n: Int", "Int", "{ ...n }.a", "type_error", "n }"),
        (
            "w: Way",
            "Int",
            "switch w { pay => 1 }",
            "switch_cases",
            "switch",
        ),
        (
            "w: Way",
            "Int",
            "switch w { pay => 1, wait => 2, go => 3 }",
            "unknown_enum_value",
            "go",
        ),
        (
            "w: Way",
            "Int",
            "switch w { Some(a) => 1, None => 2 }",
            "switch_cases",
            "Some",
        ),
        (
            "o: Option<Int>",
            "Int",
            "switch o { a => 1 }",
            "switch_cases",
            "switch",
        ),
        ("n: Int", "Int", "switch n { a => 1 }", "type_error", "n {"),
        (
            "t: Table<Row>",
            "Int",
            "len(filter(t, r => r.n))",
            "type_error",
            "r.n",
        ),
        (
            "t: Table<Row>",
            "Int",
            "sum(t, r => r.no)",
            "type_error",
            "r.no",
        ),
        ("t: Table<Row>", "Int", "sum([], r => r)", "type_error", ""),
        (
            "t: Table<Row>",
            "Int",
            "len(sort(t, r => r.note))",
            "type_error",
            "r =>",
        ),
        (
            "t: Table<Row>",
            "Option<Text>",
            "min(t, r => r.no)",
            "type_error",
            "r =>",
        ),
        (
            "t: Table<Row>",
            "Int",
            "len(group(t, by: r => r, as: (k, g) => 1))",
            "type_error",
            "r,",
        ),
        (
            "n: Int",
            "Int",
            "len(select(n, r => r))",
            "type_error",
            "n,",
        ),
        (
            "n: Int",
            "Int",
            "verify \"a\" against Positive(\"a\")",
            "type_error",
            "\"a\")",
        ),
        (
            "a: Ambiguous<Row, Row>",
            "Text",
            "\"{a.key}\"",
            "type_error",
            "",
        ),
        ("t: Text", "Bool", "mentions(t, true)", "type_error", "true"),
    ] {
        refused(&pure(params, returns, body), reason, at);
    }
}

#[test]
fn what_a_model_wrote() {
    for body in [
        "len(r.done)",
        "len(select(r.done, x => { row: x.row.name, value: x.value }))",
        "let c = check(r.done, Found)\n ignore(c.open, \"no\")\n sum(c.accepted, x => x.value.n)",
        "let c = check(r.done, Found)\n ignore(c.accepted, \"no\")\n len(filter(c.open, x => len(x.unmet) > 0 and len(x.row.row.text) > 1))",
        "ignore(select(r.done, x => x.value), \"left out\")\n 1",
        "let e = must(first(r.done), \"none\")\n let s = verify e against Found(e)\n s.value.n",
        "switch first(r.done) { Some(e) => len(e.row.text), None => 0 }",
        "len(select(r.done, x => copy(x.value)))",
        "len(filter(r.done, x => { a: 1, b: x.value }.a == 1))",
    ] {
        accepted(&model(body));
    }
    for (body, at) in [
        ("sum(r.done, x => x.value.n)", "x.value.n"),
        ("len(sort(r.done, x => x.value.n))", "x =>"),
        (
            "let u = unique(r.done, by: x => x.value.no)\n ignore(u.kept, \"a\")\n len(u.repeated)",
            "x.value.no",
        ),
        (
            "len(group(r.done, by: x => x.value, as: (k, g) => 1))",
            "x.value",
        ),
        (
            "let m = match_exact(rows, r.done, left_key: x => x.no, right_key: x => x.value.no)\n ignore(m.matched, \"a\")\n ignore(m.only_left, \"a\")\n ignore(m.only_right, \"a\")\n len(m.ambiguous)",
            "x.value.no",
        ),
        (
            "len(filter(select(r.done, x => x.value), g => big(g.n)))",
            "n > 10",
        ),
        (
            "len(filter(select(r.done, x => copy(x.value)), g => g.n > 1))",
            "g.n > 1",
        ),
        (
            "len(filter(r.done, x => \"{x.value.no}\" == \"a\"))",
            "x.value.no",
        ),
        ("len(select(r.done, x => \"{x.value.no}\"))", "x.value.no"),
        (
            "switch must(first(r.done), \"none\").value.way { pay => 1, wait => 2 }",
            "must",
        ),
        (
            "let e = must(first(r.done), \"none\")\n verify e against Found(e)\n e.value.n",
            "e.value.n",
        ),
        ("must(first(r.done), \"none\").value.n", "must"),
        (
            "let c = check(r.done, Found)\n ignore(c.accepted, \"no\")\n sum(c.open, x => x.row.value.n)",
            "x.row.value.n",
        ),
        (
            "let e = must(first(r.done), \"none\")\n if len(e.row.text) > 1 { stop \"{e.value.no}\" }\n 1",
            "e.value.no",
        ),
        (
            "len(select(r.done, x => Checked { no: \"a\", n: x.value.n }))",
            "n > 0",
        ),
        (
            "let q = infer_each(r.done, as: Got, give: x => x.value.no, prompt: \"Again.\")\n ignore(q.failed, \"a\")\n len(q.done)",
            "x.value.no",
        ),
    ] {
        refused(&model(body), "not_accepted", at);
    }
    refused(
        &model(
            "let m = match_exact(rows, select(r.done, x => { ...x.value, no: x.row.name }), left_key: x => x.no, right_key: x => x.no)\n ignore(m.matched, \"a\")\n ignore(m.only_left, \"a\")\n ignore(m.only_right, \"a\")\n sum(m.ambiguous, x => sum(x.right, y => y.n))",
        ),
        "not_accepted",
        "y.n",
    );
    refused(
        &model(
            "let m = match_exact(rows, select(r.done, x => Got { ...x.value, no: x.row.name }), left_key: x => x.no, right_key: x => x.no, accept: Same)\n ignore(m.matched, \"a\")\n ignore(m.only_left, \"a\")\n ignore(m.only_right, \"a\")\n len(m.ambiguous)",
        ),
        "not_accepted",
        "g.n",
    );
}

#[test]
fn a_reading_on_either_side_of_a_choice_is_still_a_reading() {
    let read = "must(first(r.done), \"none\").value.n";
    for (one, other) in [("3", read), (read, "3")] {
        let source = model(&format!(
            " let v = if len(d.rows) > 1 {{ {one} }} else {{ {other} }}\n if v > 1 {{ 1 }} else {{ 2 }}"
        ));
        refused(&source, "not_accepted", "v > 1");
    }
    accepted(&model(
        " ignore(r.done, \"a\")\n let v = if len(d.rows) > 1 { 3 } else { 4 }\n if v > 1 { 1 } else { 2 }",
    ));
}

#[test]
fn a_person_releases_the_row() {
    let ask = |then: &str| {
        model(&format!(
            " let a = ask_each(r.done, role: clerk, question: x => \"Is {{x.row.name}} right?\", answer: Bool, max: 5)\n{then}"
        ))
        .replace("time: 1m", "time: 1m, asks: 5")
    };
    accepted(&ask(" sum(filter(a, x => x.answer), x => x.row.value.n)"));
    refused(
        &ask(" len(a) + sum(r.done, x => x.value.n)"),
        "not_accepted",
        "x.value.n",
    );
    for question in ["\"Is {x.value.no} right?\"", "x.value.no"] {
        let source = ask(" len(a)").replace("\"Is {x.row.name} right?\"", question);
        refused(&source, "not_accepted", "x.value.no");
    }
    for question in ["\"Is {e.value.no} right?\"", "e.value.no"] {
        let source = model(&format!(
            " let e = must(first(r.done), \"none\")\n if ask(role: clerk, question: {question}, answer: Bool) {{ 1 }} else {{ 2 }}"
        ))
        .replace("time: 1m", "time: 1m, asks: 1");
        refused(&source, "not_accepted", "e.value.no");
    }
}

#[test]
fn classes() {
    let give = |give: &str, max: &str| {
        model("len(r.done)")
            .replace("x => x.text", give)
            .replace("max_class: internal", &format!("max_class: {max}"))
            .replace("caps [", "caps [fs.read(secret), ")
            .replace(
                " let r =",
                " let s = read_csv(secret, as: Row)\n ignore(s.rejected, \"none\")\n let all = select(d.rows, y => { text: y.text, count: len(s.rows) })\n let r =",
            )
            .replace("infer_each(d.rows", "infer_each(all")
    };
    accepted(&give("x => x.text", "internal"));
    refused(&give("x => x.text", "public"), "class_above_max", "x.text");
    refused(
        &give("x => \"{x.count}\"", "confidential"),
        "class_above_max",
        "\"{x.count}",
    );
    refused(
        &give(
            "x => if any(s.rows, y => y.n > 1) { \"a\" } else { x.text }",
            "confidential",
        ),
        "class_above_max",
        "if any",
    );
}

#[test]
fn files() {
    let write = |table: &str| {
        pure(
            "t: Table<Row>",
            "Receipt",
            &format!("write_new_csv(out, \"a.csv\", {table})"),
        )
        .replace("caps []", "caps [fs.write_new(out)]")
    };
    accepted(&write("t"));
    accepted(&write("[]"));
    accepted(&write("select(t, r => { a: r.source, b: r.note })"));
    refused(&write("select(t, r => r.n)"), "type_error", "select");
    refused(&write("select(t, r => { a: r })"), "type_error", "select");
    refused(&write("1"), "type_error", "1");
    let read = |ty: &str| {
        pure(
            "n: Int",
            "Int",
            &format!("let t = read_csv(list, as: {ty})\n ignore(t.rejected, \"a\")\n len(t.rows)"),
        )
        .replace("caps []", "caps [fs.read(list)]")
        .replace("fn big", "type Deep = { row: Row }\nfn big")
    };
    accepted(&read("Row"));
    refused(&read("Deep"), "type_error", "Deep");
    refused(&read("Int"), "type_error", "Int");
}

#[test]
fn a_sum_says_what_it_adds() {
    let source = pure("t: Table<Row>", "Money<TRY>", "sum(t, r => r.price)");
    let program = read_text(source.as_bytes()).unwrap().program;
    let sums = check(&program).unwrap().sums;
    let place = u32::try_from(source.find("sum(t").unwrap()).unwrap();
    assert_eq!(sums.keys().copied().collect::<Vec<_>>(), [place]);
}

#[test]
fn a_contract_without_a_parameter() {
    let source = pure("n: Int", "Int", "n").replace(
        "fn big",
        "contract None1() { accept a \"A\" by static true }\nfn big",
    );
    refused(&source, "wrong_shape", "contract None1");
}

#[test]
fn every_wrong_name_is_told() {
    let source = pure("n: Int", "Int", "let a = b\n let c = d\n a + c");
    let refusals = from_text(source.as_bytes()).unwrap_err();
    let names: Vec<_> = refusals.iter().filter_map(|r| r.name.as_deref()).collect();
    assert_eq!(names, ["b", "d"]);
}

/// A hostile program ends in good time, whatever the answer.
fn quick(name: &str, source: &str, reason_wanted: Option<&str>) {
    assert!(source.len() <= 1_048_576, "{name}: {}", source.len());
    let start = Instant::now();
    let result = from_text(source.as_bytes());
    let took = start.elapsed();
    println!("{name}: {took:?}");
    assert_eq!(reason(&result), reason_wanted, "{name}: {result:?}");
    assert!(took < Duration::from_secs(60), "{name} took {took:?}");
}

#[test]
fn hostile_programs() {
    let mut twins = String::from("let a0 = { x: 1 }\n");
    let mut deep = String::from("let a0 = { x: 1 }\n");
    let mut sets = String::new();
    for i in 1..2500 {
        let _ = writeln!(twins, "let a{i} = {{ x: a{0}, y: a{0} }}", i - 1);
        let _ = writeln!(deep, "let a{i} = {{ x: a{} }}", i - 1);
        let _ = writeln!(
            sets,
            "let a{i} = unique(t, by: r => r.no)\nignore(a{i}.kept + a{i}.repeated, \"a\")"
        );
    }
    refused(
        &pure("n: Int", "Int", &format!("{twins} 1")),
        "type_error",
        "let a",
    );
    refused(
        &pure("n: Int", "Int", &format!("{deep} 1")),
        "type_error",
        "let a",
    );
    quick(
        "sets",
        &pure("t: Table<Row>", "Int", &format!("{sets} 1")),
        None,
    );

    let mut calls = String::new();
    for i in 0..230 {
        let _ = writeln!(
            calls,
            "fn f{i}(a: Got, b: Got, c: Got, d: Got, e: Got, f: Got) -> Got {{ let x = f{0}(b, c, d, e, f, a)\n let y = f{0}(b, a, c, d, e, f)\n f{0}(x, y, a, b, c, d) }}",
            i + 1
        );
    }
    calls.push_str("fn f230(a: Got, b: Got, c: Got, d: Got, e: Got, f: Got) -> Got { Got { ...a, way: b.way, n: c.n } }\n");
    let body = "let e = must(first(r.done), \"none\").value\n let g = must(first(rows), \"none\")\n let p = Got { no: g.no, n: g.n, way: Way.pay }\n ignore(f0(e, p, Got { ...e, n: 1 }, Got { ...p, no: e.no }, p, p), \"a\")\n 1";
    quick(
        "calls",
        &model(body).replace("fn big", &format!("{calls}fn big")),
        None,
    );

    let mut types = String::new();
    for i in 0..230 {
        let _ = writeln!(
            types,
            "type T{i} = {{ a: T{0}, b: T{0}, c: List<T{0}> }}",
            i + 1
        );
    }
    types.push_str("type T230 = { a: Int }\n");
    quick(
        "types",
        &pure(
            "t: Table<T0>",
            "Int",
            "len(group(t, by: r => r, as: (k, g) => k))",
        )
        .replace("fn big", &format!("{types}fn big")),
        None,
    );

    let fields: Vec<String> = (0..7000).map(|i| format!("f{i}: Int")).collect();
    let reads: Vec<String> = (0..7000).map(|i| format!("w.f{i}")).collect();
    let wide = format!("type Wide = {{ {} }}\nfn big", fields.join(", "));
    quick(
        "fields",
        &pure("w: Wide", "Int", &format!("len([{}])", reads.join(", "))).replace("fn big", &wide),
        None,
    );

    let copies = "Wide { ...w }, ".repeat(500);
    quick(
        "copies",
        &pure("w: Wide", "Int", &format!("len([{copies}])")).replace("fn big", &wide),
        None,
    );

    let mut nested = String::from("t");
    for i in 0..8 {
        nested = format!("select(t, a{i} => {{ x: {nested}, y: a{i} }})");
    }
    quick(
        "nested",
        &pure("t: Table<Row>", "Int", &format!("len({nested})")),
        None,
    );
}

#[test]
fn the_length_of_a_list_a_model_wrote() {
    let long = |body: &str| {
        model(&format!(
            " let g = must(first(r.done), \"none\").value\n ignore(g, \"a\")\n{body}"
        ))
        .replace("as: Got", "as: Long")
        .replace(
            "fn big",
            "type Long = { no: Text, n: Int, items: List<Text> }\ncontract Any(t: Text) { accept a \"It says something\" by static t != \"\" }\nfn count(t: List<Text>) -> Int { sum(t, i => 1) }\nfn big",
        )
    };
    let sets = |call: &str, names: &[&str]| {
        let rest: Vec<String> = names[1..]
            .iter()
            .map(|n| format!(" ignore(m.{n}, \"a\")\n"))
            .collect();
        format!(" let m = {call}\n{} len(m.{})", rest.concat(), names[0])
    };
    let pairs = ["matched", "only_left", "only_right", "ambiguous"];
    let match_exact = |l: &str, r: &str| {
        sets(
            &format!("match_exact({l}, {r}, left_key: x => 1, right_key: x => 1)"),
            &pairs,
        )
    };
    for body in [
        " len(g.items)".to_owned(),
        " sum(g.items, i => 1)".to_owned(),
        " if any(g.items, i => true) { 1 } else { 2 }".to_owned(),
        " if all(g.items, i => false) { 1 } else { 2 }".to_owned(),
        " if is_some(first(g.items)) { 1 } else { 2 }".to_owned(),
        " if is_some(min(g.items, i => 1)) { 1 } else { 2 }".to_owned(),
        " or_else(max(g.items, i => 1), 2)".to_owned(),
        " len(select(g.items, i => 1))".to_owned(),
        " len(filter(g.items, i => true))".to_owned(),
        " len(sort(g.items, i => 1))".to_owned(),
        " len(group(g.items, by: i => 1, as: (k, t) => 1))".to_owned(),
        " len(g.items + [])".to_owned(),
        " count(g.items)".to_owned(),
        " if sum(g.items, i => 1) > 2 { stop \"many\" }\n 1".to_owned(),
        " len(filter(r.done, x => sum(x.value.items, i => 1) > 3))".to_owned(),
        " sum(select(r.done, x => { a: sum(x.value.items, i => 1) }), x => x.a)".to_owned(),
        sets("unique(g.items, by: i => 1)", &["kept", "repeated"]),
        sets("check(g.items, Any)", &["accepted", "open"]),
        match_exact("g.items", "rows"),
        match_exact("rows", "g.items"),
        sets(
            "infer_each(g.items, as: Got, give: x => \"a\", prompt: \"Again.\")",
            &["done", "failed"],
        ),
    ] {
        let result = both(&long(&body));
        assert_eq!(reason(&result), Some("not_accepted"), "{body}: {result:?}");
    }
    accepted(&long(" ignore(select(g.items, i => 1), \"a\")\n 1"));
    accepted(&long(
        " let c = check(r.done, Seen)\n ignore(c.open, \"a\")\n sum(c.accepted, x => count(x.value.items))",
    )
    .replace(
        "fn big",
        "contract Seen(e: Reading<Document, Long>) { accept no \"It is there\" by static mentions(e.row.text, e.value.no) }\nfn big",
    ));
    let ask =
        long(" len(ask_each(g.items, role: clerk, question: x => \"?\", answer: Bool, max: 5))")
            .replace("time: 1m", "time: 1m, asks: 5");
    assert_eq!(reason(&both(&ask)), Some("not_accepted"));
}

#[test]
fn what_restricted_rows_tell() {
    let give = |before: &str, give: &str| {
        model("len(r.done)")
            .replace("x => x.text", give)
            .replace("max_class: internal", "max_class: confidential")
            .replace("caps [", "caps [fs.read(secret), ")
            .replace(
                "fn big",
                "fn count(t: Table<Row>) -> Int { sum(t, i => 1) }\ncontract Known(r: Row) { accept n \"It is known\" by static r.n > 0 }\nfn big",
            )
            .replace(
                " let r =",
                &format!(
                    " let s = read_csv(secret, as: Row)\n ignore(s.rejected, \"none\")\n{before} let r ="
                ),
            )
    };
    let names = "x => join(select(f, q => q.no), \",\")";
    let pick = "any(s.rows, r => r.no == q.no)";
    let rest = |names: &[&str]| -> String {
        names
            .iter()
            .map(|n| format!(" ignore(m.{n}, \"a\")\n"))
            .collect()
    };
    let matched = "match_exact(rows, s.rows, left_key: x => x.no, right_key: x => x.no)";
    for (before, what) in [
        (String::new(), "x => \"{sum(s.rows, r => 1)}\""),
        (
            String::new(),
            "x => \"{sum(filter(s.rows, r => r.no == x.name), r => 1)}\"",
        ),
        (
            String::new(),
            "x => \"{sum(filter(s.rows, r => r.price > 10000.00 TRY), r => 1)}\"",
        ),
        (String::new(), "x => \"{is_some(max(s.rows, r => 1))}\""),
        (String::new(), "x => \"{or_else(min(s.rows, r => 1), 0)}\""),
        (String::new(), "x => \"{count(s.rows)}\""),
        (String::new(), "x => or_else(first(select(s.rows, r => \"a\")), \"b\")"),
        (
            " let f = filter(select(s.rows, r => { a: 1 }), r => true)\n".to_owned(),
            "x => \"{any(f, r => true)}\"",
        ),
        (
            " let f = filter(select(s.rows, r => { a: 1 }), r => true)\n".to_owned(),
            "x => \"{all(f, r => false)}\"",
        ),
        (format!(" let f = filter(rows, q => {pick})\n"), names),
        (format!(" let f = sort(rows, q => {pick})\n"), names),
        (
            format!(" let f = group(rows, by: q => {{ a: {pick} }}, as: (k, g) => {{ no: \"a\" }})\n"),
            names,
        ),
        (
            format!(" let f = group(rows, by: q => {pick}, as: (k, g) => {{ no: \"a\" }})\n"),
            names,
        ),
        (
            format!(" let m = unique(rows, by: q => {pick})\n{} let f = m.kept\n", rest(&["repeated"])),
            names,
        ),
        (
            format!(" let m = {matched}\n{} let f = m.only_left\n", rest(&["matched", "only_right", "ambiguous"])),
            names,
        ),
        (
            format!(" let m = {matched}\n{} let f = select(m.matched, p => p.left)\n", rest(&["only_left", "only_right", "ambiguous"])),
            names,
        ),
        (
            format!(" let m = {matched}\n{} let f = m.only_left\n", rest(&["matched", "only_right", "ambiguous"])),
            "x => \"{sum(f, q => 1)}\"",
        ),
        (
            " let m = check(select(s.rows, q => Row { ...q, no: \"a\" }), Known)\n ignore(m.open, \"a\")\n let f = m.accepted\n".to_owned(),
            names,
        ),
    ] {
        let source = give(&before, what);
        let result = both(&source);
        assert_eq!(
            reason(&result),
            Some("class_above_max"),
            "{before}{what}: {result:?}"
        );
    }
    accepted(&give(
        " let f = filter(rows, q => q.n > 1)\n ignore(s.rows, \"a\")\n",
        names,
    ));
    accepted(&give(
        " let m = check(rows, Known)\n ignore(m.open, \"a\")\n ignore(s.rows, \"a\")\n let f = m.accepted\n",
        names,
    ));
}

#[test]
fn a_name_that_nothing_reads() {
    let rows = |body: &str| pure("t: Table<Row>", "Int", body);
    let sets = "let u = unique(t, by: r => r.no)\n";
    for (body, at) in [
        ("let k = u.kept\n let q = u.repeated\n 1", "let k"),
        ("let a = u.kept + u.repeated\n let q = a\n 1", "let q"),
        (
            "let a = u.kept + u.repeated\n if len(a) > 1 { let b = a\n 1 } else { 2 }",
            "let b",
        ),
    ] {
        refused(&rows(&format!("{sets}{body}")), "set_unused", at);
    }
    accepted(&rows(&format!(
        "{sets}let a = u.kept + u.repeated\n ignore(a, \"a\")\n 1"
    )));
    accepted(&rows("let a = 1\n 2"));
}

#[test]
fn a_contract_that_looks_at_nothing() {
    let free = |test: &str, body: &str| {
        model(body).replace(
            "fn big",
            &format!("contract Free(e: Reading<Document, Got>) {{ accept a \"A thing\" by static {test} }}\nfn big"),
        )
    };
    let verify =
        "let e = must(first(r.done), \"none\")\n let v = verify e against Free(e)\n v.value.n";
    let check =
        "let c = check(r.done, Free)\n ignore(c.open, \"a\")\n sum(c.accepted, x => x.value.n)";
    for body in [verify, check] {
        refused(&free("true", body), "untested_value", "");
        refused(&free("e.row.text != \"\"", body), "untested_value", "");
        accepted(&free("e.value.n > 0", body));
    }
}

#[test]
fn refusals_come_in_good_time() {
    let one = |body: &str| pure("n: Int", "Int", body);
    let wide = |count: usize| -> String {
        let fields: Vec<String> = (0..count).map(|i| format!("f{i}: Int")).collect();
        format!("type Wide = {{ {} }}\nfn big", fields.join(", "))
    };
    let caps: String = "fs.read(list), ".repeat(25_000);
    for (name, source, wanted) in [
        (
            "unknown names",
            one(&format!("len([{}])", "a, ".repeat(35_000))),
            "unresolved_name",
        ),
        (
            "type errors",
            one(&format!("len([{}])", "n + true, ".repeat(10_000))),
            "type_error",
        ),
        (
            "caps",
            one("1").replace("caps []", &format!("caps [{caps}]")),
            "duplicate_item",
        ),
        (
            "wrong fields",
            pure(
                "w: Wide",
                "Int",
                &format!("len([{}])", "w.x, ".repeat(9_000)),
            )
            .replace("fn big", &wide(4_000)),
            "unknown_record_field",
        ),
        (
            "spreads",
            pure(
                "w: Wide",
                "Int",
                &format!("Wide {{ {} }}.f1", "...w, ".repeat(9_000)),
            )
            .replace("fn big", &wide(12_000)),
            "duplicate_record_field",
        ),
        (
            "spreads without a type",
            pure(
                "w: Wide",
                "Int",
                &format!("{{ {} }}.f1", "...w, ".repeat(9_000)),
            )
            .replace("fn big", &wide(12_000)),
            "duplicate_record_field",
        ),
        (
            "switches",
            pure(
                "w: Many",
                "Int",
                &format!("len([{}])", "switch w { v1 => 1 }, ".repeat(2_500)),
            )
            .replace(
                "fn big",
                &format!(
                    "type Many = enum {{ {} }}\nfn big",
                    (0..20_000).map(|i| format!("v{i}, ")).collect::<String>()
                ),
            ),
            "switch_cases",
        ),
    ] {
        quick(name, &source, Some(wanted));
        let start = Instant::now();
        let mut told = vec![compile_text(source.as_bytes()).unwrap_err()];
        if let Ok(reading) = read_text(source.as_bytes()) {
            let ir = mandate_lang::to_json(&reading.program).to_canonical();
            if ir.len() <= 1_048_576 {
                told.push(compile_ir(ir.as_bytes()).unwrap_err());
            }
        }
        for problems in told {
            assert!(problems.len() <= 100, "{name}");
            let size: usize = problems.iter().map(|p| p.message.len()).sum();
            assert!(size < 200_000, "{name}: {size}");
        }
        let took = start.elapsed();
        println!("{name}, placed: {took:?}");
        assert!(took < Duration::from_secs(60), "{name} took {took:?}");
    }
    let names: String = (0..60_000).map(|i| format!("\"a{i:05}\",")).collect();
    let program = read_text(one("n").as_bytes()).unwrap().program;
    let ir = mandate_lang::to_json(&program).to_canonical();
    let uses = format!(
        "\"uses\":[{{\"from\":\"std.table\",\"names\":[{}]}}]",
        names.trim_end_matches(',')
    );
    let ir = ir.replace("\"uses\":[]", &uses);
    let start = Instant::now();
    let problems = compile_ir(ir.as_bytes()).unwrap_err();
    assert_eq!(
        (problems.len(), problems[0].reason),
        (100, "unknown_import")
    );
    let took = start.elapsed();
    println!("names of a use: {took:?}");
    assert!(took < Duration::from_secs(60), "{took:?}");
}
