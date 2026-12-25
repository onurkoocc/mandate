/// What a reader noticed in a file that a person should know. Nothing was
/// dropped or changed because of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoteKind {
    /// Rows above the row of the column names.
    AboveHeader,
    /// Cells whose value was calculated by a formula when the file was saved.
    Formula,
    /// Rows that the sheet hides, by hand or by a filter. They were read.
    HiddenRow,
    /// Columns that the sheet hides and the program reads.
    HiddenColumn,
    /// The sheet itself is hidden.
    HiddenSheet,
    /// Merged cells, of which only the first holds a value.
    MergedCells,
    /// Pages with pictures, whose content was not read.
    Picture,
    /// Remarks on a page, which were not read, or in an e-invoice, where they
    /// are the field `remarks`.
    Remark,
    /// Invoices with a remark that is the amount to pay in words and nothing
    /// else. It is not in the field `remarks`.
    AmountInWords,
    /// Invoices whose amount to pay differs from the total with taxes.
    PayableDiffers,
    /// Invoices that give one tax amount without naming the tax. It was read
    /// as VAT.
    TaxNotNamed,
}

impl NoteKind {
    /// The name of the note.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            NoteKind::AboveHeader => "above_header",
            NoteKind::Formula => "formula",
            NoteKind::HiddenRow => "hidden_row",
            NoteKind::HiddenColumn => "hidden_column",
            NoteKind::HiddenSheet => "hidden_sheet",
            NoteKind::MergedCells => "merged_cells",
            NoteKind::Picture => "picture",
            NoteKind::Remark => "remark",
            NoteKind::AmountInWords => "amount_in_words",
            NoteKind::PayableDiffers => "payable_differs",
            NoteKind::TaxNotNamed => "tax_not_named",
        }
    }
}

/// Which rows a note is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    /// Every row.
    All,
    /// These rows of the file: the first and the last number of each run. None
    /// when the note is about no row.
    Rows(Vec<(usize, usize)>),
    /// These files of the folder.
    Files(Vec<String>),
}

/// One note with the places it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// What was noticed.
    pub kind: NoteKind,
    /// How often.
    pub count: usize,
    /// The first places, at most twenty: a row, a column, a cell or a file.
    pub places: Vec<String>,
    /// The rows it is about, all of them.
    pub about: About,
}

pub(crate) fn add(notes: &mut Vec<Note>, kind: NoteKind, place: String, about: About) {
    let at = notes.iter().position(|note| note.kind == kind);
    let note = match at.and_then(|at| notes.get_mut(at)) {
        Some(note) => note,
        None => {
            notes.push(Note {
                kind,
                count: 0,
                places: Vec::new(),
                about: match about {
                    About::All => About::All,
                    About::Rows(_) => About::Rows(Vec::new()),
                    About::Files(_) => About::Files(Vec::new()),
                },
            });
            let Some(note) = notes.last_mut() else {
                return;
            };
            note
        }
    };
    note.count = note.count.saturating_add(1);
    if note.places.len() < 20 {
        note.places.push(place);
    }
    match (&mut note.about, about) {
        (About::Rows(all), About::Rows(more)) => {
            for (first, last) in more {
                match all.last_mut() {
                    Some((from, to)) if (*from..=to.saturating_add(1)).contains(&first) => {
                        *to = last.max(*to);
                    }
                    _ => all.push((first, last)),
                }
            }
        }
        (About::Files(all), About::Files(more)) => {
            for file in more {
                if all.last() != Some(&file) {
                    all.push(file);
                }
            }
        }
        _ => {}
    }
}
