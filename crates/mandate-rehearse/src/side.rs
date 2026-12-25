use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use mandate_files::{CellKind, Column, FileFault, Limits, Others, Read, read_csv, read_sheet};
use mandate_runtime::{Record, Value, text};

use crate::RehearseFault;
use crate::composed::composed;
use crate::map::{As, Form, Map, Role, SetOf, SideMap, Table, ValueColumn};

type Found<T> = Result<T, RehearseFault>;

/// A table as a file: a workbook, or a CSV file.
#[derive(Clone, Copy, Debug)]
pub struct File<'a> {
    /// Its name, as differences show it.
    pub name: &'a str,
    /// Its content.
    pub bytes: &'a [u8],
}

/// What is sorted into sets: an invoice, or a row of a list.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unit {
    /// Its name in the map.
    pub kind: String,
    /// The name of the file, the number in the list or the text of the cell.
    pub id: String,
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.id)
    }
}

/// The name of a value, and the units that share it.
pub(crate) type ValueOf = (String, BTreeSet<Unit>);

/// The file of a unit, or the list and the sheet of its row.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Home {
    path: String,
    sheet: String,
}

impl Home {
    /// Whether both can be the same place: one side may name more folders.
    fn fits(&self, other: &Home) -> bool {
        let ends = |long: &str, short: &str| {
            let folder = long.strip_suffix(short);
            folder.is_some_and(|folder| folder.is_empty() || folder.ends_with('/'))
        };
        self.sheet == other.sheet
            && (ends(&self.path, &other.path) || ends(&other.path, &self.path))
    }
}

impl fmt::Display for Home {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path)?;
        if !self.sheet.is_empty() {
            write!(f, " / {}", self.sheet)?;
        }
        Ok(())
    }
}

/// A unit where a table names it.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    pub unit: Unit,
    /// The set, or the unknown word that stands in its place.
    pub set: Result<String, String>,
    /// Without a column of reasons nothing is known of them.
    pub reasons: Option<BTreeSet<String>>,
    pub links: BTreeSet<Unit>,
    /// The values that the table has a column for, each with the units of
    /// this kind that its row names. An empty cell is `None`.
    pub values: BTreeMap<ValueOf, Option<String>>,
    pub places: Vec<String>,
}

/// A whole table side: the units in the order of the file.
#[derive(Debug, Default)]
pub(crate) struct Side {
    pub order: Vec<Unit>,
    pub seen: BTreeMap<Unit, Vec<Seen>>,
    /// The rows that name no unit, such as a total.
    pub other_rows: Vec<String>,
    /// By the kind and the file name; all rows of a kind are of one list, so
    /// their name is empty.
    homes: BTreeMap<(String, String), Home>,
}

fn same_name(kind: &str, name: &str, one: &Home, other: &Home) -> RehearseFault {
    let what = if name.is_empty() {
        format!("rows of the unit {kind} are of \"{one}\" and of \"{other}\"")
    } else {
        format!("{kind} {name} is \"{one}\" and \"{other}\"")
    };
    RehearseFault::new("same_name", what)
}

/// The sides have to mean the same file or list by the same name.
pub(crate) fn same_homes(one: &Side, other: &Side) -> Found<()> {
    for ((kind, name), home) in &one.homes {
        let there = other.homes.get(&(kind.clone(), name.clone()));
        if let Some(there) = there.filter(|there| !home.fits(there)) {
            return Err(same_name(kind, name, home, there));
        }
    }
    Ok(())
}

impl Side {
    /// Notes where a unit is. Two places under one name cannot be told apart.
    fn note(&mut self, unit: &Unit, home: Home, row: bool) -> Found<()> {
        let name = if row { String::new() } else { unit.id.clone() };
        let at = (unit.kind.clone(), name);
        match self.homes.get(&at) {
            Some(before) if *before != home => Err(same_name(&at.0, &at.1, before, &home)),
            _ => {
                self.homes.insert(at, home);
                Ok(())
            }
        }
    }

    fn add(&mut self, seen: Seen) {
        let all = self.seen.entry(seen.unit.clone()).or_default();
        if all.is_empty() {
            self.order.push(seen.unit.clone());
        }
        all.push(seen);
    }

