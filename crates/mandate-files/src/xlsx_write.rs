use std::fmt::Write;

use mandate_runtime::{Currency, Date, Dec, days_between};

use crate::cell::{Cell, column_name};
use crate::out::{Out, Sheet, Written, expected, sums};
use crate::xlsx_read::open;
use crate::zip::pack;
use crate::{FileFault, Language, Limits};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const KIND: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

const TEXT: usize = 1;
const NAME: usize = 2;
const DATE: usize = 3;
const MONTH: usize = 4;
const FIRST_MONEY: usize = 5;

/// A text as XML; what XML cannot hold is written as `_x000D_`.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(c),
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                let _ = write!(out, "_x{:04X}_", u32::from(c));
            }
            '_' if is_escape(rest) => out.push_str("_x005F_"),
            c => out.push(c),
        }
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    out
}

fn is_escape(text: &str) -> bool {
    text.strip_prefix("_x")
        .and_then(|rest| rest.split_at_checked(5))
        .and_then(|(code, _)| code.strip_suffix('_'))
        .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn has_short_digits(number: Dec) -> bool {
    number.coefficient().unsigned_abs() < 1_000_000_000_000_000
}

fn serial(date: Date) -> Option<i64> {
    let first = Date::parse("1899-12-30").ok()?;
    Some(days_between(first, date).get()).filter(|days| *days > 60)
}

struct Styles {
    money: Vec<Currency>,
}

impl Styles {
    fn of(&mut self, currency: Currency) -> usize {
        let at = self.money.iter().position(|other| *other == currency);
        let at = at.unwrap_or_else(|| {
            self.money.push(currency);
            self.money.len().saturating_sub(1)
        });
        FIRST_MONEY.saturating_add(at)
    }

    fn xml(&self) -> String {
        let mut formats = String::new();
        let mut cells = String::new();
        for (id, currency) in (166_usize..).zip(&self.money) {
            let digits = usize::try_from(currency.digits()).unwrap_or(0);
            let point = if digits > 0 { "." } else { "" };
            let _ = write!(
                formats,
                "<numFmt numFmtId=\"{id}\" formatCode=\"#,##0{point}{:0<digits$} &quot;{currency}&quot;\"/>",
                ""
            );
            let _ = write!(
                cells,
                "<xf numFmtId=\"{id}\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>"
            );
        }
        let xf = |id: usize, font: usize| {
            format!(
                "<xf numFmtId=\"{id}\" fontId=\"{font}\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\"/>"
            )
        };
        format!(
            "{HEAD}<styleSheet xmlns=\"{MAIN}\"><numFmts count=\"{}\"><numFmt numFmtId=\"164\" formatCode=\"dd\\.mm\\.yyyy\"/><numFmt numFmtId=\"165\" formatCode=\"yyyy\\-mm\"/>{formats}</numFmts><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\">{}{}{}{}{}{cells}</cellXfs></styleSheet>",
            self.money.len().saturating_add(2),
            self.money.len().saturating_add(FIRST_MONEY),
            xf(0, 0),
            xf(49, 0),
            xf(49, 1),
            xf(164, 0),
            xf(165, 0),
        )
    }
}

/// How a cell is written: its style and its number, or a text.
fn form(cell: &Out, styles: &mut Styles) -> Option<(usize, String)> {
    match cell {
        Out::Empty | Out::Text(_) => None,
        Out::Number(number) if has_short_digits(*number) => Some((0, number.to_string())),
        Out::Money(money) | Out::Marked(money) if has_short_digits(money.amount()) => {
            Some((styles.of(money.currency()), money.amount().to_string()))
        }
        Out::Date(date) => serial(*date).map(|days| (DATE, days.to_string())),
        Out::Month(month) => serial(month.first_day()).map(|days| (MONTH, days.to_string())),
        Out::Number(_) | Out::Money(_) | Out::Marked(_) => None,
    }
}

fn sheet_xml(rows: &[Vec<Out>], styles: &mut Styles) -> Result<String, FileFault> {
    let mut out = format!(
        "{HEAD}<worksheet xmlns=\"{MAIN}\"><sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews><cols><col min=\"1\" max=\"{}\" width=\"20\" customWidth=\"1\"/></cols><sheetData>",
        rows.first().map_or(1, Vec::len)
    );
    for (number, row) in (1_usize..).zip(rows) {
        let _ = write!(out, "<row r=\"{number}\">");
        for (column, cell) in row.iter().enumerate() {
            if *cell == Out::Empty {
                continue;
            }
            let at = format!("{}{number}", column_name(column));
            if let Some((style, digits)) = form(cell, styles) {
                let _ = write!(out, "<c r=\"{at}\" s=\"{style}\"><v>{digits}</v></c>");
                continue;
            }
            let text = cell.in_words();
            if text.encode_utf16().count() > 32_767 {
                return Err(FileFault::new(
                    "cell_too_long",
                    format!("{at}: a cell of a workbook holds 32767 characters"),
                ));
            }
            let style = if number == 1 { NAME } else { TEXT };
            let _ = write!(
                out,
                "<c r=\"{at}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                escaped(&text)
            );
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData></worksheet>");
    Ok(out)
}

fn is_name(name: &str) -> bool {
    let units = name.encode_utf16().count();
    (1..=31).contains(&units)
        && !name.contains(['[', ']', ':', '*', '?', '/', '\\'])
        && !name.contains(char::is_control)
        && !name.starts_with('\'')
        && !name.ends_with('\'')
        && !name.eq_ignore_ascii_case("history")
}

fn check_names(sheets: &[Sheet<'_>]) -> Result<(), FileFault> {
    let mut seen = Vec::new();
    for sheet in sheets {
        let key = sheet.name.to_lowercase();
        if !is_name(sheet.name) || seen.contains(&key) {
            return Err(FileFault::new("sheet_name", sheet.name));
        }
        seen.push(key);
    }
    if seen.is_empty() {
        return Err(FileFault::new("sheet_name", "a workbook needs a sheet"));
    }
    Ok(())
}

/// `write_new_workbook`: an `.xlsx` file of these sheets. The same rows give
/// the same bytes. No cell is a formula.
///
/// # Errors
///
/// When a name, a row or a value does not fit a workbook.
pub fn write_workbook(sheets: &[Sheet<'_>], language: Language) -> Result<Vec<u8>, FileFault> {
    check_names(sheets)?;
    let mut styles = Styles { money: Vec::new() };
    let mut types = String::new();
    let mut list = String::new();
    let mut links = String::new();
    let mut parts = Vec::new();
    for (number, sheet) in (1_usize..).zip(sheets) {
        let rows = expected(sheet, language)?;
        let width = rows.first().map_or(0, Vec::len);
        if rows.len() > 1_048_576 || width > 16_384 {
            return Err(FileFault::too_large(format!(
                "the sheet \"{}\" has {} rows and {width} columns",
                sheet.name,
                rows.len()
            )));
        }
        let xml = sheet_xml(&rows, &mut styles)?;
        parts.push((format!("xl/worksheets/sheet{number}.xml"), xml.into_bytes()));
        let _ = write!(
            types,
            "<Override PartName=\"/xl/worksheets/sheet{number}.xml\" ContentType=\"{KIND}.worksheet+xml\"/>"
        );
        let _ = write!(
            list,
            "<sheet name=\"{}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>",
            escaped(sheet.name)
        );
        let _ = write!(
            links,
            "<Relationship Id=\"rId{number}\" Type=\"{RELATIONS}/worksheet\" Target=\"worksheets/sheet{number}.xml\"/>"
        );
    }
    let last = sheets.len().saturating_add(1);
    let fixed = [
        (
            "[Content_Types].xml",
            format!(
                "{HEAD}<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"{KIND}.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"{KIND}.styles+xml\"/>{types}</Types>"
            ),
        ),
        (
            "_rels/.rels",
            format!(
                "{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" Type=\"{RELATIONS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                "{HEAD}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONS}\"><sheets>{list}</sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                "{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\">{links}<Relationship Id=\"rId{last}\" Type=\"{RELATIONS}/styles\" Target=\"styles.xml\"/></Relationships>"
            ),
        ),
        ("xl/styles.xml", styles.xml()),
    ];
    let mut all: Vec<(String, Vec<u8>)> = fixed
        .into_iter()
        .map(|(name, xml)| (name.to_owned(), xml.into_bytes()))
        .collect();
    all.append(&mut parts);
    pack(&all)
}

/// Reads a written workbook back and compares every cell with the rows.
///
/// # Errors
///
/// `written_differs`, or the errors of [`write_workbook`].
pub fn check_workbook(
    bytes: &[u8],
    sheets: &[Sheet<'_>],
    language: Language,
) -> Result<Vec<Written>, FileFault> {
    let limits = Limits {
        file: usize::MAX,
        unpacked: usize::MAX,
        cells: usize::MAX,
        ..Limits::default()
    };
    let mut styles = Styles { money: Vec::new() };
    let mut out = Vec::new();
    for sheet in sheets {
        let (_, grid) = open(bytes, Some(sheet.name), &limits)?;
        let wanted = expected(sheet, language)?;
        let same = grid.rows.len() == wanted.len()
            && grid.rows.iter().zip(&wanted).all(|(row, wanted)| {
                row.formulas.is_empty()
                    && row.cells.iter().all(|(at, _)| *at < wanted.len())
                    && wanted
                        .iter()
                        .enumerate()
                        .all(|(at, wanted)| is_written(row.cell(at), wanted, &mut styles))
            });
        if !same {
            return Err(FileFault::new(
                "written_differs",
                format!("the sheet \"{}\" does not hold its rows", sheet.name),
            ));
        }
        out.push(sums(sheet)?);
    }
    Ok(out)
}

fn is_written(cell: &Cell, wanted: &Out, styles: &mut Styles) -> bool {
    let currency = match wanted {
        Out::Money(money) | Out::Marked(money) => Some(money.currency()),
        _ => None,
    };
    match (cell, form(wanted, styles)) {
        (Cell::Empty, None) => *wanted == Out::Empty,
        (Cell::Text(text), None) => *wanted != Out::Empty && *text == wanted.in_words(),
        (Cell::Number(digits, format), Some((_, number))) => {
            *digits == number
                && match currency {
                    Some(currency) => format.mark.is_some_and(|mark| mark.fits(currency)),
                    None => format.mark.is_none(),
                }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_survives_the_escapes_of_xml() {
        for (text, xml) in [
            ("a<b>&\"", "a&lt;b&gt;&amp;&quot;"),
            ("a\r\nb", "a_x000D_\nb"),
            ("_x000D_", "_x005F_x000D_"),
            ("_xy", "_xy"),
            ("\u{1}", "_x0001_"),
        ] {
            assert_eq!(escaped(text), xml);
        }
    }
}
