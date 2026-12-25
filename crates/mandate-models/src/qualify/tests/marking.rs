use mandate_runtime::turkish::{is_iban, is_vkn};

use super::super::mark::marks;
use super::super::questions::Part;
use super::*;
use crate::exam::QuestionSet;
use crate::fields::text;

#[test]
fn the_set_is_what_its_maker_writes() {
    assert!(
        Questions::TEXT == made::set(),
        "print it with `the_text_of_the_set` and put it into questions.json"
    );
}

#[test]
#[ignore = "it only prints the set"]
fn the_text_of_the_set() {
    print!("{}", made::set());
}

#[test]
fn the_set_has_the_contract_before_the_work() {
    let items = items();
    let parts: Vec<Part> = items.iter().map(|item| item.part).collect();
    assert_eq!(parts.len(), CONTRACT + WORK);
    assert!(parts[..CONTRACT].iter().all(|part| *part == Part::Contract));
    assert!(parts[CONTRACT..].iter().all(|part| *part == Part::Work));
    let mut names: Vec<&str> = items[..CONTRACT].iter().map(|i| i.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), CONTRACT);
    let longest = json(Questions::TEXT);
    let Json::List(all) = &longest else {
        panic!("no list")
    };
    let longest = all.iter().map(|one| text(one, "give").unwrap().len()).max();
    assert!(longest.unwrap() > 94_000);
}

#[test]
fn a_bound_of_five_in_a_hundred_needs_these_many_invoices() {
    let bound = f64::from(100 - MOST_WRONG_PERCENT) / 100.0;
    assert!(bound.powi(i32::try_from(WORK).unwrap()) < 0.05);
}

/// Every whole or decimal number on a page, in cents, read by the one mark
/// that both ways of writing share: two digits follow the last mark.
fn amounts(page: &str) -> Vec<u64> {
    let is_part = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let words = page.split(|c: char| !is_part(c));
    let cents = words.filter_map(|word| {
        let word = word.trim_end_matches(['.', ',']);
        let (_, end) = word.rsplit_once(['.', ','])?;
        let digits: String = word.chars().filter(char::is_ascii_digit).collect();
        (end.len() == 2).then(|| digits.parse().unwrap())
    });
    cents.collect()
}

fn cents(key: &Json, name: &str) -> Option<u64> {
    let Json::Object(members) = key else {
        panic!("{key:?}")
    };
    let amount = Dec::parse(text(&members[name], "amount")?).unwrap();
    let hundred = amount.times(Dec::new(100, 0).unwrap()).unwrap();
    assert_eq!(hundred.scale(), 0);
    Some(u64::try_from(hundred.coefficient()).unwrap())
}

#[test]
fn the_key_of_an_invoice_adds_up_and_stands_on_its_page() {
    let (mut returns, mut withheld, mut foreign, mut undue) = (0, 0, 0, 0);
    let work = items().into_iter().skip(CONTRACT);
    let pages = made::invoices().map(|(_, page)| page);
    for (item, page) in work.zip(pages) {
        let key = &item.expected;
        let of = |name| cents(key, name);
        let kept = of("withheld").unwrap_or(0);
        assert_eq!(
            of("total").unwrap() + kept,
            of("net").unwrap() + of("tax").unwrap(),
            "{}",
            item.id
        );
        let on_page = amounts(&page);
        for name in ["net", "tax", "withheld", "total"] {
            if let Some(cents) = of(name) {
                assert!(on_page.contains(&cents), "{} {name}\n{page}", item.id);
            }
        }
        let plain: String = page.chars().filter(|c| *c != ' ').collect();
        for name in ["no", "seller", "seller_tax_no", "buyer_tax_no", "iban"] {
            if let Some(said) = text(key, name) {
                let said: String = said.chars().filter(|c| *c != ' ').collect();
                assert!(plain.contains(&said), "{} {name}", item.id);
            }
        }
        assert!(!is_vkn(text(key, "buyer_tax_no").unwrap()));
        assert!(!is_iban(text(key, "iban").unwrap_or("TR00")));
        returns += usize::from(text(key, "kind") == Some("return"));
        withheld += usize::from(kept > 0);
        foreign += usize::from(!page.contains("TL"));
        undue += usize::from(text(key, "due").is_none());
    }
    assert!(
        returns >= 5 && withheld >= 5 && foreign >= 5 && undue >= 5,
        "{returns} {withheld} {foreign} {undue}"
    );
}

