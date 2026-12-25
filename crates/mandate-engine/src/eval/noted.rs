use std::collections::BTreeSet;

use mandate_card::noted;
use mandate_runtime::{Json, Origin, Record, Row, Value};

/// What a note is about.
enum About {
    All,
    /// Rows by their number, from the first to the last of each run of them.
    Rows(Vec<(i64, i64)>),
    Files(BTreeSet<String>),
}

/// What a reader noticed in a file that a person should know (IR-108).
struct Note {
    name: String,
    places: Vec<String>,
    about: About,
}

/// The notes of one read of an input.
pub(super) struct Noted {
    input: String,
    part: Option<String>,
    notes: Vec<Note>,
}

fn texts(value: &Value) -> Option<Vec<String>> {
    let Value::List(items) = value else {
        return None;
    };
    let text = |item: &Value| match item {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    };
    items.iter().map(text).collect()
}

fn runs(value: &Value) -> Option<Vec<(i64, i64)>> {
    let Value::List(items) = value else {
        return None;
    };
    let run = |item: &Value| match item {
        Value::List(ends) => match ends.as_slice() {
            [Value::Int(first), Value::Int(last)] => Some((first.get(), last.get())),
            _ => None,
        },
        _ => None,
    };
    let mut all: Vec<(i64, i64)> = items.iter().map(run).collect::<Option<_>>()?;
    if all.iter().any(|(first, last)| *first < 1 || last < first) {
        return None;
    }
    all.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (first, last) in all {
        match out.last_mut() {
            Some((_, end)) if first <= end.saturating_add(1) => *end = last.max(*end),
            _ => out.push((first, last)),
        }
    }
    Some(out)
}

fn is_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl Note {
    fn read(value: &Value) -> Option<Note> {
        let Value::Record(fields) = value else {
            return None;
        };
        let known = ["count", "files", "note", "places", "rows"];
        if fields.iter().any(|(name, _)| !known.contains(&name)) {
            return None;
        }
        let Some(Value::Text(name)) = fields.get("note") else {
            return None;
        };
        let Some(Value::Int(count)) = fields.get("count") else {
            return None;
        };
        let about = match (fields.get("rows"), fields.get("files")) {
            (None, None) => About::All,
            (Some(rows), None) => About::Rows(runs(rows)?),
            (None, Some(files)) => About::Files(texts(files)?.into_iter().collect()),
            (Some(_), Some(_)) => return None,
        };
        (is_name(name) && count.get() > 0).then_some(Note {
            name: name.clone(),
            places: texts(fields.get("places")?)?,
            about,
        })
    }

    fn holds(&self, origin: &Origin) -> bool {
        match &self.about {
            About::All => true,
            About::Rows(runs) => origin.row().is_some_and(|row| {
                let after = runs.partition_point(|(first, _)| *first <= row.get());
                let run = after.checked_sub(1).and_then(|at| runs.get(at));
                run.is_some_and(|(_, last)| row.get() <= *last)
            }),
            About::Files(files) => files.contains(origin.name()),
        }
    }

    fn text(&self) -> String {
        let text = noted(&self.name);
        match &self.about {
            About::All if self.places.iter().any(|place| !place.is_empty()) => {
                format!("{text} ({})", self.places.join(", "))
            }
            _ => text,
        }
    }
}

/// The notes of an answer as they are stored, or `None` when they do not have
/// their form.
pub(super) fn stored(notes: &[Json]) -> Option<Value> {
    let notes: Vec<Value> = notes
        .iter()
        .map(|note| Value::from_json(note).ok())
        .collect::<Option<_>>()?;
    let fit = notes.iter().all(|note| Note::read(note).is_some());
    fit.then_some(Value::List(notes))
}

/// The sheet that the rows of a read came from.
fn part_of(read: &Record) -> Option<String> {
    let sets = ["rows", "rejected"].into_iter();
    let mut rows = sets.filter_map(|set| match read.get(set) {
        Some(Value::List(rows)) => rows.first()?.sources(),
        _ => None,
    });
    let part = rows.next()?.origins().first()?.part();
    part.map(str::to_owned)
}

impl Noted {
    /// Takes the notes out of the result of a read, which the program does
    /// not see.
    pub(super) fn take(input: &str, part: Option<&str>, read: Record) -> (Record, Option<Noted>) {
        let Some(Value::List(notes)) = read.get("notes") else {
            return (read, None);
        };
        let notes = notes.iter().filter_map(Note::read).collect();
        let part = part.map(str::to_owned).or_else(|| part_of(&read));
        let rest = read.iter().filter(|(name, _)| *name != "notes");
        let rest = rest.map(|(name, value)| (name.to_owned(), value.clone()));
        let rest = Record::new(rest.collect::<Vec<_>>()).unwrap_or_default();
        let noted = Noted {
            input: input.to_owned(),
            part,
            notes,
        };
        (rest, Some(noted))
    }
}

/// What was noted about those places of a row that are in `places`.
pub(super) fn about(all: &[Noted], row: &Row, places: &[&Origin]) -> Vec<String> {
    let mut out = Vec::new();
    let many = row.sources.origins().len() > 1;
    for origin in places.iter().copied() {
        let of = all.iter().filter(|noted| {
            noted.input == origin.input() && noted.part.as_deref() == origin.part()
        });
        for note in of
            .flat_map(|noted| &noted.notes)
            .filter(|n| n.holds(origin))
        {
            let text = if many {
                format!("{}: {}", super::files::place(origin), note.text())
            } else {
                note.text()
            };
            if !out.contains(&text) {
                out.push(text);
            }
        }
    }
    out
}
