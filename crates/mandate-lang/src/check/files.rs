//! The names of files and sheets (IR-66 and IR-67), as far as the program
//! writes them out.

use crate::characters::is_unseen;
use crate::ir::{At, Expr, ExprKind, Part};

const MAX_FILE: usize = 128;
const MAX_SHEET: usize = 31;
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// What a written name shows: its texts, whether its start and its end are
/// among them, and whether nothing else is.
struct Written<'a> {
    texts: Vec<&'a str>,
    first: Option<&'a str>,
    last: Option<&'a str>,
    whole: bool,
}

fn text(part: &Part) -> Option<&str> {
    match part {
        Part::Text(text) => Some(text),
        Part::Expr(_) => None,
    }
}

fn written(name: &Expr) -> Option<Written<'_>> {
    match &name.kind {
        ExprKind::Text(text) => Some(Written {
            texts: vec![text],
            first: Some(text),
            last: Some(text),
            whole: true,
        }),
        ExprKind::Template(parts) => {
            let texts: Vec<_> = parts.iter().map(text).collect();
            Some(Written {
                first: texts.first().copied().flatten(),
                last: texts.last().copied().flatten(),
                texts: texts.into_iter().flatten().collect(),
                whole: false,
            })
        }
        _ => None,
    }
}

/// What is wrong with the name of a file that must end with `ending`.
pub fn file(name: &Expr, ending: &str) -> Option<String> {
    let name = written(name)?;
    let sign = |c: char| "/\\:*?\"<>|".contains(c) || is_unseen(c);
    if name.texts.iter().any(|text| text.contains(sign)) {
        return Some(
            "Name one file, not a path: without / \\ : * ? \" < > | and without a hidden character."
                .to_owned(),
        );
    }
    if name.first.is_some_and(|text| text.starts_with([' ', '.'])) {
        return Some("Start the name of the file with a letter or a digit.".to_owned());
    }
    let ends = name
        .last
        .is_none_or(|text| text.ends_with(ending) || (!name.whole && ending.ends_with(text)));
    if !ends || name.last == Some(ending) && name.whole {
        return Some(format!("End the name of the file with `{ending}`."));
    }
    let length: usize = name.texts.iter().map(|text| text.chars().count()).sum();
    if length > MAX_FILE {
        return Some(format!(
            "Make the name of the file at most {MAX_FILE} characters long."
        ));
    }
    let stem = name.first.and_then(|text| text.split_once('.'));
    if stem.is_some_and(|(stem, _)| is_device(stem)) {
        return Some("Windows keeps this name for a device; choose another one.".to_owned());
    }
    None
}

fn is_device(stem: &str) -> bool {
    let stem = stem.trim_end_matches(' ').to_ascii_lowercase();
    let port = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    DEVICES.contains(&stem.as_str())
        || port.is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn whole(name: &str) -> Expr {
    Expr {
        at: At(0),
        kind: ExprKind::Text(name.to_owned()),
    }
}

/// What is wrong with the whole name of a file that must end with `ending`,
/// such as `.csv` (IR-66).
#[must_use]
pub fn file_problem(name: &str, ending: &str) -> Option<String> {
    file(&whole(name), ending)
}

/// What is wrong with the whole name of a sheet (IR-67).
#[must_use]
pub fn sheet_problem(name: &str) -> Option<&'static str> {
    sheet(&whole(name))
}

/// What is wrong with the name of a sheet.
pub fn sheet(name: &Expr) -> Option<&'static str> {
    let name = written(name)?;
    let sign = |c: char| "[]:*?/\\".contains(c) || is_unseen(c);
    if name.texts.iter().any(|text| text.contains(sign)) {
        return Some("Name the sheet without [ ] : * ? / \\ and without a hidden character.");
    }
    if name.first.is_some_and(|text| text.starts_with('\''))
        || name.last.is_some_and(|text| text.ends_with('\''))
    {
        return Some("Name the sheet without ' at its start or its end.");
    }
    let length: usize = name.texts.iter().map(|t| t.encode_utf16().count()).sum();
    if length > MAX_SHEET || (name.whole && length == 0) {
        return Some("Give the sheet a name of 1 to 31 characters.");
    }
    let kept = name
        .first
        .is_some_and(|text| text.to_lowercase() == "history");
    (name.whole && kept).then_some("Excel keeps the name History; choose another one.")
}

/// The name of a sheet as Excel compares it, if it is written out.
pub fn sheet_key(name: &Expr) -> Option<String> {
    match &name.kind {
        ExprKind::Text(text) => Some(text.to_lowercase()),
        _ => None,
    }
}
