use mandate_runtime::{Currency, Date, Dec, Money, Month, Sources, Value};

use crate::{CellKind, Column, FileFault, Language, Others};

/// One sheet to be written.
#[derive(Clone, Copy, Debug)]
pub struct Sheet<'a> {
    /// Its name.
    pub name: &'a str,
    /// The columns, in order.
    pub columns: &'a [Column],
    /// The rows: records that have every column's field.
    pub rows: &'a [Value],
}

/// What a written sheet holds, after it was read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The name of the sheet.
    pub name: String,
    /// How many rows it has, without the row of the column names.
    pub rows: usize,
    /// The sum of each column of amounts, by currency.
    pub sums: Vec<(String, Money)>,
}

/// The columns of a table of `Rejected`.
#[must_use]
pub fn columns_of_rejected(language: Language) -> Vec<Column> {
    let labels = match language {
        Language::Tr => ["Kaynak", "Neden", "Ham"],
        Language::En => ["Source", "Reason", "Raw"],
    };
    ["source", "reason", "raw"]
        .into_iter()
        .zip(labels)
        .map(|(field, label)| Column {
            field: field.to_owned(),
            label: label.to_owned(),
            others: Others::default(),
            kind: if field == "source" {
                CellKind::Source
            } else {
                CellKind::Text
            },
            optional: false,
        })
        .collect()
}

/// A cell to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Empty,
    Text(String),
    Number(Dec),
    Money(Money),
    /// An amount whose currency stands in no column.
    Marked(Money),
    Date(Date),
    Month(Month),
}

impl Out {
    /// The cell as a person writes it.
    pub(crate) fn in_words(&self) -> String {
        match self {
            Out::Empty => String::new(),
            Out::Text(text) => text.clone(),
            Out::Number(number) => number.to_string().replace('.', ","),
            Out::Money(money) => amount(*money),
            Out::Marked(money) => format!("{} {}", amount(*money), money.currency()),
            Out::Date(date) => {
                let month = date.month();
                format!("{:02}.{:02}.{:04}", date.day(), month.month(), month.year())
            }
            Out::Month(month) => month.to_string(),
        }
    }
}

fn amount(money: Money) -> String {
    let text = money.amount().to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let digits = usize::try_from(money.currency().digits()).unwrap_or(0);
    if digits == 0 {
        return whole.to_owned();
    }
    format!("{whole},{fraction:0<digits$}")
}

fn place(sources: &Sources) -> String {
    let places: Vec<String> = sources
        .origins()
        .iter()
        .map(|origin| {
            let row = origin.row().map(|row| row.to_string());
            [Some(origin.name()), origin.part(), row.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" › ")
        })
        .collect();
    places.join("; ")
}

fn cells(value: &Value, column: &Column, language: Language) -> Option<Vec<Out>> {
    let cell = match (value, &column.kind) {
        (Value::Bool(yes), CellKind::Bool) => Out::Text(
            match (language, yes) {
                (Language::Tr, true) => "Evet",
                (Language::Tr, false) => "Hayır",
                (Language::En, true) => "Yes",
                (Language::En, false) => "No",
            }
            .to_owned(),
        ),
        (Value::Int(n), CellKind::Int) => Out::Number((*n).into()),
        (Value::Int(n), CellKind::Dec) => Out::Number((*n).into()),
        (Value::Dec(n), CellKind::Dec) => Out::Number(*n),
        (Value::Text(text), CellKind::Text) => Out::Text(text.clone()),
        (Value::Date(date), CellKind::Date) => Out::Date(*date),
        (Value::Month(month), CellKind::Month) => Out::Month(*month),
        (Value::Currency(currency), CellKind::Currency) => Out::Text(currency.code().to_owned()),
        (Value::Money(money), CellKind::Money(currency)) if money.currency() == *currency => {
            Out::Money(*money)
        }
        (Value::Money(money), CellKind::AnyMoney(None)) => Out::Marked(*money),
        (Value::Money(money), CellKind::AnyMoney(Some(_))) => {
            let code = money.currency().code().to_owned();
            return Some(vec![Out::Money(*money), Out::Text(code)]);
        }
        (Value::Enum(value), CellKind::Enum(name, values)) if value.ty() == name => {
            let label = values.iter().find(|(name, _)| name == value.name());
            Out::Text(label?.1.clone())
        }
        (Value::Source(sources), CellKind::Source) => Out::Text(place(sources)),
        _ => return None,
    };
    Some(vec![cell])
}

fn width(column: &Column) -> usize {
    match column.kind {
        CellKind::AnyMoney(Some(_)) => 2,
        _ => 1,
    }
}

/// The row of the column names and then every row.
pub(crate) fn expected(sheet: &Sheet<'_>, language: Language) -> Result<Vec<Vec<Out>>, FileFault> {
    let names = crate::columns::first_names(sheet.columns);
    if sheet.columns.is_empty() || names.iter().any(String::is_empty) {
        return Err(FileFault::new("column_name", "a column has no name"));
    }
    for (at, name) in names.iter().enumerate() {
        if names.iter().skip(at.saturating_add(1)).any(|n| n == name) {
            return Err(FileFault::new("column_twice", name.clone()));
        }
    }
    let mut out = vec![names.into_iter().map(Out::Text).collect::<Vec<_>>()];
    for (number, row) in (1_usize..).zip(sheet.rows) {
        let mut line = Vec::new();
        for column in sheet.columns {
            let value = row.field(&column.field).map_err(|fault| {
                FileFault::new(
                    fault.name(),
                    format!("row {number}, column \"{}\"", column.label),
                )
            })?;
            let written = match &value {
                Value::Option(None) if column.optional => Some(vec![Out::Empty; width(column)]),
                Value::Option(Some(value)) if column.optional => cells(value, column, language),
                value => cells(value, column, language),
            };
            line.extend(written.ok_or_else(|| {
                let rule = match value {
                    Value::Inferred(_) => "not_accepted",
                    _ => "type_error",
                };
                FileFault::new(rule, format!("row {number}, column \"{}\"", column.label))
            })?);
        }
        out.push(line);
    }
    Ok(out)
}

/// The number of rows and the sums of a sheet that was compared cell by cell.
pub(crate) fn sums(sheet: &Sheet<'_>) -> Result<Written, FileFault> {
    let mut sums: Vec<(String, Money)> = Vec::new();
    for column in sheet.columns {
        for row in sheet.rows {
            let money = match row.field(&column.field) {
                Ok(Value::Money(money)) => money,
                Ok(Value::Option(Some(value))) => match *value {
                    Value::Money(money) => money,
                    _ => continue,
                },
                _ => continue,
            };
            add(&mut sums, &column.label, money)?;
        }
    }
    Ok(Written {
        name: sheet.name.to_owned(),
        rows: sheet.rows.len(),
        sums,
    })
}

fn add(sums: &mut Vec<(String, Money)>, label: &str, money: Money) -> Result<(), FileFault> {
    let currency: Currency = money.currency();
    let sum = sums
        .iter_mut()
        .find(|(name, sum)| name == label && sum.currency() == currency);
    match sum {
        Some((_, sum)) => {
            *sum = sum
                .plus(money)
                .map_err(|fault| FileFault::new(fault.name(), label))?;
        }
        None => sums.push((label.to_owned(), money)),
    }
    Ok(())
}
