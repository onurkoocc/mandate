use std::collections::BTreeMap;

use crate::cell::{Area, Cell, Format, Grid, GridRow, place};
use crate::columns::{header, rows};
use crate::xml::{Event, Reader, local, text};
use crate::zip::Zip;
use crate::{Column, FileFault, Limits, Read};

const OLD: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const COLUMNS: usize = 16_384;

struct Link {
    id: String,
    kind: String,
    target: String,
}

/// The path of a part that `from` points to.
fn resolve(from: &str, target: &str) -> Option<String> {
    let mut path: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        from.split('/').collect()
    };
    path.pop();
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                path.pop()?;
            }
            step => path.push(step),
        }
    }
    Some(path.join("/"))
}

fn links(zip: &mut Zip<'_>, of: &str, limits: &Limits) -> Result<Vec<Link>, FileFault> {
    let (folder, file) = of.rsplit_once('/').unwrap_or(("", of));
    let slash = if folder.is_empty() { "" } else { "/" };
    let name = format!("{folder}{slash}_rels/{file}.rels");
    let bytes = zip.read(&name)?;
    let mut reader = Reader::new(text(&bytes)?, limits.depth);
    let mut out = Vec::new();
    while let Some(event) = reader.next()? {
        let Event::Open(element) = event else {
            continue;
        };
        if local(element.name) != "Relationship" || element.attr("TargetMode") == Some("External") {
            continue;
        }
        let attr = |name| element.attr(name).unwrap_or_default().to_owned();
        let kind = attr("Type");
        out.push(Link {
            id: attr("Id"),
            kind: kind.rsplit('/').next().unwrap_or_default().to_owned(),
            target: resolve(of, &attr("Target"))
                .ok_or_else(|| FileFault::damaged("a part points outside the workbook"))?,
        });
        limits.list(out.len(), "links")?;
    }
    Ok(out)
}

struct Book {
    path: String,
    name: String,
    sheet: String,
    hidden: bool,
    from_1904: bool,
    links: Vec<Link>,
}

