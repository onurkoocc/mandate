use std::collections::{BTreeMap, BTreeSet};

use crate::json::{write_list, write_object, write_text};
use crate::{Currency, Date, Dec, Fault, Int, Json, Money, Month};

/// A value of the language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `Bool`.
    Bool(bool),
    /// `Int`.
    Int(Int),
    /// `Dec`.
    Dec(Dec),
    /// `Money`.
    Money(Money),
    /// `Currency`.
    Currency(Currency),
    /// `Text`.
    Text(String),
    /// `Date`.
    Date(Date),
    /// `Month`.
    Month(Month),
    /// A value of an enum.
    Enum(Enum),
    /// `Option`.
    Option(Option<Box<Value>>),
    /// `List`, and `Table` when its rows carry their origins.
    List(Vec<Value>),
    /// A record.
    Record(Record),
    /// A record with its origins.
    Row(Row),
    /// `SourceRef`.
    Source(Sources),
    /// Model output that nobody has accepted.
    Inferred(Box<Value>),
    /// A written file.
    Receipt(Receipt),
}

/// The value `name` of the enum `ty`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Enum {
    ty: String,
    name: String,
}

fn is_name(text: &str, first: impl Fn(&char) -> bool) -> bool {
    text.len() <= 64
        && text.chars().next().is_some_and(|c| first(&c))
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_field(text: &str) -> bool {
    is_name(text, char::is_ascii_lowercase)
}

impl Enum {
    /// The value `name` of the enum `ty`.
    ///
    /// # Errors
    ///
    /// `tag_shape` when one of them is no such name.
    pub fn new(ty: &str, name: &str) -> Result<Enum, Fault> {
        if !is_name(ty, char::is_ascii_uppercase) || !is_field(name) {
            return Err(Fault::TagShape);
        }
        Ok(Enum {
            ty: ty.to_owned(),
            name: name.to_owned(),
        })
    }

    /// The enum.
    #[must_use]
    pub fn ty(&self) -> &str {
        &self.ty
    }

    /// The name of the value.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// The fields of a record. Their order is no part of the value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record(BTreeMap<String, Value>);

impl Record {
    /// A record of these fields.
    ///
    /// # Errors
    ///
    /// `field_name` or `duplicate_name`.
    pub fn new(fields: impl IntoIterator<Item = (String, Value)>) -> Result<Record, Fault> {
        let mut out = BTreeMap::new();
        for (name, value) in fields {
            if !is_field(&name) {
                return Err(Fault::FieldName);
            }
            if out.insert(name, value).is_some() {
                return Err(Fault::DuplicateName);
            }
        }
        Ok(Record(out))
    }

    pub(crate) fn of<const N: usize>(fields: [(&str, Value); N]) -> Record {
        Record(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// The field `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// The fields, by name.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }
}

/// Where a row came from (CAN-27).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Origin {
    input: String,
    name: String,
    part: Option<String>,
    row: Option<Int>,
}

impl Origin {
    /// The file `name` of the program's input `input`, with the part of it
    /// and the row, counted from 1.
    ///
    /// # Errors
    ///
    /// `origin`.
    pub fn new(
        input: &str,
        name: &str,
        part: Option<&str>,
        row: Option<Int>,
    ) -> Result<Origin, Fault> {
        if !is_field(input) || name.is_empty() || row.is_some_and(|row| row <= Int::ZERO) {
            return Err(Fault::Origin);
        }
        Ok(Origin {
            input: input.to_owned(),
            name: name.to_owned(),
            part: part.map(str::to_owned),
            row,
        })
    }

    /// The program's input.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The file's name inside the input.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The sheet or other part of the file.
    #[must_use]
    pub fn part(&self) -> Option<&str> {
        self.part.as_deref()
    }

    /// The row, counted from 1.
    #[must_use]
    pub fn row(&self) -> Option<Int> {
        self.row
    }

    fn from_json(json: &Json) -> Result<Origin, Fault> {
        let Json::Object(members) = json else {
            return Err(Fault::Origin);
        };
        if members
            .keys()
            .any(|k| !["input", "name", "part", "row"].contains(&k.as_str()))
        {
            return Err(Fault::Origin);
        }
        let text = |name: &str| match members.get(name) {
            Some(Json::Text(text)) => Ok(Some(text.as_str())),
            None => Ok(None),
            Some(_) => Err(Fault::Origin),
        };
        let row = match members.get("row") {
            Some(Json::Number(n)) => Some(Int::parse(n).map_err(|_| Fault::Origin)?),
            None => None,
            Some(_) => return Err(Fault::Origin),
        };
        Origin::new(
            text("input")?.ok_or(Fault::Origin)?,
            text("name")?.ok_or(Fault::Origin)?,
            text("part")?,
            row,
        )
    }

    fn write(&self, out: &mut String) {
        let mut members = vec![
            ("input", Value::Text(self.input.clone())),
            ("name", Value::Text(self.name.clone())),
        ];
        members.extend(self.part.clone().map(|part| ("part", Value::Text(part))));
        members.extend(self.row.map(|row| ("row", Value::Int(row))));
        let members = members.iter().map(|(name, value)| (*name, value));
        write_object(out, members, |out, value| value.write(out));
    }
}

/// The origins of a row, at least one, each once, in order of first use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sources(Vec<Origin>);

impl Sources {
    /// These origins.
    ///
    /// # Errors
    ///
    /// `origin` when there is none, or one twice.
    pub fn new(origins: Vec<Origin>) -> Result<Sources, Fault> {
        let distinct: BTreeSet<&Origin> = origins.iter().collect();
        if origins.is_empty() || distinct.len() != origins.len() {
            return Err(Fault::Origin);
        }
        Ok(Sources(origins))
    }

    /// The origins of all of `parts`, each once; `None` when there is none.
    #[must_use]
    pub fn union<'a>(parts: impl IntoIterator<Item = &'a Sources>) -> Option<Sources> {
        let mut seen = BTreeSet::new();
        let origins: Vec<Origin> = parts
            .into_iter()
            .flat_map(|sources| &sources.0)
            .filter(|origin| seen.insert(*origin))
            .cloned()
            .collect();
        (!origins.is_empty()).then_some(Sources(origins))
    }

    /// The origins.
    #[must_use]
    pub fn origins(&self) -> &[Origin] {
        &self.0
    }

    fn from_json(json: &Json) -> Result<Sources, Fault> {
        let Json::List(items) = json else {
            return Err(Fault::Origin);
        };
        Sources::new(
            items
                .iter()
                .map(Origin::from_json)
                .collect::<Result<_, _>>()?,
        )
    }
}

/// A record with its origins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The fields.
    pub fields: Record,
    /// The origins.
    pub sources: Sources,
}

/// A file the run has written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    bytes: Int,
    digest: String,
    file: String,
    output: String,
}

