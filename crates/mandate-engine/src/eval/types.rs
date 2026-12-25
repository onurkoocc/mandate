use std::collections::BTreeMap;
use std::rc::Rc;

use mandate_lang::check::Shape;
use mandate_lang::ir::{DefinitionKind, EnumValue, Expr, Field, Program, Type};
use mandate_runtime::{Currency, Fault, Record, Row, Value};

use super::walk::{Eval, Halt};

/// A field of a record of the program.
pub(super) struct Known<'p> {
    pub(super) field: &'p Field,
    pub(super) shape: Shape,
}

const INVOICE_KINDS: [&str; 2] = ["sale", "refund"];

/// The names of the values of an enum and their labels, in order.
pub(super) fn enum_values<'p>(program: &'p Program, name: &str) -> Vec<(&'p str, &'p str)> {
    match program.defs.get(name).map(|d| &d.kind) {
        Some(DefinitionKind::Enum { values }) => values
            .iter()
            .map(|EnumValue { name, label, .. }| (name.as_str(), label.as_deref().unwrap_or(name)))
            .collect(),
        _ if name == "InvoiceKind" => INVOICE_KINDS.map(|kind| (kind, kind)).to_vec(),
        _ => Vec::new(),
    }
}

/// The value without any mark of model output.
pub(super) fn released(value: Value) -> Value {
    let record = |fields: &Record| {
        let fields = fields
            .iter()
            .map(|(name, value)| (name.to_owned(), released(value.clone())));
        Record::new(fields).unwrap_or_default()
    };
    match value {
        value if !is_marked(&value) => value,
        Value::Inferred(value) => released(*value),
        Value::Option(Some(value)) => Value::Option(Some(Box::new(released(*value)))),
        Value::List(items) => Value::List(items.into_iter().map(released).collect()),
        Value::Record(fields) => Value::Record(record(&fields)),
        Value::Row(row) => Value::Row(Row {
            fields: record(&row.fields),
            sources: row.sources,
        }),
        value => value,
    }
}

/// The value as model output that nobody has accepted.
pub(super) fn inferred(value: Value) -> Value {
    Value::Inferred(Box::new(released(value)))
}

/// Whether the value is or holds model output that nobody has accepted.
pub(super) fn is_marked(value: &Value) -> bool {
    match value {
        Value::Inferred(_) => true,
        Value::Option(Some(value)) => is_marked(value),
        Value::List(items) => items.iter().any(is_marked),
        Value::Record(fields) => fields.iter().any(|(_, value)| is_marked(value)),
        Value::Row(row) => row.fields.iter().any(|(_, value)| is_marked(value)),
        _ => false,
    }
}

fn fields_of(value: &Value) -> Result<&Record, Fault> {
    match value {
        Value::Record(fields) => Ok(fields),
        Value::Row(row) => Ok(&row.fields),
        Value::Inferred(_) => Err(Fault::NotAccepted),
        _ => Err(Fault::TypeError),
    }
}

pub(super) fn currency_fits(wanted: Option<Currency>, found: Currency) -> Result<(), Fault> {
    if wanted.is_none_or(|wanted| wanted == found) {
        Ok(())
    } else {
        Err(Fault::CurrencyMismatch)
    }
}

impl<'p> Eval<'p> {
    /// The type that the program writes at a place.
    pub(super) fn shape(&mut self, ty: &'p Type) -> Rc<Shape> {
        let program = self.program;
        let place = std::ptr::from_ref(ty).addr();
        Rc::clone(
            self.shapes
                .entry(place)
                .or_insert_with(|| Rc::new(Shape::of(program, ty))),
        )
    }

