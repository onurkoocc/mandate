//! What a program asks the core for, and what becomes of the answers.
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

use eval_core::{Script, compiled, file, gives, result, run_of, unchecked};
use mandate_card::Sight;
use mandate_engine::seam::Ended;
use mandate_lang::ir::Class;
use mandate_runtime::Value;

const HEAD: &str = "mandate @ 1.0\nmodule test.case @ 1.0\n";

const CLAIMS: &str = "use adapters.csv.{read_csv}
role owner \"Owner\"
role clerk \"Clerk\"
input claims: File \"Claims\" class internal
output out: Folder \"Results\"
type State = enum { open \"Açık\", shut }
type Claim = {
  no: Text \"No\" where len(no) > 1,
  day: Option<Date> \"Day\",
  amount: Money \"Amount\" currency \"Unit\",
  fee: Money<TRY> \"Fee\",
  state: State \"State\",
}
";

const FILE: &str = r#"{"file":"claims.csv","columns":["No","Day","Amount","Unit","Fee","State","Other"],"rows":[
 {"No":"A-1","Day":"2026-12-25","Amount":"10.50","Unit":"USD","Fee":"1","State":"Açık","Other":"x"},
 {"No":"A","Day":null,"Amount":"1","Unit":"TRY","Fee":"1","State":"shut"},
 {"No":"A-3","Day":"soon","Amount":"1","Unit":"TRY","Fee":"1","State":"shut"},
 {"No":"A-4","Day":"","Amount":"1.555","Unit":"TRY","Fee":"1","State":"shut"},
 {"No":"A-5","Day":null,"Amount":"1","Unit":"TRY","Fee":"1 USD","State":"shut"},
 {"No":"A-6","Day":null,"Amount":"1","Unit":null,"Fee":"1","State":"shut"},
 {"No":"A-7","Day":null,"Amount":7,"Unit":"TRY","Fee":"2 TRY","State":"shut"}]}"#;

fn claims(uses: &str, caps: &str, budget: &str, returns: &str, body: &str) -> String {
    format!(
        "{HEAD}{uses}{CLAIMS}workflow Case() -> {returns}\n  owner owner\n  \
         caps [fs.read(claims){caps}]\n  budget {{ time: 5m{budget} }}\n{{\n  \
         let c = read_csv(claims, as: Claim)\n{body}\n}}\n"
    )
}

#[test]
fn rows_of_a_file_are_typed_or_rejected_with_a_reason() {
    let source = claims(
        "use std.table.{select}\n",
        "",
        "",
        "Text",
        "  \"{join(select(c.rows, x => \"{x.no} {x.amount} {x.fee} {x.state}\"), \"; \")} | {join(select(c.rejected, x => x.reason), \"; \")}\"",
    );
    let mut core = Script::default().file("claims", FILE);
    assert_eq!(
        gives(&source, "{}", &mut core),
        "\"A-1 10.5 USD 1 TRY Açık; A-7 7 TRY 2 TRY shut | \
         No: the condition of the type does not hold; Day: this is no date; \
         Amount: the amount has more digits than its currency; \
         Fee: the amount has another currency; Amount: the amount has no currency\""
    );
    assert_eq!(core.log, ["read /c read_csv {\"input\":\"claims\"}"]);
}

#[test]
fn a_row_knows_its_place_in_the_file() {
    let source = claims(
        "use std.table.{filter}\n",
        "",
        "",
        "Table<Claim>",
        "  ignore(c.rejected, \"none\")\n  filter(c.rows, x => x.no == \"A-7\")",
    );
    let found = gives(&source, "{}", &mut Script::default().file("claims", FILE));
    assert!(
        found.ends_with("\"$source\":[{\"input\":\"claims\",\"name\":\"claims.csv\",\"row\":8}]}]"),
        "{found}"
    );
}

#[test]
fn an_answer_of_an_adapter_that_does_not_fit_fails_the_read() {
    let source = claims(
        "",
        "",
        "",
        "Int",
        "  ignore(c.rejected, \"none\")\n  len(c.rows)",
    );
    for (answer, wanted) in [
        ("{\"file\":\"a\",\"rows\":[]}", "0"),
        (
            "{\"file\":\"a\",\"rows\":[{\"No\":\"A-1\"}]}",
            "missing_column",
        ),
        (
            "{\"file\":\"a\",\"rows\":[],\"columns\":[\"No\",\"No\"]}",
            "repeated_column",
        ),
        ("{\"rows\":[]}", "adapter_answer"),
        ("{\"file\":\"a\",\"rows\":[],\"more\":1}", "adapter_answer"),
        ("[]", "adapter_answer"),
        ("no", "adapter_answer"),
        ("{\"file\":\"\\ud800\",\"rows\":[]}", "unstorable_result"),
    ] {
        let mut core = Script::default().file("claims", answer);
        assert_eq!(gives(&source, "{}", &mut core), wanted, "{answer}");
    }
}