impl Receipt {
    /// The file `file` of the program's output `output`.
    ///
    /// # Errors
    ///
    /// `tag_shape` or `digest`.
    pub fn new(bytes: Int, digest: &str, file: &str, output: &str) -> Result<Receipt, Fault> {
        if bytes < Int::ZERO || file.is_empty() || !is_field(output) {
            return Err(Fault::TagShape);
        }
        let hex = digest.strip_prefix("sha256:").ok_or(Fault::Digest)?;
        let good = hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !good {
            return Err(Fault::Digest);
        }
        Ok(Receipt {
            bytes,
            digest: digest.to_owned(),
            file: file.to_owned(),
            output: output.to_owned(),
        })
    }

    /// The size of the file.
    #[must_use]
    pub fn bytes(&self) -> Int {
        self.bytes
    }

    /// The digest of the file.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The name of the file.
    #[must_use]
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The program's output.
    #[must_use]
    pub fn output(&self) -> &str {
        &self.output
    }

    fn from_json(json: &Json) -> Result<Receipt, Fault> {
        let Json::Object(members) = json else {
            return Err(Fault::TagShape);
        };
        let text = |name: &str| members.get(name).ok_or(Fault::TagShape).and_then(tag_text);
        let Some(Json::Number(bytes)) = members.get("bytes") else {
            return Err(Fault::TagShape);
        };
        if members.len() != 4 {
            return Err(Fault::TagShape);
        }
        Receipt::new(
            Int::parse(bytes)?,
            text("digest")?,
            text("file")?,
            text("output")?,
        )
    }

    fn write(&self, out: &mut String) {
        let members = [
            ("bytes", Value::Int(self.bytes)),
            ("digest", Value::Text(self.digest.clone())),
            ("file", Value::Text(self.file.clone())),
            ("output", Value::Text(self.output.clone())),
        ];
        let members = members.iter().map(|(name, value)| (*name, value));
        write_object(out, members, |out, value| value.write(out));
    }
}

