//! PDF pages on which a person and a reader could see different texts, and
//! files of other producers.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod damaged;
mod drawn;
mod misread;
mod samples;
mod seen;

use mandate_files::{FolderFile, Limits, NoteKind, read_text_folder};
use mandate_runtime::Value;

/// The text of a file, or the name and the details of what refuses it, and the
/// places that are noted for its pictures.
fn read(bytes: &[u8]) -> (Result<String, String>, Vec<String>) {
    let file = FolderFile {
        name: "a.pdf",
        bytes,
    };
    let read = read_text_folder([file], "docs", &Limits::default()).unwrap();
    let text = match &read.lines()[0].row {
        Ok(fields) => match fields.get("text") {
            Some(Value::Text(text)) => Ok(text.clone()),
            other => panic!("{other:?}"),
        },
        Err(reasons) => Err(reasons[0].rule().to_owned()),
    };
    let pictures = read
        .notes()
        .iter()
        .filter(|note| note.kind == NoteKind::Picture);
    (
        text,
        pictures.flat_map(|note| note.places.clone()).collect(),
    )
}

/// How often remarks on a page are noted.
fn remarks(bytes: &[u8]) -> usize {
    let file = FolderFile {
        name: "a.pdf",
        bytes,
    };
    let read = read_text_folder([file], "docs", &Limits::default()).unwrap();
    let notes = read.notes().iter();
    notes.filter(|note| note.kind == NoteKind::Remark).count()
}

fn rule(bytes: &[u8]) -> Result<String, String> {
    read(bytes).0
}
