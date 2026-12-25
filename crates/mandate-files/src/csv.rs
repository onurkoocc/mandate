use mandate_runtime::Value;

use crate::bytes::decode;
use crate::cell::{Cell, Grid, GridRow};
use crate::columns::{Header, header, rows};
use crate::out::{Out, Sheet, Written, expected, sums};
use crate::{Column, FileFault, Language, Limits, Read};

const FORMULA: [char; 10] = ['=', '+', '-', '@', '\t', '\r', '＝', '＋', '－', '＠'];

/// A spreadsheet takes a text that starts like this for a formula.
fn looks_like_formula(text: &str) -> bool {
    text.trim_start_matches('\'').starts_with(FORMULA)
}

/// The text without the one apostrophe that keeps it from being a formula.
fn unguarded(text: &str) -> &str {
    text.strip_prefix('\'')
        .filter(|rest| looks_like_formula(rest))
        .unwrap_or(text)
}

struct Parsed {
    rows: Vec<GridRow>,
    fault: Option<FileFault>,
}

fn parse(text: &str, separator: char, limits: &Limits) -> Parsed {
    let mut out = Parsed {
        rows: Vec::new(),
        fault: None,
    };
    let mut rest = text;
    let mut cells = 0_usize;
    while !rest.is_empty() {
        let number = out.rows.len().saturating_add(1);
        let mut row = GridRow {
            number,
            ..GridRow::default()
        };
        loop {
            let (cell, after) = match cell(rest, separator) {
                Ok(found) => found,
                Err(what) => {
                    out.fault = Some(FileFault::damaged(format!("row {number}: {what}")));
                    return out;
                }
            };
            cells = cells.saturating_add(1);
            if number > limits.rows || cells > limits.cells {
                out.fault = Some(FileFault::too_large(format!("row {number}")));
                return out;
            }
            row.cells
                .push((row.cells.len(), Cell::Text(unguarded(&cell).to_owned())));
            if let Some(after) = after.strip_prefix(separator) {
                rest = after;
                continue;
            }
            rest = after
                .strip_prefix("\r\n")
                .or_else(|| after.strip_prefix(['\r', '\n']))
                .unwrap_or(after);
            break;
        }
        row.width = Some(row.cells.len());
        out.rows.push(row);
    }
    out
}

fn cell(text: &str, separator: char) -> Result<(String, &str), &'static str> {
    let is_end = |c: char| c == separator || c == '\r' || c == '\n';
    let Some(mut rest) = text.strip_prefix('"') else {
        let end = text.find(is_end).unwrap_or(text.len());
        let (cell, rest) = text.split_at_checked(end).ok_or("a broken cell")?;
        return Ok((cell.to_owned(), rest));
    };
    let mut out = String::new();
    loop {
        let (inside, after) = rest
            .split_once('"')
            .ok_or("a quotation mark is not closed")?;
        out.push_str(inside);
        match after.strip_prefix('"') {
            Some(after) => {
                out.push('"');
                rest = after;
            }
            None if after.is_empty() || after.starts_with(is_end) => return Ok((out, after)),
            None => return Err("text after a closing quotation mark"),
        }
    }
}