const TAGS: [&str; 11] = [
    "$currency",
    "$date",
    "$dec",
    "$enum",
    "$inferred",
    "$money",
    "$month",
    "$receipt",
    "$row",
    "$some",
    "$source",
];

fn tag_text(json: &Json) -> Result<&str, Fault> {
    match json {
        Json::Text(text) => Ok(text),
        _ => Err(Fault::TagShape),
    }
}

impl Value {
    /// Reads a value of a document (CAN-20 to CAN-28).
    ///
    /// # Errors
    ///
    /// The fault the rule names.
    pub fn from_json(json: &Json) -> Result<Value, Fault> {
        Ok(match json {
            Json::Null => Value::Option(None),
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => Value::Int(Int::parse(n)?),
            Json::Text(text) => Value::Text(text.clone()),
            Json::List(items) => Value::List(
                items
                    .iter()
                    .map(Value::from_json)
                    .collect::<Result<_, _>>()?,
            ),
            Json::Object(members) if members.keys().any(|name| name.starts_with('$')) => {
                Value::tagged(members)?
            }
            Json::Object(members) => Value::Record(Record::from_json(members)?),
        })
    }

    fn tagged(members: &BTreeMap<String, Json>) -> Result<Value, Fault> {
        let names: Vec<&str> = members.keys().map(String::as_str).collect();
        if names
            .iter()
            .any(|name| name.starts_with('$') && !TAGS.contains(name))
        {
            return Err(Fault::UnknownTag);
        }
        let values: Vec<&Json> = members.values().collect();
        Ok(match (names.as_slice(), values.as_slice()) {
            (["$dec"], [n]) => Value::Dec(Dec::parse(tag_text(n)?)?),
            (["$currency", "$money"], [currency, amount]) => {
                Value::Money(Money::parse(tag_text(amount)?, tag_text(currency)?)?)
            }
            (["$currency"], [code]) => Value::Currency(Currency::parse(tag_text(code)?)?),
            (["$date"], [date]) => Value::Date(Date::parse(tag_text(date)?)?),
            (["$month"], [month]) => Value::Month(Month::parse(tag_text(month)?)?),
            (["$enum"], [value]) => {
                let (ty, name) = tag_text(value)?.split_once('.').ok_or(Fault::TagShape)?;
                Value::Enum(Enum::new(ty, name)?)
            }
            (["$some"], [value]) => Value::Option(Some(Box::new(Value::from_json(value)?))),
            (["$row", "$source"], [row, sources]) => {
                let Value::Record(fields) = Value::from_json(row)? else {
                    return Err(Fault::TagShape);
                };
                Value::Row(Row {
                    fields,
                    sources: Sources::from_json(sources)?,
                })
            }
            (["$source"], [sources]) => Value::Source(Sources::from_json(sources)?),
            (["$inferred"], [value]) => match Value::from_json(value)? {
                Value::Inferred(_) => return Err(Fault::TagShape),
                value => Value::Inferred(Box::new(value)),
            },
            (["$receipt"], [receipt]) => Value::Receipt(Receipt::from_json(receipt)?),
            _ => return Err(Fault::TagShape),
        })
    }

