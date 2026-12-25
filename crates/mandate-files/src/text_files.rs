use mandate_runtime::{Record, Value};

use crate::bytes::decode;
use crate::efatura::{name_ends_with, origin};
use crate::pdf::{self, Found};
use crate::{About, FileFault, FolderFile, Limits, Line, NoteKind, Read, Reason};

fn text_of(file: FolderFile<'_>, limits: &Limits) -> Result<Found, FileFault> {
    if file.bytes.len() > limits.file {
        return Err(FileFault::too_large(format!("{} bytes", file.bytes.len())));
    }
    let found = if name_ends_with(file.name, ".txt") {
        Found {
            text: decode(file.bytes)?,
            ..Found::default()
        }
    } else if name_ends_with(file.name, ".pdf") {
        pdf::read(file.bytes, limits)?
    } else {
        return Err(FileFault::new("other_kind", file.name));
    };
    if found.text.trim().is_empty() {
        return Err(FileFault::new("no_text", ""));
    }
    Ok(found)
}

/// `read_text_folder`: one `Document` for each `.txt` and digital `.pdf` of
/// the folder that is the program's input `input`.
///
/// # Errors
///
/// Only when a name cannot be an origin; a file that cannot be read is a
/// rejected line.
pub fn read_text_folder<'a>(
    files: impl IntoIterator<Item = FolderFile<'a>>,
    input: &str,
    limits: &Limits,
) -> Result<Read, FileFault> {
    let mut read = Read::default();
    for file in files {
        let sources = origin(input, file.name)?;
        let row = match text_of(file, limits) {
            Ok(found) => {
                for page in found.pictures {
                    read.note(
                        NoteKind::Picture,
                        format!("{} › {page}", file.name),
                        About::Files(vec![file.name.to_owned()]),
                    );
                }
                for page in found.remarks {
                    read.note(
                        NoteKind::Remark,
                        format!("{} › {page}", file.name),
                        About::Files(vec![file.name.to_owned()]),
                    );
                }
                let fields = [
                    ("name".to_owned(), Value::Text(file.name.to_owned())),
                    ("text".to_owned(), Value::Text(found.text)),
                ];
                Ok(Record::new(fields).map_err(|fault| FileFault::new(fault.name(), file.name))?)
            }
            Err(fault) => Err(vec![Reason::new(fault.rule(), None, fault.detail())]),
        };
        read.lines.push(Line {
            sources,
            raw: String::new(),
            row,
        });
    }
    Ok(read)
}
