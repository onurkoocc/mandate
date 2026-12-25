use std::collections::{BTreeMap, BTreeSet};

use mandate_engine::Called;
use mandate_files::{
    About, CellKind, Column, FileFault, FolderFile, Language, Limits, Others, Read, Sheet,
    check_csv, check_workbook, read_csv, read_efatura, read_sheet, read_text_folder, write_csv,
    write_workbook,
};
use mandate_host::files::{Frozen, Store};
use mandate_lang::library::LIBRARIES;
use mandate_runtime::{Currency, Date, Dec, Int, Json, Money, Month, Record, Value};

use crate::json::{as_text, get, list, number, object, text, word, words};

const VERSION: &str = "1.0.0";
const SYSTEMS: [&str; 5] = [
    "linux-aarch64",
    "linux-x86_64",
    "macos-aarch64",
    "macos-x86_64",
    "windows-x86_64",
];
const READ_MS: u32 = 600_000;
const WRITE_MS: u32 = 300_000;
const MOST_BYTES: u32 = 256 << 20;

/// The names of the core readers and writers.
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    let all = LIBRARIES.iter().map(|(name, _)| *name);
    all.filter(|name| name.starts_with("adapters."))
}

/// The manifest of a core reader or writer. Its targets have the digest of
/// the source, which is the same on every system.
pub(crate) fn manifest(adapter: &str) -> Option<Json> {
    let (name, functions) = LIBRARIES
        .iter()
        .find(|(name, _)| *name == adapter && name.starts_with("adapters."))?;
    let target = object([
        ("bytes", number(env!("MANDATE_CORE_BYTES"))),
        ("digest", word(env!("MANDATE_CORE_DIGEST"))),
    ]);
    let targets = SYSTEMS.map(|system| (system.to_owned(), target.clone()));
    let operations = functions.iter().filter(|name| **name != "sheet");
    let operations = operations.map(|name| ((*name).to_owned(), operation(name)));
    Some(object([
        ("format", word("mandate/adapter/1.0")),
        ("name", word(*name)),
        ("version", word(VERSION)),
        ("targets", Json::Object(targets.into())),
        ("operations", Json::Object(operations.collect())),
        ("destinations", Json::List(Vec::new())),
        ("secrets", Json::List(Vec::new())),
        ("isolation", word("defined")),
    ]))
}

fn operation(name: &str) -> Json {
    let writes = mandate_lang::library::writes(name);
    let of = |kind: &str| object([("type", word(kind))]);
    let (touches, input, needed) = match name {
        "write_new_csv" => (
            words(["output"]),
            object([
                ("columns", of("array")),
                ("name", of("string")),
                ("output", of("string")),
                ("rows", of("array")),
            ]),
            words(["columns", "name", "output", "rows"]),
        ),
        "write_new_workbook" => (
            words(["output"]),
            object([
                ("name", of("string")),
                ("output", of("string")),
                ("sheets", of("array")),
            ]),
            words(["name", "output", "sheets"]),
        ),
        "read_sheet" => (
            words(["input"]),
            object([("input", of("string")), ("sheet", of("string"))]),
            words(["input"]),
        ),
        "read_efatura" => (
            words(["input"]),
            object([("currency", of("string")), ("input", of("string"))]),
            words(["currency", "input"]),
        ),
        name if name.starts_with("read_") => (
            words(["input"]),
            object([("input", of("string"))]),
            words(["input"]),
        ),
        _ => (words([]), object([("text", of("string"))]), words(["text"])),
    };
    let output = match name {
        name if writes => object([
            ("type", word("object")),
            (
                "properties",
                object([("bytes", of("integer")), ("digest", of("string"))]),
            ),
            ("required", words(["bytes", "digest"])),
            ("title", word(name)),
        ]),
        name if name.starts_with("read_") => of("object"),
        _ => of("boolean"),
    };
    object([
        ("effect", word(if writes { "write" } else { "read_only" })),
        (
            "retry",
            word(if writes { "non_retryable" } else { "read_only" }),
        ),
        ("key", Json::Null),
        ("reconcile", Json::Null),
        ("touches", touches),
        (
            "input_schema",
            object([
                ("type", word("object")),
                ("properties", input),
                ("required", needed),
            ]),
        ),
        ("output_schema", output),
        ("time_ms", number(if writes { WRITE_MS } else { READ_MS })),
        ("output_bytes", number(MOST_BYTES)),
    ])
}

