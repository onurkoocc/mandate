use std::collections::BTreeSet;

use mandate_card::{Shown, Sight, noted_label};
use mandate_lang::check::Shape;
use mandate_lang::ir::Program;
use mandate_runtime::{Fault, Origin, Record, Value};

use super::noted::Noted;
use super::types::enum_values;
use super::walk::Eval;

/// The label of a value of an enum.
pub(super) fn label(program: &Program, value: &mandate_runtime::Enum) -> String {
    enum_values(program, value.ty())
        .into_iter()
        .find(|(name, _)| *name == value.name())
        .map_or_else(|| value.name().to_owned(), |(_, label)| label.to_owned())
}

/// How a template writes a value (IR-77).
pub(super) fn text(program: &Program, value: &Value) -> Result<String, Fault> {
    Ok(match value {
        Value::Text(text) => text.clone(),
        Value::Int(n) => n.to_string(),
        Value::Dec(n) => n.to_string(),
        Value::Money(m) => format!("{} {}", m.amount(), m.currency()),
        Value::Date(d) => d.to_string(),
        Value::Month(m) => m.to_string(),
        Value::Currency(c) => c.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Enum(e) => label(program, e),
        Value::Inferred(_) => return Err(Fault::NotAccepted),
        Value::Option(_)
        | Value::List(_)
        | Value::Record(_)
        | Value::Row(_)
        | Value::Source(_)
        | Value::Receipt(_) => return Err(Fault::TypeError),
    })
}

/// What was noted, and the places of the rows around a value, whose notes
/// stand there.
#[derive(Clone, Copy)]
struct Notes<'n> {
    all: &'n [Noted],
    around: &'n BTreeSet<&'n Origin>,
}

impl Eval<'_> {
    /// A value as a card shows it, with the labels and the order of the
    /// program. A row also says what was noted about the places it came from,
    /// but for those of a row around it, which says so itself.
    pub(super) fn sight(&mut self, value: &Value, shape: &Shape) -> Result<Sight, Fault> {
        let noted = std::mem::take(&mut self.noted);
        let notes = Notes {
            all: &noted,
            around: &BTreeSet::new(),
        };
        let sight = self.sight_with(notes, value, shape);
        self.noted = noted;
        sight
    }

    fn sight_with(
        &mut self,
        notes: Notes<'_>,
        value: &Value,
        shape: &Shape,
    ) -> Result<Sight, Fault> {
        Ok(match (value, shape) {
            (Value::Inferred(value), _) => {
                Sight::Unaccepted(Box::new(self.sight_with(notes, value, shape)?))
            }
            (Value::Option(None), _) => Sight::Nothing,
            (Value::Option(Some(value)), Shape::Option(inside)) => {
                self.sight_with(notes, value, inside)?
            }
            (Value::Option(Some(value)), _) => self.sight_with(notes, value, &Shape::Any)?,
            (Value::Enum(e), _) => Sight::Plain(Value::Text(label(self.program, e))),
            (Value::List(items), _) => {
                let row = shape.row();
                Sight::List(
                    items
                        .iter()
                        .map(|item| self.sight_with(notes, item, row))
                        .collect::<Result<_, _>>()?,
                )
            }
            (Value::Record(fields), _) => Sight::Fields(self.shown(notes, fields, shape)?),
            (Value::Row(row), _) => {
                let origins = row.sources.origins().iter();
                let new: Vec<&Origin> =
                    origins.filter(|o| !notes.around.contains(o)).collect();
                let about = super::noted::about(notes.all, row, &new);
                let mut shown = if new.is_empty() {
                    self.shown(notes, &row.fields, shape)?
                } else {
                    let around = notes.around.iter().copied().chain(new).collect();
                    let around = &around;
                    self.shown(Notes { around, ..notes }, &row.fields, shape)?
                };
                if !about.is_empty() {
                    shown.push(Shown {
                        label: noted_label().to_owned(),
                        value: Sight::Plain(Value::Text(about.join("; "))),
                    });
                }
                Sight::Row(shown, row.sources.clone())
            }
            (plain, _) => Sight::Plain(plain.clone()),
        })
    }

    fn shown(
        &mut self,
        notes: Notes<'_>,
        record: &Record,
        shape: &Shape,
    ) -> Result<Vec<Shown>, Fault> {
        let mut out = Vec::new();
        for (name, label, shape) in self.fields(record, shape)? {
            let value = record.get(&name).ok_or(Fault::TypeError)?;
            out.push(Shown {
                label,
                value: self.sight_with(notes, value, &shape)?,
            });
        }
        Ok(out)
    }

    /// The name, label and type of each field, in the order of the program.
    /// A type that the program does not write has the order of the names.
    pub(super) fn fields(
        &mut self,
        record: &Record,
        shape: &Shape,
    ) -> Result<Vec<(String, String, Shape)>, Fault> {
        let plain = |name: &str, shape: &Shape| (name.to_owned(), name.to_owned(), shape.clone());
        Ok(match shape {
            Shape::Record(name) => self
                .known(name)?
                .iter()
                .map(|k| {
                    let name = k.field.name.clone();
                    let label = k.field.label.clone().unwrap_or_else(|| name.clone());
                    (name, label, k.shape.clone())
                })
                .collect(),
            Shape::Fields(fields) => fields.iter().map(|(n, s)| plain(n, s)).collect(),
            Shape::Reading(both) => vec![plain("row", &both.0), plain("value", &both.1)],
            _ => record.iter().map(|(n, _)| plain(n, &Shape::Any)).collect(),
        })
    }
}
