//! The stored vectors of `vectors/v1/`, written by code that shares nothing
//! with this crate.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::fmt::Write;

use mandate_runtime::table::{self, Many, SumOf};
use mandate_runtime::{
    Currency, Date, Dec, Fault, Int, Json, Money, Month, Origin, Record, Rounding, Row, Sources,
    Value, convert, days_between, ops, portion, text, workdays,
};
use mandate_testkit::{path, read_bytes, sha256};

fn cases(file: &str) -> Vec<Json> {
    let json = Json::read_outside(&read_bytes(file).unwrap())
        .or_else(|_| Json::read(&read_bytes(file).unwrap()))
        .unwrap();
    let cases = list(get(&json, "cases").unwrap()).to_vec();
    assert!(!cases.is_empty());
    cases
}

fn get<'a>(json: &'a Json, name: &str) -> Option<&'a Json> {
    match json {
        Json::Object(members) => members.get(name),
        _ => panic!("an object expected: {json:?}"),
    }
}

fn list(json: &Json) -> &[Json] {
    match json {
        Json::List(items) => items,
        _ => panic!("a list expected: {json:?}"),
    }
}

fn word(json: &Json) -> &str {
    match json {
        Json::Text(text) | Json::Number(text) => text,
        _ => panic!("a text expected: {json:?}"),
    }
}

fn texts(json: &Json) -> Vec<&str> {
    list(json).iter().map(word).collect()
}

fn told<T: ToString>(result: Result<T, Fault>) -> String {
    match result {
        Ok(value) => value.to_string(),
        Err(fault) => format!("!{fault}"),
    }
}

fn report(what: &str, count: usize, wrong: &[String]) {
    println!("{what}: {count} cases");
    let shown = wrong.iter().take(20).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{what}: {} of {count} differ:\n{}",
        wrong.len(),
        shown.join("\n")
    );
}