/// Why a read or a write did not happen: its name, and what was found.
pub(crate) struct Refusal {
    pub(crate) fault: String,
    said: String,
}

impl Refusal {
    fn new(fault: &str, said: &str) -> Refusal {
        Refusal {
            fault: fault.to_owned(),
            said: said.to_owned(),
        }
    }

    /// The same, with the file or input it happened in.
    pub(crate) fn within(self, place: &str) -> Refusal {
        let said = if self.said.is_empty() {
            place.to_owned()
        } else {
            format!("{place}: {}", self.said)
        };
        Refusal { said, ..self }
    }

    pub(crate) fn called(self) -> Called {
        Called::Refused {
            fault: self.fault,
            said: self.said,
        }
    }
}

fn fault(fault: &FileFault) -> Refusal {
    Refusal::new(fault.rule(), fault.detail())
}

fn refused(refused: &mandate_host::Refused) -> Refusal {
    Refusal::new(refused.reason, &refused.name)
}

fn invalid() -> Refusal {
    Refusal::new("invalid_parameters", "")
}

/// Says of a file that is another kind than its reader takes what it is.
fn kind(operation: &str, bytes: &[u8], refusal: Refusal) -> Refusal {
    let is_zip = bytes.starts_with(b"PK");
    match operation {
        "read_sheet" if !is_zip && refusal.fault == "file_damaged" => {
            Refusal::new("file_damaged", "it is no Excel workbook (.xlsx)")
        }
        "read_csv" if is_zip => Refusal::new(
            "file_damaged",
            "it is a workbook or an archive, not a CSV file",
        ),
        _ => refusal,
    }
}

fn column(at: usize, one: &Json) -> Option<Column> {
    let kind = match text(one, "kind") {
        "bool" => CellKind::Bool,
        "int" => CellKind::Int,
        "dec" => CellKind::Dec,
        "text" => CellKind::Text,
        "date" => CellKind::Date,
        "month" => CellKind::Month,
        "currency" => CellKind::Currency,
        "money" => {
            let beside = as_text(get(one, "currency_label")).map(str::to_owned);
            match as_text(get(one, "currency")) {
                Some(currency) if beside.is_none() => {
                    CellKind::Money(Currency::parse(currency).ok()?)
                }
                _ => CellKind::AnyMoney(beside),
            }
        }
        "enum" => {
            let values = (0..).zip(list(one, "values"));
            let values = values.map(|(n, label)| Some((format!("v{n}"), as_text(label)?.into())));
            CellKind::Enum("Choice".to_owned(), values.collect::<Option<_>>()?)
        }
        _ => return None,
    };
    let others = |name| {
        let all = list(one, name).iter().map(|label| as_text(label));
        all.map(|label| label.map(str::to_owned))
            .collect::<Option<_>>()
    };
    Some(Column {
        field: format!("c{at}"),
        label: text(one, "label").to_owned(),
        others: Others {
            label: others("other_labels")?,
            currency: others("other_currency_labels")?,
        },
        kind,
        optional: get(one, "optional") == &Json::Bool(true),
    })
}

fn put(cells: &mut BTreeMap<String, Json>, column: &Column, value: &Value) {
    let json = match (value, &column.kind) {
        (Value::Option(None), _) => Json::Null,
        (Value::Option(Some(value)), _) => return put(cells, column, value),
        (Value::Bool(b), _) => Json::Bool(*b),
        (Value::Int(n), _) => number(n),
        (Value::Dec(n), _) => word(n.to_string()),
        (Value::Date(day), _) => word(day.to_string()),
        (Value::Month(month), _) => word(month.to_string()),
        (Value::Currency(currency), _) => word(currency.code()),
        (Value::Text(text), _) => word(text),
        (Value::Money(money), CellKind::AnyMoney(Some(beside))) => {
            cells.insert(beside.clone(), word(money.currency().code()));
            word(money.amount().to_string())
        }
        (Value::Money(money), _) => word(format!("{} {}", money.amount(), money.currency().code())),
        (Value::Enum(one), CellKind::Enum(_, values)) => {
            let known = values.iter().find(|(name, _)| name == one.name());
            known.map_or(Json::Null, |(_, label)| word(label))
        }
        _ => Json::Null,
    };
    cells.insert(column.label.clone(), json);
}

