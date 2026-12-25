//! What expressions give, and the parameters of a start.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "a test fails by a panic"
)]

mod eval_core;

use std::fmt::Write as _;

use eval_core::{Script, compiled, file, gives, json, result, run_of, unchecked};
use mandate_engine::eval::{bind, written};
use mandate_runtime::{Json, Value};

fn member<'j>(case: &'j Json, name: &str) -> Option<&'j Json> {
    match case {
        Json::Object(members) => members.get(name),
        _ => panic!("an object expected"),
    }
}

fn text<'j>(case: &'j Json, name: &str) -> Option<&'j str> {
    match member(case, name) {
        Some(Json::Text(text)) => Some(text),
        None => None,
        Some(other) => panic!("{name}: {other:?}"),
    }
}

fn cases(path: &str) -> Vec<Json> {
    let document = json(&file(path));
    match member(&document, "cases") {
        Some(Json::List(cases)) => cases.clone(),
        _ => panic!("{path}: no cases"),
    }
}

/// A pure program: its definitions, parameters, type of result and body.
fn program(defs: &str, params: &str, returns: &str, body: &str) -> String {
    let functions = [
        "all", "any", "desc", "filter", "first", "group", "max", "min", "select", "sort", "sum",
    ];
    let used: Vec<&str> = functions
        .into_iter()
        .filter(|name| format!("{defs}{body}").contains(&format!("{name}(")))
        .collect();
    let uses = if used.is_empty() {
        String::new()
    } else {
        format!("use std.table.{{{}}}\n", used.join(", "))
    };
    let checks = ["valid_iban", "valid_tckn", "valid_vkn"];
    let used: Vec<&str> = checks.into_iter().filter(|c| body.contains(c)).collect();
    let checks = if used.is_empty() {
        String::new()
    } else {
        format!("use adapters.tr_checks.{{{}}}\n", used.join(", "))
    };
    format!(
        "mandate @ 1.0\nmodule test.case @ 1.0\n{checks}{uses}\nrole owner \"Owner\"\n{defs}\n\
         workflow Case({params}) -> {returns}\n  owner owner\n  caps []\n  budget {{ time: 5m }}\n\
         {{\n{body}\n}}\n"
    )
}

fn pure(defs: &str, returns: &str, body: &str) -> String {
    gives(
        &program(defs, "", returns, body),
        "{}",
        &mut Script::default(),
    )
}

#[test]
fn templates_write_values_as_the_vectors_say() {
    let source = program(
        "type Choice = enum { pay \"Ödenecek\", wait }",
        "",
        "Bool",
        "true",
    );
    let (program, _) = compiled(&source);
    let mut seen = 0;
    for case in cases("vectors/v1/ir/templates.json") {
        let value = Value::from_json(member(&case, "value").unwrap()).unwrap();
        let found = written(&program, &value).map_err(|fault| fault.name());
        match text(&case, "refused") {
            Some(refused) => assert_eq!(found, Err(refused), "{case:?}"),
            None => assert_eq!(
                found.as_deref(),
                Ok(text(&case, "text").unwrap()),
                "{case:?}"
            ),
        }
        seen += 1;
    }
    assert_eq!(seen, 35);
}

fn type_of(value: &Value) -> String {
    match value {
        Value::Bool(_) => "Bool".to_owned(),
        Value::Int(_) => "Int".to_owned(),
        Value::Dec(_) => "Dec".to_owned(),
        Value::Money(m) => format!("Money<{}>", m.currency()),
        Value::Date(_) => "Date".to_owned(),
        Value::List(_) => "List<Date>".to_owned(),
        _ => "Text".to_owned(),
    }
}

#[test]
fn functions_give_what_the_vectors_say() {
    let mut seen = 0;
    for case in cases("vectors/v1/ir/functions.json") {
        let function = text(&case, "fn").unwrap();
        let Some(Json::List(args)) = member(&case, "args") else {
            panic!("{case:?}");
        };
        let (mut params, mut given, mut call) = (Vec::new(), Vec::new(), Vec::new());
        for (i, arg) in args.iter().enumerate() {
            match arg {
                Json::Text(mode) if ["down", "half_even", "half_up"].contains(&mode.as_str()) => {
                    call.push(mode.clone());
                }
                arg if arg.to_canonical().starts_with("{\"$currency\":\"USD\"}") => {
                    call.push("USD".to_owned());
                }
                arg => {
                    let value = Value::from_json(arg).unwrap();
                    params.push(format!("a{i}: {}", type_of(&value)));
                    given.push(format!("\"a{i}\":{}", arg.to_canonical()));
                    call.push(format!("a{i}"));
                }
            }
        }
        let returns = match function {
            "round" | "ratio" => "Dec",
            "add_days" | "add_months" => "Date",
            "slice" => "Text",
            "portion" => "Money<TRY>",
            "convert" => "Money<USD>",
            "div" | "mod" | "workdays" => "Int",
            "mentions" => "Bool",
            other => panic!("{other}"),
        };
        let body = format!("{function}({})", call.join(", "));
        let source = program("", &params.join(", "), returns, &body);
        let input = format!("{{{}}}", given.join(","));
        let found = gives(&source, &input, &mut Script::default());
        let wanted = text(&case, "canonical").or(text(&case, "refused"));
        assert_eq!(found, wanted.unwrap(), "{case:?}");
        seen += 1;
    }
    assert_eq!(seen, 114);
}

