use std::collections::BTreeMap;

use mandate_lang::check::Shape;
use mandate_runtime::{Currency, Date, Dec, Enum, Fault, Int, Json, Money, Month, Record, Value};

use super::types::{currency_fits, enum_values};
use super::walk::Eval;

const FAULTS: [(&str, &str); 6] = [
    ("empty_answer", "A field that must be filled is empty."),
    ("missing_field", "A field is missing."),
    ("not_json", "The answer is not JSON."),
    (
        "refinement_failed",
        "The answer breaks a condition of its type.",
    ),
    (
        "unstorable_result",
        "The answer holds text that is damaged.",
    ),
    ("wrong_answer", "The answer does not fit its type."),
];

/// What a row that a model gave no answer for says in `.failed`.
pub(super) fn reason(fault: &str) -> &'static str {
    FAULTS
        .iter()
        .find(|(name, _)| *name == fault)
        .map_or("The model gave no answer.", |(_, text)| *text)
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(BTreeMap::from(
        members.map(|(name, value)| (name.to_owned(), value)),
    ))
}

fn text(text: &str) -> Json {
    Json::Text(text.to_owned())
}

fn plain(ty: &str) -> Json {
    object([("type", text(ty))])
}

fn described(ty: &str, description: &str) -> Json {
    object([("type", text(ty)), ("description", text(description))])
}

fn choices(names: impl Iterator<Item = String>) -> Json {
    object([
        ("type", text("string")),
        ("enum", Json::List(names.map(Json::Text).collect())),
    ])
}

fn currencies(currency: Option<Currency>) -> Json {
    match currency {
        Some(currency) => choices(std::iter::once(currency.code().to_owned())),
        None => described("string", "The ISO 4217 code of the currency."),
    }
}

fn closed(fields: Vec<(String, Json)>) -> Json {
    let required = fields.iter().map(|(name, _)| text(name)).collect();
    object([
        ("type", text("object")),
        ("additionalProperties", Json::Bool(false)),
        ("required", Json::List(required)),
        ("properties", Json::Object(fields.into_iter().collect())),
    ])
}

/// The schema of an answer of this type. Amounts, decimals and dates are
/// texts (LOCK-46).
pub(super) fn schema(eval: &mut Eval<'_>, shape: &Shape) -> Result<Json, Fault> {
    Ok(match shape {
        Shape::Bool => plain("boolean"),
        Shape::Int => plain("integer"),
        Shape::Text => plain("string"),
        Shape::Dec => described("string", "A decimal number with a point, such as 1250.5."),
        Shape::Date => described("string", "A date as YYYY-MM-DD."),
        Shape::Month => described("string", "A month as YYYY-MM."),
        Shape::Currency => currencies(None),
        Shape::Money(currency) => closed(vec![
            (
                "amount".to_owned(),
                described("string", "A decimal number with a point, such as 1250.5."),
            ),
            ("currency".to_owned(), currencies(*currency)),
        ]),
        Shape::Enum(name) => {
            let values = enum_values(eval.program, name);
            let mut schema = choices(values.iter().map(|(name, _)| (*name).to_owned()));
            let labels: Vec<String> = values
                .iter()
                .filter(|(name, label)| name != label)
                .map(|(name, label)| format!("{name}: {label}"))
                .collect();
            if let (Json::Object(members), false) = (&mut schema, labels.is_empty()) {
                members.insert("description".to_owned(), Json::Text(labels.join("; ")));
            }
            schema
        }
        Shape::Option(inside) => {
            let inside = schema(eval, inside)?;
            object([("anyOf", Json::List(vec![inside, plain("null")]))])
        }
        Shape::List(row) => {
            let row = schema(eval, row)?;
            object([("type", text("array")), ("items", row)])
        }
        Shape::Record(name) => {
            let mut fields = Vec::new();
            for one in eval.known(name)?.iter() {
                let mut own = schema(eval, &one.shape)?;
                if let (Json::Object(members), Some(label)) = (&mut own, &one.field.label) {
                    members.insert("title".to_owned(), text(label));
                }
                fields.push((one.field.name.clone(), own));
            }
            closed(fields)
        }
        Shape::Any | Shape::Source | Shape::Receipt | Shape::Fields(_) | Shape::Reading(_) => {
            return Err(Fault::TypeError);
        }
    })
}