/// The notes of the reader, as the engine takes them.
fn notes(read: &Read) -> Json {
    let texts = |all: &[String]| words(all.iter().map(String::as_str));
    let one = |note: &mandate_files::Note| {
        let mut members = BTreeMap::from([
            ("note".to_owned(), word(note.kind.name())),
            ("count".to_owned(), number(note.count)),
            ("places".to_owned(), texts(&note.places)),
        ]);
        match &note.about {
            About::All => {}
            About::Rows(rows) => {
                let run = |(first, last): &(usize, usize)| {
                    Json::List(vec![number(*first), number(*last)])
                };
                let rows = Json::List(rows.iter().map(run).collect());
                members.insert("rows".to_owned(), rows);
            }
            About::Files(files) => {
                members.insert("files".to_owned(), texts(files));
            }
        }
        Json::Object(members)
    };
    Json::List(read.notes().iter().map(one).collect())
}

fn rejected(read: &Read, language: Language) -> Json {
    let lines = read.lines().iter().filter_map(|line| {
        let reasons = line.row.as_ref().err()?;
        let reasons: Vec<String> = reasons.iter().map(|one| one.text(language)).collect();
        let origin = line.sources.origins().first()?;
        let mut members = BTreeMap::from([
            ("file".to_owned(), word(origin.name())),
            ("raw".to_owned(), word(&line.raw)),
            ("reason".to_owned(), word(reasons.join("; "))),
        ]);
        if let Some(row) = origin.row() {
            members.insert("row".to_owned(), number(row));
        }
        Some(Json::Object(members))
    });
    Json::List(lines.collect())
}

fn table(file: &str, columns: &[Column], read: &Read, language: Language) -> Json {
    let mut rows = Vec::new();
    let mut numbers = Vec::new();
    for line in read.lines() {
        let (Ok(fields), Some(row)) = (
            &line.row,
            line.sources
                .origins()
                .first()
                .and_then(mandate_runtime::Origin::row),
        ) else {
            continue;
        };
        let mut cells = BTreeMap::new();
        for column in columns {
            if let Some(value) = fields.get(&column.field) {
                put(&mut cells, column, value);
            }
        }
        rows.push(Json::Object(cells));
        numbers.push(number(row));
    }
    let mut labels = BTreeSet::new();
    for column in columns {
        labels.insert(column.label.as_str());
        if let CellKind::AnyMoney(Some(beside)) = &column.kind {
            labels.insert(beside);
        }
    }
    let mut members = BTreeMap::from([
        ("file".to_owned(), word(file)),
        ("columns".to_owned(), words(labels)),
        ("rows".to_owned(), Json::List(rows)),
        ("numbers".to_owned(), Json::List(numbers)),
        ("rejected".to_owned(), rejected(read, language)),
        ("notes".to_owned(), notes(read)),
    ]);
    if let Some(sheet) = read.part() {
        members.insert("sheet".to_owned(), word(sheet));
    }
    Json::Object(members)
}

