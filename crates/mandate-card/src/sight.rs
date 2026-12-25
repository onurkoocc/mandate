use mandate_lang::ir::{DefinitionKind, Program, Type};
use mandate_runtime::{Record, Value};

use crate::{Shown, Sight};

/// A value as a card shows it, with the labels of the program: the fields of
/// a record in the order of its type, the label of an enum value, the origins
/// of a row. Without the type the fields stand by name.
#[must_use]
pub fn sight(program: &Program, ty: Option<&Type>, value: &Value) -> Sight {
    match value {
        Value::Enum(value) => {
            let label = enum_label(program, value.ty(), value.name());
            Sight::Plain(Value::Text(label.to_owned()))
        }
        Value::Option(None) => Sight::Nothing,
        Value::Option(Some(inner)) => sight(program, argument(ty, "Option").or(ty), inner),
        Value::List(items) => {
            let ty = argument(ty, "Table").or_else(|| argument(ty, "List"));
            Sight::List(items.iter().map(|item| sight(program, ty, item)).collect())
        }
        Value::Record(record) => Sight::Fields(fields(program, ty, record)),
        Value::Row(row) => Sight::Row(fields(program, ty, &row.fields), row.sources.clone()),
        Value::Inferred(inner) => Sight::Unaccepted(Box::new(sight(program, ty, inner))),
        plain => Sight::Plain(plain.clone()),
    }
}

/// The label of an enum value, or its name.
pub(crate) fn enum_label<'p>(program: &'p Program, ty: &str, name: &'p str) -> &'p str {
    let Some(DefinitionKind::Enum { values }) = program.defs.get(ty).map(|d| &d.kind) else {
        return name;
    };
    let value = values.iter().find(|value| value.name == name);
    value.and_then(|v| v.label.as_deref()).unwrap_or(name)
}

fn argument<'t>(ty: Option<&'t Type>, name: &str) -> Option<&'t Type> {
    ty.filter(|ty| ty.name == name)?.args.first()
}

/// The fields of a built-in record in the order of `spec/v1/ir.md`, with the
/// argument of the type that each one is of.
fn built_in(ty: &Type) -> &'static [(&'static str, Option<usize>)] {
    match ty.name.as_str() {
        "Pair" => &[("left", Some(0)), ("right", Some(1))],
        "Ambiguous" => &[
            ("key", None),
            ("left", Some(0)),
            ("right", Some(1)),
            ("unmet", None),
        ],
        "Reading" => &[("row", Some(0)), ("value", Some(1))],
        "Open" => &[("row", Some(0)), ("unmet", None)],
        "Answered" => &[("row", Some(0)), ("answer", Some(1))],
        "Rejected" => &[("source", None), ("reason", None), ("raw", None)],
        "Document" => &[("name", None), ("text", None)],
        "EInvoice" => &[
            ("invoice_no", None),
            ("kind", None),
            ("issue_date", None),
            ("seller_vkn", None),
            ("seller_name", None),
            ("iban", None),
            ("buyer_vkn", None),
            ("buyer_name", None),
            ("ettn", None),
            ("net", None),
            ("vat", None),
            ("withheld", None),
            ("total", None),
            ("remarks", None),
        ],
        _ => &[],
    }
}

fn fields(program: &Program, ty: Option<&Type>, record: &Record) -> Vec<Shown> {
    let mut known: Vec<(&str, &str, Option<&Type>)> = Vec::new();
    if let Some(ty) = ty {
        let definition = program.defs.get(&ty.name).map(|d| &d.kind);
        if let Some(DefinitionKind::Record { fields }) = definition {
            known.extend(
                fields
                    .iter()
                    .map(|field| (field.name.as_str(), field.header(), Some(&field.ty))),
            );
        } else {
            let inner = |n: Option<usize>| n.and_then(|n| ty.args.get(n));
            let fields = built_in(ty).iter();
            known.extend(fields.map(|(name, n)| (*name, *name, inner(*n))));
        }
    }
    let shown = |label: &str, ty: Option<&Type>, value: &Value| Shown {
        label: label.to_owned(),
        value: match value {
            Value::List(items) if ty.is_some_and(|ty| !["List", "Table"].contains(&&*ty.name)) => {
                Sight::List(items.iter().map(|item| sight(program, ty, item)).collect())
            }
            value => sight(program, ty, value),
        },
    };
    let typed = known.iter().filter_map(|(name, label, ty)| {
        let value = record.get(name)?;
        Some(shown(label, *ty, value))
    });
    let rest = record
        .iter()
        .filter(|(name, _)| known.iter().all(|(known, _, _)| known != name));
    typed
        .chain(rest.map(|(name, value)| shown(name, None, value)))
        .collect()
}
