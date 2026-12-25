//! The comparison of a finished table with a planned file, on a small month.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use mandate_files::{CellKind, Column, Language, Others, Sheet, write_workbook};
use mandate_rehearse::{Aspect, Comparison, File, Kept, Kind, Map, Sample, changes, compare};
use mandate_runtime::{Currency, Dec, Json, Money, Record, Value};

const MAP: &str = include_str!("map.json");

/// Four invoices that match, one to ask about, one without a payment, and a
/// payment without an invoice.
const KEY: &str = "\
Set;Invoice;No on list;Due;Paid;Currency;Why
MATCHED;a.xml;1;100,00;100,00;TRY;
MATCHED;b.xml;2;200,00;200,00;TRY;
MATCHED;c.xml;3;300,00;300,00;TRY;
MATCHED;d, e.pdf;4;400,00;400,00;USD;
ASK;f.xml;5;500,00;500,01;TRY;amount
ALONE;g.xml;;600,00;;TRY;
ALONE;;6;;700,00;TRY;
;;;2100,00;;TRY;
";

#[derive(Clone)]
struct Made {
    matched: Vec<[&'static str; 4]>,
    asked: Vec<[&'static str; 2]>,
    alone: Vec<[&'static str; 2]>,
}

impl Made {
    fn right() -> Made {
        Made {
            matched: vec![
                ["a.xml", "list.xlsx / July / 5", "100 TRY", "100 TRY"],
                ["b.xml", "list.xlsx / July / 6", "200 TRY", "200 TRY"],
                ["c.xml", "list.xlsx / July / 7", "300 TRY", "300 TRY"],
                ["d, e.pdf", "list.xlsx › July › 8", "400 USD", "400 USD"],
            ],
            asked: vec![[
                "f.xml, list.xlsx / July / 9",
                "The payment is another amount",
            ]],
            alone: vec![["g.xml", "600 TRY"], ["list.xlsx / July / 10", "700 TRY"]],
        }
    }

    fn file(&self) -> Vec<u8> {
        let money = |text: &str| {
            let (amount, currency) = text.split_once(' ').unwrap();
            let currency = Currency::parse(currency).unwrap();
            Value::Money(Money::new(Dec::parse(amount).unwrap(), currency).unwrap())
        };
        let text = |text: &str| Value::Text(text.to_owned());
        let matched = self.matched.iter().map(|[invoice, payment, due, paid]| {
            row(&[text(invoice), text(payment), money(due), money(paid)])
        });
        let asked = self
            .asked
            .iter()
            .map(|[place, why]| row(&[text(place), text(why)]));
        let alone = self
            .alone
            .iter()
            .map(|[place, amount]| row(&[text(place), money(amount)]));
        let total = vec![row(&[text("Matched")])];
        let any = || CellKind::AnyMoney(None);
        let sheets = [
            (
                "Matched",
                columns(&[
                    ("Invoice", CellKind::Text),
                    ("Payment", CellKind::Text),
                    ("To be paid", any()),
                    ("Paid", any()),
                ]),
                matched.collect::<Vec<_>>(),
            ),
            (
                "To ask",
                columns(&[("Where", CellKind::Text), ("Why", CellKind::Text)]),
                asked.collect(),
            ),
            (
                "Alone",
                columns(&[("Where", CellKind::Text), ("Amount", any())]),
                alone.collect(),
            ),
            ("Totals", columns(&[("Sheet", CellKind::Text)]), total),
        ];
        let sheets: Vec<Sheet<'_>> = sheets
            .iter()
            .map(|(name, columns, rows)| Sheet {
                name,
                columns,
                rows,
            })
            .collect();
        write_workbook(&sheets, Language::En).unwrap()
    }

    fn compared(&self) -> Comparison {
        against(KEY, self)
    }
}

fn columns(of: &[(&str, CellKind)]) -> Vec<Column> {
    let of = of.iter().enumerate();
    of.map(|(at, (label, kind))| Column {
        field: format!("c{at}"),
        label: (*label).to_owned(),
        others: Others::default(),
        kind: kind.clone(),
        optional: false,
    })
    .collect()
}

fn row(cells: &[Value]) -> Value {
    let cells = cells.iter().enumerate();
    let cells = cells.map(|(at, cell)| (format!("c{at}"), cell.clone()));
    Value::Record(Record::new(cells).unwrap())
}

fn map() -> Map {
    Map::read(MAP.as_bytes()).unwrap()
}

fn key(text: &str) -> File<'_> {
    File {
        name: "finished.csv",
        bytes: text.as_bytes(),
    }
}

fn planned(bytes: &[u8]) -> File<'_> {
    File {
        name: "planned.xlsx",
        bytes,
    }
}

fn against(finished: &str, made: &Made) -> Comparison {
    compare(&map(), key(finished), planned(&made.file())).unwrap()
}

fn kinds(comparison: &Comparison) -> Vec<String> {
    let of = comparison.differences.iter();
    of.map(mandate_rehearse::Difference::id).collect()
}

fn refused(finished: &str, bytes: &[u8]) -> String {
    let fault = compare(&map(), key(finished), planned(bytes)).unwrap_err();
    fault.to_string()
}

#[test]
fn a_right_result_has_no_difference_and_an_upper_limit() {
    let found = Made::right().compared();
    assert_eq!(kinds(&found), [""; 0]);
    let numbers = &found.numbers;
    assert_eq!((numbers.units, numbers.silent, numbers.errors), (12, 0, 0));
    assert_eq!((numbers.values, numbers.uncompared), (10, 0));
    assert_eq!((numbers.asked_rightly, numbers.asked_needlessly), (2, 0));
    assert!(numbers.conserved());
    let limit = numbers.upper_limit().unwrap();
    assert_eq!(
        limit.documents, 5,
        "the invoice that was asked about is out"
    );
    assert_eq!(limit.to_string(), "60.00 %");
    assert_eq!(found.other_rows_of_key, ["finished.csv, row 9"]);
}

#[test]
fn five_faults_put_into_the_key_come_out_under_their_five_names() {
    let finished = KEY
        .replace(
            "MATCHED;a.xml;1;100,00;100,00;TRY;",
            "ASK;a.xml;1;100,00;100,00;TRY;iban",
        )
        .replace("b.xml;2;200,00", "b.xml;2;200,01")
        .replace("MATCHED;c.xml;3;300,00;300,00;TRY;\n", "")
        .replace(
            "ASK;f.xml;5;500,00;500,01;TRY;amount",
            "MATCHED;f.xml;5;500,00;500,00;TRY;",
        )
        .replace(
            "ALONE;g.xml;;600,00;;TRY;",
            "ALONE;g.xml;;600,00;;TRY;\nALONE;h.xml;;1,00;;TRY;",
        );
    let found = against(&finished, &Made::right());
    assert_eq!(
        kinds(&found),
        [
            "silent_match/invoice/a.xml",
            "silent_match/payment/1",
            "missing/invoice/h.xml",
            "other_value/invoice/b.xml/due",
            "extra/invoice/c.xml",
            "extra/payment/3",
            "needless_question/invoice/f.xml",
            "needless_question/payment/5",
        ]
    );
    assert_eq!(found.numbers.silent, 4);
    assert_eq!(found.numbers.errors, 6);
    assert_eq!(found.numbers.upper_limit(), None);
    let value = &found.differences[3];
    assert_eq!((&*value.key, &*value.result), ("200.01 TRY", "200 TRY"));
    assert_eq!(value.key_places, ["finished.csv, row 3"]);
    assert_eq!(value.result_places, ["planned.xlsx, sheet Matched, row 3"]);
}

#[test]
fn a_changed_link_reason_set_and_repetition_have_their_own_names() {
    let mut made = Made::right();
    made.matched[0][1] = "list.xlsx / July / 6";
    made.matched[1][1] = "list.xlsx / July / 5";
    assert_eq!(
        kinds(&made.compared()),
        [
            "wrong_link/invoice/a.xml",
            "wrong_link/payment/1",
            "wrong_link/invoice/b.xml",
            "wrong_link/payment/2",
            "other_value/payment/1/paid",
            "other_value/payment/2/paid",
        ]
    );

    let mut made = Made::right();
    made.asked[0][1] = "The IBAN is another one";
    assert_eq!(
        kinds(&made.compared()),
        [
            "missing_reason/invoice/f.xml",
            "missing_reason/payment/5",
            "extra_reason/invoice/f.xml",
            "extra_reason/payment/5",
        ]
    );
    assert_eq!(made.compared().numbers.errors, 0, "a person was asked");

    let mut made = Made::right();
    let last = made.matched[2];
    made.matched.push(last);
    let found = made.compared();
    assert_eq!(kinds(&found), ["twice/invoice/c.xml", "twice/payment/3"]);
    assert_eq!((found.numbers.silent, found.numbers.errors), (0, 2));
    assert_eq!(found.numbers.upper_limit(), None);

    let mut made = Made::right();
    made.matched.pop();
    made.alone.push(["d, e.pdf", "400 USD"]);
    made.alone.push(["list.xlsx / July / 8", "400 USD"]);
    let found = made.compared();
    assert_eq!(
        kinds(&found),
        ["missed_match/invoice/d, e.pdf", "missed_match/payment/4"]
    );
    assert_eq!((found.numbers.silent, found.numbers.errors), (0, 2));

    let mut made = Made::right();
    made.asked.clear();
    made.alone.push(["f.xml", "500 TRY"]);
    made.alone.push(["list.xlsx / July / 9", "500.01 TRY"]);
    let found = made.compared();
    assert_eq!(
        kinds(&found),
        ["other_set/invoice/f.xml", "other_set/payment/5"]
    );
    assert_eq!(found.numbers.upper_limit(), None, "nobody was asked");
}

#[test]
fn a_unit_that_is_matched_and_asked_about_is_a_silent_match_when_the_key_asks() {
    let mut made = Made::right();
    made.matched
        .push(["f.xml", "list.xlsx / July / 9", "500 TRY", "500.01 TRY"]);
    let found = made.compared();
    assert_eq!(found.numbers.of(Kind::SilentMatch), 2);
    assert_eq!(found.numbers.of(Kind::TwoSets), 2);
    assert_eq!(found.numbers.of(Kind::Twice), 2);
    assert_eq!(found.numbers.asked_rightly, 0);
}

#[test]
fn the_reasons_of_a_question_may_stand_in_several_rows_but_a_match_may_not() {
    let mut made = Made::right();
    made.asked
        .push(["f.xml, list.xlsx / July / 9", "The IBAN is another one"]);
    let finished = KEY.replace(";amount", ";amount, iban");
    assert_eq!(kinds(&against(&finished, &made)), [""; 0]);
    let joins = MAP.replace(
        "\"set\": \"matched\"",
        "\"set\": \"matched\", \"join\": true",
    );
    let fault = Map::read(joins.as_bytes()).unwrap_err();
    assert!(fault.detail().contains("there twice"), "{fault}");
}

#[test]
fn the_limit_counts_only_the_documents_that_the_program_settled() {
    let mut made = Made::right();
    made.matched.truncate(1);
    made.asked.push(["b.xml, list.xlsx / July / 6", "x"]);
    made.asked.push(["c.xml, list.xlsx / July / 7", "x"]);
    made.asked.push(["d, e.pdf, list.xlsx / July / 8", "x"]);
    let found = made.compared();
    assert_eq!(found.numbers.asked_needlessly, 6);
    assert_eq!(found.numbers.upper_limit().unwrap().documents, 2);

    made.matched.clear();
    made.alone.clear();
    made.asked.push(["a.xml, list.xlsx / July / 5", "x"]);
    made.asked.push(["g.xml, list.xlsx / July / 10", "x"]);
    let found = made.compared();
    assert_eq!(found.numbers.errors, 0);
    assert_eq!(
        found.numbers.upper_limit(),
        None,
        "it settled nothing itself"
    );
}

#[test]
fn a_unit_that_the_key_leaves_open_is_only_looked_for() {
    let finished = KEY.replace("MATCHED;a.xml", "OPEN;a.xml");
    let found = against(&finished, &Made::right());
    assert_eq!(kinds(&found), [""; 0]);
    assert_eq!(found.numbers.open, 2);
    assert_eq!(found.numbers.upper_limit().unwrap().documents, 4);
    let mut made = Made::right();
    made.matched.remove(0);
    assert_eq!(
        kinds(&against(&finished, &made)),
        ["missing/invoice/a.xml", "missing/payment/1"]
    );
}

#[test]
fn what_cannot_be_compared_whole_is_refused_by_name() {
    let right = Made::right().file();
    let other = KEY.replace("ALONE;g.xml", "ALONE;a.xml");
    assert!(refused(&other, &right).starts_with("key_disagrees: invoice a.xml: "));
    let other = KEY.replace("ALONE;g.xml", "LATER;g.xml");
    assert!(refused(&other, &right).starts_with("key_set: finished.csv, row 7: "));
    let other = KEY.replace("g.xml", "g.doc");
    assert!(refused(&other, &right).starts_with("unit_unclear: finished.csv, row 7: "));
    let other = KEY.replace("600,00", "six");
    assert!(refused(&other, &right).starts_with("row_unread: finished.csv, row 7: "));
    assert!(refused(KEY.lines().next().unwrap(), &right).starts_with("key_empty: "));
    assert!(refused(KEY, b"PK").starts_with("file_damaged: planned.xlsx: "));
}

#[test]
fn a_sheet_that_the_map_does_not_name_stops_the_comparison() {
    let right = Made::right().file();
    let less = MAP.replace("\"ignore\": [\"Totals\"]", "\"ignore\": []");
    let map = Map::read(less.as_bytes()).unwrap();
    let fault = compare(&map, key(KEY), planned(&right)).unwrap_err();
    assert_eq!(fault.rule(), "sheet_not_mapped");
    assert!(fault.detail().contains("\"Totals\""), "{fault}");
}

#[test]
fn a_map_with_an_unknown_or_missing_member_is_refused() {
    for (from, to, says) in [
        ("\"links\"", "\"link\"", "unknown member \"link\""),
        ("\"counts\": true", "\"counts\": false", "no unit counts"),
        ("\"open\": \"open\"", "\"open\": \"maybe\"", "is \"maybe\""),
        (
            "\"set\": \"asked\"",
            "\"set\": \"questions\"",
            "no set of the map",
        ),
        ("\"first_row\": 5", "\"first_row\": 0", "counted from 1"),
        (
            "\"of\": [\"invoice\"]",
            "\"of\": [\"bill\"]",
            "names no unit",
        ),
        ("\"as\": \"money\"", "\"as\": \"amount\"", "none of money"),
        (
            "\"sheet\": \"Alone\"",
            "\"sheet\": \"Matched\"",
            "a sheet twice",
        ),
        ("\"set\": \"alone\"", "\"set\": \"open\"", "only the key"),
        (
            "\"invoice\", \"column\": \"To be paid\"",
            "\"payment\", \"column\": \"To be paid\"",
            "only one side has the value \"due\"",
        ),
        (
            "\"reason_column\": \"Why\",\n        \"join\"",
            "\"join\"",
            "only one side has a column of reasons",
        ),
    ] {
        assert!(MAP.contains(from), "{from}");
        let fault = Map::read(MAP.replace(from, to).as_bytes()).unwrap_err();
        assert_eq!(fault.rule(), "map");
        assert!(fault.detail().contains(says), "{fault}");
    }
}

#[test]
fn the_numbers_quote_nothing_of_the_key() {
    let finished = KEY.replace("ALONE;g.xml", "ASK;g.xml");
    let numbers = against(&finished, &Made::right()).numbers.to_json();
    assert_eq!(
        numbers.to_canonical(),
        "{\"asked_needlessly\":0,\"asked_rightly\":2,\"conserved\":true,\"errors\":1,\
         \"kinds\":{\"other_set\":1},\"missing_or_twice\":0,\"open\":0,\"other_rows_of_key\":1,\
         \"other_rows_of_result\":0,\"settled\":5,\"silent\":0,\"to_ask\":3,\"uncompared\":0,\"units\":12,\"upper_limit\":null,\"values\":10}"
    );
}

#[test]
fn an_amount_that_another_model_reads_differently_is_a_change_beside_the_key() {
    let old = Made::right();
    let mut new = old.clone();
    new.matched[1][2] = "210 TRY";
    let of = |old: &Made, new: &Made| {
        let (old, new) = (old.file(), new.file());
        changes(&map(), key(KEY), planned(&old), planned(&new)).unwrap()
    };
    let found = of(&old, &new);
    assert!(!found.same_bytes);
    let [change] = &found.changes[..] else {
        panic!("{found:?}")
    };
    assert_eq!(change.unit.to_string(), "invoice b.xml");
    assert_eq!(change.aspect, Aspect::Value("due".to_owned()));
    assert_eq!(change.old.as_deref(), Some("200 TRY"));
    assert_eq!(change.new.as_deref(), Some("210 TRY"));
    assert_eq!(change.key.as_deref(), Some("200 TRY"));

    let found = of(&old, &old);
    assert!(found.same_bytes && found.changes.is_empty());

    let mut new = old.clone();
    new.asked[0][0] = "f.xml";
    let found = of(&old, &new);
    let gone = &found.changes[1];
    assert_eq!(
        (gone.unit.to_string().as_str(), &gone.new),
        ("payment 5", &None)
    );
    assert_eq!(gone.old.as_deref(), Some("asked"));
}

#[test]
fn a_sample_comes_back_as_it_was_written_and_counts_what_the_key_has_wrong() {
    let kept = |name: &str| Kept {
        input: String::new(),
        name: name.to_owned(),
        sha256: "0a".repeat(32),
    };
    let found = against(&KEY.replace("ALONE;g.xml", "ASK;g.xml"), &Made::right());
    let files = [kept("map.json"), kept("finished.csv"), kept("planned.xlsx")];
    let input = Kept {
        input: "invoices".to_owned(),
        ..kept("a.xml")
    };
    let mut sample = Sample::new("made-up", Json::Null, vec![input], files, &found.numbers);
    assert_eq!((sample.attempt, sample.blind), (1, true));
    let fault = sample.say_key_is_wrong(&found, "missing/invoice/a.xml");
    assert_eq!(fault.unwrap_err().rule(), "difference_unknown");
    sample
        .say_key_is_wrong(&found, "other_set/invoice/g.xml")
        .unwrap();
    sample.attempt = 5;
    sample.blind = false;
    let written = sample.write();
    let read = Sample::read(written.as_bytes()).unwrap();
    assert_eq!(read, sample);
    assert_eq!(read.key_wrong().len(), 1);
    assert_eq!(read.numbers, found.numbers.to_json(), "the numbers stay");

    for (from, to) in [
        ("\"attempt\":5", "\"attempt\":0"),
        ("\"blind\":false,", ""),
        ("0a0a", "0A0a"),
        ("\"mandate_sample\":\"1\"", "\"mandate_sample\":\"2\""),
        ("\"package\"", "\"packages\""),
    ] {
        assert!(written.contains(from), "{from}");
        let fault = Sample::read(written.replacen(from, to, 1).as_bytes());
        assert_eq!(fault.unwrap_err().rule(), "sample", "{from}");
    }
}