    pub(crate) fn of(&self, unit: &Unit) -> &[Seen] {
        self.seen.get(unit).map_or(&[], Vec::as_slice)
    }
}

fn from_file(file: File<'_>, fault: &FileFault) -> RehearseFault {
    RehearseFault::new(fault.rule(), format!("{}: {}", file.name, fault.detail()))
}

const INPUT: &str = "table";

fn is_workbook(file: File<'_>) -> bool {
    file.bytes.starts_with(b"PK") || file.bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0])
}

/// Every sheet has to stand in the map, so that no result is passed over.
/// The reader names the sheets of a workbook when it misses one.
fn all_sheets_known(file: File<'_>, map: &SideMap) -> Found<()> {
    let tables = map.tables.iter().filter_map(|table| table.sheet.as_ref());
    let mut known: Vec<&String> = tables.chain(&map.ignore).collect();
    if known.is_empty() {
        return Ok(());
    }
    known.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let absent = "\u{1}";
    let limits = Limits::default();
    let fault = match read_sheet(file.bytes, INPUT, file.name, Some(absent), &[], &limits) {
        Err(fault) if fault.rule() == "sheet_missing" => fault,
        Err(fault) => return Err(from_file(file, &fault)),
        Ok(_) => return Err(RehearseFault::new("sheet_not_mapped", file.name)),
    };
    let start = format!("there is no sheet \"{absent}\"; the workbook has ");
    let mut left = fault.detail().strip_prefix(&start);
    while let Some(rest) = left.filter(|rest| !rest.is_empty()) {
        let after = known.iter().find_map(|name| {
            let after = rest.strip_prefix(&format!("\"{name}\""))?;
            after.strip_prefix(", ").or(after.is_empty().then_some(""))
        });
        left = after;
    }
    match left {
        Some(_) => Ok(()),
        None => Err(RehearseFault::new(
            "sheet_not_mapped",
            format!(
                "{}: a sheet is neither a table of the map nor ignored: {}",
                file.name,
                fault.detail().strip_prefix(&start).unwrap_or_default()
            ),
        )),
    }
}

fn column(at: usize, label: &str, kind: CellKind) -> Column {
    Column {
        field: format!("c{at}"),
        label: label.to_owned(),
        others: Others::default(),
        kind,
        optional: true,
    }
}

fn read(file: File<'_>, table: &Table, columns: &[Column]) -> Found<Read> {
    let limits = Limits::default();
    let read = if is_workbook(file) {
        let sheet = table.sheet.as_deref();
        read_sheet(file.bytes, INPUT, file.name, sheet, columns, &limits)
    } else {
        read_csv(file.bytes, INPUT, file.name, columns, &limits)
    };
    read.map_err(|fault| from_file(file, &fault))
}

/// The rows of a table by their number, each with its place in words.
fn rows(
    file: File<'_>,
    table: &Table,
    columns: &[Column],
) -> Found<BTreeMap<i64, (String, Record)>> {
    let read = read(file, table, columns)?;
    let mut out = BTreeMap::new();
    for line in read.lines() {
        let origin = line.sources.origins().first();
        let number = origin.and_then(mandate_runtime::Origin::row);
        let number = number.map_or(0, mandate_runtime::Int::get);
        let sheet = read.part().map(|sheet| format!(", sheet {sheet}"));
        let place = format!("{}{}, row {number}", file.name, sheet.unwrap_or_default());
        match &line.row {
            Ok(record) => out.insert(number, (place, record.clone())),
            Err(reasons) => {
                let reasons = reasons.iter();
                let reasons = reasons.map(|reason| reason.text(mandate_files::Language::En));
                let reasons: Vec<String> = reasons.collect();
                let detail = format!("{place}: {}", reasons.join("; "));
                return Err(RehearseFault::new("row_unread", detail));
            }
        };
    }
    Ok(out)
}

fn cell(record: &Record, field: &str) -> Option<String> {
    let value = match record.get(field)? {
        Value::Option(value) => value.as_deref()?,
        value => value,
    };
    Some(match value {
        Value::Text(text) => text.clone(),
        Value::Money(money) => format!("{} {}", money.amount(), money.currency()),
        Value::Dec(number) => number.to_string(),
        Value::Date(date) => date.to_string(),
        _ => return None,
    })
}

