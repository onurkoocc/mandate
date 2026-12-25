//! Tables that cannot be compared whole: no row is passed over in silence.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use mandate_rehearse::{Comparison, File, Map, compare};

const MAP: &str = r#"{
  "mandate_map": "1",
  "units": {
    "invoice": { "form": "file", "endings": [".xml"], "counts": true },
    "payment": { "form": "row", "first_row": 5 }
  },
  "sets": { "M": "match", "Q": "ask", "A": "alone" },
  "links": true,
  "key": SIDE,
  "result": SIDE
}"#;

const SIDE: &str = r#"{
    "sets": { "M": "M", "Q": "Q", "A": "A" },
    "reason_separator": ", ",
    "reasons": { "The IBAN is*": "iban", "Amount": "amount", "Late, or early": "date" },
    "tables": [{
      "set_column": "Set",
      "units": [{ "column": "Invoice", "of": ["invoice"] }, { "column": "Payment", "of": ["payment"] }],
      "reason_column": "Why",
      "values": [{ "name": "due", "unit": "invoice", "column": "Due", "as": "text" }]
    }]
  }"#;

fn map() -> String {
    MAP.replace("SIDE", SIDE)
}

fn tried(map: &str, key: &str, result: &str) -> Result<Comparison, String> {
    let table = |rows: &str| format!("Set;Invoice;Payment;Why;Due\n{rows}\n");
    let (key, result) = (table(key), table(result));
    let file = |name, text| File {
        name,
        bytes: str::as_bytes(text),
    };
    let map = Map::read(map.as_bytes()).unwrap();
    let (key, result) = (file("key.csv", &key), file("result.csv", &result));
    compare(&map, key, result).map_err(|fault| fault.to_string())
}

fn compared(key: &str, result: &str) -> Comparison {
    tried(&map(), key, result).unwrap()
}

fn refused(key: &str, result: &str, rule: &str) {
    let fault = tried(&map(), key, result).unwrap_err();
    assert!(fault.starts_with(rule), "{fault}");
}

fn kinds(found: &Comparison) -> Vec<String> {
    let of = found.differences.iter();
    of.map(mandate_rehearse::Difference::id).collect()
}

fn unsure(found: &Comparison) {
    assert_eq!(kinds(found), [""; 0]);
    assert_eq!(found.numbers.upper_limit(), None, "{:?}", found.numbers);
}

#[test]
fn two_files_of_one_name_are_refused() {
    let both = "A;jan/a.xml;;;\nA;feb/a.xml;;;\nA;b.xml;;;";
    refused(both, "A;jan/a.xml;;;\nA;b.xml;;;", "same_name: ");
    refused("A;a.xml;;;", both, "same_name: ");
    refused("A;jan/a.xml;;;", "A;feb/a.xml;;;", "same_name: ");
    let same = compared("A;in/jan/a.xml;;;", "A;jan\\a.xml;;;");
    assert!(same.numbers.upper_limit().is_some());
}

#[test]
fn rows_of_two_sheets_or_lists_are_refused() {
    let july = "M;a.xml;list.xlsx / July / 5;;";
    refused(july, "M;a.xml;list.xlsx / August / 5;;", "same_name: ");
    refused(july, "M;a.xml;old-list.xlsx / July / 5;;", "same_name: ");
    let both = "A;;list.xlsx / July / 5;;\nA;;list.xlsx / August / 5;;";
    refused(both, "A;;list.xlsx / July / 5;;", "same_name: ");
    for result in [july, "M;a.xml;1;;", "M;a.xml;in/list.xlsx / July / 5;;"] {
        assert!(
            compared(july, result).numbers.upper_limit().is_some(),
            "{result}"
        );
    }
}