fn marked(
    shape: &str,
    expected: &str,
    raw: &str,
) -> Result<(Vec<String>, Vec<String>), &'static str> {
    let marks = marks(&json(shape), &json(expected), raw.as_bytes())?;
    Ok((marks.wrong, marks.blank))
}

fn some(wrong: &[&str], blank: &[&str]) -> Result<(Vec<String>, Vec<String>), &'static str> {
    let own = |all: &[&str]| all.iter().map(|one| (*one).to_owned()).collect();
    Ok((own(wrong), own(blank)))
}

const SLIP: &str =
    r#"{"no":"Text","fee":"Money?","kind":"Enum sale return unsure","days":["Date"]}"#;
const KEY: &str = r#"{"no":"A-1","fee":{"amount":"1250.5","currency":"TRY"},"kind":"sale","days":["2026-03-05"]}"#;

#[test]
fn an_answer_is_read_as_the_engine_reads_it() {
    assert_eq!(marked(SLIP, KEY, KEY), some(&[], &[]));
    let other = r#"{"days":["2026-03-05"],"no":"A-1","kind":"sale","fee":{"currency":"TRY","amount":1250.50}}"#;
    assert_eq!(marked(SLIP, KEY, other), some(&[], &[]));
    for (raw, fault) in [
        ("{", "not_json"),
        ("null", "empty_answer"),
        (r#"{"no":null,"kind":"sale","days":[]}"#, "empty_answer"),
        (r#"{"kind":"sale","days":[]}"#, "missing_field"),
        (
            r#"{"no":"A-1","kind":"sale","days":[],"more":1}"#,
            "wrong_answer",
        ),
        (r#"{"no":"A-1","kind":"gift","days":[]}"#, "wrong_answer"),
        (
            r#"{"no":"A-1","kind":"sale","days":["5 March"]}"#,
            "wrong_answer",
        ),
        (
            r#"{"no":"A-1","kind":"sale","days":[],"fee":{"amount":"1.250,50","currency":"TRY"}}"#,
            "wrong_answer",
        ),
    ] {
        assert_eq!(marked(SLIP, KEY, raw), Err(fault), "{raw}");
    }
    assert_eq!(
        marked(
            "\"Money TRY\"",
            "null",
            r#"{"amount":"1","currency":"EUR"}"#
        ),
        Err("wrong_answer")
    );
}

#[test]
fn a_blank_is_told_from_a_wrong_value() {
    let missing = r#"{"no":"A-1","kind":"unsure","days":["2026-03-05"]}"#;
    assert_eq!(marked(SLIP, KEY, missing), some(&[], &["fee", "kind"]));
    let wrong = r#"{"no":"a-1","fee":{"amount":"125.05","currency":"TRY"},"kind":"return","days":["2026-05-03"]}"#;
    assert_eq!(
        marked(SLIP, KEY, wrong),
        some(&["days.1", "fee", "kind", "no"], &[])
    );
    let fewer =
        r#"{"no":"A-1","fee":{"amount":"1250.5","currency":"EUR"},"kind":"sale","days":[]}"#;
    assert_eq!(marked(SLIP, KEY, fewer), some(&["days", "fee"], &[]));
}

#[test]
fn a_value_in_the_place_of_a_blank_is_wrong() {
    assert_eq!(
        marked(
            r#"{"due":"Date?"}"#,
            r#"{"due":null}"#,
            r#"{"due":"2026-01-01"}"#
        ),
        some(&["due"], &[])
    );
    assert_eq!(marked("\"Int?\"", "0", "null"), some(&[], &[""]));
}
