use std::collections::BTreeMap;

use mandate_runtime::{Currency, Date, Dec, Int, Json, Money, Month};

/// The value of an enum that says nothing.
const UNSURE: &str = "unsure";
const WRONG: &str = "wrong_answer";

/// What is not right in an answer that the engine would take.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Marks {
    /// The fields with another value than the page has.
    pub(super) wrong: Vec<String>,
    /// The fields with no value although the page has one.
    pub(super) blank: Vec<String>,
}

fn text(said: &str) -> Json {
    Json::Text(said.to_owned())
}

/// An answer in the one form that each value has, or why the engine would put
/// the row aside. It takes what the engine takes (IR-102).
fn fit(shape: &Json, json: &Json) -> Result<Json, &'static str> {
    let word = match (shape, json) {
        (Json::Text(word), _) => word.as_str(),
        (_, Json::Null) => return Err("empty_answer"),
        (Json::List(row), Json::List(items)) => {
            let row = row.first().ok_or(WRONG)?;
            let items = items.iter().map(|item| fit(row, item));
            return items.collect::<Result<_, _>>().map(Json::List);
        }
        (Json::Object(known), Json::Object(given)) => return record(known, given),
        _ => return Err(WRONG),
    };
    if let Some(inside) = word.strip_suffix('?') {
        return match json {
            Json::Null => Ok(Json::Null),
            json => fit(&text(inside), json),
        };
    }
    if json == &Json::Null {
        return Err("empty_answer");
    }
    let (kind, rest) = word.split_once(' ').unwrap_or((word, ""));
    one(kind, rest, json).ok_or(WRONG)
}

fn record(
    known: &BTreeMap<String, Json>,
    given: &BTreeMap<String, Json>,
) -> Result<Json, &'static str> {
    if given.keys().any(|name| !known.contains_key(name)) {
        return Err(WRONG);
    }
    let is_option = |shape: &Json| matches!(shape, Json::Text(word) if word.ends_with('?'));
    let fields = known.iter().map(|(name, shape)| {
        let value = match given.get(name) {
            Some(value) => fit(shape, value)?,
            None if is_option(shape) => Json::Null,
            None => return Err("missing_field"),
        };
        Ok((name.clone(), value))
    });
    fields.collect::<Result<_, _>>().map(Json::Object)
}

fn one(kind: &str, rest: &str, json: &Json) -> Option<Json> {
    let own = |said: String| Some(Json::Text(said));
    match (kind, json) {
        ("Text", Json::Text(_)) | ("Bool", Json::Bool(_)) => Some(json.clone()),
        ("Int", Json::Number(n)) => {
            let n = Int::from_outside(n).ok()?;
            Some(Json::Number(n.get().to_string()))
        }
        ("Dec", Json::Number(n) | Json::Text(n)) => own(Dec::from_outside(n).ok()?.to_string()),
        ("Date", Json::Text(day)) => own(Date::parse(day).ok()?.to_string()),
        ("Month", Json::Text(month)) => own(Month::parse(month).ok()?.to_string()),
        ("Currency", Json::Text(code)) => own(Currency::parse(code).ok()?.code().to_owned()),
        ("Enum", Json::Text(name)) => rest
            .split(' ')
            .any(|known| known == name)
            .then(|| json.clone()),
        ("Money", Json::Object(members)) if members.len() == 2 => {
            let (Some(Json::Number(amount) | Json::Text(amount)), Some(Json::Text(code))) =
                (members.get("amount"), members.get("currency"))
            else {
                return None;
            };
            let currency = Currency::parse(code).ok()?;
            if !rest.is_empty() && rest != currency.code() {
                return None;
            }
            let money = Money::new(Dec::from_outside(amount).ok()?, currency).ok()?;
            let members = [
                ("amount", money.amount().to_string()),
                ("currency", currency.code().to_owned()),
            ];
            let members = members.map(|(name, said)| (name.to_owned(), Json::Text(said)));
            Some(Json::Object(BTreeMap::from(members)))
        }
        _ => None,
    }
}

fn compare(at: &str, shape: &Json, expected: &Json, given: &Json, marks: &mut Marks) {
    if expected == given {
        return;
    }
    let below = |name: &str| {
        if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}.{name}")
        }
    };
    match (shape, expected, given) {
        (Json::Object(shapes), Json::Object(expected), Json::Object(given)) => {
            for (name, shape) in shapes {
                let of = |one: &BTreeMap<String, Json>| one.get(name).cloned();
                let (expected, given) = (of(expected), of(given));
                let (expected, given) =
                    (expected.unwrap_or(Json::Null), given.unwrap_or(Json::Null));
                compare(&below(name), shape, &expected, &given, marks);
            }
        }
        (Json::List(row), Json::List(expected), Json::List(given))
            if expected.len() == given.len() =>
        {
            let shape = row.first().unwrap_or(&Json::Null);
            for ((expected, given), n) in expected.iter().zip(given).zip(1_u32..) {
                compare(&below(&n.to_string()), shape, expected, given, marks);
            }
        }
        (_, _, Json::Null) => marks.blank.push(at.to_owned()),
        (Json::Text(word), _, Json::Text(said)) if word.starts_with("Enum ") && said == UNSURE => {
            marks.blank.push(at.to_owned());
        }
        _ => marks.wrong.push(at.to_owned()),
    }
}

/// Compares an answer with its key, field by field.
///
/// # Errors
///
/// Why the engine would put the row aside, so that nobody takes it for a value.
pub(super) fn marks(shape: &Json, expected: &Json, raw: &[u8]) -> Result<Marks, &'static str> {
    let given = Json::read_outside(raw).map_err(|_| "not_json")?;
    let given = fit(shape, &given)?;
    let mut marks = Marks::default();
    compare("", shape, expected, &given, &mut marks);
    Ok(marks)
}
