use std::collections::{BTreeMap, BTreeSet};

use mandate_runtime::Json;

use crate::RehearseFault;
use crate::composed::composed;
use crate::fields::Fields;

const RULE: &str = "map";

/// What the program did with a unit that stands in a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// It found the unit and its partner to agree.
    Match,
    /// It asks a person.
    Ask,
    /// It says that the unit has no partner.
    Alone,
    /// The key does not say: only that the unit is there once is checked.
    Open,
}

/// How a cell names a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// By the name of a file with one of these endings.
    File(Vec<String>),
    /// By its place in a list: `list.xlsx / Sheet / 17`, or its number in the
    /// list, which begins with 1 at `first_row`.
    Row {
        file: Option<String>,
        sheet: Option<String>,
        first_row: u64,
    },
    /// By the whole text of the cell.
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnitKind {
    pub form: Form,
    /// It is a document of its own, which the upper limit counts.
    pub counts: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum As {
    /// An amount, with the column of its currency when that does not stand
    /// beside it.
    Money(Option<String>),
    Number,
    Date,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValueColumn {
    pub name: String,
    pub unit: String,
    pub column: String,
    pub kind: As,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SetOf {
    Fixed(String),
    Column(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Table {
    pub sheet: Option<String>,
    pub set: SetOf,
    pub units: Vec<(String, Vec<String>)>,
    pub reason: Option<String>,
    pub values: Vec<ValueColumn>,
    /// Rows that ask about the same unit are one: a program that lists the
    /// reasons of a question below each other.
    pub join: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SideMap {
    pub tables: Vec<Table>,
    pub ignore: Vec<String>,
    pub sets: BTreeMap<String, String>,
    pub reasons: BTreeMap<String, String>,
    pub separator: String,
}

/// Where the finished table and the planned file name their units, sets,
/// reasons and values. An agent proposes it and a person accepts it, before
/// anything is compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map {
    pub(crate) units: BTreeMap<String, UnitKind>,
    pub(crate) sets: BTreeMap<String, Role>,
    pub(crate) links: bool,
    pub(crate) key: SideMap,
    pub(crate) result: SideMap,
}

fn wrong<T>(detail: impl Into<String>) -> Result<T, RehearseFault> {
    Err(RehearseFault::new(RULE, detail))
}

impl Map {
    /// Reads a map from its JSON.
    ///
    /// # Errors
    ///
    /// `map`, with what is wrong: an unknown member is refused too.
    pub fn read(bytes: &[u8]) -> Result<Map, RehearseFault> {
        let json = Json::read(bytes).map_err(|fault| RehearseFault::new(RULE, fault.name()))?;
        let known = ["mandate_map", "units", "sets", "links", "key", "result"];
        let map = Fields::of(&json, RULE, "the map", &known)?;
        if map.text("mandate_map")? != "1" {
            return map.fault("mandate_map", "is not \"1\"");
        }
        let mut units = BTreeMap::new();
        for (name, json) in map.object("units")? {
            units.insert(name.to_owned(), unit(name, json)?);
        }
        if !units.values().any(|unit| unit.counts) {
            return wrong("no unit counts as a document of its own");
        }
        let rows = units.values().filter_map(|unit| match &unit.form {
            Form::Row { file, sheet, .. } => Some((file, sheet)),
            _ => None,
        });
        let rows: Vec<_> = rows.collect();
        let differ = |a: &Option<String>, b: &Option<String>| a.is_some() && b.is_some() && a != b;
        let apart = |(at, (file, sheet)): (usize, &(&Option<String>, &Option<String>))| {
            let mut before = rows.iter().take(at);
            before.all(|other| differ(file, other.0) || differ(sheet, other.1))
        };
        if !rows.iter().enumerate().all(apart) {
            return wrong(
                "two units are rows, and they are not told apart by \"file\" or \"sheet\"",
            );
        }
        let mut sets = BTreeMap::new();
        for (name, role) in map.words("sets")? {
            let role = match role.as_str() {
                "match" => Role::Match,
                "ask" => Role::Ask,
                "alone" => Role::Alone,
                "open" => Role::Open,
                other => return wrong(format!("the set \"{name}\" is \"{other}\"")),
            };
            sets.insert(name, role);
        }
        let side = |name: &str| match map.get(name) {
            Some(json) => side(name, json, &units, &sets),
            None => map.fault(name, "is missing"),
        };
        let (key, result) = (side("key")?, side("result")?);
        let open = |set: &String| sets.get(set) == Some(&Role::Open);
        if result.sets.values().any(open)
            || result
                .tables
                .iter()
                .any(|table| matches!(&table.set, SetOf::Fixed(set) if open(set)))
        {
            return wrong("only the key can leave a set open");
        }
        both_sides_say_it(&key, &result)?;
        let links = map.yes("links")?;
        for table in key.tables.iter().chain(&result.tables) {
            let named = table.units.iter().flat_map(|(_, of)| of);
            let named: BTreeSet<&String> = named.collect();
            if named.len() > 1 && map.get("links").is_none() {
                return map.fault("links", "is missing, and a table names two units");
            }
            let counts = |name: &&&String| units.get(**name).is_some_and(|unit| unit.counts);
            if named.iter().filter(counts).count() > 1 {
                return wrong(
                    "two units of a table count as documents, and a matched pair would count twice",
                );
            }
        }
        Ok(Map {
            units,
            sets,
            links,
            key,
            result,
        })
    }

    pub(crate) fn role(&self, set: &str) -> Role {
        self.sets.get(set).copied().unwrap_or(Role::Open)
    }
}

/// A value or a reason that only one side has would never be compared, and
/// nobody would see that.
fn both_sides_say_it(key: &SideMap, result: &SideMap) -> Result<(), RehearseFault> {
    let named = |side: &SideMap| -> BTreeSet<(String, String)> {
        let values = side.tables.iter().flat_map(|table| &table.values);
        values
            .map(|value| (value.unit.clone(), value.name.clone()))
            .collect()
    };
    let (ours, theirs) = (named(key), named(result));
    if let Some((unit, name)) = ours.symmetric_difference(&theirs).next() {
        return wrong(format!(
            "only one side has the value \"{name}\" of the unit \"{unit}\""
        ));
    }
    let reasoned = |side: &SideMap| side.tables.iter().any(|table| table.reason.is_some());
    if reasoned(key) != reasoned(result) {
        return wrong("only one side has a column of reasons");
    }
    Ok(())
}

fn unit(name: &str, json: &Json) -> Result<UnitKind, RehearseFault> {
    let at = format!("the unit \"{name}\"");
    let known = ["form", "counts", "endings", "file", "sheet", "first_row"];
    let unit = Fields::of(json, RULE, &at, &known)?;
    let form = unit.text("form")?;
    for (member, of) in [
        ("endings", "file"),
        ("file", "row"),
        ("sheet", "row"),
        ("first_row", "row"),
    ] {
        if unit.get(member).is_some() && form != of {
            return unit.fault(member, "does not belong to this form");
        }
    }
    let form = match form {
        "file" => {
            let endings = unit.texts("endings")?;
            if endings.is_empty() {
                return unit.fault("endings", "is missing");
            }
            let endings = endings.iter().map(|ending| ending.to_lowercase());
            Form::File(endings.collect())
        }
        "row" => Form::Row {
            file: unit.text_if("file")?.map(composed),
            sheet: unit.text_if("sheet")?.map(composed),
            first_row: match unit.number("first_row")? {
                0 => return unit.fault("first_row", "is 0, and rows are counted from 1"),
                row => row,
            },
        },
        "text" => Form::Text,
        _ => return unit.fault("form", "is none of file, row and text"),
    };
    Ok(UnitKind {
        form,
        counts: unit.yes("counts")?,
    })
}

fn side(
    name: &str,
    json: &Json,
    units: &BTreeMap<String, UnitKind>,
    sets: &BTreeMap<String, Role>,
) -> Result<SideMap, RehearseFault> {
    let known = ["tables", "ignore", "sets", "reasons", "reason_separator"];
    let side = Fields::of(json, RULE, &format!("\"{name}\""), &known)?;
    let names = side.words("sets")?;
    if let Some(set) = names.values().find(|set| !sets.contains_key(*set)) {
        return wrong(format!("\"{name}\" names the set \"{set}\", which is none"));
    }
    let mut tables = Vec::new();
    for json in side.list("tables")? {
        tables.push(table(name, json, units, sets)?);
    }
    let by_column = |table: &Table| matches!(table.set, SetOf::Column(_));
    if tables.is_empty() {
        return side.fault("tables", "is empty");
    }
    if names.is_empty() && tables.iter().any(by_column) {
        return side.fault("sets", "is missing");
    }
    let ignore = side.texts("ignore")?;
    let mut sheets = BTreeSet::new();
    for sheet in tables.iter().map(|table| table.sheet.as_ref()) {
        if sheet.is_none() && (tables.len() > 1 || !ignore.is_empty()) {
            return wrong(format!("a table of \"{name}\" does not name its sheet"));
        }
        if !sheets.insert(sheet) || sheet.is_some_and(|sheet| ignore.contains(sheet)) {
            return wrong(format!("\"{name}\" names a sheet twice"));
        }
    }
    Ok(SideMap {
        tables,
        ignore,
        sets: names,
        reasons: side.words("reasons")?,
        separator: side.text_if("reason_separator")?.unwrap_or("; ").to_owned(),
    })
}

fn table(
    side: &str,
    json: &Json,
    units: &BTreeMap<String, UnitKind>,
    sets: &BTreeMap<String, Role>,
) -> Result<Table, RehearseFault> {
    let known = [
        "sheet",
        "set",
        "set_column",
        "units",
        "reason_column",
        "values",
        "join",
    ];
    let table = Fields::of(json, RULE, &format!("a table of \"{side}\""), &known)?;
    let set = match (table.text_if("set")?, table.text_if("set_column")?) {
        (Some(set), None) if sets.contains_key(set) => SetOf::Fixed(set.to_owned()),
        (Some(_), None) => return table.fault("set", "is no set of the map"),
        (None, Some(column)) => SetOf::Column(column.to_owned()),
        _ => return table.fault("set", "or \"set_column\" has to be there, and not both"),
    };
    let join = table.yes("join")?;
    if join && matches!(&set, SetOf::Fixed(set) if sets.get(set) != Some(&Role::Ask)) {
        return table.fault(
            "join",
            "would hide a unit that is there twice without a question",
        );
    }
    let mut columns = Vec::new();
    let mut named = BTreeSet::new();
    for json in table.list("units")? {
        let one = Fields::of(json, RULE, "a unit column", &["column", "of"])?;
        let of = one.texts("of")?;
        if of.is_empty() || of.iter().any(|unit| !units.contains_key(unit)) {
            return one.fault("of", "names no unit of the map");
        }
        let whole = |unit: &String| units.get(unit).is_some_and(|unit| unit.form == Form::Text);
        if of.len() > 1 && of.iter().any(whole) {
            return one.fault("of", "has a unit of the form text beside another");
        }
        named.extend(of.iter().cloned());
        columns.push((one.text("column")?.to_owned(), of));
    }
    if columns.is_empty() {
        return table.fault("units", "is empty");
    }
    let mut values: Vec<ValueColumn> = Vec::new();
    for json in table.list("values")? {
        let known = ["name", "unit", "column", "as", "currency"];
        let one = Fields::of(json, RULE, "a value", &known)?;
        let currency = one.text_if("currency")?;
        let value = ValueColumn {
            name: one.text("name")?.to_owned(),
            unit: one.text("unit")?.to_owned(),
            column: one.text("column")?.to_owned(),
            kind: match one.text("as")? {
                "money" => As::Money(currency.map(str::to_owned)),
                "number" => As::Number,
                "date" => As::Date,
                "text" => As::Text,
                _ => return one.fault("as", "is none of money, number, date and text"),
            },
        };
        if currency.is_some() && !matches!(value.kind, As::Money(_)) {
            return one.fault("currency", "belongs to money alone");
        }
        if !named.contains(&value.unit) {
            return one.fault("unit", "is no unit of the table");
        }
        let same = |other: &ValueColumn| other.name == value.name && other.unit == value.unit;
        if values.iter().any(same) {
            return one.fault("name", "is there twice");
        }
        values.push(value);
    }
    Ok(Table {
        sheet: table.text_if("sheet")?.map(str::to_owned),
        set,
        units: columns,
        reason: table.text_if("reason_column")?.map(str::to_owned),
        values,
        join,
    })
}
