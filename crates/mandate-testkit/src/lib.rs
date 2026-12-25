//! What the tests of the crates share: the files of the repository, and a
//! JSON reader and a canonical writer that the product has no part in.
#![forbid(unsafe_code)]

mod json;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use json::{Int, Map, Value, canonicalize, parse_json};

/// The path of `rel`, which starts at the root of the repository.
#[must_use]
pub fn path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// The bytes of the repository file `rel`.
///
/// # Errors
///
/// When it cannot be read; the message names the file.
pub fn read_bytes(rel: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path(rel)).map_err(|e| format!("{rel}: {e}"))
}

/// The text of the repository file `rel`.
///
/// # Errors
///
/// When it cannot be read or is not UTF-8.
pub fn read_text(rel: &str) -> Result<String, String> {
    String::from_utf8(read_bytes(rel)?).map_err(|e| format!("{rel}: not UTF-8: {e}"))
}

/// The JSON of the repository file `rel`.
///
/// # Errors
///
/// When it cannot be read or [`parse_json`] refuses it.
pub fn read_json(rel: &str) -> Result<Value, String> {
    parse_json(&read_bytes(rel)?).map_err(|e| format!("{rel}: {e}"))
}

fn entries(rel: &str, dirs: bool) -> Result<Vec<String>, String> {
    let read = std::fs::read_dir(path(rel)).map_err(|e| format!("{rel}: {e}"))?;
    let mut names = Vec::new();
    for entry in read {
        let entry = entry.map_err(|e| format!("{rel}: {e}"))?;
        if entry.path().is_dir() == dirs {
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| format!("{rel}: a name that is not UTF-8"))?;
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// The names of the directories in the repository directory `rel`, sorted.
///
/// # Errors
///
/// When it cannot be listed.
pub fn subdirectories(rel: &str) -> Result<Vec<String>, String> {
    entries(rel, true)
}

/// The names of the files in the repository directory `rel`, sorted.
///
/// # Errors
///
/// When it cannot be listed.
pub fn files(rel: &str) -> Result<Vec<String>, String> {
    entries(rel, false)
}

/// `sha256:` and the lowercase hex SHA-256 of `text`.
#[must_use]
pub fn sha256(text: &str) -> String {
    let mut out = String::from("sha256:");
    for byte in Sha256::digest(text.as_bytes()).iter() {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