fn yes(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

fn book(zip: &mut Zip<'_>, wanted: Option<&str>, limits: &Limits) -> Result<Book, FileFault> {
    let start = links(zip, "", limits)?;
    let path = start
        .into_iter()
        .find(|link| link.kind == "officeDocument")
        .map(|link| link.target)
        .ok_or_else(|| FileFault::damaged("the file is no workbook"))?;
    if !path.to_ascii_lowercase().ends_with(".xml") {
        return Err(FileFault::new(
            "workbook_kind",
            "a binary workbook is not read; save it as .xlsx",
        ));
    }
    let bytes = zip.read(&path)?;
    let mut reader = Reader::new(text(&bytes)?, limits.depth);
    let mut names = Vec::new();
    let mut from_1904 = false;
    let mut found = None;
    while let Some(event) = reader.next()? {
        let Event::Open(element) = event else {
            continue;
        };
        match local(element.name) {
            "workbookPr" => from_1904 = yes(element.attr("date1904")),
            "sheet" => {
                let name = unescaped(element.attr("name").unwrap_or_default());
                if wanted.is_none_or(|wanted| name == wanted) {
                    let id = element.attr_with_prefix("id").unwrap_or_default();
                    let hidden = element
                        .attr("state")
                        .is_some_and(|state| state != "visible");
                    found = Some((id.to_owned(), hidden, name.clone()));
                }
                names.push(format!("\"{name}\""));
                limits.list(names.len(), "sheets")?;
            }
            _ => {}
        }
    }
    if wanted.is_none() && names.len() > 1 {
        return Err(FileFault::new(
            "sheet_unclear",
            format!(
                "the program names no sheet and the workbook has {}",
                names.join(", ")
            ),
        ));
    }
    let (id, hidden, name) = found.ok_or_else(|| match wanted {
        Some(wanted) => FileFault::new(
            "sheet_missing",
            format!(
                "there is no sheet \"{wanted}\"; the workbook has {}",
                names.join(", ")
            ),
        ),
        None => FileFault::damaged("the workbook has no sheet"),
    })?;
    let links = links(zip, &path, limits)?;
    let sheet = links
        .iter()
        .find(|link| link.id == id && link.kind == "worksheet")
        .map(|link| link.target.clone())
        .ok_or_else(|| {
            FileFault::new("sheet_missing", format!("\"{name}\" is no sheet of cells"))
        })?;
    Ok(Book {
        path,
        name,
        sheet,
        hidden,
        from_1904,
        links,
    })
}

/// `_x000D_` stands for a character that XML cannot hold.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("_x") {
        out.push_str(before);
        let code = after.split_at_checked(5).and_then(|(code, tail)| {
            let hex = code.strip_suffix('_')?;
            let good = hex.bytes().all(|b| b.is_ascii_hexdigit());
            let unit = u32::from_str_radix(hex, 16).ok().filter(|_| good)?;
            Some((char::from_u32(unit)?, tail))
        });
        match code {
            Some((c, tail)) => {
                out.push(c);
                rest = tail;
            }
            None => {
                out.push_str("_x");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of an `si` or an `is`: its runs, without the reading aids.
#[derive(Default)]
struct Rich {
    text: String,
    aside: usize,
    inside: bool,
}

impl Rich {
    fn open(&mut self, name: &str) {
        if name == "rPh" || self.aside > 0 {
            self.aside = self.aside.saturating_add(1);
        }
        self.inside = name == "t" && self.aside == 0;
    }

    fn close(&mut self) {
        self.aside = self.aside.saturating_sub(1);
        self.inside = false;
    }

    fn see(&mut self, text: &str) {
        if self.inside {
            self.text.push_str(text);
        }
    }

    fn take(&mut self) -> String {
        let text = std::mem::take(self).text;
        unescaped(&text)
    }
}

fn shared(bytes: &[u8], limits: &Limits) -> Result<Vec<String>, FileFault> {
    let mut reader = Reader::new(text(bytes)?, limits.depth);
    let mut out = Vec::new();
    let mut rich = Rich::default();
    let mut depth = 0_usize;
    while let Some(event) = reader.next()? {
        match event {
            Event::Open(element) => {
                depth = depth.saturating_add(1);
                if depth > 2 {
                    rich.open(local(element.name));
                }
            }
            Event::Text(text) => rich.see(&text),
            Event::Close => {
                if depth > 2 {
                    rich.close();
                } else if depth == 2 {
                    out.push(rich.take());
                    limits.list(out.len(), "texts")?;
                }
                depth = depth.saturating_sub(1);
            }
        }
    }
    Ok(out)
}

fn styles(bytes: &[u8], limits: &Limits) -> Result<Vec<Format>, FileFault> {
    let mut reader = Reader::new(text(bytes)?, limits.depth);
    let mut own: BTreeMap<u32, Format> = BTreeMap::new();
    let mut out = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    while let Some(event) = reader.next()? {
        match event {
            Event::Open(element) => {
                let name = local(element.name);
                let id = || element.attr("numFmtId").and_then(|id| id.parse().ok());
                if name == "numFmt"
                    && path.last() == Some(&"numFmts")
                    && let Some(id) = id()
                {
                    own.insert(id, Format::of(element.attr("formatCode").unwrap_or("")));
                    limits.list(own.len(), "formats")?;
                }
                if name == "xf" && path.last() == Some(&"cellXfs") {
                    let id = id().unwrap_or(0);
                    let known = own.get(&id).copied();
                    out.push(known.unwrap_or_else(|| Format::built_in(id)));
                    limits.list(out.len(), "styles")?;
                }
                path.push(name);
            }
            Event::Text(_) => {}
            Event::Close => {
                path.pop();
            }
        }
    }
    Ok(out)
}

#[derive(Default)]
struct Open {
    column: usize,
    kind: String,
    style: usize,
    value: Option<String>,
    rich: Rich,
    formula: bool,
}

struct Tables {
    texts: Vec<String>,
    formats: Vec<Format>,
}

fn finish(open: Open, tables: &Tables, at: &str) -> Result<Cell, FileFault> {
    let broken = |what: &str| FileFault::damaged(format!("cell {at}: {what}"));
    let Some(value) = open.value else {
        let mut rich = open.rich;
        return Ok(match open.kind.as_str() {
            "inlineStr" => Cell::Text(rich.take()),
            _ if open.formula => Cell::NoValue,
            _ => Cell::Empty,
        });
    };
    let cell = match open.kind.as_str() {
        "" | "n" => {
            if value.trim().is_empty() {
                return Ok(if open.formula {
                    Cell::NoValue
                } else {
                    Cell::Empty
                });
            }
            let format = if tables.formats.is_empty() && open.style == 0 {
                Some(&Format::PLAIN)
            } else {
                tables.formats.get(open.style)
            };
            let format = format.ok_or_else(|| broken("an unknown style"))?;
            Cell::Number(value.trim().to_owned(), *format)
        }
        "s" => {
            let at: usize = value
                .trim()
                .parse()
                .map_err(|_| broken("an unknown text"))?;
            let text = tables.texts.get(at);
            Cell::Text(text.ok_or_else(|| broken("an unknown text"))?.clone())
        }
        "str" => Cell::Text(unescaped(&value)),
        "b" => match value.trim() {
            "1" | "true" => Cell::Bool(true),
            "0" | "false" => Cell::Bool(false),
            _ => return Err(broken("a value that is neither true nor false")),
        },
        "e" => Cell::Error(value),
        "d" => Cell::Iso(value.trim().to_owned()),
        _ => return Err(broken("an unknown kind of cell")),
    };
    Ok(cell)
}

struct Builder<'a> {
    grid: Grid,
    tables: &'a Tables,
    limits: &'a Limits,
    cells: usize,
    /// How many bytes of text the cells may still hold.
    left: usize,
    row: Option<GridRow>,
    cell: Option<Open>,
}

fn area(text: &str) -> Option<Area> {
    let (first, last) = text.split_once(':').unwrap_or((text, text));
    let ((left, top), (right, bottom)) = (place(first)?, place(last)?);
    Some((top, left, bottom, right))
}

impl Builder<'_> {
    fn row(&mut self, number: Option<&str>, hidden: bool) -> Result<(), FileFault> {
        let last = self.grid.rows.last().map_or(0, |row| row.number);
        let number = match number {
            Some(number) => number.parse().ok(),
            None => last.checked_add(1),
        };
        let number = number
            .filter(|number| *number > last)
            .ok_or_else(|| FileFault::damaged(format!("a row after row {last} has no order")))?;
        if number > self.limits.rows {
            return Err(FileFault::too_large(format!("row {number}")));
        }
        self.row = Some(GridRow {
            number,
            hidden,
            ..GridRow::default()
        });
        Ok(())
    }

    fn cell(&mut self, at: Option<&str>, kind: &str, style: Option<&str>) -> Result<(), FileFault> {
        let Some(row) = &self.row else {
            return Err(FileFault::damaged("a cell outside a row"));
        };
        let next = row
            .cells
            .last()
            .map_or(0, |(column, _)| column.saturating_add(1));
        let column = match at {
            None => Some(next),
            Some(at) => place(at)
                .filter(|(column, number)| *column >= next && *number == row.number)
                .map(|(column, _)| column),
        };
        let column = column
            .filter(|column| *column < COLUMNS)
            .ok_or_else(|| FileFault::damaged(format!("row {}: a misplaced cell", row.number)))?;
        self.cells = self.cells.saturating_add(1);
        if self.cells > self.limits.cells {
            return Err(FileFault::too_large(format!("{} cells", self.cells)));
        }
        let style = style.unwrap_or("0").parse();
        self.cell = Some(Open {
            column,
            kind: kind.to_owned(),
            style: style.map_err(|_| FileFault::damaged("a cell with an unknown style"))?,
            ..Open::default()
        });
        Ok(())
    }

    fn end_cell(&mut self) -> Result<(), FileFault> {
        let (Some(open), Some(row)) = (self.cell.take(), &mut self.row) else {
            return Ok(());
        };
        let column = open.column;
        let at = format!("{}{}", crate::cell::column_name(column), row.number);
        if open.formula {
            row.formulas.push(column);
        }
        let cell = finish(open, self.tables, &at)?;
        self.left = self
            .left
            .checked_sub(cell.shown().len())
            .ok_or_else(|| FileFault::too_large("the cells hold too much text"))?;
        row.cells.push((column, cell));
        Ok(())
    }
}

fn grid(
    bytes: &[u8],
    tables: &Tables,
    limits: &Limits,
    hidden: bool,
    from_1904: bool,
) -> Result<Grid, FileFault> {
    let mut reader = Reader::new(text(bytes)?, limits.depth);
    let mut build = Builder {
        grid: Grid {
            hidden,
            from_1904,
            ..Grid::default()
        },
        tables,
        limits,
        cells: 0,
        left: limits.unpacked,
        row: None,
        cell: None,
    };
    let mut path: Vec<&str> = Vec::new();
    while let Some(event) = reader.next()? {
        match event {
            Event::Open(element) => {
                let name = local(element.name);
                let inside = (path.len(), path.last().copied());
                match (inside, name) {
                    ((1, _), "mergeCells" | "cols" | "sheetData") | ((0, _), _) => {}
                    ((2, Some("sheetData")), "row") => {
                        build.row(element.attr("r"), yes(element.attr("hidden")))?;
                    }
                    ((3, Some("row")), "c") => {
                        let kind = element.attr("t").unwrap_or_default();
                        build.cell(element.attr("r"), kind, element.attr("s"))?;
                    }
                    ((2, Some("cols")), "col") if yes(element.attr("hidden")) => {
                        let number = |name| {
                            let at: Option<usize> = element.attr(name)?.parse().ok();
                            at?.checked_sub(1)
                        };
                        if let (Some(first), Some(last)) = (number("min"), number("max")) {
                            build.grid.hidden_columns.push((first, last));
                            limits.list(build.grid.hidden_columns.len(), "columns")?;
                        }
                    }
                    ((2, Some("mergeCells")), "mergeCell") => {
                        let area = area(element.attr("ref").unwrap_or_default())
                            .ok_or_else(|| FileFault::damaged("a merged area"))?;
                        build.grid.merged.push(area);
                        limits.list(build.grid.merged.len(), "merged areas")?;
                    }
                    ((4, Some("c")), "f") => {
                        if let Some(cell) = &mut build.cell {
                            cell.formula = true;
                        }
                    }
                    ((4, Some("c")), "v") => {
                        if let Some(cell) = &mut build.cell {
                            cell.value = Some(String::new());
                        }
                    }
                    ((5.., _), _) => {
                        if let Some(cell) = &mut build.cell
                            && path.get(4) == Some(&"is")
                        {
                            cell.rich.open(name);
                        }
                    }
                    _ => {}
                }
                path.push(name);
            }
            Event::Text(text) => {
                if let Some(cell) = &mut build.cell {
                    match (path.get(4), path.len()) {
                        (Some(&"v"), 5) => {
                            cell.value.get_or_insert_default().push_str(&text);
                        }
                        (Some(&"is"), _) => cell.rich.see(&text),
                        _ => {}
                    }
                }
            }
            Event::Close => match (path.len(), path.pop()) {
                (4, Some("c")) => build.end_cell()?,
                (3, Some("row")) => {
                    if let Some(row) = build.row.take() {
                        build.grid.rows.push(row);
                    }
                }
                (6.., _) => {
                    if let Some(cell) = &mut build.cell {
                        cell.rich.close();
                    }
                }
                _ => {}
            },
        }
    }
    Ok(build.grid)
}

/// The name and the cells of the sheet `name`, or of the only sheet.
pub(crate) fn open(
    bytes: &[u8],
    name: Option<&str>,
    limits: &Limits,
) -> Result<(String, Grid), FileFault> {
    if bytes.len() > limits.file {
        return Err(FileFault::too_large(format!("{} bytes", bytes.len())));
    }
    if bytes.starts_with(&OLD) {
        return Err(FileFault::new(
            "workbook_kind",
            "the workbook has a password or is of the old kind .xls; save it as .xlsx without a password",
        ));
    }
    let mut zip = Zip::open(bytes, limits)?;
    let book = book(&mut zip, name, limits)?;
    let mut part = |kind: &str| {
        let link = book.links.iter().find(|link| link.kind == kind);
        match link {
            Some(link) if zip.has(&link.target) => zip.read(&link.target).map(Some),
            Some(link) => Err(FileFault::damaged(format!(
                "{} points to {}, which is missing",
                book.path, link.target
            ))),
            None => Ok(None),
        }
    };
    let texts = part("sharedStrings")?;
    let formats = part("styles")?;
    let tables = Tables {
        texts: texts.map_or(Ok(Vec::new()), |bytes| shared(&bytes, limits))?,
        formats: formats.map_or(Ok(Vec::new()), |bytes| styles(&bytes, limits))?,
    };
    let sheet = zip.read(&book.sheet)?;
    let grid = grid(&sheet, &tables, limits, book.hidden, book.from_1904)?;
    Ok((book.name, grid))
}

/// `read_sheet`: the rows of the sheet `sheet` of the workbook `name` of the
/// program's input `input`. Without a `sheet` the workbook has only one.
///
/// # Errors
///
/// When the workbook cannot be read as a whole, has no such sheet or columns,
/// or has several sheets and none is named (`sheet_unclear`).
pub fn read_sheet(
    bytes: &[u8],
    input: &str,
    name: &str,
    sheet: Option<&str>,
    columns: &[Column],
    limits: &Limits,
) -> Result<Read, FileFault> {
    let (sheet, grid) = open(bytes, sheet, limits)?;
    let header = header(&grid.rows, columns)?;
    rows(&grid, &header, columns, (input, name, Some(&sheet)))
}
