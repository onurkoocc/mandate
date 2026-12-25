//! The gate that every file of a run passes.
//!
//! An input is opened once, copied into the folder of a [`Store`] and hashed,
//! before anything uses it. From then on the run reads the copy, so a file
//! that changes, moves or goes away later changes nothing.
//!
//! An output is a new file, always. It is written beside its place under a
//! name of its own, flushed, given its name by a step that fails when the name
//! is taken, and read back. When a folder above the output folder was replaced
//! by a link since the folder was opened, nothing is written. A swap in the
//! moment between that look and the write, or by another real folder, is not
//! seen; it takes the right to change the folder above. No file is written over
//! in any case.
//!
//! | Reason | Meaning |
//! |---|---|
//! | `missing_input` | there is nothing at the path |
//! | `wrong_input` | a folder where a file is expected, or the other way round |
//! | `link` | a symbolic link, a junction or another link |
//! | `device` | a device, a pipe or a socket, or a name that Windows keeps for one |
//! | `input_in_use` | another program has the file open for writing |
//! | `input_changed` | the file or the folder changed while it was copied |
//! | `input_size`, `input_count` | more than the [`Limits`] allow |
//! | `input_name` | a name that is not Unicode, or on Windows one that ends with a point or a space |
//! | `unreadable` | the system does not let us read it |
//! | `stored_changed` | a copy in the store is not what was put there |
//! | `file_name` | a name that IR-66 forbids |
//! | `output_folder` | the folder is missing, or is no folder |
//! | `output_exists` | the name is taken |
//! | `output_changed` | the bytes are not the planned ones |
//! | `no_space` | the disk is full |
//! | `no_permission` | the account may not write there |
//! | `storage` | the disk or the system failed in another way |

mod name;
mod output;
mod source;
mod store;

pub use output::{Found, OutputFolder, Plan, Unwritten, Written};
pub use store::{Folder, Frozen, Limits, Store};

pub(crate) use source::Source;
pub(crate) use store::{Kind, WorkFolder, private_folder};

use std::path::{Component, Path, PathBuf};

use crate::Refused;

/// The path with every link before its last part followed, once. The last part
/// is left as it is, for the caller to look at.
pub(crate) fn resolved(path: &Path) -> Result<(PathBuf, String), Refused> {
    let shown = || path.display().to_string();
    let Some(Component::Normal(last)) = path.components().next_back() else {
        return Err(Refused::new("wrong_input", shown()));
    };
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let real = parent
        .canonicalize()
        .map(plain)
        .map_err(|_| Refused::new("missing_input", shown()))?;
    let name = last
        .to_str()
        .filter(|name| cfg!(unix) || !name.ends_with(['.', ' ']))
        .ok_or_else(|| Refused::new("input_name", shown()))?;
    Ok((real.join(last), name.to_owned()))
}

/// Windows gives a real path as `\\?\C:\a`, which many programs do not read.
/// This is `C:\a` where the short form means the same.
fn plain(path: PathBuf) -> PathBuf {
    const LONGEST: usize = 200;
    let short = path
        .to_str()
        .filter(|text| cfg!(windows) && text.len() <= LONGEST)
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .filter(|text| text.as_bytes().get(1..3) == Some(br":\"));
    match short {
        Some(short) => PathBuf::from(short),
        None => path,
    }
}