/// The separator is the one that finds every column name, and the most names
/// in that row.
fn choose(text: &str, columns: &[Column], limits: &Limits) -> Result<(Parsed, Header), FileFault> {
    let line = text.lines().next().unwrap_or_default();
    let said = line
        .strip_prefix("sep=")
        .and_then(|said| said.chars().next())
        .filter(|said| line.len() == said.len_utf8().saturating_add(4));
    let candidates = said.map_or_else(|| vec![';', ',', '\t'], |said| vec![said]);
    let mut best: Option<(Parsed, Header)> = None;
    let mut tied = false;
    let mut fault: Option<FileFault> = None;
    for separator in candidates {
        let parsed = parse(text, separator, limits);
        match header(&parsed.rows, columns) {
            Ok(found) => {
                let most = best.as_ref().map_or(0, |(_, header)| header.names);
                if found.names > most {
                    tied = false;
                    best = Some((parsed, found));
                } else if found.names == most && most > 1 {
                    tied = true;
                }
            }
            Err(missing) => {
                let twice = missing.rule() == "column_twice";
                let own = if twice { None } else { parsed.fault };
                if fault.is_none() || own.is_some() || twice {
                    fault = Some(own.unwrap_or(missing));
                }
            }
        }
    }
    if tied {
        return Err(FileFault::new(
            "separator_unclear",
            "the row of the column names can be split in two ways",
        ));
    }
    let Some((parsed, header)) = best else {
        return Err(fault.unwrap_or_else(|| FileFault::damaged("no rows")));
    };
    match parsed.fault {
        Some(fault) => Err(fault),
        None => Ok((parsed, header)),
    }
}

/// `read_csv`: the rows of the file `name` of the program's input `input`.
///
/// # Errors
///
/// When the file cannot be read as a whole, or has no such columns.
pub fn read_csv(
    bytes: &[u8],
    input: &str,
    name: &str,
    columns: &[Column],
    limits: &Limits,
) -> Result<Read, FileFault> {
    if bytes.len() > limits.file {
        return Err(FileFault::too_large(format!("{} bytes", bytes.len())));
    }
    let text = decode(bytes)?;
    let (parsed, header) = choose(&text, columns, limits)?;
    let grid = Grid {
        rows: parsed.rows,
        ..Grid::default()
    };
    rows(&grid, &header, columns, (input, name, None))
}

fn quoted(text: &str) -> String {
    let guard = if looks_like_formula(text) { "'" } else { "" };
    if text.contains([';', ',', '\t', '"', '\r', '\n']) || text.trim().len() < text.len() {
        format!("\"{guard}{}\"", text.replace('"', "\"\""))
    } else {
        format!("{guard}{text}")
    }
}

/// `write_new_csv`: UTF-8 with a byte order mark, `;` between the cells and
/// CRLF after each row.
///
/// # Errors
///
/// When a row does not fit the columns or a value does not fit a cell.
pub fn write_csv(
    columns: &[Column],
    rows: &[Value],
    language: Language,
) -> Result<Vec<u8>, FileFault> {
    let sheet = Sheet {
        name: "csv",
        columns,
        rows,
    };
    let mut out = String::from("\u{feff}");
    for row in expected(&sheet, language)? {
        let cells: Vec<String> = row
            .iter()
            .map(|cell| match cell {
                Out::Text(text) => quoted(text),
                other => other.in_words(),
            })
            .collect();
        out.push_str(&cells.join(";"));
        out.push_str("\r\n");
    }
    Ok(out.into_bytes())
}

/// Reads a written CSV file back and compares every cell with the rows.
///
/// # Errors
///
/// `written_differs`, or the errors of [`write_csv`].
pub fn check_csv(
    bytes: &[u8],
    columns: &[Column],
    rows: &[Value],
    language: Language,
) -> Result<Written, FileFault> {
    let sheet = Sheet {
        name: "csv",
        columns,
        rows,
    };
    let limits = Limits {
        file: usize::MAX,
        rows: usize::MAX,
        cells: usize::MAX,
        ..Limits::default()
    };
    let parsed = parse(&decode(bytes)?, ';', &limits);
    let wanted = expected(&sheet, language)?;
    let same = parsed.fault.is_none()
        && parsed.rows.len() == wanted.len()
        && parsed.rows.iter().zip(&wanted).all(|(row, wanted)| {
            row.cells.len() == wanted.len()
                && row
                    .cells
                    .iter()
                    .zip(wanted)
                    .all(|((_, cell), wanted)| cell.shown() == wanted.in_words())
        });
    if !same {
        return Err(FileFault::new(
            "written_differs",
            "the CSV file does not hold the rows it was written from",
        ));
    }
    sums(&sheet)
}