/// The text columns of a table, and which one holds what.
struct Texts {
    columns: Vec<Column>,
}

impl Texts {
    fn at(&mut self, label: &str) -> String {
        let name = text::level(label);
        let found = self.columns.iter().find(|column| column.label == name);
        if let Some(column) = found {
            return column.field.clone();
        }
        let made = column(self.columns.len(), &name, CellKind::Text);
        let field = made.field.clone();
        self.columns.push(made);
        field
    }
}

/// One column of values, by the number of the row.
fn values(
    file: File<'_>,
    table: &Table,
    texts: &Texts,
    value: &ValueColumn,
) -> Found<BTreeMap<i64, Option<String>>> {
    let own = text::level(&value.column);
    let (kind, currency) = match &value.kind {
        As::Money(currency) => (
            CellKind::AnyMoney(currency.clone()),
            currency.as_deref().map(text::level),
        ),
        As::Number => (CellKind::Dec, None),
        As::Date => (CellKind::Date, None),
        As::Text => (CellKind::Text, None),
    };
    let beside = texts.columns.iter();
    let beside =
        beside.filter(|column| column.label != own && Some(&column.label) != currency.as_ref());
    let mut columns: Vec<Column> = beside.cloned().collect();
    let made = column(texts.columns.len(), &own, kind);
    let field = made.field.clone();
    columns.push(made);
    let rows = rows(file, table, &columns)?;
    let rows = rows.into_iter();
    Ok(rows
        .map(|(number, (_, record))| (number, cell(&record, &field)))
        .collect())
}

/// The path with one kind of stroke.
fn path(text: &str) -> String {
    let path = text.trim().replace('\\', "/");
    path.trim_start_matches("./").to_owned()
}

fn base_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.trim().to_owned()
}

/// A unit and, when the cell says it, where it is.
type Named = (Unit, Option<Home>);

/// The unit that a piece of a cell names, once it is whole.
fn unit_of(piece: &str, of: &[String], map: &Map) -> Option<Named> {
    let piece = piece.trim();
    of.iter().find_map(|name| {
        let found = match &map.units.get(name)?.form {
            Form::Text => (!piece.is_empty()).then(|| (piece.to_owned(), None)),
            Form::File(endings) => {
                let small = piece.to_lowercase();
                let named = endings.iter().any(|ending| small.ends_with(ending));
                named.then(|| {
                    let path = path(piece);
                    let sheet = String::new();
                    (base_name(&path), Some(Home { path, sheet }))
                })
            }
            Form::Row {
                file,
                sheet,
                first_row,
            } => {
                let digits = |text: &str| {
                    let all = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
                    all.then(|| text.parse::<u64>().ok()).flatten()
                };
                if let Some(number) = digits(piece) {
                    return (of.len() == 1).then(|| {
                        let kind = name.clone();
                        let id = number.to_string();
                        (Unit { kind, id }, None)
                    });
                }
                let parts: Vec<&str> = piece
                    .split(" / ")
                    .flat_map(|part| part.split(" › "))
                    .collect();
                let (row, list) = parts.split_last()?;
                let row = digits(row)?;
                let (list, part) = list.split_first()?;
                let home = Home {
                    path: path(list),
                    sheet: part.join(" / "),
                };
                if file
                    .as_ref()
                    .is_some_and(|file| *file != base_name(&home.path))
                    || sheet.as_ref().is_some_and(|sheet| *sheet != home.sheet)
                {
                    return None;
                }
                let number = row.checked_sub(*first_row)?.checked_add(1)?;
                Some((number.to_string(), Some(home)))
            }
        };
        found.map(|(id, home)| {
            let kind = name.clone();
            (Unit { kind, id }, home)
        })
    })
}