    /// The fields of a record of the program, in order.
    pub(super) fn known(&mut self, name: &str) -> Result<Rc<Vec<Known<'p>>>, Fault> {
        if let Some(known) = self.records.get(name) {
            return Ok(Rc::clone(known));
        }
        let program = self.program;
        let Some((name, DefinitionKind::Record { fields })) =
            program.defs.get_key_value(name).map(|(n, d)| (n, &d.kind))
        else {
            return Err(Fault::TypeError);
        };
        let known = fields
            .iter()
            .map(|field| Known {
                field,
                shape: Shape::of(program, &field.ty),
            })
            .collect();
        let known = Rc::new(known);
        self.records.insert(name, Rc::clone(&known));
        Ok(known)
    }

    /// The value at a place of this type: an `Int` widened to a `Dec`, and
    /// amounts held to the currency. `None` when nothing changes.
    fn change(&mut self, value: &Value, shape: &Shape) -> Result<Option<Value>, Fault> {
        Ok(match (shape, value) {
            (Shape::Any, _) => None,
            (_, Value::Inferred(value)) => self.change(value, shape)?.map(inferred),
            (Shape::Dec, Value::Int(n)) => Some(Value::Dec((*n).into())),
            (Shape::Bool, Value::Bool(_))
            | (Shape::Int, Value::Int(_))
            | (Shape::Dec, Value::Dec(_))
            | (Shape::Text, Value::Text(_))
            | (Shape::Date, Value::Date(_))
            | (Shape::Month, Value::Month(_))
            | (Shape::Currency, Value::Currency(_))
            | (Shape::Source, Value::Source(_))
            | (Shape::Receipt, Value::Receipt(_))
            | (Shape::Option(_), Value::Option(None)) => None,
            (Shape::Money(wanted), Value::Money(m)) => {
                currency_fits(*wanted, m.currency())?;
                None
            }
            (Shape::Enum(name), Value::Enum(e)) => {
                let is_value = |(known, _): &(&str, &str)| *known == e.name();
                if e.ty() != name || !enum_values(self.program, name).iter().any(is_value) {
                    return Err(Fault::TypeError);
                }
                None
            }
            (Shape::Option(inside), Value::Option(Some(value))) => self
                .change(value, inside)?
                .map(|value| Value::Option(Some(Box::new(value)))),
            (Shape::List(row), Value::List(items)) => {
                let mut changed: Option<Vec<Value>> = None;
                for (i, item) in items.iter().enumerate() {
                    if let Some(new) = self.change(item, row)? {
                        let items = changed.get_or_insert_with(|| items.clone());
                        if let Some(old) = items.get_mut(i) {
                            *old = new;
                        }
                    }
                }
                changed.map(Value::List)
            }
            (Shape::Record(name), _) => {
                let known = self.known(name)?;
                let fields = known.iter().map(|k| (k.field.name.as_str(), &k.shape));
                self.change_fields(value, &fields.collect::<Vec<_>>())?
            }
            (Shape::Fields(fields), _) => {
                let fields = fields.iter().map(|(name, shape)| (name.as_str(), shape));
                self.change_fields(value, &fields.collect::<Vec<_>>())?
            }
            (Shape::Reading(both), _) => {
                self.change_fields(value, &[("row", &both.0), ("value", &both.1)])?
            }
            _ => return Err(Fault::TypeError),
        })
    }

    fn change_fields(
        &mut self,
        value: &Value,
        shapes: &[(&str, &Shape)],
    ) -> Result<Option<Value>, Fault> {
        let fields = fields_of(value)?;
        if fields.iter().count() != shapes.len() {
            return Err(Fault::TypeError);
        }
        let mut changed = BTreeMap::new();
        for (name, shape) in shapes {
            let old = fields.get(name).ok_or(Fault::TypeError)?;
            if let Some(new) = self.change(old, shape)? {
                changed.insert(*name, new);
            }
        }
        if changed.is_empty() {
            return Ok(None);
        }
        let fields = Record::new(fields.iter().map(|(name, old)| {
            let new = changed.remove(name).unwrap_or_else(|| old.clone());
            (name.to_owned(), new)
        }))?;
        Ok(Some(Value::Record(fields).with_sources(value.sources())))
    }

    /// The value where a type is written.
    pub(super) fn typed(&mut self, value: Value, shape: &Shape) -> Result<Value, Fault> {
        Ok(self.change(&value, shape)?.unwrap_or(value))
    }

    /// A value from outside where a type is written: only the value of a
    /// `Reading` is model output that nobody has accepted, and it always is.
    pub(super) fn outside(&mut self, value: Value, shape: &Shape) -> Result<Value, Fault> {
        if !self.holds_reading(shape)? {
            if is_marked(&value) {
                return Err(Fault::NotAccepted);
            }
            return self.typed(value, shape);
        }
        let value = self.typed(released(value), shape)?;
        self.marked(value, shape)
    }

    fn holds_reading(&mut self, shape: &Shape) -> Result<bool, Fault> {
        Ok(match shape {
            Shape::Reading(_) => true,
            Shape::Option(inside) | Shape::List(inside) => self.holds_reading(inside)?,
            Shape::Fields(fields) => {
                for (_, shape) in fields {
                    if self.holds_reading(shape)? {
                        return Ok(true);
                    }
                }
                false
            }
            Shape::Record(name) => {
                if let Some(holds) = self.readings.get(name) {
                    return Ok(*holds);
                }
                let known = self.known(name)?;
                let mut holds = false;
                for one in known.iter() {
                    holds = holds || self.holds_reading(&one.shape)?;
                }
                self.readings.insert(name.clone(), holds);
                holds
            }
            _ => false,
        })
    }

    fn marked(&mut self, value: Value, shape: &Shape) -> Result<Value, Fault> {
        let shapes: Vec<(String, Shape)> = match (shape, &value) {
            (Shape::Option(inside), Value::Option(Some(value))) => {
                let value = self.marked((**value).clone(), inside)?;
                return Ok(Value::Option(Some(Box::new(value))));
            }
            (Shape::List(row), Value::List(items)) => {
                let items = items.iter().map(|item| self.marked(item.clone(), row));
                return Ok(Value::List(items.collect::<Result<_, _>>()?));
            }
            (Shape::Record(name), _) => self
                .known(name)?
                .iter()
                .map(|k| (k.field.name.clone(), k.shape.clone()))
                .collect(),
            (Shape::Fields(fields), _) => fields.clone(),
            (Shape::Reading(both), _) => vec![("row".to_owned(), both.0.clone())],
            _ => return Ok(value),
        };
        let mut out = Vec::new();
        for (name, old) in fields_of(&value)?.iter() {
            let new = match shapes.iter().find(|(known, _)| known == name) {
                Some((_, shape)) => self.marked(old.clone(), shape)?,
                None => inferred(old.clone()),
            };
            out.push((name.to_owned(), new));
        }
        Ok(Value::Record(Record::new(out)?).with_sources(value.sources()))
    }

    /// The first field of a record of the program in the value whose `where`
    /// does not hold (IR-45).
    pub(super) fn refused(
        &mut self,
        value: &Value,
        shape: &Shape,
    ) -> Result<Option<&'p Field>, Halt> {
        match (shape, value) {
            (_, Value::Inferred(value)) => self.refused(value, shape),
            (Shape::Option(inside), Value::Option(Some(value))) => self.refused(value, inside),
            (Shape::List(row), Value::List(items)) => {
                for item in items {
                    if let Some(field) = self.refused(item, row)? {
                        return Ok(Some(field));
                    }
                }
                Ok(None)
            }
            (Shape::Record(name), _) => {
                let known = self.known(name)?;
                let fields = fields_of(value)?;
                for one in known.iter() {
                    let value = fields.get(&one.field.name).ok_or(Fault::TypeError)?;
                    if let Some(field) = self.refused(value, &one.shape)? {
                        return Ok(Some(field));
                    }
                }
                self.unmet(&known, fields)
            }
            (Shape::Fields(shapes), _) => {
                let fields = fields_of(value)?;
                for (name, shape) in shapes {
                    let value = fields.get(name).ok_or(Fault::TypeError)?;
                    if let Some(field) = self.refused(value, shape)? {
                        return Ok(Some(field));
                    }
                }
                Ok(None)
            }
            (Shape::Reading(both), _) => {
                let fields = fields_of(value)?;
                for (name, shape) in [("row", &both.0), ("value", &both.1)] {
                    let value = fields.get(name).ok_or(Fault::TypeError)?;
                    if let Some(field) = self.refused(value, shape)? {
                        return Ok(Some(field));
                    }
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// The first field of these whose own `where` does not hold.
    pub(super) fn unmet(
        &mut self,
        known: &[Known<'p>],
        fields: &Record,
    ) -> Result<Option<&'p Field>, Halt> {
        let tests: Vec<(&'p Field, &'p Expr)> = known
            .iter()
            .filter_map(|k| Some((k.field, k.field.condition.as_ref()?)))
            .collect();
        if tests.is_empty() {
            return Ok(None);
        }
        let mut names = Vec::new();
        for one in known {
            let name = one.field.name.as_str();
            let value = fields.get(name).ok_or(Fault::TypeError)?;
            names.push((name, Rc::new(value.clone())));
        }
        self.frame(names, |eval| {
            for (field, test) in tests {
                let inside = match fields.get(&field.name) {
                    Some(Value::Option(None)) => continue,
                    Some(Value::Option(Some(inside))) => Some(Rc::new((**inside).clone())),
                    _ => None,
                };
                let holds = match inside {
                    None => eval.condition(test)?,
                    Some(inside) => {
                        eval.names.push((&field.name, inside));
                        let holds = eval.condition(test)?;
                        eval.names.pop();
                        holds
                    }
                };
                if !holds {
                    return Ok(Some(field));
                }
            }
            Ok(None)
        })
    }
}