fn invoices(read: &Read, language: Language) -> Json {
    let rows = read.lines().iter().filter_map(|line| {
        let fields = line.row.as_ref().ok()?;
        let file = line.sources.origins().first()?.name();
        let plain = |name: &str| match fields.get(name) {
            Some(Value::Text(text)) => word(text),
            Some(Value::Option(Some(text))) => match &**text {
                Value::Text(text) => word(text),
                _ => Json::Null,
            },
            Some(Value::Date(day)) => word(day.to_string()),
            Some(Value::Enum(one)) => word(one.name()),
            Some(Value::Money(money)) => word(money.amount().to_string()),
            Some(Value::List(texts)) => {
                let texts = texts.iter().filter_map(|text| match text {
                    Value::Text(text) => Some(word(text)),
                    _ => None,
                });
                Json::List(texts.collect())
            }
            _ => Json::Null,
        };
        let names = [
            "invoice_no",
            "kind",
            "issue_date",
            "seller_vkn",
            "seller_name",
            "iban",
            "buyer_vkn",
            "buyer_name",
            "ettn",
            "net",
            "vat",
            "withheld",
            "total",
            "remarks",
        ];
        let mut cells: BTreeMap<String, Json> = names
            .into_iter()
            .map(|name| (name.to_owned(), plain(name)))
            .collect();
        let Some(Value::Money(total)) = fields.get("total") else {
            return None;
        };
        cells.insert("currency".to_owned(), word(total.currency().code()));
        cells.insert("file".to_owned(), word(file));
        Some(Json::Object(cells))
    });
    object([
        ("rows", Json::List(rows.collect())),
        ("rejected", rejected(read, language)),
        ("notes", notes(read)),
    ])
}

fn documents(read: &Read, language: Language) -> Json {
    let texts = read.lines().iter().filter_map(|line| {
        let fields = line.row.as_ref().ok()?;
        match (fields.get("name"), fields.get("text")) {
            (Some(Value::Text(name)), Some(Value::Text(text))) => Some((name.clone(), word(text))),
            _ => None,
        }
    });
    object([
        ("texts", Json::Object(texts.collect())),
        ("rejected", rejected(read, language)),
        ("notes", notes(read)),
    ])
}

/// Carries out a read over the copies that the run took.
pub(crate) fn read(
    operation: &str,
    params: &Json,
    columns: Option<&Json>,
    store: &Store,
    files: &[Frozen],
    language: Language,
) -> Result<Json, Refusal> {
    let input = text(params, "input");
    let limits = Limits::default();
    let bytes = |frozen: &Frozen| store.read(frozen).map_err(|why| refused(&why));
    if matches!(operation, "read_csv" | "read_sheet") {
        let [file] = files else {
            return Err(Refusal::new("file_missing", input));
        };
        let Some(Json::List(all)) = columns else {
            return Err(invalid());
        };
        let columns = all.iter().enumerate().map(|(at, one)| column(at, one));
        let columns: Vec<Column> = columns.collect::<Option<_>>().ok_or_else(invalid)?;
        let bytes = bytes(file)?;
        let read = if operation == "read_csv" {
            read_csv(&bytes, input, &file.name, &columns, &limits)
        } else {
            let sheet = as_text(get(params, "sheet"));
            read_sheet(&bytes, input, &file.name, sheet, &columns, &limits)
        };
        let sheet = text(params, "sheet");
        let place = if sheet.is_empty() {
            format!("input {input}, file {}", file.name)
        } else {
            format!("input {input}, file {}, sheet \"{sheet}\"", file.name)
        };
        let read = read.map_err(|why| kind(operation, &bytes, fault(&why)).within(&place))?;
        return Ok(table(&file.name, &columns, &read, language));
    }
    let all: Vec<Vec<u8>> = files.iter().map(bytes).collect::<Result<_, _>>()?;
    let folder = files.iter().zip(&all).map(|(file, bytes)| FolderFile {
        name: &file.name,
        bytes,
    });
    Ok(match operation {
        "read_efatura" => {
            let currency = Currency::parse(text(params, "currency")).map_err(|_| invalid())?;
            let read = read_efatura(folder, input, currency, &limits);
            let read = read.map_err(|why| fault(&why).within(&format!("input {input}")))?;
            invoices(&read, language)
        }
        "read_text_folder" => {
            let read = read_text_folder(folder, input, &limits);
            let read = read.map_err(|why| fault(&why).within(&format!("input {input}")))?;
            documents(&read, language)
        }
        _ => return Err(Refusal::new("not_allowed", operation)),
    })
}

