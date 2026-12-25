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
            NoteKind::PayableDiffers => "payable_differs",
            NoteKind::TaxNotNamed => "tax_not_named",
        }
    }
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
}

pub(crate) fn add(notes: &mut Vec<Note>, kind: NoteKind, place: String) {
    let at = notes.iter().position(|note| note.kind == kind);
    let note = match at.and_then(|at| notes.get_mut(at)) {
        Some(note) => note,
        None => {
            notes.push(Note {
                kind,
                count: 0,
                places: Vec::new(),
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
}
