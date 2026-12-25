//! Tables: lists whose rows carry their origins (IR-89, IR-97, IR-98). A
//! function value of the program is a closure, and its error ends the call.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::dec::Total;
use crate::value::Record;
use crate::{Currency, Dec, Fault, Int, Money, Sources, Value, ops, text};

/// The text two keys share when they are equal.
///
/// # Errors
///
/// `type_error` when the key holds an `Option` (IR-83), `not_accepted`.
pub fn key_text(key: &Value) -> Result<String, Fault> {
    let plain = key.plain()?;
    if plain.holds_option() {
        return Err(Fault::TypeError);
    }
    Ok(plain.to_canonical())
}

fn keys<E: From<Fault>>(
    table: &[Value],
    mut key: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Vec<(String, Value)>, E> {
    table
        .iter()
        .map(|row| {
            let key = key(row)?;
            Ok((key_text(&key)?, key))
        })
        .collect()
}

fn sources_of<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Option<Sources> {
    Sources::union(rows.into_iter().filter_map(Value::sources))
}

/// The rows for which `keep` is true.
///
/// # Errors
///
/// Those of `keep`.
pub fn filter<E>(
    table: &[Value],
    mut keep: impl FnMut(&Value) -> Result<bool, E>,
) -> Result<Vec<Value>, E> {
    let mut out = Vec::new();
    for row in table {
        if keep(row)? {
            out.push(row.clone());
        }
    }
    Ok(out)
}

/// One record or value for each row. A record keeps the origins of its row.
///
/// # Errors
///
/// Those of `make`.
pub fn select<E>(
    table: &[Value],
    mut make: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Vec<Value>, E> {
    table
        .iter()
        .map(|row| Ok(make(row)?.with_sources(row.sources())))
        .collect()
}

fn order(a: &Value, b: &Value) -> Result<Ordering, Fault> {
    match (a, b) {
        (Value::Text(a), Value::Text(b)) => Ok(text::compare(a, b)),
        (Value::Bool(a), Value::Bool(b)) => Ok(a.cmp(b)),
        _ => ops::compare(a, b),
    }
}

/// The rows in the order of their keys; equal rows keep their order. `keys`
/// gives a row one key for each of `descending`. The key of an enum value is
/// its label, as text.
///
/// # Errors
///
/// Those of `keys`, `type_error` for a key without an order,
/// `currency_mismatch` or `not_accepted`.
pub fn sort<E: From<Fault>>(
    table: &[Value],
    descending: &[bool],
    mut keys: impl FnMut(&Value) -> Result<Vec<Value>, E>,
) -> Result<Vec<Value>, E> {
    let mut rows: Vec<(Vec<Value>, &Value)> = Vec::new();
    for row in table {
        let own = keys(row)?;
        if own.len() != descending.len() {
            return Err(Fault::TypeError.into());
        }
        let first = rows.first().map_or(&own, |(first, _)| first);
        for (a, b) in first.iter().zip(&own) {
            order(a, b)?;
        }
        rows.push((own, row));
    }
    rows.sort_by(|(a, _), (b, _)| {
        a.iter()
            .zip(b)
            .zip(descending)
            .map(|((a, b), down)| {
                let order = order(a, b).unwrap_or(Ordering::Equal);
                if *down { order.reverse() } else { order }
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    Ok(rows.into_iter().map(|(_, row)| row.clone()).collect())
}

/// One row for each key, in order of first appearance, with the origins of
/// its whole group.
///
/// # Errors
///
/// Those of `by` and `make`, and of [`key_text`].
pub fn group<E: From<Fault>>(
    table: &[Value],
    by: impl FnMut(&Value) -> Result<Value, E>,
    mut make: impl FnMut(&Value, &[Value]) -> Result<Value, E>,
) -> Result<Vec<Value>, E> {
    let mut places = BTreeMap::new();
    let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
    for ((text, key), row) in keys(table, by)?.into_iter().zip(table) {
        let place = *places.entry(text).or_insert(groups.len());
        match groups.get_mut(place) {
            Some((_, rows)) => rows.push(row.clone()),
            None => groups.push((key, vec![row.clone()])),
        }
    }
    groups
        .iter()
        .map(|(key, rows)| Ok(make(key, rows)?.with_sources(sources_of(rows).as_ref())))
        .collect()
}

/// The sets of [`unique`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unique {
    /// The first row of each key.
    pub kept: Vec<Value>,
    /// The later ones.
    pub repeated: Vec<Value>,
}

/// Separates the first row of each key from the later ones.
///
/// # Errors
///
/// Those of `by` and of [`key_text`].
pub fn unique<E: From<Fault>>(
    table: &[Value],
    by: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Unique, E> {
    let mut seen = BTreeMap::new();
    let mut out = Unique::default();
    for ((text, _), row) in keys(table, by)?.into_iter().zip(table) {
        let set = if seen.insert(text, ()).is_none() {
            &mut out.kept
        } else {
            &mut out.repeated
        };
        set.push(row.clone());
    }
    Ok(out)
}

/// What a sum adds up, which the program's types say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SumOf {
    /// `Int`.
    Int,
    /// `Dec`.
    Dec,
    /// `Money<C>`.
    Money(Currency),
    /// `Money` of a currency that only the rows tell.
    AnyMoney,
}

/// The exact sum. Only the result must fit its type, so the order of the
/// rows cannot change it.
///
/// # Errors
///
/// Those of `amount`, `overflow`, `currency_mismatch`, `empty_sum`,
/// `type_error` or `not_accepted`.
pub fn sum<E: From<Fault>>(
    table: &[Value],
    of: SumOf,
    mut amount: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Value, E> {
    let mut total = Total::default();
    let mut currency = match of {
        SumOf::Money(currency) => Some(currency),
        _ => None,
    };
    for row in table {
        let part = match (of, amount(row)?) {
            (SumOf::Int | SumOf::Dec, Value::Int(n)) => n.into(),
            (SumOf::Dec, Value::Dec(n)) => n,
            (SumOf::Money(_) | SumOf::AnyMoney, Value::Money(m)) => {
                if *currency.get_or_insert(m.currency()) != m.currency() {
                    return Err(Fault::CurrencyMismatch.into());
                }
                m.amount()
            }
            (_, Value::Inferred(_)) => return Err(Fault::NotAccepted.into()),
            _ => return Err(Fault::TypeError.into()),
        };
        total.add(part)?;
    }
    let total = total.get()?;
    Ok(match of {
        SumOf::Int => Value::Int(whole(total)?),
        SumOf::Dec => Value::Dec(total),
        SumOf::Money(_) | SumOf::AnyMoney => {
            Value::Money(Money::new(total, currency.ok_or(Fault::EmptySum)?)?)
        }
    })
}

fn whole(n: Dec) -> Result<Int, Fault> {
    i64::try_from(n.coefficient())
        .ok()
        .and_then(Int::new)
        .ok_or(Fault::Overflow)
}

fn extreme<E: From<Fault>>(
    table: &[Value],
    wanted: Ordering,
    mut value: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Option<Value>, E> {
    let mut best: Option<Value> = None;
    for row in table {
        let next = value(row)?;
        if ops::compare(&next, best.as_ref().unwrap_or(&next))? == wanted || best.is_none() {
            best = Some(next);
        }
    }
    Ok(best)
}

/// The least value; none for an empty table.
///
/// # Errors
///
/// Those of `value` and of [`ops::compare`].
pub fn min<E: From<Fault>>(
    table: &[Value],
    value: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Option<Value>, E> {
    extreme(table, Ordering::Less, value)
}

/// The greatest value; none for an empty table.
///
/// # Errors
///
/// Those of `value` and of [`ops::compare`].
pub fn max<E: From<Fault>>(
    table: &[Value],
    value: impl FnMut(&Value) -> Result<Value, E>,
) -> Result<Option<Value>, E> {
    extreme(table, Ordering::Greater, value)
}

/// True when `test` holds for a row. Every row is tested.
///
/// # Errors
///
/// Those of `test`.
pub fn any<E>(table: &[Value], mut test: impl FnMut(&Value) -> Result<bool, E>) -> Result<bool, E> {
    table
        .iter()
        .try_fold(false, |found, row| Ok(test(row)? || found))
}

/// True when `test` holds for every row. Every row is tested.
///
/// # Errors
///
/// Those of `test`.
pub fn all<E>(table: &[Value], mut test: impl FnMut(&Value) -> Result<bool, E>) -> Result<bool, E> {
    table
        .iter()
        .try_fold(true, |held, row| Ok(test(row)? && held))
}

/// The sets of [`check`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// The rows that meet every criterion.
    pub accepted: Vec<Value>,
    /// `row` and the labels it does not meet, `unmet`.
    pub open: Vec<Value>,
}

fn labels(unmet: Vec<String>) -> Value {
    Value::List(unmet.into_iter().map(Value::Text).collect())
}

/// Tests every row; `unmet` gives the labels of the criteria a row does not
/// meet.
///
/// # Errors
///
/// Those of `unmet`.
pub fn check<E>(
    table: &[Value],
    mut unmet: impl FnMut(&Value) -> Result<Vec<String>, E>,
) -> Result<Checked, E> {
    let mut out = Checked::default();
    for row in table {
        let unmet = unmet(row)?;
        if unmet.is_empty() {
            out.accepted.push(row.clone());
        } else {
            let open = Record::of([("row", row.clone()), ("unmet", labels(unmet))]);
            out.open
                .push(Value::Record(open).with_sources(row.sources()));
        }
    }
    Ok(out)
}

/// The sets of [`match_exact`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matching {
    /// `left` and `right`.
    pub matched: Vec<Value>,
    /// The rows of the left table whose key the right one lacks.
    pub only_left: Vec<Value>,
    /// The rows of the right table whose key the left one lacks.
    pub only_right: Vec<Value>,
    /// `key`, the tables `left` and `right`, and `unmet`.
    pub ambiguous: Vec<Value>,
}

/// How [`match_exact`] treats a key that several left rows have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Many {
    /// It is ambiguous.
    No,
    /// Each left row is matched alone.
    Left,
}

fn ambiguous(key: &Value, left: &[&Value], right: &[&Value], unmet: Vec<String>) -> Value {
    let rows = |rows: &[&Value]| Value::List(rows.iter().map(|row| (*row).clone()).collect());
    let record = Record::of([
        ("key", key.clone()),
        ("left", rows(left)),
        ("right", rows(right)),
        ("unmet", labels(unmet)),
    ]);
    Value::Record(record).with_sources(sources_of(left.iter().chain(right).copied()).as_ref())
}

/// Matches two tables by equal keys (IR-97); `unmet` gives the labels of the
/// criteria a pair does not meet.
///
/// # Errors
///
/// Those of the functions given and of [`key_text`].
pub fn match_exact<E: From<Fault>>(
    left: &[Value],
    right: &[Value],
    left_key: impl FnMut(&Value) -> Result<Value, E>,
    right_key: impl FnMut(&Value) -> Result<Value, E>,
    mut unmet: impl FnMut(&Value, &Value) -> Result<Vec<String>, E>,
    many: Many,
) -> Result<Matching, E> {
    let left_keys = keys(left, left_key)?;
    let right_keys = keys(right, right_key)?;
    let mut sides: BTreeMap<&str, (Vec<&Value>, Vec<&Value>)> = BTreeMap::new();
    for ((key, _), row) in left_keys.iter().zip(left) {
        sides.entry(key).or_default().0.push(row);
    }
    for ((key, _), row) in right_keys.iter().zip(right) {
        sides.entry(key).or_default().1.push(row);
    }
    let mut out = Matching::default();
    let mut told = BTreeMap::new();
    for ((text, key), row) in left_keys.iter().zip(left) {
        let Some((lefts, rights)) = sides.get(text.as_str()) else {
            continue;
        };
        let single = lefts.len() == 1 || many == Many::Left;
        match rights.as_slice() {
            [] => out.only_left.push(row.clone()),
            [other] if single => {
                let unmet = unmet(row, other)?;
                if unmet.is_empty() {
                    let pair = Record::of([("left", row.clone()), ("right", (*other).clone())]);
                    let sources = sources_of([row, *other]);
                    out.matched
                        .push(Value::Record(pair).with_sources(sources.as_ref()));
                } else {
                    out.ambiguous.push(ambiguous(key, &[row], &[*other], unmet));
                }
            }
            rights => {
                if told.insert(text.as_str(), ()).is_none() {
                    out.ambiguous
                        .push(ambiguous(key, lefts, rights, Vec::new()));
                }
            }
        }
    }
    for ((key, _), row) in right_keys.iter().zip(right) {
        if sides
            .get(key.as_str())
            .is_some_and(|(lefts, _)| lefts.is_empty())
        {
            out.only_right.push(row.clone());
        }
    }
    Ok(out)
}
