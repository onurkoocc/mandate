//! The lines of a card.

use std::fmt::Write as _;

use mandate_lang::is_unseen;
use mandate_runtime::{Origin, Sources, Value};

use crate::words::{Words, fill};
use crate::{Shown, Sight};

/// `text` with each character that nobody sees as its code (DEC-63).
pub(crate) fn seen(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c != '\t' && c != '\n' && is_unseen(c) {
            let _ = write!(out, "[U+{:04X}]", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) struct Lines<'w> {
    pub(crate) words: &'w Words,
    out: String,
}

impl Lines<'_> {
    pub(crate) fn new(words: &Words) -> Lines<'_> {
        Lines {
            words,
            out: String::new(),
        }
    }

    pub(crate) fn finish(self) -> String {
        self.out
    }

    pub(crate) fn gap(&mut self) {
        if !self.out.is_empty() {
            self.out.push('\n');
        }
    }

    /// One line. A line break in it goes on in a marked line, so that no
    /// value can pose as a line of the card.
    pub(crate) fn line(&mut self, indent: usize, line: &str) {
        for (n, part) in seen(line).split('\n').enumerate() {
            if n > 0 || !part.is_empty() {
                self.out.push_str(&"  ".repeat(indent));
            }
            self.out.push_str(if n > 0 { "| " } else { "" });
            self.out.push_str(part);
            self.out.push('\n');
        }
    }

    pub(crate) fn put(&mut self, indent: usize, word: &str, with: &[&str]) {
        self.line(indent, &fill(word, with));
    }

    /// The first line of a part.
    pub(crate) fn part(&mut self, word: &str, with: &[&str]) {
        self.gap();
        self.put(0, word, with);
    }

    pub(crate) fn all(&mut self, indent: usize, shown: &[Shown]) {
        for one in shown {
            self.value(indent, &one.label, &one.value);
        }
    }

    pub(crate) fn value(&mut self, indent: usize, label: &str, value: &Sight) {
        let inner = indent.saturating_add(1);
        match value {
            Sight::Unaccepted(value) => {
                let label = fill(self.words.unaccepted, &[label]);
                self.value(indent, &label, value);
            }
            Sight::List(items) if items.iter().any(has_parts) => {
                let count = match items.len() {
                    1 => self.words.one_row.to_owned(),
                    n => fill(self.words.rows, &[&n.to_string()]),
                };
                self.put(indent, self.words.labelled, &[label, &count]);
                self.rows(inner, items);
            }
            Sight::List(items) if !items.is_empty() => {
                self.line(indent, &format!("{label}:"));
                for item in items {
                    self.line(inner, &format!("- {}", self.plain(item)));
                }
            }
            Sight::Fields(fields) => {
                self.line(indent, &format!("{label}:"));
                self.all(inner, fields);
            }
            Sight::Row(fields, sources) => {
                self.line(indent, &format!("{label}:"));
                self.put(inner, self.words.from, &[&self.origins(sources)]);
                self.all(inner, fields);
            }
            plain => {
                let plain = self.plain(plain);
                self.put(indent, self.words.labelled, &[label, &plain]);
            }
        }
    }

    pub(crate) fn rows(&mut self, indent: usize, rows: &[Sight]) {
        for (n, row) in rows.iter().enumerate() {
            let n = n.saturating_add(1).to_string();
            let (row, unaccepted) = match row {
                Sight::Unaccepted(row) => (&**row, true),
                row => (row, false),
            };
            let head = match row {
                Sight::Row(_, sources) => fill(self.words.row_from, &[&n, &self.origins(sources)]),
                _ => fill(self.words.row, &[&n]),
            };
            let head = if unaccepted {
                fill(self.words.unaccepted, &[&head])
            } else {
                head
            };
            match row {
                Sight::Row(fields, _) | Sight::Fields(fields) => {
                    self.line(indent, &head);
                    self.all(indent.saturating_add(1), fields);
                }
                other => self.value(indent, &head, other),
            }
        }
    }

    fn origins(&self, sources: &Sources) -> String {
        let one = |origin: &Origin| {
            let mut text = origin.name().to_owned();
            if let Some(part) = origin.part() {
                text = fill(self.words.source_part, &[&text, part]);
            }
            if let Some(row) = origin.row() {
                text = fill(self.words.source_row, &[&text, &row.to_string()]);
            }
            text
        };
        let all: Vec<String> = sources.origins().iter().map(one).collect();
        all.join("; ")
    }

    fn plain(&self, value: &Sight) -> String {
        match value {
            Sight::Plain(value) => self.word(value),
            Sight::Nothing | Sight::List(_) | Sight::Fields(_) | Sight::Row(..) => {
                self.words.nothing.to_owned()
            }
            Sight::Unaccepted(value) => fill(self.words.unaccepted, &[&self.plain(value)]),
        }
    }

    /// A value by IR-77. Only the words for `true`, `false` and `None`, and
    /// the sign for an empty text, are those of the card (DEC-66).
    fn word(&self, value: &Value) -> String {
        match value {
            Value::Bool(true) => self.words.yes.to_owned(),
            Value::Bool(false) => self.words.no.to_owned(),
            Value::Option(None) => self.words.nothing.to_owned(),
            Value::Option(Some(value)) => self.word(value),
            Value::Text(text) if text.is_empty() => self.words.empty_text.to_owned(),
            Value::Text(text) => text.clone(),
            Value::Int(n) => n.to_string(),
            Value::Dec(n) => n.to_string(),
            Value::Money(m) => format!("{} {}", m.amount(), m.currency()),
            Value::Currency(c) => c.code().to_owned(),
            Value::Date(d) => d.to_string(),
            Value::Month(m) => m.to_string(),
            Value::Enum(e) => e.name().to_owned(),
            Value::Source(sources) => self.origins(sources),
            Value::Receipt(r) => fill(
                self.words.receipt,
                &[r.file(), &r.bytes().to_string(), r.output()],
            ),
            Value::Inferred(value) => fill(self.words.unaccepted, &[&self.word(value)]),
            whole @ (Value::List(_) | Value::Record(_) | Value::Row(_)) => whole.to_canonical(),
        }
    }
}

/// Whether a value needs lines of its own.
fn has_parts(value: &Sight) -> bool {
    match value {
        Sight::Fields(_) | Sight::Row(..) => true,
        Sight::List(items) => !items.is_empty(),
        Sight::Unaccepted(value) => has_parts(value),
        Sight::Plain(_) | Sight::Nothing => false,
    }
}