fn written(kind: &CellKind, cell: &Json) -> Option<Value> {
    Some(match (kind, cell) {
        (_, Json::Null) => Value::Option(None),
        (CellKind::Bool, Json::Bool(b)) => Value::Bool(*b),
        (CellKind::Int, Json::Number(n)) => Value::Int(Int::parse(n).ok()?),
        (CellKind::Dec, Json::Text(n)) => Value::Dec(Dec::parse(n).ok()?),
        (CellKind::Date, Json::Text(day)) => Value::Date(Date::parse(day).ok()?),
        (CellKind::Month, Json::Text(month)) => Value::Month(Month::parse(month).ok()?),
        (CellKind::Money(currency), Json::Text(amount)) => {
            Value::Money(Money::new(Dec::parse(amount).ok()?, *currency).ok()?)
        }
        (CellKind::AnyMoney(_), Json::Text(amount)) => {
            let (amount, code) = amount.split_once(' ')?;
            Value::Money(Money::parse(amount, code).ok()?)
        }
        (CellKind::Text, Json::Text(text)) => Value::Text(text.clone()),
        _ => return None,
    })
}

struct Table {
    name: String,
    columns: Vec<Column>,
    rows: Vec<Value>,
}

impl Table {
    fn of(json: &Json) -> Option<Table> {
        let columns = list(json, "columns").iter().enumerate();
        let columns: Vec<Column> = columns
            .map(|(at, one)| {
                let kind = match (text(one, "type"), as_text(get(one, "currency"))) {
                    ("bool", _) => CellKind::Bool,
                    ("int", _) => CellKind::Int,
                    ("dec", _) => CellKind::Dec,
                    ("date", _) => CellKind::Date,
                    ("month", _) => CellKind::Month,
                    ("money", Some(code)) => CellKind::Money(Currency::parse(code).ok()?),
                    ("money", None) => CellKind::AnyMoney(None),
                    ("text", _) => CellKind::Text,
                    _ => return None,
                };
                Some(Column {
                    field: format!("c{at}"),
                    label: text(one, "name").to_owned(),
                    others: Others::default(),
                    kind,
                    optional: true,
                })
            })
            .collect::<Option<_>>()?;
        let rows = list(json, "rows").iter().map(|row| {
            let cells = columns.iter().enumerate().map(|(at, column)| {
                let cell = match row {
                    Json::List(cells) => cells.get(at)?,
                    row => get(row, &column.label),
                };
                let value = written(&column.kind, cell)?;
                let value = match value {
                    Value::Option(None) => value,
                    value => Value::Option(Some(Box::new(value))),
                };
                Some((column.field.clone(), value))
            });
            let cells: Vec<_> = cells.collect::<Option<_>>()?;
            Some(Value::Record(Record::new(cells).ok()?))
        });
        Some(Table {
            name: text(json, "name").to_owned(),
            rows: rows.collect::<Option<_>>()?,
            columns,
        })
    }
}

/// The bytes of a new file, from the parameters as a writer gets them or as
/// the ledger keeps them, where a row is a list. They are read back and compared
/// with what they hold.
pub(crate) fn file(operation: &str, params: &Json, language: Language) -> Result<Vec<u8>, Refusal> {
    if operation == "write_new_csv" {
        let table = Table::of(params).ok_or_else(invalid)?;
        let bytes = write_csv(&table.columns, &table.rows, language).map_err(|w| fault(&w))?;
        check_csv(&bytes, &table.columns, &table.rows, language).map_err(|w| fault(&w))?;
        return Ok(bytes);
    }
    let tables = list(params, "sheets").iter().map(Table::of);
    let tables: Vec<Table> = tables.collect::<Option<_>>().ok_or_else(invalid)?;
    let sheets: Vec<Sheet<'_>> = tables
        .iter()
        .map(|table| Sheet {
            name: &table.name,
            columns: &table.columns,
            rows: &table.rows,
        })
        .collect();
    let bytes = write_workbook(&sheets, language).map_err(|why| fault(&why))?;
    check_workbook(&bytes, &sheets, language).map_err(|why| fault(&why))?;
    Ok(bytes)
}