fn dec(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

fn int(text: &str) -> Int {
    Int::parse(text).unwrap()
}

fn mode(text: &str) -> Rounding {
    Rounding::from_name(text).unwrap()
}

fn amount(money: Money) -> String {
    money.amount().to_string()
}

fn number_case(op: &str, a: &[&str]) -> String {
    match op {
        "add" => told(dec(a[0]).plus(dec(a[1]))),
        "sub" => told(dec(a[0]).minus(dec(a[1]))),
        "mul" => told(dec(a[0]).times(dec(a[1]))),
        "compare" => (dec(a[0]).cmp(&dec(a[1])) as i8).to_string(),
        "round" => told(dec(a[0]).round(int(a[1]), mode(a[2]))),
        "ratio" => told(dec(a[0]).ratio(dec(a[1]), int(a[2]), mode(a[3]))),
        "portion" => {
            let money = Money::parse(a[0], a[1]).unwrap();
            told(portion(money, dec(a[2]), dec(a[3]), mode(a[4])).map(amount))
        }
        "convert" => {
            let money = Money::parse(a[0], a[1]).unwrap();
            let to = Currency::parse(a[3]).unwrap();
            told(convert(money, dec(a[2]), to, mode(a[4])).map(amount))
        }
        "int_add" => told(int(a[0]).plus(int(a[1]))),
        "int_sub" => told(int(a[0]).minus(int(a[1]))),
        "int_mul" => told(int(a[0]).times(int(a[1]))),
        "int_div" => told(int(a[0]).div_floor(int(a[1]))),
        "int_mod" => told(int(a[0]).mod_floor(int(a[1]))),
        "sum" => {
            let rows: Vec<Value> = a.iter().map(|n| Value::Dec(dec(n))).collect();
            match table::sum::<Fault>(&rows, SumOf::Dec, |n| Ok(n.clone())) {
                Ok(Value::Dec(n)) => n.to_string(),
                Ok(other) => panic!("{other:?}"),
                Err(fault) => format!("!{fault}"),
            }
        }
        _ => panic!("{op}"),
    }
}

#[test]
fn numbers_equal_rational_arithmetic() {
    let cases = cases("vectors/v1/values/numbers.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let words = texts(case);
        let (expected, rest) = words.split_last().unwrap();
        let got = number_case(rest[0], &rest[1..]);
        if got != *expected {
            wrong.push(format!("{words:?} gives {got}"));
        }
    }
    report("numbers", cases.len(), &wrong);
}

#[test]
fn dates_equal_the_calendar() {
    let cases = cases("vectors/v1/values/dates.json");
    let mut wrong = Vec::new();
    let date = |json: &Json| Date::parse(word(json)).unwrap();
    for case in &cases {
        let case = list(case);
        let (expected, rest) = case.split_last().unwrap();
        let got = match word(&rest[0]) {
            "add_days" => told(date(&rest[1]).add_days(int(word(&rest[2])))),
            "add_months" => told(date(&rest[1]).add_months(int(word(&rest[2])))),
            "days_between" => days_between(date(&rest[1]), date(&rest[2])).to_string(),
            "last_day" => {
                let month = Month::parse(word(&rest[1])).unwrap();
                assert_eq!(month.first_day().month(), month);
                month.last_day().to_string()
            }
            "workdays" => {
                let holidays: Vec<Date> = list(&rest[3]).iter().map(date).collect();
                workdays(date(&rest[1]), date(&rest[2]), &holidays).to_string()
            }
            other => panic!("{other}"),
        };
        if got != word(expected) {
            wrong.push(format!("{case:?} gives {got}"));
        }
    }
    report("dates", cases.len(), &wrong);
}

#[test]
fn texts_follow_the_turkish_rules() {
    let cases = cases("vectors/v1/values/texts.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let case = list(case);
        let input = word(&case[1]);
        let (expected, got) = match word(&case[0]) {
            "mentions" => {
                let value = Value::from_json(&case[2]).unwrap();
                let got = text::mentions(input, &value).unwrap();
                (case[3].clone(), Json::Bool(got))
            }
            "compare" => {
                let got = text::compare(input, word(&case[2])) as i8;
                (case[3].clone(), Json::Number(got.to_string()))
            }
            name => {
                let got = match name {
                    "upper" => text::upper(input),
                    "lower" => text::lower(input),
                    "lower_en" => text::lower_en(input),
                    "normalize" => text::normalize(input),
                    _ => panic!("{name}"),
                };
                (case[2].clone(), Json::Text(got))
            }
        };
        if got != expected {
            wrong.push(format!("{case:?} gives {got:?}"));
        }
    }
    report("texts", cases.len(), &wrong);
}

#[test]
fn every_character_follows_unicode_16() {
    let cases = cases("vectors/v1/values/characters.json");
    let mut wrong = Vec::new();
    for case in &cases {
        let words = texts(case);
        let start = u32::from_str_radix(words[0], 16).unwrap();
        let mut lines = String::new();
        for c in (start..start + 0x1000).filter_map(char::from_u32) {
            let own = c.to_string();
            let one = Value::Text("1".to_owned());
            let parts = [
                text::upper(&own),
                text::lower(&own),
                text::lower_en(&own),
                text::lower_en(&format!("a{c}Σ")),
                text::lower_en(&format!("aΣ{c}a")),
                text::lower(&format!("I{c}\u{307}")),
                (if text::mentions(&format!("1{c}"), &one).unwrap() {
                    ""
                } else {
                    "word"
                })
                .to_owned(),
                (if text::trim(&own).is_empty() {
                    "space"
                } else {
                    ""
                })
                .to_owned(),
            ];
            writeln!(lines, "{}", parts.join("|")).unwrap();
        }
        if sha256(&lines) != format!("sha256:{}", words[1]) {
            wrong.push(words[0].to_owned());
        }
    }
    report("characters", cases.len(), &wrong);
}

fn origin(id: &str) -> Origin {
    let row = int(&id[1..]).plus(1.into()).unwrap();
    let input = if id.starts_with('l') { "left" } else { "right" };
    Origin::new(input, "list.xlsx", Some("Liste"), Some(row)).unwrap()
}

fn rows(json: &Json) -> Vec<Value> {
    list(json)
        .iter()
        .map(|row| {
            let row = list(row);
            let id = word(&row[0]);
            let fields = Record::new([
                ("id".to_owned(), Value::Text(id.to_owned())),
                ("key".to_owned(), Value::from_json(&row[1]).unwrap()),
                ("amount".to_owned(), Value::Int(int(word(&row[2])))),
            ]);
            Value::Row(Row {
                fields: fields.unwrap(),
                sources: Sources::new(vec![origin(id)]).unwrap(),
            })
        })
        .collect()
}

fn id(row: &Value) -> Json {
    match row.field("id").unwrap() {
        Value::Text(id) => Json::Text(id),
        other => panic!("{other:?}"),
    }
}

fn ids(rows: &[Value]) -> Json {
    Json::List(rows.iter().map(id).collect())
}

fn table_of(value: Value) -> Vec<Value> {
    match value {
        Value::List(rows) => rows,
        other => panic!("{other:?}"),
    }
}

fn carries(row: &Value, parts: &[Value]) {
    let expected = Sources::union(parts.iter().filter_map(Value::sources));
    assert_eq!(row.sources(), expected.as_ref());
}

fn matching(left: &[Value], right: &[Value], many: Many) -> Json {
    let key = |row: &Value| row.field("key");
    let sets = table::match_exact(
        left,
        right,
        key,
        key,
        |l, r| {
            let same = ops::equal(&l.field("amount")?, &r.field("amount")?)?;
            Ok::<_, Fault>(if same {
                vec![]
            } else {
                vec!["same".to_owned()]
            })
        },
        many,
    )
    .unwrap();
    let matched = sets.matched.iter().map(|pair| {
        let both = [pair.field("left").unwrap(), pair.field("right").unwrap()];
        carries(pair, &both);
        ids(&both)
    });
    let ambiguous = sets.ambiguous.iter().map(|row| {
        let l = table_of(row.field("left").unwrap());
        let r = table_of(row.field("right").unwrap());
        assert!(ops::equal(&row.field("key").unwrap(), &key(&l[0]).unwrap()).unwrap());
        carries(row, &[l.clone(), r.clone()].concat());
        let unmet = table_of(row.field("unmet").unwrap());
        let unmet = unmet.iter().map(|label| match label {
            Value::Text(label) => Json::Text(label.clone()),
            other => panic!("{other:?}"),
        });
        Json::List(vec![ids(&l), ids(&r), Json::List(unmet.collect())])
    });
    Json::Object(
        [
            ("matched", Json::List(matched.collect())),
            ("only_left", ids(&sets.only_left)),
            ("only_right", ids(&sets.only_right)),
            ("ambiguous", Json::List(ambiguous.collect())),
        ]
        .into_iter()
        .map(|(name, set)| (name.to_owned(), set))
        .collect(),
    )
}

#[test]
fn tables_keep_every_row_its_order_and_its_origin() {
    let cases = cases("vectors/v1/values/tables.json");
    for case in &cases {
        let (left, right) = (
            rows(get(case, "left").unwrap()),
            rows(get(case, "right").unwrap()),
        );
        let expect = |name: &str, got: Json| {
            assert_eq!(Some(&got), get(case, name), "{name} of {case:?}");
        };
        let key = |row: &Value| row.field("key");
        let amount = |row: &Value| row.field("amount");
        let mut groups = Vec::new();
        let grouped = table::group(&left, key, |key, rows| {
            groups.push(ids(rows));
            let total = table::sum(rows, SumOf::Int, amount)?;
            Record::new([("k".to_owned(), key.clone()), ("total".to_owned(), total)])
                .map(Value::Record)
        })
        .unwrap();
        for (row, members) in grouped.iter().zip(&groups) {
            let origins: Vec<Origin> = texts(members).into_iter().map(origin).collect();
            assert_eq!(row.sources().unwrap().origins(), origins);
        }
        expect("group", Json::List(groups));
        let sets = table::unique(&left, key).unwrap();
        expect("kept", ids(&sets.kept));
        expect("repeated", ids(&sets.repeated));
        let sorted = table::sort(&left, &[true], |row| Ok::<_, Fault>(vec![amount(row)?])).unwrap();
        expect("sorted", ids(&sorted));
        match table::sum(&left, SumOf::Int, amount).unwrap() {
            Value::Int(n) => expect("sum", Json::Text(n.to_string())),
            other => panic!("{other:?}"),
        }
        expect("one", matching(&left, &right, Many::No));
        expect("many", matching(&left, &right, Many::Left));
    }
    report("tables", cases.len(), &[]);
}

fn canonical_cases(file: &str, run: impl Fn(&Json) -> Result<String, Fault>) {
    let cases = cases(file);
    let mut wrong = Vec::new();
    for case in &cases {
        let expected = match (get(case, "refused"), get(case, "canonical")) {
            (Some(reason), _) => Err(word(reason)),
            (None, Some(text)) => Ok(word(text).to_owned()),
            (None, None) => Ok(String::new()),
        };
        let got = run(case);
        if got.as_ref().map_err(|fault| fault.name()) != expected.as_ref().map_err(|r| *r) {
            wrong.push(format!("{:?} gives {got:?}", get(case, "name")));
        }
    }
    report(file, cases.len(), &wrong);
}

#[test]
fn canonical_values_are_read_and_written() {
    canonical_cases("vectors/v1/canonical/values.json", |case| {
        let value = Value::from_json(get(case, "value").unwrap())?;
        let text = value.to_canonical();
        let again = Json::read_canonical(text.as_bytes()).and_then(|json| Value::from_json(&json));
        assert_eq!(again.as_ref(), Ok(&value));
        let zeros = "0".repeat(64);
        let commitment = format!(
            r#"{{"format":"mandate/commitment/1.0","of":"test","salt":"{zeros}","value":{text}}}"#
        );
        let digest = sha256(&format!("mandate/commitment/1.0\n{commitment}"));
        assert_eq!(word(get(case, "commitment").unwrap()), digest);
        Ok(text)
    });
}

#[test]
fn numbers_from_outside_keep_their_digits() {
    canonical_cases("vectors/v1/canonical/outside.json", |case| {
        let read = Json::read_outside(word(get(case, "input").unwrap()).as_bytes())?;
        let value = match word(get(case, "as").unwrap()) {
            "Dec" => Value::Dec(Dec::from_outside(word(&read))?),
            _ => Value::Int(Int::from_outside(word(&read))?),
        };
        Ok(value.to_canonical())
    });
}

fn from_base64(text: &str) -> Vec<u8> {
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut held = 0;
    let mut out = Vec::new();
    for c in text.chars().filter(|c| *c != '=') {
        bits = bits << 6 | u32::try_from(alphabet.find(c).unwrap()).unwrap();
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held & 0xff) as u8);
        }
    }
    out
}

