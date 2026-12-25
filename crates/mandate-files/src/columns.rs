//! From the cells of a sheet to the rows of a type.

use mandate_runtime::{
    Currency, Date, Dec, Enum, Fault, Int, Money, Month, Origin, Record, Sources, Value, text,
};

use crate::cell::{Cell, Format, Grid, GridRow, Mark, Shown, column_name};
use crate::number::{Style, amount, date, iso, month_of, serial, stored, stored_amount, written};
use crate::reason::cut;
use crate::{About, FileFault, NoteKind, Read, Reason};

/// What a column holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// `Bool`.
    Bool,
    /// `Int`.
    Int,
    /// `Dec`.
    Dec,
    /// `Text`.
    Text,
    /// `Date`.
    Date,
    /// `Month`.
    Month,
    /// `Currency`.
    Currency,
    /// `Money<C>`.
    Money(Currency),
    /// `Money`, with the name of the column that holds its currency. Without
    /// one the currency stands beside the amount.
    AnyMoney(Option<String>),
    /// An enum: its name, and the name and the label of each value.
    Enum(String, Vec<(String, String)>),
    /// `SourceRef`, which is only written.
    Source,
}

/// One field of a row type and its column in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// The name of the field.
    pub field: String,
    /// The first name of the column. It is written and shown.
    pub label: String,
    /// The other names that the column may have in a file that is read.
    pub others: Others,
    /// What it holds.
    pub kind: CellKind,
    /// The field is an `Option`: an empty cell is `None`.
    pub optional: bool,
}

/// The other names of the column of a field and of its currency column.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Others {
    /// Of the column.
    pub label: Vec<String>,
    /// Of the currency column that [`CellKind::AnyMoney`] names.
    pub currency: Vec<String>,
}

const HEADER_ROWS: usize = 100;
const RAW: usize = 2_000;

pub(crate) struct Header {
    /// The place of the row in the grid.
    at: usize,
    /// How many names the row has.
    pub names: usize,
    /// How many cells a row needs to reach the last name.
    least: usize,
    /// How many cells the row has.
    most: usize,
    /// Where each wanted column stands.
    wanted: Vec<Wanted>,
}

struct Wanted {
    /// The names of the column, the first one first.
    names: Vec<String>,
    at: usize,
}