/// The units of a cell. A file name can hold a comma, so a piece that names
/// no unit is joined with the next one.
fn units_of(cell: &str, of: &[String], map: &Map) -> Option<Vec<Named>> {
    let whole = |name: &String| {
        map.units
            .get(name)
            .is_some_and(|unit| unit.form == Form::Text)
    };
    if of.iter().any(whole) {
        return unit_of(cell, of, map).map(|unit| vec![unit]);
    }
    let mut out = Vec::new();
    let mut open = String::new();
    let mut rest = cell;
    loop {
        let cut = rest
            .char_indices()
            .find(|(_, c)| matches!(c, ',' | ';' | '\n'));
        let (piece, separator, after) = match cut {
            Some((at, c)) => {
                let (piece, after) = rest.split_at_checked(at)?;
                (piece, Some(c), after.strip_prefix(c)?)
            }
            None => (rest, None, ""),
        };
        open.push_str(piece);
        if open.trim().is_empty() {
            open.clear();
        } else if let Some(unit) = unit_of(&open, of, map) {
            out.push(unit);
            open.clear();
        } else {
            open.extend(separator);
        }
        if separator.is_none() {
            return open.trim().is_empty().then_some(out);
        }
        rest = after;
    }
}

/// The reasons of a cell. A name of the map can hold the separator, so the
/// longest one that begins at a part is taken; a pattern stands for one part.
fn reasons_of(cell: &str, map: &SideMap) -> BTreeSet<String> {
    let separator = map.separator.as_str();
    let like = |text: &str| {
        let starts = map.reasons.iter();
        let starts = starts.filter(|(from, _)| {
            let start = from.strip_suffix('*');
            start.is_some_and(|start| text.starts_with(start))
        });
        let longest = starts.max_by_key(|(from, _)| from.len());
        longest.map(|(_, to)| to)
    };
    let mut out = BTreeSet::new();
    let mut rest = Some(cell);
    while let Some(text) = rest {
        let ends = text.match_indices(separator).map(|(at, _)| at);
        let ends: Vec<usize> = ends.chain([text.len()]).collect();
        let exact = ends.iter().rev().find_map(|end| {
            let (name, after) = text.split_at_checked(*end)?;
            Some((map.reasons.get(name.trim())?, after))
        });
        let (reason, after) = match exact {
            Some((reason, after)) => (reason.clone(), after),
            None => {
                let end = ends.first().copied().unwrap_or(text.len());
                let (part, after) = text.split_at_checked(end).unwrap_or((text, ""));
                let part = part.trim();
                (like(part).map_or(part, String::as_str).to_owned(), after)
            }
        };
        if !reason.is_empty() {
            out.insert(reason);
        }
        rest = after.strip_prefix(separator);
    }
    out
}

pub(crate) fn side(file: File<'_>, map: &Map, side: &SideMap) -> Found<Side> {
    if is_workbook(file) {
        all_sheets_known(file, side)?;
    } else if side.tables.len() > 1 {
        let detail = format!("{} is no workbook, and the map names sheets", file.name);
        return Err(RehearseFault::new("map", detail));
    }
    let mut out = Side::default();
    for table in &side.tables {
        read_table(file, map, side, table, &mut out)?;
    }
    Ok(out)
}