#[test]
fn documents_are_read_and_written() {
    canonical_cases("vectors/v1/canonical/read.json", |case| {
        let bytes = match get(case, "input") {
            Some(text) => word(text).as_bytes().to_vec(),
            None => from_base64(word(get(case, "base64").unwrap())),
        };
        Json::read(&bytes).map(|json| json.to_canonical())
    });
}

#[test]
fn texts_are_sorted_by_the_turkish_alphabet() {
    for case in cases("vectors/v1/ir/order.json") {
        let rows: Vec<Value> = texts(get(&case, "list").unwrap())
            .into_iter()
            .map(|text| Value::Text(text.to_owned()))
            .collect();
        let sorted = table::sort(&rows, &[false], |row| Ok::<_, Fault>(vec![row.clone()])).unwrap();
        let sorted: Vec<&str> = sorted
            .iter()
            .map(|row| match row {
                Value::Text(text) => text.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(sorted, texts(get(&case, "sorted").unwrap()));
    }
}

#[test]
fn the_currencies_are_those_of_the_page() {
    let page = Json::read(&read_bytes("spec/v1/currencies.json").unwrap()).unwrap();
    let Some(Json::Object(digits)) = get(&page, "minor_digits") else {
        panic!("no minor_digits in {:?}", path("spec/v1/currencies.json"));
    };
    let mut own: Vec<(String, String)> = Currency::all()
        .map(|c| (c.code().to_owned(), c.digits().to_string()))
        .collect();
    own.sort();
    let page: Vec<(String, String)> = digits
        .iter()
        .map(|(code, n)| (code.clone(), word(n).to_owned()))
        .collect();
    assert_eq!(own, page);
}