#[test]
fn two_sheets_of_a_list_are_two_units_when_the_map_names_them() {
    let two = r#""payment": { "form": "row", "sheet": "July", "first_row": 5 },
    "refund": { "form": "row", "sheet": "August", "first_row": 3 }"#;
    let map = map()
        .replace(r#""payment": { "form": "row", "first_row": 5 }"#, two)
        .replace(r#"["payment"]"#, r#"["payment", "refund"]"#);
    let key = "M;a.xml;list.xlsx / July / 5;;\nA;;list.xlsx / August / 3;;";
    let found = tried(&map, key, "M;a.xml;list.xlsx / August / 3;;").unwrap();
    assert_eq!(
        kinds(&found),
        [
            "silent_match/refund/1",
            "missing/payment/1",
            "wrong_link/invoice/a.xml"
        ]
    );
    let same = map.replace("August", "July");
    let fault = Map::read(same.as_bytes()).unwrap_err();
    assert!(fault.detail().contains("not told apart"), "{fault}");
}

#[test]
fn an_amount_of_a_group_is_compared_for_the_group() {
    let key = "M;a.xml, b.xml;1;;100";
    let found = compared(key, "M;b.xml, a.xml;1;;999");
    assert_eq!(
        kinds(&found),
        [
            "other_value/invoice/a.xml/due",
            "other_value/invoice/b.xml/due"
        ]
    );
    assert_eq!(found.numbers.errors, 2);
    let found = compared(key, key);
    assert_eq!(found.numbers.values, 2);
    assert!(found.numbers.upper_limit().is_some());
    let found = compared("A;a.xml, b.xml;;;100", "A;a.xml;;;40\nA;b.xml;;;60");
    unsure(&found);
    assert_eq!(found.numbers.uncompared, 2);
    let names = found.uncompared.iter().map(|one| one.unit.to_string());
    let names: BTreeSet<String> = names.collect();
    assert!(names.contains("invoice a.xml") && names.contains("invoice b.xml"));
}

#[test]
fn an_empty_value_is_not_the_word_nothing() {
    let found = compared("A;a.xml;;;nothing", "A;a.xml;;;");
    assert_eq!(kinds(&found), ["other_value/invoice/a.xml/due"]);
    assert_eq!(found.numbers.errors, 1);
}

#[test]
fn partners_that_were_not_compared_keep_the_limit_away() {
    let no_links = map().replace("\"links\": true,", "");
    let fault = Map::read(no_links.as_bytes()).unwrap_err();
    assert!(
        fault.detail().contains("\"links\" of the map is missing"),
        "{fault}"
    );
    let said_no = map().replace("\"links\": true", "\"links\": false");
    let (key, result) = ("M;a.xml;1;;\nM;b.xml;2;;", "M;a.xml;2;;\nM;b.xml;1;;");
    unsure(&tried(&said_no, key, result).unwrap());
    unsure(&compared("M;a.xml;;;\nA;;1;;", "M;a.xml;;;\nA;;1;;"));
}

#[test]
fn a_value_that_only_one_side_says_keeps_the_limit_away() {
    unsure(&compared("A;a.xml;;;", "A;a.xml;;;999"));
    let two = |values: &str| {
        let of = |set: &str| format!(r#""set": "{set}", "sheet": "{set}""#);
        let table = |head: String, values: &str| {
            format!(
                r#"{{ {head}, "units": [{{ "column": "Invoice", "of": ["invoice"] }}]{values} }}"#
            )
        };
        let due =
            r#", "values": [{ "name": "due", "unit": "invoice", "column": "Due", "as": "text" }]"#;
        format!(
            r#"{{ "tables": [{}, {}] }}"#,
            table(of("M"), values),
            table(of("A"), due)
        )
    };
    let side = SIDE.replace("\"reason_column\": \"Why\",", "");
    let map = MAP
        .replace("\"key\": SIDE", &format!("\"key\": {side}"))
        .replace("SIDE", &two(""));
    let sheets = |rows: [&str; 2]| {
        use mandate_files::{CellKind, Column, Language, Others, Sheet, write_workbook};
        use mandate_runtime::{Record, Value};
        let columns: Vec<Column> = [("c0", "Invoice"), ("c1", "Due")]
            .map(|(field, label)| Column {
                field: field.to_owned(),
                label: label.to_owned(),
                others: Others::default(),
                kind: CellKind::Text,
                optional: false,
            })
            .to_vec();
        let rows = rows.map(|row| {
            let (name, due) = row.split_once(' ').unwrap();
            let cell = |field: &str, text: &str| (field.to_owned(), Value::Text(text.to_owned()));
            vec![Value::Record(
                Record::new([cell("c0", name), cell("c1", due)]).unwrap(),
            )]
        });
        let sheets: Vec<Sheet<'_>> = ["M", "A"]
            .into_iter()
            .zip(&rows)
            .map(|(name, rows)| Sheet {
                name,
                columns: &columns,
                rows,
            })
            .collect();
        write_workbook(&sheets, Language::En).unwrap()
    };
    let key = "Set;Invoice;Payment;Due\nM;a.xml;;777\nA;b.xml;;5\n";
    let bytes = sheets(["a.xml 100", "b.xml 5"]);
    let map = map.replace("\"links\": true", "\"links\": false");
    let file = |name, bytes| File { name, bytes };
    let found = compare(
        &Map::read(map.as_bytes()).unwrap(),
        file("key.csv", key.as_bytes()),
        file("result.xlsx", &bytes),
    );
    unsure(&found.unwrap());
}

#[test]
fn a_matched_pair_is_not_counted_twice() {
    let map = map().replace("\"first_row\": 5", "\"first_row\": 5, \"counts\": true");
    let fault = Map::read(map.as_bytes()).unwrap_err();
    assert!(fault.detail().contains("count"), "{fault}");
}

#[test]
fn only_the_rows_of_a_question_are_joined() {
    let join = map().replace(
        "\"set_column\": \"Set\"",
        "\"set_column\": \"Set\", \"join\": true",
    );
    let found = tried(&join, "A;a.xml;;;", "A;a.xml;;;\nA;a.xml;;;").unwrap();
    assert_eq!(kinds(&found), ["twice/invoice/a.xml"]);
    let asked = "Q;a.xml;;amount;\nQ;a.xml;;iban;";
    let found = tried(&join, "Q;a.xml;;amount, iban;", asked).unwrap();
    assert_eq!(kinds(&found), [""; 0]);
    let fixed = map().replace("\"set_column\": \"Set\"", "\"set\": \"A\", \"join\": true");
    let fault = Map::read(fixed.as_bytes()).unwrap_err();
    assert!(fault.detail().contains("\"join\""), "{fault}");
}

#[test]
fn a_pattern_does_not_swallow_the_other_reasons_of_a_cell() {
    let result = "Q;a.xml;;The IBAN is new, Amount;";
    assert_eq!(
        kinds(&compared("Q;a.xml;;iban;", result)),
        ["extra_reason/invoice/a.xml"]
    );
    assert_eq!(kinds(&compared("Q;a.xml;;iban, amount;", result)), [""; 0]);
    let result = "Q;a.xml;;Amount, Late, or early;";
    assert_eq!(kinds(&compared("Q;a.xml;;amount, date;", result)), [""; 0]);
}

#[test]
fn a_name_from_macos_is_the_same_name() {
    let found = compared(
        "A;ü.xml;;;\nA;Ǟệ.xml;;;",
        "A;u\u{308}.xml;;;\nA;A\u{308}\u{304}e\u{323}\u{302}.xml;;;",
    );
    assert_eq!(kinds(&found), [""; 0]);
    assert!(found.numbers.conserved());
}
