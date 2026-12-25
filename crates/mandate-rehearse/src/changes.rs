use std::collections::{BTreeMap, BTreeSet};

use crate::RehearseFault;
use crate::compare::{listed, set_of};
use crate::map::Map;
use crate::side::{File, Seen, Unit, key, same_homes, side};

/// What of a unit changed from one result to the next.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aspect {
    /// Its set, or how often it is there.
    Set,
    /// What it was matched with.
    Link,
    /// The value of this name.
    Value(String),
    /// Its reasons.
    Reasons,
}

/// One change, with what the key says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The unit.
    pub unit: Unit,
    /// What changed.
    pub aspect: Aspect,
    /// The old result. `None` when it does not have the unit.
    pub old: Option<String>,
    /// The new result. `None` when it does not have the unit.
    pub new: Option<String>,
    /// The key. `None` when it does not have the unit or does not say it.
    pub key: Option<String>,
}

/// The new result beside the old one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    /// The changes that the map can see.
    pub changes: Vec<Change>,
    /// Whether the two files are the same byte for byte. When they are not
    /// and there is no change, something changed that the map does not name,
    /// and a person has to be told so.
    pub same_bytes: bool,
}

fn said(all: &[Seen]) -> BTreeMap<Aspect, String> {
    let mut out = BTreeMap::new();
    if all.is_empty() {
        return out;
    }
    let mut sets: Vec<&str> = all.iter().map(set_of).collect();
    sets.sort_unstable();
    out.insert(Aspect::Set, listed(sets));
    let links: BTreeSet<&Unit> = all.iter().flat_map(|seen| &seen.links).collect();
    if !links.is_empty() {
        out.insert(Aspect::Link, listed(links));
    }
    let reasons = all.iter().filter_map(|seen| seen.reasons.as_ref());
    let reasons: BTreeSet<&String> = reasons.flatten().collect();
    if !reasons.is_empty() {
        out.insert(Aspect::Reasons, listed(reasons));
    }
    let mut values: BTreeMap<&String, BTreeSet<String>> = BTreeMap::new();
    for ((name, of), value) in all.iter().flat_map(|seen| &seen.values) {
        let value = value.iter().map(|value| match of.len() {
            0 | 1 => value.clone(),
            _ => format!("{value} for {}", listed(of)),
        });
        values.entry(name).or_default().extend(value);
    }
    for (name, values) in values {
        if !values.is_empty() {
            out.insert(Aspect::Value(name.clone()), listed(values));
        }
    }
    out
}

/// Compares the results of two runs over the same inputs, such as before and
/// after a change of the model, and puts the key beside each change.
///
/// # Errors
///
/// As [`crate::compare`].
pub fn changes(
    map: &Map,
    finished: File<'_>,
    old: File<'_>,
    new: File<'_>,
) -> Result<Changes, RehearseFault> {
    let before = side(old, map, &map.result)?;
    let after = side(new, map, &map.result)?;
    same_homes(&before, &after)?;
    let (wanted, _) = key(finished, map, &[&before, &after])?;
    let wanted: BTreeMap<&Unit, &Seen> = wanted.iter().map(|seen| (&seen.unit, seen)).collect();
    let added = after.order.iter();
    let added = added.filter(|unit| before.of(unit).is_empty());
    let mut out = Vec::new();
    for unit in before.order.iter().chain(added) {
        let (was, is) = (said(before.of(unit)), said(after.of(unit)));
        let judged = wanted
            .get(unit)
            .map(|seen| said(std::slice::from_ref(*seen)));
        let judged = judged.unwrap_or_default();
        let aspects: BTreeSet<&Aspect> = was.keys().chain(is.keys()).collect();
        for aspect in aspects {
            let (old, new) = (was.get(aspect), is.get(aspect));
            if old != new {
                out.push(Change {
                    unit: unit.clone(),
                    aspect: aspect.clone(),
                    old: old.cloned(),
                    new: new.cloned(),
                    key: judged.get(aspect).cloned(),
                });
            }
        }
    }
    Ok(Changes {
        changes: out,
        same_bytes: old.bytes == new.bytes,
    })
}