#[test]
fn a_column_has_one_of_its_names_in_an_answer() {
    let source = claims(
        "use std.table.{select}\n",
        "",
        "",
        "Text",
        "  ignore(c.rejected, \"none\")\n  join(select(c.rows, r => \"{r.no} {r.amount}\"), \", \")",
    );
    let source = source
        .replace("\"No\"", "\"No\" or \"Number\"")
        .replace("currency \"Unit\"", "currency \"Unit\" or \"Currency\"");
    let row = r#""Day":null,"Amount":"5","Fee":"1","State":"shut""#;
    for (names, wanted) in [
        (r#""No":"A-1","Unit":"TRY""#, "\"A-1 5 TRY\""),
        (r#""Number":"A-1","Currency":"USD""#, "\"A-1 5 USD\""),
        (
            r#""No":"A-1","Number":"A-1","Unit":"TRY""#,
            "repeated_column",
        ),
        (
            r#""No":"A-1","Unit":"TRY","Currency":"TRY""#,
            "repeated_column",
        ),
        (r#""Nummer":"A-1","Unit":"TRY""#, "missing_column"),
        (r#""number":"A-1","Unit":"TRY""#, "missing_column"),
        (r#""No":"A-1","Currencies":"TRY""#, "missing_column"),
        (r#"" No ":"A-1","Unit":"TRY""#, "\"A-1 5 TRY\""),
        (r#""No":"A-1","No ":"A-2","Unit":"TRY""#, "repeated_column"),
    ] {
        let answer = format!(r#"{{"file":"a.csv","rows":[{{{names},{row}}}]}}"#);
        let mut core = Script::default().file("claims", &answer);
        assert_eq!(gives(&source, "{}", &mut core), wanted, "{names}");
    }
}

#[test]
fn a_sheet_that_the_program_does_not_name_is_named_by_the_answer() {
    let source = |sheet: &str| {
        let read = "  ignore(c.rejected, \"none\")\n  c.rows";
        let source = claims("", "", "", "Table<Claim>", read);
        let source = source.replace("adapters.csv.{read_csv}", "adapters.excel.{read_sheet}");
        source.replace("read_csv(claims, ", &format!("read_sheet(claims, {sheet}"))
    };
    let row = r#"{"No":"A-1","Day":null,"Amount":"5","Unit":"TRY","Fee":"1","State":"shut"}"#;
    let answer = |sheet: &str| format!(r#"{{"file":"a.xlsx","rows":[{row}]{sheet}}}"#);
    let (none, july) = (answer(""), answer(r#","sheet":"July""#));
    let found = |sheet: &str, answer: &str| {
        let mut core = Script::default().file("claims", answer);
        let found = gives(&source(sheet), "{}", &mut core);
        (found, core.log.join("; "))
    };
    let place = |found: &str| found.contains("\"part\":\"July\"") && found.contains("\"row\":2");
    let (unnamed, log) = found("", &july);
    assert!(place(&unnamed), "{unnamed}");
    assert!(!log.contains("sheet\""), "{log}");
    let (named, log) = found("\"July\", ", &none);
    assert!(place(&named), "{named}");
    assert!(log.contains("July"), "{log}");
    assert_eq!(found("\"July\", ", &july).0, named);
    assert_eq!(found("", &none).0, "adapter_answer");
    assert_eq!(found("\"June\", ", &july).0, "adapter_answer");
    assert_eq!(found("", &answer(r#","sheet":1"#)).0, "adapter_answer");
}

const NOTES: &str = "use adapters.text.{read_text_folder}
role owner \"Owner\"
role clerk \"Clerk\"
input notes: Folder \"Notes\"
type Kind = enum { bill \"Fatura\", other }
type Got = { no: Text where len(no) < 9, n: Int, fee: Option<Money<TRY>>, rate: Dec, kind: Kind }
contract Sure(r: Reading<Document, Got>) {
  accept said \"The number is in the text\" by static mentions(r.row.text, r.value.no)
  accept many \"More than one\" by static r.value.n > 1
}
";

fn notes(uses: &str, asks: &str, returns: &str, body: &str) -> String {
    format!(
        "{HEAD}{uses}{NOTES}workflow Case() -> {returns}\n  owner owner\n  \
         caps [fs.read(notes), model.infer(max_class: confidential)]\n  \
         budget {{ time: 5m, tokens: 100k, spend: 1.00 USD{asks} }}\n{{\n  \
         let d = read_text_folder(notes)\n  ignore(d.rejected, \"none\")\n  \
         let r = infer_each(d.rows, as: Got, give: x => x.text, prompt: \"Read it.\")\n{body}\n}}\n"
    )
}

fn answered() -> Script {
    Script::default()
        .file(
            "notes",
            "{\"texts\":{\"a.txt\":\"No A-1\",\"b.txt\":\"No A-2\",\"c.txt\":\"No A-3\"}}",
        )
        .model(&[
            r#"{"no":"A-1","n":2,"fee":{"amount":"1.50","currency":"TRY"},"rate":"0.5","kind":"bill"}"#,
            r#"{"no":"A-9","n":1,"fee":null,"rate":1,"kind":"other"}"#,
            r#"{"no":"A-3","n":4,"rate":"2.0","kind":"other"}"#,
        ])
}

#[test]
fn a_reading_is_used_once_a_contract_accepts_it() {
    let source = notes(
        "use std.table.{check, infer_each, select}\n",
        "",
        "Text",
        "  ignore(r.failed, \"counted\")\n  let k = check(r.done, Sure)\n  \
         let open = join(select(k.open, x => \"{x.row.row.name}: {join(x.unmet, \", \")}\"), \"; \")\n  \
         \"{join(select(k.accepted, x => \"{x.value.no} {x.value.n} {x.value.rate} {x.value.kind}\"), \"; \")} | {open}\"",
    );
    let mut core = answered();
    let ended = run_of(&compiled(&source), "{}", &mut core).unwrap();
    assert_eq!(
        result(&ended),
        "\"A-1 2 0.5 Fatura; A-3 4 2 other | b.txt: The number is in the text, More than one\""
    );
    assert_eq!(
        core.log,
        [
            "read /d read_text_folder {\"input\":\"notes\"}",
            "infer /r 3",
            "prove /k Sure.said true",
            "prove /k Sure.many true",
            "prove /k Sure.said false",
            "prove /k Sure.many false",
            "prove /k Sure.said true",
            "prove /k Sure.many true",
        ]
    );
    assert_eq!(core.given, ["\"No A-1\"", "\"No A-2\"", "\"No A-3\""]);
    assert_eq!(ended.undecided.len(), 2);
    assert!(
        core.schema.contains("\"enum\":[\"bill\",\"other\"]"),
        "{}",
        core.schema
    );
    assert!(!core.schema.contains("\"number\""), "{}", core.schema);
}

#[test]
fn an_answer_that_does_not_fit_puts_its_row_aside() {
    let source = notes(
        "use std.table.{infer_each, select}\n",
        "",
        "Text",
        "  \"{len(r.done)} {join(select(r.failed, x => x.reason), \"; \")}\"",
    );
    let good = r#"{"no":"1","n":1,"rate":"1","kind":"bill"}"#;
    for (answer, wanted) in [
        (good, "\"1 \""),
        ("no JSON", "\"0 The answer is not JSON.\""),
        (
            "{\"no\":\"\\ud800\"}",
            "\"0 The answer holds text that is damaged.\"",
        ),
        (
            r#"{"no":"1","n":1,"rate":"1"}"#,
            "\"0 A field is missing.\"",
        ),
        (
            r#"{"no":null,"n":1,"rate":"1","kind":"bill"}"#,
            "\"0 A field that must be filled is empty.\"",
        ),
        (
            r#"{"no":"123456789","n":1,"rate":"1","kind":"bill"}"#,
            "\"0 The answer breaks a condition of its type.\"",
        ),
        (
            r#"{"no":"1","n":1.5,"rate":"1","kind":"bill"}"#,
            "\"0 The answer does not fit its type.\"",
        ),
        (
            r#"{"no":"1","n":1,"rate":"1","kind":"Fatura"}"#,
            "\"0 The answer does not fit its type.\"",
        ),
        (
            r#"{"no":"1","n":1,"rate":"1","kind":"bill","fee":{"amount":"1","currency":"USD"}}"#,
            "\"0 The answer does not fit its type.\"",
        ),
        (
            r#"{"no":"1","n":1,"rate":"1","kind":"bill","more":1}"#,
            "\"0 The answer does not fit its type.\"",
        ),
        (
            r#"{"no":{"$inferred":"1"},"n":1,"rate":"1","kind":"bill"}"#,
            "\"0 The answer is not JSON.\"",
        ),
    ] {
        let mut core = Script::default()
            .file("notes", "{\"texts\":{\"a.txt\":\"1\"}}")
            .model(&[answer]);
        assert_eq!(gives(&source, "{}", &mut core), wanted, "{answer}");
    }
}

#[test]
fn a_person_who_answers_on_a_reading_releases_it() {
    let source = notes(
        "use std.table.{ask_each, infer_each, select}\n",
        ", asks: 3",
        "Text",
        "  ignore(r.failed, \"counted\")\n  \
         let a = ask_each(r.done, role: clerk, question: x => \"Is {x.row.name} right?\", answer: Bool, max: 3)\n  \
         join(select(a, x => \"{x.row.value.no} {x.answer}\"), \"; \")",
    );
    let mut core = answered().answer("true").answer("false").answer("true");
    assert_eq!(
        gives(&source, "{}", &mut core),
        "\"A-1 true; A-9 false; A-3 true\""
    );
    assert_eq!(core.log[2], "ask /a/1 clerk: Is a.txt right?");
    assert_eq!(core.log[4], "ask /a/3 clerk: Is c.txt right?");
    let Sight::Row(fields, _) = &core.asks[0].shown[0].value else {
        panic!("{:?}", core.asks[0].shown);
    };
    assert_eq!(fields[0].label, "row");
    assert!(matches!(fields[1].value, Sight::Unaccepted(_)));
}

#[test]
fn a_run_refuses_unaccepted_output_that_no_check_has_refused() {
    let uses = "use std.table.{all, any, ask_each, check, filter, first, group, infer_each, len, match_exact, max, min, select, sort, sum, unique}\nuse adapters.csv.{write_new_csv}\noutput out: Folder \"Results\"\n";
    for (returns, body) in [
        ("Text", "must(first(r.done), \"none\").value.no"),
        ("Got", "must(first(r.done), \"none\").value"),
        ("Table<Reading<Document, Got>>", "r.done"),
        ("Int", "must(first(r.done), \"none\").value.n + 1"),
        ("Bool", "must(first(r.done), \"none\").value.n == 2"),
        ("Bool", "must(first(r.done), \"none\").value.n in [2]"),
        (
            "Int",
            "if must(first(r.done), \"none\").value.n > 0 { 1 } else { 2 }",
        ),
        ("Text", "\"{must(first(r.done), \"none\").value.no}\""),
        ("Int", "len(must(first(r.done), \"none\").value.no)"),
        ("Int", "len(filter(r.done, x => x.value.n > 1))"),
        ("Int", "len(sort(r.done, x => x.value.n))"),
        (
            "Int",
            "len(group(r.done, by: x => x.value.no, as: (k, g) => g))",
        ),
        ("Int", "len(unique(r.done, by: x => x.value.no).kept)"),
        ("Int", "sum(r.done, x => x.value.n)"),
        ("Bool", "is_some(must(first(r.done), \"none\").value.fee)"),
        (
            "Int",
            "len(match_exact(r.done, r.done, left_key: x => x.value.no, right_key: x => x.row.name).matched)",
        ),
        (
            "Int",
            "switch must(first(r.done), \"none\").value.kind { bill => 1, other => 2 }",
        ),
        (
            "Bool",
            "ask(role: owner, question: \"{must(first(r.done), \"none\").value.no}?\", answer: Bool)",
        ),
        (
            "Bool",
            "ask(role: owner, question: must(first(r.done), \"none\").value.no, answer: Bool)",
        ),
        (
            "Int",
            "len(ask_each(r.done, role: owner, question: x => x.value.no, answer: Bool, max: 9))",
        ),
        (
            "Int",
            "len(infer_each(r.done, as: Got, give: x => x.value.no, prompt: \"Again.\").done)",
        ),
        (
            "Receipt",
            "write_new_csv(out, \"a.csv\", select(r.done, x => x.value))",
        ),
        (
            "Receipt",
            "write_new_csv(out, \"a.csv\", select(r.done, x => { no: x.value.no }))",
        ),
        (
            "Receipt",
            "write_new_csv(out, must(first(r.done), \"none\").value.no, [{ a: 1 }])",
        ),
        (
            "Int",
            "if must(first(r.done), \"none\").value.n > 0 { stop \"a\" }\n  1",
        ),
    ] {
        let source = notes(uses, ", asks: 9", returns, &format!("  {body}"));
        let found = run_of(&unchecked(&source), "{}", &mut answered());
        assert_eq!(
            found.map(|e| result(&e)).unwrap_err(),
            "not_accepted",
            "{body}"
        );
    }
}

#[test]
fn a_yes_of_the_model_decides_nothing_before_it_is_accepted() {
    let raw = |body: &str| {
        let source = notes(
            "use std.table.{filter, first}\n",
            "",
            "Int",
            &format!("  ignore(r.failed, \"none\")\n  {body}"),
        )
        .replace("kind: Kind }", "kind: Kind, sure: Bool }");
        let mut core = Script::default()
            .file("notes", "{\"texts\":{\"a.txt\":\"No A-1\"}}")
            .model(&[r#"{"no":"A-1","n":2,"fee":null,"rate":1,"kind":"other","sure":true}"#]);
        run_of(&unchecked(&source), "{}", &mut core).map(|e| result(&e))
    };
    assert_eq!(raw("len(r.done)"), Ok("1".to_owned()));
    for body in [
        "if must(first(r.done), \"none\").value.sure { 1 } else { 2 }",
        "len(filter(r.done, x => x.value.sure))",
        "if not must(first(r.done), \"none\").value.sure { 1 } else { 2 }",
    ] {
        assert_eq!(raw(body), Err("not_accepted".to_owned()), "{body}");
    }
}

const PEOPLE: &str = "role owner \"Owner\"
role clerk \"Clerk\"
type Row = { no: Text \"No\", fee: Money<TRY> \"Fee\" }
contract Fine(rows: Table<Row>, most: Money<TRY>) {
  accept seen \"The owner agrees\" by human.approve(role: owner)
  accept small \"It is small\" by static sum(rows, r => r.fee) <= most
}
";

fn verified(core: &mut Script, most: &str) -> Result<Ended, String> {
    let source = format!(
        "{HEAD}use std.table.{{sum}}\n{PEOPLE}workflow Case(rows: Table<Row>, most: Money<TRY>) -> Table<Row>\n  \
         owner owner\n  caps []\n  budget {{ time: 5m, asks: 1 }}\n{{\n  \
         let v = verify rows against Fine(rows, most)\n  v\n}}\n"
    );
    let input = format!(
        "{{\"rows\":[{{\"no\":\"1\",\"fee\":{{\"$currency\":\"TRY\",\"$money\":\"5\"}}}}],\"most\":{{\"$currency\":\"TRY\",\"$money\":\"{most}\"}}}}"
    );
    run_of(&compiled(&source), &input, core)
}

#[test]
fn a_person_judges_only_what_the_static_criteria_accept() {
    let mut core = Script::default();
    assert_eq!(verified(&mut core, "4").unwrap_err(), "contract_unmet");
    assert_eq!(core.log, ["prove /v Fine.small false"]);

    let mut core = Script::default();
    let ended = verified(&mut core, "5").unwrap();
    assert_eq!(
        core.log,
        ["prove /v Fine.small true", "approve /v:seen owner"]
    );
    assert!(ended.undecided.is_empty());
    let labels: Vec<&str> = core.approvals[0]
        .shown
        .iter()
        .map(|s| s.label.as_str())
        .collect();
    assert_eq!(labels, ["rows", "most"]);

    let mut core = Script {
        refuse: true,
        ..Script::default()
    };
    assert_eq!(verified(&mut core, "5").unwrap_err(), "contract_unmet");
}

#[test]
fn a_write_has_columns_rows_and_the_evidence_that_it_rests_on() {
    let source = format!(
        "{HEAD}use adapters.csv.{{read_csv, write_new_csv}}\nuse adapters.excel.{{sheet, write_new_workbook}}\nuse std.table.{{check, select}}\n{}\
         contract Big(c: Claim) {{ accept big \"It is big\" by static c.fee > 1.00 TRY }}\n\
         workflow Case(day: Date) -> Receipt\n  owner owner\n  caps [fs.read(claims), fs.write_new(out)]\n  budget {{ time: 5m }}\n{{\n  \
         let c = read_csv(claims, as: Claim)\n  let k = check(c.rows, Big)\n  \
         ignore(c.rejected, \"none\")\n  \
         write_new_csv(out, \"small.csv\", select(k.open, x => {{ no: x.row.no, from: x.row.source, day: x.row.day }}))\n  \
         write_new_workbook(out, \"big-{{day}}.xlsx\", [sheet(\"Big\", k.accepted), sheet(\"Notes\", [{{ n: 1, d: 0.5, ok: true }}])])\n}}\n",
        CLAIMS.replace("use adapters.csv.{read_csv}\n", "")
    );
    let mut core = Script::default().file("claims", FILE);
    let input = "{\"day\":{\"$date\":\"2026-12-25\"}}";
    let ended = run_of(&compiled(&source), input, &mut core).unwrap();
    assert_eq!(result(&ended), "receipt 1");
    let [small, big] = ended.writes.as_slice() else {
        panic!("{:?}", ended.writes);
    };
    assert_eq!(small.command, "/3");
    assert_eq!(big.command, "/.result");
    assert_eq!(
        small.params.to_canonical(),
        "{\"columns\":[{\"name\":\"no\",\"type\":\"text\"},{\"name\":\"from\",\"type\":\"text\"},{\"name\":\"day\",\"type\":\"date\"}],\
         \"name\":\"small.csv\",\"output\":\"out\",\"rows\":[{\"day\":\"2026-12-25\",\"from\":\"claims.csv / 2\",\"no\":\"A-1\"}]}"
    );
    assert!(small.evidence.is_empty());
    assert_eq!(big.file, "big-2026-12-25.xlsx");
    let big_params = big.params.to_canonical();
    assert!(
        big_params.contains(
            "{\"Amount\":\"7 TRY\",\"Day\":null,\"Fee\":\"2\",\"No\":\"A-7\",\"State\":\"shut\"}"
        ),
        "{big_params}"
    );
    assert!(
        big_params.contains("{\"currency\":\"TRY\",\"name\":\"Fee\",\"type\":\"money\"}"),
        "{big_params}"
    );
    assert!(
        big_params.contains("{\"d\":\"0.5\",\"n\":1,\"ok\":true}"),
        "{big_params}"
    );
    assert_eq!(big.shown.len(), 2);
}

#[test]
fn a_file_has_the_highest_class_of_what_is_in_it() {
    let write = |sheets: &str| {
        let source = claims(
            "use adapters.excel.{sheet, write_new_workbook}\nuse std.table.{select}\n",
            ", fs.write_new(out)",
            "",
            "Receipt",
            &format!(
                "  ignore(c.rejected, \"none\")\n  write_new_workbook(out, \"a.xlsx\", [{sheets}])"
            ),
        )
        .replace("class internal", "class restricted");
        let mut core = Script::default().file("claims", FILE);
        run_of(&compiled(&source), "{}", &mut core).unwrap().writes[0].class
    };
    let (open, closed) = (
        "sheet(\"Open\", [{ n: 1 }])",
        "sheet(\"Closed\", select(c.rows, x => { no: x.no }))",
    );
    let one = "sheet(\"One\", [{ n: len(c.rows) }])";
    assert_eq!(write(one), Class::Restricted);
    assert_eq!(write(&format!("{open}, {closed}")), Class::Restricted);
    assert_eq!(write(&format!("{closed}, {open}")), Class::Restricted);
}

#[test]
fn data_above_the_class_of_the_program_reaches_no_model_without_a_check() {
    let source = notes("", "", "Int", "  len(r.done)");
    let mut core = answered();
    assert_eq!(
        run_of(&unchecked(&source), "{}", &mut core).map(|e| result(&e)),
        Ok("3".to_owned())
    );
    let source = source.replace("max_class: confidential", "max_class: internal");
    let mut core = answered();
    let found = run_of(&unchecked(&source), "{}", &mut core).map(|e| result(&e));
    assert_eq!(found, Err("class_above_max".to_owned()));
    assert!(core.given.is_empty());
}

#[test]
fn the_names_of_sheets_are_looked_at_when_they_are_whole() {
    let source = |name: &str| {
        format!(
            "{HEAD}use adapters.excel.{{sheet, write_new_workbook}}\nrole owner \"Owner\"\noutput out: Folder \"Results\"\n\
             workflow Case(a: Text) -> Receipt\n  owner owner\n  caps [fs.write_new(out)]\n  budget {{ time: 5m }}\n{{\n  \
             write_new_workbook(out, \"a.xlsx\", [sheet(\"One\", [{{ n: 1 }}]), sheet({name}, [{{ n: 1 }}])])\n}}\n"
        )
    };
    for (given, wanted) in [
        ("Two", "receipt 0"),
        ("ONE", "sheet_name"),
        ("a/b", "sheet_name"),
        ("", "sheet_name"),
    ] {
        let input = format!("{{\"a\":\"{given}\"}}");
        let found = gives(&source("a"), &input, &mut Script::default());
        assert_eq!(found, wanted, "{given}");
    }
}

#[test]
fn a_command_has_the_place_of_its_call_in_the_program() {
    let source = format!(
        "{HEAD}role owner \"Owner\"\nworkflow Case(n: Int) -> Int\n  owner owner\n  caps []\n  budget {{ time: 5m, asks: 4 }}\n{{\n  \
         let a = ask(role: owner, question: \"a\", answer: Int)\n  \
         ignore(ask(role: owner, question: \"b\", answer: Int), \"not used\")\n  \
         if ask(role: owner, question: \"c\", answer: Bool) {{ stop \"end\" }}\n  \
         if n > 0 {{ a + ask(role: owner, question: \"d {{a}}\", answer: Int) }} else {{ 0 }}\n}}\n"
    );
    let run = |n: &str, third: &str| {
        let mut core = Script::default()
            .answer("5")
            .answer("6")
            .answer(third)
            .answer("7");
        let found = gives(&source, &format!("{{\"n\":{n}}}"), &mut core);
        (found, core.log)
    };
    let (found, log) = run("1", "false");
    assert_eq!(found, "12");
    assert_eq!(
        log,
        [
            "ask /a owner: a",
            "ask /1 owner: b",
            "ask /2/.if owner: c",
            "ask /.result/.then/.result/1 owner: d 5",
        ]
    );
    assert_eq!(run("1", "true").0, "stopped: end");
    assert_eq!(run("0", "false").1.len(), 3);
}

#[test]
fn too_many_questions_are_not_begun() {
    let source = file("conformance/run/IR-104/program.mdt");
    let rows = |n: usize| format!("{{\"xs\":[{}]}}", vec!["{\"no\":\"1\"}"; n].join(","));
    let mut core = Script::default().answer("true");
    assert_eq!(gives(&source, &rows(2), &mut core), "too_many_questions");
    assert!(core.log.is_empty());
    assert_eq!(gives(&source, &rows(0), &mut core), "0");
    assert!(core.log.is_empty());
    assert_eq!(gives(&source, &rows(1), &mut core), "1");
}

#[test]
fn the_tour_runs_to_its_two_files() {
    let source = file("vectors/v1/ir/tour.mdt");
    let mut core = Script::default()
        .file("claims", r#"{"file":"claims.csv","rows":[
            {"Claim no":"C00001","Day":"2026-12-21","Amount":"120","Unit":"TRY","Share":"0.5","Person":"1234567890","Urgent":"false"},
            {"Claim no":"C00002","Day":"2026-11-02","Amount":"100","Unit":"USD","Share":null,"Person":null,"Urgent":"true"},
            {"Claim no":"C00002","Day":"2026-11-02","Amount":"100","Unit":"USD","Share":null,"Person":null,"Urgent":"false"},
            {"Claim no":"X","Day":"2026-11-02","Amount":"100","Unit":"USD","Share":null,"Person":null,"Urgent":"false"}]}"#)
        .file("rates", r#"{"file":"rates.csv","rows":[
            {"Unit":"TRY","Month":"2026-12","Rate":"1"},
            {"Unit":"USD","Month":"2026-11","Rate":"2"},
            {"Unit":"EUR","Month":"2026-11","Rate":"3"}]}"#)
        .file("notes", "{\"texts\":{\"a.txt\":\"about C00001\"}}")
        .file("invoices", r#"{"rows":[{"file":"i.xml","invoice_no":"I1","kind":"refund","issue_date":"2026-12-01","seller_vkn":"1234567890","seller_name":"S","iban":null,"buyer_vkn":"1234567891","buyer_name":"B","ettn":"f47ac10b-58cc-4372-a567-0e02b2c3d479","withheld":"0","remarks":["Made up."],"currency":"TRY","net":"1","vat":"0.2","total":"1.2"},{"file":"j.xml"}]}"#)
        .answer("true");
    let input = "{\"today\":{\"$date\":\"2026-12-25\"},\"budget\":null}";
    let ended = run_of(&compiled(&source), input, &mut core).unwrap();
    assert_eq!(result(&ended), "receipt 1");
    let csv = ended.writes[0].params.to_canonical();
    assert!(csv.contains("\"name\":\"claims-2026-12-25.csv\""), "{csv}");
    assert!(
        csv.contains("\"tax\":\"20\"") && csv.contains("\"tax\":\"33.33\""),
        "{csv}"
    );
    let book = ended.writes[1].params.to_canonical();
    assert!(book.contains("{\"no\":\"I1\",\"sign\":-1}"), "{book}");
    assert!(
        book.contains("kind: missing") || book.contains("currency: missing"),
        "{book}"
    );
    assert!(
        core.log
            .iter()
            .any(|l| l.starts_with("approve ") && l.ends_with(":seen chief"))
    );
    assert_eq!(ended.writes[1].evidence.len(), 2);
}

#[test]
fn rows_that_a_contract_accepts_wait_for_a_person() {
    let source = |last: &str| {
        format!(
            "{HEAD}use std.table.{{ask_each, check, match_exact, sum}}\n{PEOPLE}\
             contract Some1(r: Row) {{ accept some \"There is a fee\" by static r.fee > 0.00 TRY }}\n\
             contract Same(a: Row, b: Row) {{ accept same \"One fee\" by static a.fee == b.fee }}\n\
             workflow Case(rows: Table<Row>) -> Int\n  owner owner\n  caps []\n  budget {{ time: 5m, asks: 9 }}\n{{\n  \
             let k = check(rows, Some1)\n  ignore(k.open, \"none\")\n  \
             let m = match_exact(rows, rows, left_key: r => r.no, right_key: r => r.no, accept: Same)\n  \
             ignore(m.ambiguous, \"none\")\n  ignore(m.only_left, \"none\")\n  ignore(m.only_right, \"none\")\n  \
             ignore(m.matched, \"looked at\")\n  ignore(k.accepted, \"looked at\")\n  \
             len(ask_each({last}, role: clerk, question: r => \"Right?\", answer: Bool, max: 9))\n}}\n"
        )
    };
    let fee = "{\"$currency\":\"TRY\",\"$money\":\"5\"}";
    let input =
        format!("{{\"rows\":[{{\"no\":\"1\",\"fee\":{fee}}},{{\"no\":\"2\",\"fee\":{fee}}}]}}");
    let undecided = |last: &str| {
        let mut core = Script::default().answer("true").answer("true");
        run_of(&compiled(&source(last)), &input, &mut core)
            .unwrap()
            .undecided
    };
    let pairs = undecided("k.accepted");
    assert_eq!(pairs.len(), 2, "{pairs:?}");
    let Sight::Fields(pair) = &pairs[0].0 else {
        panic!("{pairs:?}");
    };
    assert_eq!(pair[0].label, "left");
    let Sight::Fields(left) = &pair[0].value else {
        panic!("{pair:?}");
    };
    assert_eq!([&left[0].label, &left[1].label], ["No", "Fee"]);
    assert!(undecided("m.matched").is_empty());
}

#[test]
fn a_large_table_is_done_in_time() {
    let source = format!(
        "{HEAD}use std.table.{{check, group, match_exact, select, sort, sum}}\n{PEOPLE}\
         contract Some1(r: Row) {{ accept some \"There is a fee\" by static r.fee > 0.00 TRY }}\n\
         workflow Case(rows: Table<Row>) -> Int\n  owner owner\n  caps []\n  budget {{ time: 5m }}\n{{\n  \
         let k = check(rows, Some1)\n  ignore(k.open, \"none\")\n  \
         let m = match_exact(k.accepted, rows, left_key: r => r.no, right_key: r => r.no)\n  \
         ignore(m.ambiguous, \"none\")\n  ignore(m.only_left, \"none\")\n  ignore(m.only_right, \"none\")\n  \
         let g = group(sort(m.matched, p => p.left.no), by: p => p.right.no, as: (n, g) => {{ no: n, fee: sum(g, p => p.left.fee) }})\n  \
         len(select(g, r => r.fee))\n}}\n"
    );
    let rows: Vec<String> = (0..10_000)
        .map(|n| format!("{{\"fee\":{{\"$currency\":\"TRY\",\"$money\":\"5\"}},\"no\":\"{n}\"}}"))
        .collect();
    let input = format!("{{\"rows\":[{}]}}", rows.join(","));
    let start = std::time::Instant::now();
    assert_eq!(gives(&source, &input, &mut Script::default()), "10000");
    let spent = start.elapsed();
    assert!(spent < std::time::Duration::from_secs(60), "{spent:?}");
    println!("10000 rows: {spent:?}");
}

const PLACES: &str = "role owner \"Owner\"
output out: Folder \"Results\"
type Power = enum { on, off, result }
type Row = { no: Text }
type Two = { a: Int, b: Int }
contract Seen(n: Int, m: Int) {
  accept fine \"It is fine\" by static n + m > 0
  accept seen \"The owner agrees\" by human.approve(role: owner)
}

workflow Case() -> Receipt
  owner owner
  caps [fs.write_new(out)]
  budget { time: 5m, asks: 99 }
{
  let result = INT
  let core = ask_each([Row { no: TEXT }], role: owner, question: r => \"each\", answer: Int, max: 1)
  let on = switch POWER { on => INT, off => INT + INT, result => 2 * INT }
  let some = switch Some(INT) { Some(x) => x + INT, None => 0 }
  let reason = Two { a: INT, b: INT }
  let question = if BOOL { INT } else {
    let inner = INT
    INT + inner
  }
  let listed = [INT, INT]
  let seen = verify result against Seen(result, INT)
  if HALT { stop \"{TEXT}\" }
  ignore(INT, \"not used\")
  write_new_csv(out, \"{TEXT}{TEXT}.csv\", [Row { no: TEXT }, Row { no: \"{on + some + question + seen}\" }])
  if BOOL {
    ignore(INT, \"not used\")
    write_new_csv(out, \"{TEXT}.csv\", [Row { no: \"{len(core) + len(listed) + reason.a}\" }])
  } else {
    write_new_workbook(out, \"{TEXT}.xlsx\", [
      sheet(\"1{TEXT}\", [Row { no: TEXT }]),
      sheet(\"2{TEXT}\", [Row { no: TEXT }]),
      sheet(\"3{TEXT}\", [Row { no: TEXT }]),
    ])
  }
}
";

/// The program with a question of its own at each word.
fn with_questions(source: &str) -> (String, usize) {
    let types = [
        ("INT", "Int"),
        ("TEXT", "Text"),
        ("BOOL", "Bool"),
        ("POWER", "Power"),
        ("HALT", "Bool"),
    ];
    let (mut out, mut rest, mut n) = (String::new(), source, 0);
    while let Some((at, word, ty)) = types
        .iter()
        .filter_map(|(word, ty)| Some((rest.find(word)?, *word, *ty)))
        .min()
    {
        n += 1;
        out.push_str(&rest[..at]);
        out.push_str(&format!(
            "ask(role: owner, question: \"{word} {n}\", answer: {ty})"
        ));
        rest = &rest[at + word.len()..];
    }
    out.push_str(rest);
    (out, n)
}

#[test]
fn no_two_places_of_a_program_have_one_command() {
    fn answered(ask: &mandate_engine::seam::Ask, yes: &str, power: &str) -> Value {
        use mandate_card::AnswerForm;
        let json = match &ask.answer {
            AnswerForm::Bool => ask.question.starts_with(yes).to_string(),
            AnswerForm::Enum { .. } => format!("{{\"$enum\":\"Power.{power}\"}}"),
            AnswerForm::Text => "\"a\"".to_owned(),
            _ => "1".to_owned(),
        };
        Value::from_json(&eval_core::json(&json)).unwrap()
    }
    let (body, questions) = with_questions(PLACES);
    let source = format!(
        "{HEAD}use adapters.csv.{{write_new_csv}}\nuse adapters.excel.{{sheet, write_new_workbook}}\nuse std.table.{{ask_each}}\n{body}"
    );
    let program = compiled(&source);
    let mut places = std::collections::BTreeMap::new();
    let ways: [fn(&mandate_engine::seam::Ask) -> Value; 5] = [
        |ask| answered(ask, "none", "on"),
        |ask| answered(ask, "none", "off"),
        |ask| answered(ask, "HALT", "result"),
        |ask| answered(ask, "BOOL", "result"),
        |ask| answered(ask, "BOOL", "off"),
    ];
    for way in ways {
        let mut core = Script {
            answers_by: Some(way),
            ..Script::default()
        };
        let ended = run_of(&program, "{}", &mut core);
        let mut once = std::collections::BTreeSet::new();
        let asks = core.asks.iter().map(|a| (&a.command, a.question.clone()));
        let approvals = core
            .approvals
            .iter()
            .map(|a| (&a.command, "seen".to_owned()));
        let ended = ended.into_iter().flat_map(|ended| ended.writes);
        let writes: Vec<_> = ended.map(|w| (w.command, w.operation)).collect();
        let writes = writes
            .iter()
            .map(|(command, name)| (command, format!("{name} {command}")));
        for (command, what) in asks.chain(approvals).chain(writes) {
            assert!(!command.starts_with("/.core/"), "{command}");
            assert!(once.insert(command.clone()), "{command} twice");
            let known = places
                .entry(command.clone())
                .or_insert_with(|| what.clone());
            assert_eq!(*known, what, "{command}");
        }
    }
    assert!(places.len() > questions / 2, "{places:?}");
}
