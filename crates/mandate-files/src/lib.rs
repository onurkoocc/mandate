//! The core readers and writers of language 1.0, as `docs/adapters-1.0.md`
//! describes them: bytes in, tables and bytes out. The crate opens no file
//! and starts no process. What it cannot read exactly it refuses by name; a
//! row or a file is never dropped in silence.

mod bytes;
mod cell;
mod columns;
mod csv;
mod efatura;
mod fault;
mod in_words;
mod inflate;
mod limits;
mod notes;
mod number;
mod out;
mod pdf;
mod read;
mod reason;
mod text_files;
pub mod tr_checks;
mod xlsx_read;
mod xlsx_write;
mod xml;
mod zip;

pub use columns::{CellKind, Column, Others};
pub use csv::{check_csv, read_csv, write_csv};
pub use efatura::read_efatura;
pub use fault::FileFault;
pub use limits::Limits;
pub use notes::{About, Note, NoteKind};
pub use out::{Sheet, Written, columns_of_rejected};
pub use read::{FolderFile, Line, Read};
pub use reason::{Language, Reason};
pub use text_files::read_text_folder;
pub use xlsx_read::read_sheet;
pub use xlsx_write::{check_workbook, write_workbook};