#[test]
fn expressions_give_exact_values() {
    let defs = "const VAT: Dec = 1\n\
                type State = enum { b \"Zebra\", a \"Çay\", c \"Cam\" }\n\
                type R = { n: Int, d: Dec, s: State }\n\
                fn twice(d: Dec) -> Dec { d * 2 }\n\
                fn rows() -> List<R> { [R { n: 1, d: 1, s: State.b }, R { n: 2, d: 0.5, s: State.a }, R { n: 1, d: 3, s: State.c }] }";
    for (returns, body, wanted) in [
        ("Dec", "VAT", "{\"$dec\":\"1\"}"),
        ("Dec", "twice(2)", "{\"$dec\":\"4\"}"),
        ("Dec", "twice(d: 1.5)", "{\"$dec\":\"3\"}"),
        ("Bool", "1 == 1.0 and not (2 in [1, 3])", "true"),
        ("Bool", "false and 1 == div(1, 0)", "false"),
        ("Bool", "true or 1 == div(1, 0)", "true"),
        ("Int", "if false { div(1, 0) } else { 7 }", "7"),
        ("Int", "div(1, 0)", "division_by_zero"),
        ("Int", "div(-7, 2) * 2 + mod(-7, 2)", "-7"),
        ("Int", "9007199254740991 + 1", "overflow"),
        (
            "Money<TRY>",
            "portion(10.00 TRY, 1, 3, half_up)",
            "{\"$currency\":\"TRY\",\"$money\":\"3.33\"}",
        ),
        (
            "Money<USD>",
            "convert(1.00 TRY, 0.125, USD, half_even)",
            "{\"$currency\":\"USD\",\"$money\":\"0.12\"}",
        ),
        (
            "Dec",
            "ratio(1.00 TRY, 4.00 TRY, 2, down)",
            "{\"$dec\":\"0.25\"}",
        ),
        ("Int", "let r = rows()\n sum(r, x => x.n)", "4"),
        ("Dec", "sum(rows(), x => x.d)", "{\"$dec\":\"4.5\"}"),
        (
            "Money<TRY>",
            "sum(filter(rows(), x => x.n > 5), x => 1.00 TRY)",
            "{\"$currency\":\"TRY\",\"$money\":\"0\"}",
        ),
        (
            "List<Int>",
            "select(sort(rows(), x => x.s), x => x.n)",
            "[1,2,1]",
        ),
        (
            "List<Dec>",
            "select(sort(rows(), x => x.n, desc(x => x.d)), x => x.d)",
            "[{\"$dec\":\"3\"},{\"$dec\":\"1\"},{\"$dec\":\"0.5\"}]",
        ),
        (
            "Text",
            "join(select(group(rows(), by: x => x.n, as: (k, g) => { k: k, c: len(g) }), x => \"{x.k}:{x.c}\"), \",\")",
            "\"1:2,2:1\"",
        ),
        ("Option<Int>", "min(rows(), x => x.n)", "{\"$some\":1}"),
        (
            "Option<Int>",
            "max(filter(rows(), x => x.n > 9), x => x.n)",
            "null",
        ),
        (
            "Bool",
            "any(rows(), x => x.n == 2) and all(rows(), x => x.n > 0)",
            "true",
        ),
        (
            "Text",
            "switch must(first(rows()), \"none\").s { a => \"A\", b => \"B\", c => \"C\" }",
            "\"B\"",
        ),
        (
            "Text",
            "let r = must(first(rows()), \"none\")\n \"{r.n} {r.d} {r.s}\"",
            "\"1 1 Zebra\"",
        ),
        (
            "Int",
            "switch max(rows(), x => x.n) { Some(n) => n, None => 0 }",
            "2",
        ),
        (
            "Int",
            "must(first(filter(rows(), x => x.n > 9)), \"no {1 + 1}\").n",
            "stopped: no 2",
        ),
        (
            "Int",
            "if 1 < 2 { stop \"over {VAT}\" }\n 1",
            "stopped: over 1",
        ),
        (
            "Date",
            "last_day(month(\"2028-02\"))",
            "{\"$date\":\"2028-02-29\"}",
        ),
        (
            "Int",
            "days_between(date(\"2026-12-31\"), date(\"2026-12-25\"))",
            "-6",
        ),
        (
            "Text",
            "\"{upper(\"iı\")}{lower(\"Iİ\")}{lower_en(\"I\")}\"",
            "\"İIıii\"",
        ),
        (
            "Bool",
            "valid_vkn(\"1234567890\") and valid_tckn(\"10000000146\")",
            "true",
        ),
        ("Bool", "valid_iban(\"TR330006100519786457841326\")", "true"),
        (
            "R",
            "R { ...must(first(rows()), \"none\"), d: 9 }",
            "{\"d\":{\"$dec\":\"9\"},\"n\":1,\"s\":{\"$enum\":\"State.b\"}}",
        ),
    ] {
        assert_eq!(pure(defs, returns, body), wanted, "{body}");
    }
}