/// For each column that a file needs its names, the first one first.
fn wanted(columns: &[Column]) -> Vec<Vec<String>> {
    let names = |first: &String, others: &[String]| {
        let all = std::iter::once(first).chain(others);
        all.map(|name| text::level(name))
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    for column in columns {
        out.push(names(&column.label, &column.others.label));
        if let CellKind::AnyMoney(Some(label)) = &column.kind {
            out.push(names(label, &column.others.currency));
        }
    }
    out
}

/// The names under which the columns are written.
pub(crate) fn first_names(columns: &[Column]) -> Vec<String> {
    let names = wanted(columns).into_iter();
    names.filter_map(|names| names.into_iter().next()).collect()
}

fn one_of(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    names.join(" or ")
}

/// The first row that has one of the names of every column.
pub(crate) fn header(rows: &[GridRow], columns: &[Column]) -> Result<Header, FileFault> {
    let wanted = wanted(columns);
    let mut missing: Option<Vec<&Vec<String>>> = None;
    for (at, row) in rows.iter().enumerate().take(HEADER_ROWS) {
        let names: Vec<(usize, String)> = row
            .cells
            .iter()
            .map(|(column, cell)| (*column, text::level(cell.shown())))
            .collect();
        let absent: Vec<&Vec<String>> = wanted
            .iter()
            .filter(|column| !names.iter().any(|(_, name)| column.contains(name)))
            .collect();
        if absent.is_empty() {
            let twice = |what| {
                let detail = format!("row {} has {what}", row.number);
                Err(FileFault::new("column_twice", detail))
            };
            let mut places: Vec<Wanted> = Vec::new();
            for column in &wanted {
                let mut found = names.iter().filter(|(_, name)| column.contains(name));
                let Some((at, name)) = found.next() else {
                    continue;
                };
                if let Some((_, other)) = found.next() {
                    let what = if name == other {
                        format!("two columns named \"{name}\"")
                    } else {
                        format!(
                            "the column \"{name}\" and the column \"{other}\", which are names of one column"
                        )
                    };
                    return twice(what);
                }
                if places.iter().any(|place| place.at == *at) {
                    return twice(format!(
                        "the column \"{name}\", which is a name of two columns"
                    ));
                }
                places.push(Wanted {
                    names: column.clone(),
                    at: *at,
                });
            }
            return Ok(Header {
                at,
                names: names.iter().filter(|(_, name)| !name.is_empty()).count(),
                least: names
                    .iter()
                    .rfind(|(_, name)| !name.is_empty())
                    .map_or(0, |(last, _)| last.saturating_add(1)),
                most: names.len(),
                wanted: places,
            });
        }
        if missing
            .as_ref()
            .is_none_or(|missing| absent.len() < missing.len())
        {
            missing = Some(absent);
        }
    }
    let missing = missing.unwrap_or_else(|| wanted.iter().collect());
    let names: Vec<String> = missing.iter().map(|names| one_of(names)).collect();
    Err(FileFault::new(
        "column_missing",
        format!(
            "no row among the first {HEADER_ROWS} names every column; missing: {}",
            names.join(", ")
        ),
    ))
}

struct Place<'a> {
    column: &'a Column,
    at: usize,
    currency: Option<(&'a str, usize)>,
    style: Style,
    label: String,
}

type Found<T> = Result<T, (&'static str, String)>;

fn wrong<T>(rule: &'static str, cell: &Cell) -> Found<T> {
    Err((rule, cell.shown().to_owned()))
}

fn dec(cell: &Cell, style: Style) -> Found<Dec> {
    let read = match cell {
        Cell::Text(text) => written(text, style),
        Cell::Number(digits, format) if format.shown != Shown::Date => stored(digits),
        other => return wrong(not(other, "number_form"), other),
    };
    read.map_err(|rule| (rule, cell.shown().to_owned()))
}

/// The name of the refusal for a cell of another kind than the column's.
fn not(cell: &Cell, otherwise: &'static str) -> &'static str {
    match cell {
        Cell::Error(_) => "cell_error",
        Cell::NoValue => "no_saved_value",
        Cell::Iso(_) => "is_a_date",
        Cell::Number(_, format) if format.shown == Shown::Date => "is_a_date",
        Cell::Number(..) => "is_a_number",
        Cell::Bool(_) => "is_yes_or_no",
        Cell::Empty | Cell::Text(_) => otherwise,
    }
}

fn money(cell: &Cell, style: Style) -> Found<(Dec, Option<Mark>)> {
    match cell {
        Cell::Text(text) => amount(text, style).map_err(|rule| (rule, text.clone())),
        Cell::Number(digits, format) if format.shown != Shown::Date => stored_amount(digits)
            .map(|amount| (amount, format.mark))
            .map_err(|rule| (rule, digits.clone())),
        other => dec(other, style).map(|amount| (amount, None)),
    }
}

fn in_currency(cell: &Cell, amount: Dec, mark: Option<Mark>, currency: Currency) -> Found<Value> {
    if mark.is_some_and(|mark| !mark.fits(currency)) {
        return wrong("currency_differs", cell);
    }
    Money::new(amount, currency)
        .map(Value::Money)
        .or_else(|_| wrong("amount_finer", cell))
}

fn currency_in(cell: &Cell) -> Found<Currency> {
    let Cell::Text(text) = cell else {
        return wrong(not(cell, "currency_missing"), cell);
    };
    match Mark::of(text.trim()) {
        Some(Mark::One(currency)) => Ok(currency),
        _ if text.trim().is_empty() => wrong("currency_missing", cell),
        _ => wrong("currency_unknown", cell),
    }
}

fn text_in(cell: &Cell) -> Found<String> {
    match cell {
        Cell::Text(text) if text.contains('\0') => wrong("text_nul", cell),
        Cell::Text(text) => Ok(text.trim().to_owned()),
        Cell::Number(digits, Format { shown, mark: None }) => {
            let number = stored(digits).map_err(|rule| (rule, digits.clone()))?;
            let text = number.to_string();
            match shown {
                Shown::Plain => Ok(text),
                Shown::Zeros(width) if number.scale() == 0 && !number.is_negative() => {
                    let missing = width.saturating_sub(text.len());
                    Ok(format!("{}{text}", "0".repeat(missing)))
                }
                Shown::Date => wrong("is_a_date", cell),
                _ => wrong("number_display", cell),
            }
        }
        Cell::Number(..) => wrong("number_display", cell),
        other => wrong(not(other, "empty"), other),
    }
}

fn date_in(cell: &Cell, from_1904: bool) -> Found<Date> {
    let read = match cell {
        Cell::Text(text) => date(text),
        Cell::Iso(text) => iso(text),
        Cell::Number(digits, format) if format.shown == Shown::Date => serial(digits, from_1904),
        other => return wrong(not(other, "date_form"), other),
    };
    read.map_err(|rule| (rule, cell.shown().to_owned()))
}

fn month_in(cell: &Cell, from_1904: bool) -> Found<Month> {
    if let Cell::Text(text) = cell {
        return Month::parse(text.trim()).or_else(|_| wrong("month_form", cell));
    }
    let day = date_in(cell, from_1904)?;
    month_of(day).map_err(|rule| (rule, day.to_string()))
}

fn bool_in(cell: &Cell) -> Found<bool> {
    match cell {
        Cell::Bool(value) => Ok(*value),
        Cell::Text(written) => match text::normalize(written).as_str() {
            "evet" | "doğru" | "yes" | "true" => Ok(true),
            "hayır" | "yanlış" | "no" | "false" => Ok(false),
            _ => wrong("yes_or_no_form", cell),
        },
        other => wrong(not(other, "yes_or_no_form"), other),
    }
}

fn int_in(cell: &Cell, style: Style) -> Found<Int> {
    let number = dec(cell, style)?;
    if number.scale() > 0 {
        return wrong("not_whole", cell);
    }
    i64::try_from(number.coefficient())
        .ok()
        .and_then(Int::new)
        .map_or_else(|| wrong("number_range", cell), Ok)
}

fn value(place: &Place<'_>, row: &GridRow, from_1904: bool) -> Found<Value> {
    let cell = row.cell(place.at);
    let found = match &place.column.kind {
        CellKind::Bool => Value::Bool(bool_in(cell)?),
        CellKind::Int => Value::Int(int_in(cell, place.style)?),
        CellKind::Dec => Value::Dec(dec(cell, place.style)?),
        CellKind::Text => Value::Text(text_in(cell)?),
        CellKind::Date => Value::Date(date_in(cell, from_1904)?),
        CellKind::Month => Value::Month(month_in(cell, from_1904)?),
        CellKind::Currency => Value::Currency(currency_in(cell)?),
        CellKind::Money(currency) => {
            let (amount, mark) = money(cell, place.style)?;
            in_currency(cell, amount, mark, *currency)?
        }
        CellKind::AnyMoney(_) => {
            let (amount, mark) = money(cell, place.style)?;
            let currency = match (place.currency, mark) {
                (Some((_, at)), _) => currency_in(row.cell(at))?,
                (None, Some(Mark::One(currency))) => currency,
                (None, Some(Mark::Unknown)) => return wrong("currency_unknown", cell),
                (None, _) => return wrong("currency_missing", cell),
            };
            in_currency(cell, amount, mark, currency)?
        }
        CellKind::Enum(name, values) => {
            let written = text_in(cell)?;
            let known = values.iter().find(|(_, label)| *label == written);
            let Some((value, _)) = known else {
                return wrong("choice_unknown", cell);
            };
            Value::Enum(Enum::new(name, value).or_else(|_| wrong("choice_unknown", cell))?)
        }
        CellKind::Source => return wrong("choice_unknown", cell),
    };
    Ok(found)
}

fn field(place: &Place<'_>, row: &GridRow, from_1904: bool) -> Result<Value, Reason> {
    let empty = row.cell(place.at).is_empty();
    if place.column.optional && empty {
        return Ok(Value::Option(None));
    }
    let found = if empty {
        Err(("empty", String::new()))
    } else {
        value(place, row, from_1904)
    };
    match found {
        Ok(value) if place.column.optional => Ok(Value::Option(Some(Box::new(value)))),
        Ok(value) => Ok(value),
        Err((rule, found)) => {
            let label = match (rule, place.currency) {
                ("currency_missing" | "currency_unknown", Some((label, _))) => label,
                _ => &place.label,
            };
            Err(Reason::new(rule, Some(label), &found))
        }
    }
}

pub(crate) fn raw(row: &GridRow) -> String {
    let last = row
        .cells
        .iter()
        .rfind(|(_, cell)| !cell.is_empty())
        .map_or(0, |(at, _)| at.saturating_add(1));
    let mut out = String::new();
    for column in 0..last {
        if column > 0 {
            out.push_str(" | ");
        }
        out.push_str(row.cell(column).shown().trim());
        if out.len() > RAW.saturating_mul(4) {
            break;
        }
    }
    cut(&out, RAW)
}

fn bad_type(fault: Fault) -> FileFault {
    FileFault::new("column_type", fault.name())
}

/// The rows below the header, each read or rejected.
pub(crate) fn rows(
    grid: &Grid,
    header: &Header,
    columns: &[Column],
    origin: (&str, &str, Option<&str>),
) -> Result<Read, FileFault> {
    let at_name = |label: &str| {
        let name = text::level(label);
        header
            .wanted
            .iter()
            .find(|column| column.names.first() == Some(&name))
            .map(|column| column.at)
            .ok_or_else(|| FileFault::new("column_missing", name))
    };
    let mut places = Vec::new();
    for column in columns {
        if column.kind == CellKind::Source {
            return Err(bad_type(Fault::TypeError));
        }
        places.push(Place {
            column,
            at: at_name(&column.label)?,
            currency: match &column.kind {
                CellKind::AnyMoney(Some(label)) => Some((label, at_name(label)?)),
                _ => None,
            },
            style: Style::default(),
            label: text::level(&column.label),
        });
    }
    let (above, below) = grid
        .rows
        .split_at_checked(header.at)
        .unwrap_or((&grid.rows, &[]));
    let below = below.get(1..).unwrap_or_default();
    for place in &mut places {
        for row in below {
            if let Cell::Text(text) = row.cell(place.at) {
                place.style.see(text);
            }
        }
    }
    let mut read = Read {
        part: origin.2.map(str::to_owned),
        ..Read::default()
    };
    notes(&mut read, grid, header, above);
    for row in below.iter().filter(|row| !row.is_blank()) {
        let (input, name, part) = origin;
        let number = Int::count(row.number).map_err(bad_type)?;
        let origin = Origin::new(input, name, part, Some(number)).map_err(bad_type)?;
        let sources = Sources::new(vec![origin]).map_err(bad_type)?;
        for column in &row.formulas {
            read.note(
                NoteKind::Formula,
                format!("{}{}", column_name(*column), row.number),
                About::Rows(vec![(row.number, row.number)]),
            );
        }
        if row.hidden {
            read.note(
                NoteKind::HiddenRow,
                row.number.to_string(),
                About::Rows(vec![(row.number, row.number)]),
            );
        }
        read.lines.push(crate::Line {
            sources,
            raw: raw(row),
            row: record(grid, header, &places, row)?,
        });
    }
    Ok(read)
}

fn record(
    grid: &Grid,
    header: &Header,
    places: &[Place<'_>],
    row: &GridRow,
) -> Result<Result<Record, Vec<Reason>>, FileFault> {
    let again = |column: &Wanted| {
        let shown = text::level(row.cell(column.at).shown());
        column.names.contains(&shown)
    };
    if header.wanted.iter().all(again) {
        return Ok(Err(vec![Reason::new("header_again", None, "")]));
    }
    if let Some(width) = row.width {
        let extra = |(at, cell): &(usize, Cell)| *at >= header.most && !cell.is_empty();
        if row.cells.iter().any(extra) {
            return Ok(Err(vec![Reason::new("too_many_cells", None, "")]));
        }
        if width < header.least {
            return Ok(Err(vec![Reason::new("too_few_cells", None, "")]));
        }
    }
    let mut fields = Vec::new();
    let mut reasons = Vec::new();
    for place in places {
        match field(place, row, grid.from_1904) {
            Ok(value) => fields.push((place.column.field.clone(), value)),
            Err(reason) => reasons.push(reason),
        }
    }
    if !reasons.is_empty() {
        return Ok(Err(reasons));
    }
    Record::new(fields).map(Ok).map_err(bad_type)
}

fn notes(read: &mut Read, grid: &Grid, header: &Header, above: &[GridRow]) {
    for row in above.iter().filter(|row| !row.is_blank()) {
        read.note(
            NoteKind::AboveHeader,
            row.number.to_string(),
            About::Rows(Vec::new()),
        );
    }
    if grid.hidden {
        read.note(NoteKind::HiddenSheet, "", About::All);
    }
    for column in &header.wanted {
        let hides = |(first, last): &(usize, usize)| (*first..=*last).contains(&column.at);
        if grid.hidden_columns.iter().any(hides) {
            read.note(NoteKind::HiddenColumn, column_name(column.at), About::All);
        }
    }
    let line = grid.rows.get(header.at).map_or(0, |row| row.number);
    for (top, left, bottom, right) in &grid.merged {
        if *bottom > line {
            let place = format!(
                "{}{top}:{}{bottom}",
                column_name(*left),
                column_name(*right)
            );
            read.note(
                NoteKind::MergedCells,
                place,
                About::Rows(vec![(*top, *bottom)]),
            );
        }
    }
}