fn read_table(
    file: File<'_>,
    map: &Map,
    side: &SideMap,
    table: &Table,
    out: &mut Side,
) -> Found<()> {
    let mut texts = Texts {
        columns: Vec::new(),
    };
    let named: Vec<(String, &Vec<String>)> = table
        .units
        .iter()
        .map(|(label, of)| (texts.at(label), of))
        .collect();
    let set = match &table.set {
        SetOf::Fixed(set) => Ok(set),
        SetOf::Column(label) => Err(texts.at(label)),
    };
    let reason = table.reason.as_ref().map(|label| texts.at(label));
    let mut columns = Vec::new();
    for value in &table.values {
        columns.push((value, values(file, table, &texts, value)?));
    }
    let mut joined: BTreeMap<Unit, Seen> = BTreeMap::new();
    let mut order = Vec::new();
    for (number, (place, record)) in rows(file, table, &texts.columns)? {
        let mut units = Vec::new();
        for (field, of) in &named {
            let text = cell(&record, field).unwrap_or_default();
            let Some(found) = units_of(&composed(&text), of, map) else {
                let detail = format!("{place}: \"{text}\" names no unit");
                return Err(RehearseFault::new("unit_unclear", detail));
            };
            for (unit, home) in found {
                if let Some(home) = home {
                    let form = map.units.get(&unit.kind).map(|unit| &unit.form);
                    let row = matches!(form, Some(Form::Row { .. }));
                    out.note(&unit, home, row)?;
                }
                units.push(unit);
            }
        }
        if units.is_empty() {
            out.other_rows.push(place);
            continue;
        }
        let set = match &set {
            Ok(set) => Ok((*set).clone()),
            Err(field) => {
                let word = cell(&record, field).unwrap_or_default();
                side.sets.get(&word).cloned().ok_or(word)
            }
        };
        let told = reason.as_ref().map(|field| {
            let text = cell(&record, field).unwrap_or_default();
            reasons_of(&text, side)
        });
        for unit in &units {
            let links = units.iter().filter(|other| other.kind != unit.kind);
            let sharing = units.iter().filter(|other| other.kind == unit.kind);
            let sharing: BTreeSet<Unit> = sharing.cloned().collect();
            let values = columns.iter();
            let values = values.filter(|(value, _)| value.unit == unit.kind);
            let seen = Seen {
                unit: unit.clone(),
                set: set.clone(),
                reasons: told.clone(),
                links: links.cloned().collect(),
                values: values
                    .map(|(value, cells)| {
                        let of = (value.name.clone(), sharing.clone());
                        (of, cells.get(&number).cloned().flatten())
                    })
                    .collect(),
                places: vec![place.clone()],
            };
            let asked = set.as_ref().is_ok_and(|set| map.role(set) == Role::Ask);
            if !table.join || !asked {
                out.add(seen);
                continue;
            }
            match joined.get_mut(unit) {
                Some(before) if before.set == seen.set && fits(before, &seen) => {
                    merge(before, seen)
                }
                Some(_) => out.add(seen),
                None => {
                    order.push(unit.clone());
                    joined.insert(unit.clone(), seen);
                }
            }
        }
    }
    for unit in order {
        out.seen_first(joined.remove(&unit));
    }
    Ok(())
}

impl Side {
    fn seen_first(&mut self, seen: Option<Seen>) {
        if let Some(seen) = seen {
            self.add(seen);
        }
    }
}

/// Whether two rows about a unit say no two different values.
fn fits(a: &Seen, b: &Seen) -> bool {
    b.values.iter().all(|(name, value)| {
        let other = a.values.get(name).and_then(Option::as_ref);
        value.is_none() || other.is_none() || other == value.as_ref()
    })
}

fn merge(into: &mut Seen, seen: Seen) {
    if let Some(reasons) = seen.reasons {
        into.reasons.get_or_insert_default().extend(reasons);
    }
    into.links.extend(seen.links);
    for (name, value) in seen.values {
        let own = into.values.entry(name).or_default();
        if own.is_none() {
            *own = value;
        }
    }
    into.places.extend(seen.places);
}

/// The key: every unit once. Rows about the same unit are put together, and
/// two that disagree are refused.
///
/// Each of the results has to mean the same files and lists as the key.
pub(crate) fn key(file: File<'_>, map: &Map, results: &[&Side]) -> Found<(Vec<Seen>, Vec<String>)> {
    let mut read = side(file, map, &map.key)?;
    for result in results {
        same_homes(&read, result)?;
    }
    let mut out = Vec::new();
    for unit in &read.order {
        let mut all = read.seen.remove(unit).unwrap_or_default().into_iter();
        let Some(mut one) = all.next() else {
            continue;
        };
        for seen in all {
            if one.set != seen.set || !fits(&one, &seen) {
                let detail = format!(
                    "{unit}: {} and {} disagree",
                    one.places.join("; "),
                    seen.places.join("; ")
                );
                return Err(RehearseFault::new("key_disagrees", detail));
            }
            merge(&mut one, seen);
        }
        if let Err(word) = &one.set {
            let detail = format!(
                "{}: the map has no set for \"{word}\"",
                one.places.join("; ")
            );
            return Err(RehearseFault::new("key_set", detail));
        }
        out.push(one);
    }
    if out.is_empty() {
        let detail = format!("{} names no unit", file.name);
        return Err(RehearseFault::new("key_empty", detail));
    }
    Ok((out, read.other_rows))
}