    /// The canonical text of the value.
    #[must_use]
    pub fn to_canonical(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    pub(crate) fn write(&self, out: &mut String) {
        match self {
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(n) => out.push_str(&n.to_string()),
            Value::Dec(n) => write_tag(out, "$dec", &n.to_string()),
            Value::Money(m) => {
                let members = [
                    ("$currency", Value::Text(m.currency().to_string())),
                    ("$money", Value::Text(m.amount().to_string())),
                ];
                let members = members.iter().map(|(name, value)| (*name, value));
                write_object(out, members, |out, value| value.write(out));
            }
            Value::Currency(c) => write_tag(out, "$currency", c.code()),
            Value::Text(text) => write_text(out, text),
            Value::Date(d) => write_tag(out, "$date", &d.to_string()),
            Value::Month(m) => write_tag(out, "$month", &m.to_string()),
            Value::Enum(e) => write_tag(out, "$enum", &format!("{}.{}", e.ty, e.name)),
            Value::Option(None) => out.push_str("null"),
            Value::Option(Some(value)) => write_around(out, "$some", |out| value.write(out)),
            Value::List(items) => write_list(out, items, |out, item| item.write(out)),
            Value::Record(record) => record.write(out),
            Value::Row(row) => {
                out.push_str("{\"$row\":");
                row.fields.write(out);
                out.push_str(",\"$source\":");
                write_list(out, &row.sources.0, |out, origin| origin.write(out));
                out.push('}');
            }
            Value::Source(sources) => write_around(out, "$source", |out| {
                write_list(out, &sources.0, |out, origin| origin.write(out));
            }),
            Value::Inferred(value) => write_around(out, "$inferred", |out| value.write(out)),
            Value::Receipt(receipt) => write_around(out, "$receipt", |out| receipt.write(out)),
        }
    }

    /// The field `name` of a record. `source` is the row's own origin when
    /// the record has no field of that name (IR-32).
    ///
    /// # Errors
    ///
    /// `unknown_record_field`, `not_accepted`, or `type_error` for what is no
    /// record.
    pub fn field(&self, name: &str) -> Result<Value, Fault> {
        let found = match self {
            Value::Record(record) => record.get(name).cloned(),
            Value::Row(row) => row
                .fields
                .get(name)
                .cloned()
                .or_else(|| (name == "source").then(|| Value::Source(row.sources.clone()))),
            Value::Inferred(_) => return Err(Fault::NotAccepted),
            _ => return Err(Fault::TypeError),
        };
        found.ok_or(Fault::UnknownRecordField)
    }

    /// The origins the value itself carries, also as model output.
    #[must_use]
    pub fn sources(&self) -> Option<&Sources> {
        match self {
            Value::Row(row) => Some(&row.sources),
            Value::Inferred(value) => value.sources(),
            _ => None,
        }
    }

    /// The value with `sources` before the origins it has. Only a record can
    /// carry them, also one that is model output.
    #[must_use]
    pub fn with_sources(self, sources: Option<&Sources>) -> Value {
        let (fields, own) = match self {
            Value::Record(fields) => (fields, None),
            Value::Row(row) => (row.fields, Some(row.sources)),
            Value::Inferred(value) => {
                return Value::Inferred(Box::new(value.with_sources(sources)));
            }
            other => return other,
        };
        match Sources::union(sources.into_iter().chain(&own)) {
            Some(sources) => Value::Row(Row { fields, sources }),
            None => Value::Record(fields),
        }
    }

    pub(crate) fn plain(&self) -> Result<Value, Fault> {
        Ok(match self {
            Value::Int(n) => Value::Dec((*n).into()),
            Value::Option(Some(value)) => Value::Option(Some(Box::new(value.plain()?))),
            Value::List(items) => {
                Value::List(items.iter().map(Value::plain).collect::<Result<_, _>>()?)
            }
            Value::Record(fields) | Value::Row(Row { fields, .. }) => Value::Record(Record(
                fields
                    .0
                    .iter()
                    .map(|(name, value)| Ok((name.clone(), value.plain()?)))
                    .collect::<Result<_, Fault>>()?,
            )),
            Value::Inferred(_) => return Err(Fault::NotAccepted),
            other => other.clone(),
        })
    }

    pub(crate) fn holds_option(&self) -> bool {
        match self {
            Value::Option(_) => true,
            Value::List(items) => items.iter().any(Value::holds_option),
            Value::Record(fields) | Value::Row(Row { fields, .. }) => {
                fields.0.values().any(Value::holds_option)
            }
            _ => false,
        }
    }
}

impl Record {
    fn from_json(members: &BTreeMap<String, Json>) -> Result<Record, Fault> {
        if !members.keys().all(|name| is_field(name)) {
            return Err(Fault::FieldName);
        }
        members
            .iter()
            .map(|(name, value)| Ok((name.clone(), Value::from_json(value)?)))
            .collect::<Result<_, _>>()
            .map(Record)
    }

    fn write(&self, out: &mut String) {
        write_object(out, self.iter(), |out, value| value.write(out));
    }
}

fn write_around(out: &mut String, tag: &str, inner: impl FnOnce(&mut String)) {
    out.push('{');
    write_text(out, tag);
    out.push(':');
    inner(out);
    out.push('}');
}

fn write_tag(out: &mut String, tag: &str, text: &str) {
    write_around(out, tag, |out| write_text(out, text));
}