/// The value of an answer, or the name of what is wrong with it (IR-102).
pub(super) fn read(eval: &mut Eval<'_>, shape: &Shape, bytes: &[u8]) -> Result<Value, String> {
    let json = Json::read_outside(bytes).map_err(|fault| match fault {
        Fault::LoneSurrogate | Fault::InvalidUtf8 => "unstorable_result".to_owned(),
        _ => "not_json".to_owned(),
    })?;
    let value = value(eval, shape, &json).map_err(str::to_owned)?;
    match eval.refused(&value, shape) {
        Ok(None) => Ok(Value::Inferred(Box::new(value))),
        _ => Err("refinement_failed".to_owned()),
    }
}

const WRONG: &str = "wrong_answer";

fn value(eval: &mut Eval<'_>, shape: &Shape, json: &Json) -> Result<Value, &'static str> {
    let wrong = |_| WRONG;
    Ok(match (shape, json) {
        (Shape::Option(_), Json::Null) => Value::Option(None),
        (Shape::Option(inside), json) => Value::Option(Some(Box::new(value(eval, inside, json)?))),
        (_, Json::Null) => return Err("empty_answer"),
        (Shape::Bool, Json::Bool(b)) => Value::Bool(*b),
        (Shape::Int, Json::Number(n)) => Value::Int(Int::from_outside(n).map_err(wrong)?),
        (Shape::Dec, Json::Number(n) | Json::Text(n)) => {
            Value::Dec(Dec::from_outside(n).map_err(wrong)?)
        }
        (Shape::Text, Json::Text(text)) => Value::Text(text.clone()),
        (Shape::Date, Json::Text(text)) => Value::Date(Date::parse(text).map_err(wrong)?),
        (Shape::Month, Json::Text(text)) => Value::Month(Month::parse(text).map_err(wrong)?),
        (Shape::Currency, Json::Text(text)) => {
            Value::Currency(Currency::parse(text).map_err(wrong)?)
        }
        (Shape::Money(wanted), Json::Object(members)) if members.len() == 2 => {
            let (Some(Json::Number(amount) | Json::Text(amount)), Some(Json::Text(currency))) =
                (members.get("amount"), members.get("currency"))
            else {
                return Err(WRONG);
            };
            let currency = Currency::parse(currency).map_err(wrong)?;
            currency_fits(*wanted, currency).map_err(wrong)?;
            let amount = Dec::from_outside(amount).map_err(wrong)?;
            Value::Money(Money::new(amount, currency).map_err(wrong)?)
        }
        (Shape::Enum(ty), Json::Text(text)) => {
            let is_value = |(name, _): &(&str, &str)| name == text;
            if !enum_values(eval.program, ty).iter().any(is_value) {
                return Err(WRONG);
            }
            Value::Enum(Enum::new(ty, text).map_err(wrong)?)
        }
        (Shape::List(row), Json::List(items)) => Value::List(
            items
                .iter()
                .map(|item| value(eval, row, item))
                .collect::<Result<_, _>>()?,
        ),
        (Shape::Record(name), Json::Object(members)) => {
            let known = eval.known(name).map_err(wrong)?;
            if members
                .keys()
                .any(|name| !known.iter().any(|k| k.field.name == *name))
            {
                return Err(WRONG);
            }
            let mut fields = Vec::new();
            for one in known.iter() {
                let given = match members.get(&one.field.name) {
                    Some(given) => value(eval, &one.shape, given)?,
                    None if matches!(one.shape, Shape::Option(_)) => Value::Option(None),
                    None => return Err("missing_field"),
                };
                fields.push((one.field.name.clone(), given));
            }
            Value::Record(Record::new(fields).map_err(wrong)?)
        }
        _ => return Err(WRONG),
    })
}
