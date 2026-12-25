use mandate_runtime::{Record, Row, Sources, Value};

use crate::notes::{About, Note, NoteKind, add};
use crate::reason::{Language, Reason};

/// A file of a folder.
#[derive(Clone, Copy, Debug)]
pub struct FolderFile<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its content.
    pub bytes: &'a [u8],
}

/// One row of a sheet or one file of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Where it stands.
    pub sources: Sources,
    /// What stands there, for a person.
    pub raw: String,
    /// The fields, or why there are none.
    pub row: Result<Record, Vec<Reason>>,
}

/// Everything that a file or a folder held, in its order. Each line is in
/// exactly one of [`Read::rows`] and [`Read::rejected`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    pub(crate) lines: Vec<Line>,
    pub(crate) notes: Vec<Note>,
    pub(crate) part: Option<String>,
}

fn row(fields: Record, sources: &Sources) -> Value {
    Value::Row(Row {
        fields,
        sources: sources.clone(),
    })
}

impl Read {
    pub(crate) fn note(&mut self, kind: NoteKind, place: impl Into<String>, about: About) {
        add(&mut self.notes, kind, place.into(), about);
    }

    /// The rows and files.
    #[must_use]
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The name of the sheet that was read, for a workbook.
    #[must_use]
    pub fn part(&self) -> Option<&str> {
        self.part.as_deref()
    }

    /// What a person should know about the file.
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Rejects each row for which `test` gives a reason, such as a `where`
    /// of the program.
    ///
    /// # Errors
    ///
    /// The first error of `test`.
    pub fn refuse<E>(
        &mut self,
        mut test: impl FnMut(&Record) -> Result<Option<Reason>, E>,
    ) -> Result<(), E> {
        for line in &mut self.lines {
            let reason = match &line.row {
                Ok(fields) => test(fields)?,
                Err(_) => None,
            };
            if let Some(reason) = reason {
                line.row = Err(vec![reason]);
            }
        }
        Ok(())
    }

    /// `.rows`: the rows that were read, with their origins.
    #[must_use]
    pub fn rows(&self) -> Vec<Value> {
        self.lines
            .iter()
            .filter_map(|line| Some(row(line.row.as_ref().ok()?.clone(), &line.sources)))
            .collect()
    }

    /// `.rejected`: the rest, as `Rejected`, with their origins.
    #[must_use]
    pub fn rejected(&self, language: Language) -> Vec<Value> {
        self.lines
            .iter()
            .filter_map(|line| {
                let reasons = line.row.as_ref().err()?;
                let reasons: Vec<String> =
                    reasons.iter().map(|reason| reason.text(language)).collect();
                let fields = Record::new([
                    ("source".to_owned(), Value::Source(line.sources.clone())),
                    ("reason".to_owned(), Value::Text(reasons.join("; "))),
                    ("raw".to_owned(), Value::Text(line.raw.clone())),
                ]);
                Some(row(fields.ok()?, &line.sources))
            })
            .collect()
    }
}