#[test]
fn a_condition_of_a_record_is_kept_wherever_one_is_made() {
    let defs =
        "type R = { low: Int, high: Int where high >= low, share: Option<Dec> where share <= 1 }";
    let made = |fields: &str| pure(defs, "Int", &format!("let r = R {{ {fields} }}\n r.high"));
    assert_eq!(made("low: 1, high: 2, share: None"), "2");
    assert_eq!(made("low: 1, high: 2, share: Some(0.5)"), "2");
    assert_eq!(
        made("low: 1, high: 2, share: Some(1.5)"),
        "refinement_failed"
    );
    assert_eq!(made("low: 3, high: 2, share: None"), "refinement_failed");
}

#[test]
fn a_start_is_held_to_the_parameters() {
    let defs = "type R = { no: Text where len(no) == 3 }\ntype E = enum { a, b }";
    let source = program(
        defs,
        "n: Dec, m: Money<TRY>, rows: Table<R>, e: Option<E>",
        "Dec",
        "n",
    );
    let (program, _) = compiled(&source);
    let start = |n: &str, m: &str, rows: &str, e: &str| {
        let input = format!("{{\"n\":{n},\"m\":{m},\"rows\":{rows},\"e\":{e}}}");
        bind(&program, &json(&input)).map(|bound| bound.to_canonical())
    };
    let lira = "{\"$currency\":\"TRY\",\"$money\":\"1\"}";
    assert_eq!(
        start("1", lira, "[{\"no\":\"abc\"}]", "null").unwrap(),
        format!(
            "{{\"e\":null,\"m\":{lira},\"n\":{{\"$dec\":\"1\"}},\"rows\":[{{\"no\":\"abc\"}}]}}"
        )
    );
    let wrong = Err("wrong_input".to_owned());
    let euro = "{\"$currency\":\"EUR\",\"$money\":\"1\"}";
    assert_eq!(start("1", euro, "[]", "null"), wrong);
    assert_eq!(start("\"1\"", lira, "[]", "null"), wrong);
    assert_eq!(
        start("1", lira, "[{\"no\":\"abc\",\"x\":1}]", "null"),
        wrong
    );
    assert_eq!(start("1", lira, "[{}]", "null"), wrong);
    assert_eq!(
        start("1", lira, "[]", "{\"$some\":{\"$enum\":\"E.c\"}}"),
        wrong
    );
    assert_eq!(start("{\"$inferred\":1}", lira, "[]", "null"), wrong);
    assert_eq!(
        start("1", lira, "[{\"no\":\"ab\"}]", "null"),
        Err("refinement_failed".to_owned())
    );
    let named = |input: &str| bind(&program, &json(input)).unwrap_err();
    assert_eq!(named("{\"n\":1}"), "missing_input");
    assert_eq!(named("{\"n\":1,\"other\":1}"), "unknown_input");
    assert_eq!(named("[]"), "wrong_input");
}

#[test]
fn a_program_that_no_check_has_seen_is_held_to_its_types() {
    for (returns, body, wanted) in [
        ("Int", "\"1\"", "type_error"),
        ("Money<TRY>", "1.00 USD", "currency_mismatch"),
        ("Int", "if 1 { 2 } else { 3 }", "type_error"),
        ("Int", "nothing", "unresolved_name"),
        ("Int", "nothing(1)", "unknown_function"),
        ("R", "R { n: 1 }", "missing_record_field"),
        ("R", "R { n: 1, t: \"a\", z: 1 }", "unknown_record_field"),
        ("R", "R { n: \"a\", t: \"a\" }", "type_error"),
        ("Int", "f(1, 2)", "argument_count"),
        ("Int", "f(m: 1)", "unknown_argument"),
        ("Int", "f(\"a\")", "type_error"),
        ("Text", "\"{None}\"", "type_error"),
        ("Int", "or_else(1, 2)", "type_error"),
        (
            "List<Int>",
            "select([1], x => ask(role: owner, question: \"a\", answer: Int))",
            "not_pure",
        ),
        (
            "Int",
            "f(ask(role: owner, question: 1, answer: Int))",
            "type_error",
        ),
    ] {
        let defs = "type R = { n: Int, t: Text }\nfn f(n: Int) -> Int { n }";
        let program = unchecked(&program(defs, "", returns, body));
        let found = run_of(&program, "{}", &mut Script::default());
        assert_eq!(
            found.map(|ended| result(&ended)).unwrap_err(),
            wanted,
            "{body}"
        );
    }
}

#[test]
fn a_deep_program_ends() {
    let mut defs = String::from("fn f0(n: Int) -> Int { n }\n");
    for i in 1..200 {
        let (open, close) = ("(".repeat(20), " + 0)".repeat(20));
        writeln!(
            defs,
            "fn f{i}(n: Int) -> Int {{ {open}f{}(n){close} }}",
            i - 1
        )
        .unwrap();
    }
    assert_eq!(pure(&defs, "Int", "f199(7)"), "7");
}
