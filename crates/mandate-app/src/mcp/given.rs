use std::collections::BTreeMap;

use mandate_lang::ir::{DefinitionKind, Param, Program, Type};
use mandate_lang::print_type;
use mandate_runtime::{Currency, Date, Dec, Enum, Int, Json, Money, Month, Value};

use super::Refused;

pub(crate) fn parameters(program: &Program, given: &Json) -> Result<Json, Refused> {
    let nothing: &[Param] = &[];
    let params = program
        .defs
        .values()
        .find_map(|one| match &one.kind {
            DefinitionKind::Workflow(flow) => Some(flow.params.as_slice()),
            _ => None,
        })
        .unwrap_or(nothing);
    let empty = BTreeMap::new();
    let given = match given {
        Json::Object(given) => given,
        _ => &empty,
    };
    let refuse = |message: String| Err(Refused::new("parameters", message));
    if let Some(name) = given
        .keys()
        .find(|name| !params.iter().any(|param| param.name == **name))
    {
        return refuse(format!("The workflow has no parameter {name:?}."));
    }
    let mut out = BTreeMap::new();
    for param in params {
        let kind = print_type(&param.ty);
        let Some(written) = given.get(&param.name) else {
            return refuse(format!(
                "Give the parameter {:?}, a {kind}. {}",
                param.name,
                example(&param.ty)
            ));
        };
        let Some(value) = value(program, &param.ty, written) else {
            return refuse(format!(
                "The parameter {:?} is a {kind}. {}",
                param.name,
                example(&param.ty)
            ));
        };
        out.insert(param.name.clone(), value);
    }
    Ok(Json::Object(out))
}

fn example(ty: &Type) -> &'static str {
    match ty.name.as_str() {
        "Date" => "Write it as \"2026-12-31\".",
        "Month" => "Write it as \"2026-12\".",
        "Dec" => "Write it as 0.5.",
        "Money" => "Write it as \"750.00 TRY\".",
        "Currency" => "Write it as \"TRY\".",
        "Int" => "Write it as 12.",
        "Bool" => "Write it as true or false.",
        "Text" => "Write it as a text.",
        "Option" => "Write null when there is none.",
        "List" | "Table" => "Write it as a list.",
        _ => "Write an enum as the name of its value, and a record as an object.",
    }
}

fn value(program: &Program, ty: &Type, written: &Json) -> Option<Json> {
    let plain = |value: Value| Json::read(value.to_canonical().as_bytes()).ok();
    if matches!(written, Json::Object(all) if all.keys().any(|name| name.starts_with('$'))) {
        return Some(written.clone());
    }
    match (ty.name.as_str(), written) {
        ("Date", Json::Text(text)) => plain(Value::Date(Date::parse(text).ok()?)),
        ("Month", Json::Text(text)) => plain(Value::Month(Month::parse(text).ok()?)),
        ("Currency", Json::Text(text)) => plain(Value::Currency(Currency::parse(text).ok()?)),
        ("Dec", Json::Text(text) | Json::Number(text)) => {
            plain(Value::Dec(Dec::from_outside(text).ok()?))
        }
        ("Money", Json::Text(text)) => {
            let (amount, code) = text.split_once(' ')?;
            let currency = Currency::parse(code).ok()?;
            let is_expected = ty.currency.as_ref().is_none_or(|one| one == code);
            let money = Money::new(Dec::from_outside(amount).ok()?, currency).ok()?;
            plain(Value::Money(money)).filter(|_| is_expected)
        }
        ("Int", Json::Number(number)) => plain(Value::Int(Int::from_outside(number).ok()?)),
        ("Bool", Json::Bool(_)) | ("Text", Json::Text(_)) | ("Option", Json::Null) => {
            Some(written.clone())
        }
        ("Option", _) => {
            let inside = value(program, ty.args.first()?, written)?;
            let some = BTreeMap::from([("$some".to_owned(), inside)]);
            Some(Json::Object(some))
        }
        ("List" | "Table", Json::List(items)) => {
            let ty = ty.args.first()?;
            let items = items.iter().map(|item| value(program, ty, item));
            Some(Json::List(items.collect::<Option<_>>()?))
        }
        (name, _) => match (&program.defs.get(name)?.kind, written) {
            (DefinitionKind::Enum { values }, Json::Text(text)) => {
                values.iter().find(|one| one.name == *text)?;
                plain(Value::Enum(Enum::new(name, text).ok()?))
            }
            (DefinitionKind::Record { fields }, Json::Object(all)) => {
                let is_known = |name: &String| fields.iter().any(|field| field.name == *name);
                if !all.keys().all(is_known) {
                    return None;
                }
                let fields = fields.iter().map(|field| {
                    let value = value(program, &field.ty, all.get(&field.name)?)?;
                    Some((field.name.clone(), value))
                });
                Some(Json::Object(fields.collect::<Option<_>>()?))
            }
            _ => None,
        },
    }
}
