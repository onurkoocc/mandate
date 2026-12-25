use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mandate_card::Sight;
use mandate_lang::check::Shape;
use mandate_runtime::{
    Currency, Date, Dec, Enum, Fault, Int, Json, Money, Month, Origin, Record, Sources, Value,
    text as texts,
};

use super::show::{self, label};
use super::types::{Known, currency_fits, enum_values, is_marked};
use super::walk::{Eval, Halt, Out};

/// How the answer of an adapter becomes rows.
pub(super) struct Reader {
    pub(super) input: String,
    pub(super) part: Option<String>,
    /// The program does not name the sheet, so the answer says its name.
    pub(super) told: bool,
    pub(super) content: Content,
}

pub(super) enum Content {
    /// Rows of a record of the program.
    Table(String),
    Invoices(Currency),
    Texts,
}

const ANSWER: &str = "adapter_answer";

type Cells = BTreeMap<String, Json>;

fn list<'j>(members: &'j Cells, name: &str) -> Result<Option<&'j [Json]>, &'static str> {
    match members.get(name) {
        None => Ok(None),
        Some(Json::List(items)) => Ok(Some(items)),
        Some(_) => Err(ANSWER),
    }
}

fn text<'j>(members: &'j Cells, name: &str) -> Result<&'j str, &'static str> {
    match members.get(name) {
        Some(Json::Text(text)) => Ok(text),
        _ => Err(ANSWER),
    }
}

fn whole(json: &Json) -> Result<Int, &'static str> {
    match json {
        Json::Number(n) => Int::parse(n).ok().filter(|n| n.get() > 0).ok_or(ANSWER),
        _ => Err(ANSWER),
    }
}

/// The rows and the rejected rows of what an adapter answered to a read.
pub(super) fn read(eval: &mut Eval<'_>, reader: &Reader, bytes: &[u8]) -> Result<Value, String> {
    let json = Json::read_outside(bytes).map_err(|fault| match fault {
        Fault::LoneSurrogate | Fault::InvalidUtf8 => "unstorable_result",
        _ => ANSWER,
    })?;
    let Json::Object(answer) = &json else {
        return Err(ANSWER.to_owned());
    };
    let sheet = answer.get("sheet").map(|_| text(answer, "sheet"));
    let sheet = sheet.transpose()?;
    let part = reader.part.as_deref();
    let fits = match (part, sheet) {
        (Some(part), Some(sheet)) => part == sheet,
        (_, sheet) => sheet.is_some() == reader.told,
    };
    if !fits {
        return Err(ANSWER.to_owned());
    }
    let mut sets = Sets {
        reader,
        part: part.or(sheet),
        rows: Vec::new(),
        rejected: Vec::new(),
    };
    let known: &[&str] = match &reader.content {
        Content::Table(name) => {
            sets.table(eval, name, answer)?;
            &[
                "columns", "file", "notes", "numbers", "rejected", "rows", "sheet",
            ]
        }
        Content::Invoices(currency) => {
            sets.invoices(answer, *currency)?;
            &["notes", "rejected", "rows"]
        }
        Content::Texts => {
            sets.texts(answer)?;
            &["notes", "rejected", "texts"]
        }
    };
    if answer.keys().any(|name| !known.contains(&name.as_str())) {
        return Err(ANSWER.to_owned());
    }
    let file = answer.get("file").and_then(|file| match file {
        Json::Text(file) => Some(file.as_str()),
        _ => None,
    });
    for one in list(answer, "rejected")?.unwrap_or_default() {
        let Json::Object(one) = one else {
            return Err(ANSWER.to_owned());
        };
        let row = one.get("row").map(whole).transpose()?;
        let file = match one.get("file") {
            Some(Json::Text(file)) => file,
            Some(_) => return Err(ANSWER.to_owned()),
            None => file.unwrap_or(&reader.input),
        };
        let raw = one.get("raw").map_or(Ok(""), |_| text(one, "raw"))?;
        sets.reject(file, row, text(one, "reason")?.to_owned(), raw.to_owned())?;
    }
    sets.rejected.sort_by(|(a, _), (b, _)| a.cmp(b));
    let rejected = sets.rejected.into_iter().map(|(_, row)| row).collect();
    let mut fields = vec![
        ("rows".to_owned(), Value::List(sets.rows)),
        ("rejected".to_owned(), Value::List(rejected)),
    ];
    if let Some(notes) = list(answer, "notes")?.filter(|notes| !notes.is_empty()) {
        let notes = super::noted::stored(notes).ok_or(ANSWER)?;
        fields.push(("notes".to_owned(), notes));
    }
    let sets = Record::new(fields);
    sets.map(Value::Record).map_err(|f| f.name().to_owned())
}

struct Sets<'r> {
    reader: &'r Reader,
    part: Option<&'r str>,
    rows: Vec<Value>,
    rejected: Vec<((String, Option<Int>), Value)>,
}

impl Sets<'_> {
    fn origin(&self, file: &str, row: Option<Int>) -> Result<Sources, &'static str> {
        Origin::new(&self.reader.input, file, self.part, row)
            .and_then(|origin| Sources::new(vec![origin]))
            .map_err(|_| ANSWER)
    }

    fn keep(&mut self, file: &str, row: Option<Int>, fields: Record) -> Result<(), &'static str> {
        let origin = self.origin(file, row)?;
        let value = Value::Record(fields).with_sources(Some(&origin));
        self.rows.push(value);
        Ok(())
    }

    fn reject(
        &mut self,
        file: &str,
        row: Option<Int>,
        reason: String,
        raw: String,
    ) -> Result<(), &'static str> {
        let origin = self.origin(file, row)?;
        let fields = Record::new([
            ("source".to_owned(), Value::Source(origin.clone())),
            ("reason".to_owned(), Value::Text(reason)),
            ("raw".to_owned(), Value::Text(raw)),
        ]);
        let value = Value::Record(fields.map_err(|_| ANSWER)?).with_sources(Some(&origin));
        self.rejected.push(((file.to_owned(), row), value));
        Ok(())
    }

    fn table(
        &mut self,
        eval: &mut Eval<'_>,
        name: &str,
        answer: &Cells,
    ) -> Result<(), &'static str> {
        let file = text(answer, "file")?;
        let rows = list(answer, "rows")?.ok_or(ANSWER)?;
        let numbers = list(answer, "numbers")?;
        if numbers.is_some_and(|numbers| numbers.len() != rows.len()) {
            return Err(ANSWER);
        }
        let known = eval.known(name).map_err(|_| ANSWER)?;
        let mut headers = Headers::new();
        match list(answer, "columns")? {
            Some(columns) => {
                for column in columns {
                    let Json::Text(column) = column else {
                        return Err(ANSWER);
                    };
                    if headers.insert(texts::level(column), column).is_some() {
                        return Err("repeated_column");
                    }
                }
            }
            None => {
                let cells = rows.iter().filter_map(|row| match row {
                    Json::Object(cells) => Some(cells.keys()),
                    _ => None,
                });
                for column in cells.flatten() {
                    let other = headers.insert(texts::level(column), column);
                    if other.is_some_and(|other| other != column) {
                        return Err("repeated_column");
                    }
                }
            }
        }
        let mut places = Vec::new();
        if !rows.is_empty() || answer.contains_key("columns") {
            for one in known.iter() {
                places.push(Place {
                    cell: named(&headers, one.field.headers())?,
                    currency: match one.field.currency_label {
                        Some(_) => Some(named(&headers, one.field.currency_headers())?),
                        None => None,
                    },
                });
            }
        }
        for (i, row) in rows.iter().enumerate() {
            let Json::Object(cells) = row else {
                return Err(ANSWER);
            };
            let number = match numbers.and_then(|numbers| numbers.get(i)) {
                Some(number) => whole(number)?,
                None => Int::count(i.saturating_add(2)).map_err(|_| ANSWER)?,
            };
            match record(eval, &known, &places, cells) {
                Ok(fields) => self.keep(file, Some(number), fields)?,
                Err(reason) => self.reject(file, Some(number), reason, row.to_canonical())?,
            }
        }
        Ok(())
    }

    fn invoices(&mut self, answer: &Cells, currency: Currency) -> Result<(), &'static str> {
        for row in list(answer, "rows")?.ok_or(ANSWER)? {
            let Json::Object(cells) = row else {
                return Err(ANSWER);
            };
            let file = text(cells, "file")?;
            match invoice(cells, currency) {
                Ok(fields) => self.keep(file, None, fields)?,
                Err(reason) => self.reject(file, None, reason, row.to_canonical())?,
            }
        }
        Ok(())
    }

    fn texts(&mut self, answer: &Cells) -> Result<(), &'static str> {
        let Some(Json::Object(texts)) = answer.get("texts") else {
            return Err(ANSWER);
        };
        for name in texts.keys() {
            let fields = Record::new([
                ("name".to_owned(), Value::Text(name.clone())),
                (
                    "text".to_owned(),
                    Value::Text(text(texts, name)?.to_owned()),
                ),
            ]);
            self.keep(name, None, fields.map_err(|_| ANSWER)?)?;
        }
        Ok(())
    }
}

/// What the columns of a record hold, for whoever reads the file.
pub(super) fn columns(eval: &mut Eval<'_>, name: &str) -> Out<Json> {
    let known = eval.known(name)?;
    let columns = known.iter().map(|one| {
        let (shape, optional) = match &one.shape {
            Shape::Option(inside) => (&**inside, true),
            shape => (shape, false),
        };
        let word = |text: &str| Json::Text(text.to_owned());
        let mut column = BTreeMap::from([
            ("label".to_owned(), word(one.field.header())),
            ("optional".to_owned(), Json::Bool(optional)),
        ]);
        for (name, others) in [
            ("other_labels", &one.field.other_labels),
            ("other_currency_labels", &one.field.other_currency_labels),
        ] {
            if !others.is_empty() {
                let others = others.iter().map(|label| word(label)).collect();
                column.insert(name.to_owned(), Json::List(others));
            }
        }
        let kind = match shape {
            Shape::Bool => "bool",
            Shape::Int => "int",
            Shape::Dec => "dec",
            Shape::Date => "date",
            Shape::Month => "month",
            Shape::Currency => "currency",
            Shape::Money(currency) => {
                if let Some(currency) = currency {
                    column.insert("currency".to_owned(), word(currency.code()));
                }
                if let Some(label) = &one.field.currency_label {
                    column.insert("currency_label".to_owned(), word(label));
                }
                "money"
            }
            Shape::Enum(ty) => {
                let values = enum_values(eval.program, ty);
                let labels = values.iter().map(|(_, label)| word(label)).collect();
                column.insert("values".to_owned(), Json::List(labels));
                "enum"
            }
            _ => "text",
        };
        column.insert("kind".to_owned(), word(kind));
        Json::Object(column)
    });
    Ok(Json::List(columns.collect()))
}

/// The names in an answer, by what is compared of them (IR-40).
type Headers<'h> = BTreeMap<String, &'h str>;

/// The names in an answer under which a field stands.
struct Place<'h> {
    cell: &'h str,
    currency: Option<&'h str>,
}

/// The only one of these names that the answer has (IR-121).
fn named<'h, 'n>(
    headers: &Headers<'h>,
    names: impl Iterator<Item = &'n str>,
) -> Result<&'h str, &'static str> {
    let mut found = names.filter_map(|name| headers.get(&texts::level(name)).copied());
    let one = found.next().ok_or("missing_column")?;
    match found.next() {
        Some(_) => Err("repeated_column"),
        None => Ok(one),
    }
}

/// The record of one row, or why the row is rejected.
fn record<'p>(
    eval: &mut Eval<'p>,
    known: &Rc<Vec<Known<'p>>>,
    places: &[Place<'_>],
    cells: &Cells,
) -> Result<Record, String> {
    let mut fields = Vec::new();
    for (one, place) in known.iter().zip(places) {
        let currency = match place.currency {
            Some(label) => written(cells.get(label))?,
            None => None,
        };
        let value = cell(eval, &one.shape, cells.get(place.cell), currency.as_deref())
            .map_err(|reason| format!("{}: {reason}", one.field.header()))?;
        fields.push((one.field.name.clone(), value));
    }
    let fields = Record::new(fields).map_err(|f| f.name().to_owned())?;
    match eval.unmet(known, &fields) {
        Ok(None) => Ok(fields),
        Ok(Some(field)) => {
            let header = field.header();
            Err(format!("{header}: the condition of the type does not hold"))
        }
        Err(halt) => Err(format!(
            "a condition of the type stopped as {}",
            halt.name()
        )),
    }
}

fn written(cell: Option<&Json>) -> Result<Option<String>, String> {
    Ok(match cell {
        None | Some(Json::Null) => None,
        Some(Json::Bool(b)) => Some(b.to_string()),
        Some(Json::Number(n)) => Some(n.clone()),
        Some(Json::Text(text)) => Some(text.clone()),
        Some(Json::List(_) | Json::Object(_)) => return Err("the cell holds no value".to_owned()),
    })
}

fn cell(
    eval: &Eval<'_>,
    shape: &Shape,
    json: Option<&Json>,
    currency: Option<&str>,
) -> Result<Value, String> {
    let text = written(json)?;
    if let Shape::Option(inside) = shape {
        let empty = text
            .as_ref()
            .is_none_or(|text| **inside != Shape::Text && text.trim().is_empty());
        return Ok(Value::Option(if empty {
            None
        } else {
            Some(Box::new(cell(eval, inside, json, currency)?))
        }));
    }
    let text = text.ok_or("the cell is empty")?;
    if *shape == Shape::Text {
        return Ok(Value::Text(text));
    }
    let text = text.trim();
    if text.is_empty() {
        return Err("the cell is empty".to_owned());
    }
    let is_no = |what: &str| format!("this is no {what}");
    let value = match shape {
        Shape::Bool => match text {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => return Err(is_no("true or false")),
        },
        Shape::Int => Value::Int(Int::from_outside(text).map_err(|_| is_no("whole number"))?),
        Shape::Dec => Value::Dec(Dec::from_outside(text).map_err(|_| is_no("number"))?),
        Shape::Date => Value::Date(Date::parse(text).map_err(|_| is_no("date"))?),
        Shape::Month => Value::Month(Month::parse(text).map_err(|_| is_no("month"))?),
        Shape::Currency => Value::Currency(Currency::parse(text).map_err(|_| is_no("currency"))?),
        Shape::Money(wanted) => Value::Money(amount(text, *wanted, currency)?),
        Shape::Enum(ty) => {
            let values = enum_values(eval.program, ty);
            let (name, _) = values
                .iter()
                .find(|(name, label)| *name == text || *label == text)
                .ok_or_else(|| is_no(ty))?;
            Value::Enum(Enum::new(ty, name).map_err(|_| is_no(ty))?)
        }
        _ => return Err("no cell holds this type".to_owned()),
    };
    Ok(value)
}

fn amount(text: &str, wanted: Option<Currency>, currency: Option<&str>) -> Result<Money, String> {
    let is_no = || "this is no amount".to_owned();
    let (amount, code) = match (text.split_once(' '), currency) {
        (Some((amount, code)), None) => (amount, Some(code.trim())),
        (None, code) => (text, code.map(str::trim)),
        (Some(_), Some(_)) => return Err(is_no()),
    };
    let currency = match (code, wanted) {
        (Some(code), _) => Currency::parse(code).map_err(|_| "this is no currency".to_owned())?,
        (None, Some(wanted)) => wanted,
        (None, None) => return Err("the amount has no currency".to_owned()),
    };
    currency_fits(wanted, currency).map_err(|_| "the amount has another currency".to_owned())?;
    let amount = Dec::from_outside(amount).map_err(|_| is_no())?;
    Money::new(amount, currency)
        .map_err(|_| "the amount has more digits than its currency".to_owned())
}

fn invoice(cells: &Cells, wanted: Currency) -> Result<Record, String> {
    let field = |name: &str| match cells.get(name) {
        Some(Json::Text(text)) => Ok(text.as_str()),
        _ => Err(format!("{name}: missing")),
    };
    let code = field("currency")?;
    let money = |name: &str| {
        amount(field(name)?, Some(wanted), Some(code))
            .map(Value::Money)
            .map_err(|reason| format!("{name}: {reason}"))
    };
    let plain = |name: &str| field(name).map(|text| Value::Text(text.to_owned()));
    let maybe = |name: &str| match cells.get(name) {
        Some(Json::Null) => Ok(Value::Option(None)),
        _ => plain(name).map(|text| Value::Option(Some(Box::new(text)))),
    };
    let kind = field("kind")?;
    if !["sale", "refund"].contains(&kind) {
        return Err("kind: this is neither a sale nor a refund".to_owned());
    }
    let kind = Enum::new("InvoiceKind", kind).map_err(|f| f.name().to_owned())?;
    let date = Date::parse(field("issue_date")?);
    let date = date.map_err(|_| "issue_date: this is no date".to_owned())?;
    let remarks = list(cells, "remarks").ok().flatten();
    let remarks = remarks.ok_or_else(|| "remarks: missing".to_owned())?;
    let remarks = remarks.iter().map(|remark| match remark {
        Json::Text(remark) => Ok(Value::Text(remark.clone())),
        _ => Err("remarks: this is no text".to_owned()),
    });
    let remarks = remarks.collect::<Result<Vec<_>, _>>()?;
    let fields = [
        ("invoice_no", plain("invoice_no")?),
        ("kind", Value::Enum(kind)),
        ("issue_date", Value::Date(date)),
        ("seller_vkn", plain("seller_vkn")?),
        ("seller_name", plain("seller_name")?),
        ("iban", maybe("iban")?),
        ("buyer_vkn", plain("buyer_vkn")?),
        ("buyer_name", plain("buyer_name")?),
        ("ettn", plain("ettn")?),
        ("net", money("net")?),
        ("vat", money("vat")?),
        ("withheld", money("withheld")?),
        ("total", money("total")?),
        ("remarks", Value::List(remarks)),
    ];
    let fields = fields.map(|(name, value)| (name.to_owned(), value));
    Record::new(fields).map_err(|f| f.name().to_owned())
}

/// A table on its way into a file.
pub(super) struct Sheet {
    pub(super) members: BTreeMap<String, Json>,
    pub(super) shown: Sight,
    /// `None` when a row does not tell where it came from.
    pub(super) origins: Option<BTreeSet<Origin>>,
}

fn column_type(shape: &Shape) -> (&'static str, Option<Currency>) {
    match shape {
        Shape::Option(inside) => column_type(inside),
        Shape::Bool => ("bool", None),
        Shape::Int => ("int", None),
        Shape::Dec => ("dec", None),
        Shape::Money(currency) => ("money", *currency),
        Shape::Date => ("date", None),
        Shape::Month => ("month", None),
        _ => ("text", None),
    }
}

pub(super) fn place(origin: &Origin) -> String {
    let mut out = origin.name().to_owned();
    if let Some(part) = origin.part() {
        out.push_str(" / ");
        out.push_str(part);
    }
    if let Some(row) = origin.row() {
        out.push_str(" / ");
        out.push_str(&row.to_string());
    }
    out
}

impl Eval<'_> {
    /// The columns and rows of a file, with the labels of the program.
    pub(super) fn sheet(&mut self, rows: &[Value], row: &Shape) -> Out<Sheet> {
        if rows.iter().any(is_marked) {
            return Err(Fault::NotAccepted.into());
        }
        let row = match (row, rows.first()) {
            (Shape::Any, Some(Value::Record(fields))) => guessed(fields),
            (Shape::Any, Some(Value::Row(first))) => guessed(&first.fields),
            (shape, _) => shape.clone(),
        };
        let mut cells = Vec::new();
        let mut shown = Vec::new();
        let mut origins = Some(BTreeSet::new());
        let columns = self.fields(&Record::default(), &row)?;
        let labels: BTreeSet<&str> = columns.iter().map(|(_, label, _)| label.as_str()).collect();
        if labels.len() != columns.len() {
            return Err(Halt::named("duplicate_label"));
        }
        for value in rows {
            let value = self.typed(value.clone(), &row)?;
            let fields = match &value {
                Value::Record(fields) => fields,
                Value::Row(row) => &row.fields,
                _ => return Err(Fault::TypeError.into()),
            };
            match (origins.as_mut(), value.sources()) {
                (Some(all), Some(sources)) => all.extend(sources.origins().iter().cloned()),
                _ => origins = None,
            }
            let mut members = BTreeMap::new();
            for (name, label, shape) in &columns {
                let value = fields.get(name).ok_or(Fault::TypeError)?;
                members.insert(label.clone(), self.out(value, column_type(shape).1)?);
            }
            cells.push(Json::Object(members));
            shown.push(self.sight(&value, &row)?);
        }
        let columns = columns
            .into_iter()
            .map(|(_, label, shape)| {
                let (ty, currency) = column_type(&shape);
                let mut column = BTreeMap::from([
                    ("name".to_owned(), Json::Text(label)),
                    ("type".to_owned(), Json::Text(ty.to_owned())),
                ]);
                if let Some(currency) = currency {
                    let code = Json::Text(currency.code().to_owned());
                    column.insert("currency".to_owned(), code);
                }
                Json::Object(column)
            })
            .collect();
        Ok(Sheet {
            members: BTreeMap::from([
                ("columns".to_owned(), Json::List(columns)),
                ("rows".to_owned(), Json::List(cells)),
            ]),
            shown: Sight::List(shown),
            origins,
        })
    }

    /// An amount names its currency unless its column does.
    fn out(&self, value: &Value, currency: Option<Currency>) -> Out<Json> {
        Ok(match value {
            Value::Option(None) => Json::Null,
            Value::Option(Some(value)) => self.out(value, currency)?,
            Value::Bool(b) => Json::Bool(*b),
            Value::Int(n) => Json::Number(n.to_string()),
            Value::Enum(e) => Json::Text(label(self.program, e)),
            Value::Source(sources) => {
                let places: Vec<String> = sources.origins().iter().map(place).collect();
                Json::Text(places.join(", "))
            }
            Value::Money(m) if currency.is_some() => Json::Text(m.amount().to_string()),
            other => Json::Text(show::text(self.program, other)?),
        })
    }
}

fn guessed(fields: &Record) -> Shape {
    let fields = fields.iter();
    Shape::Fields(
        fields
            .map(|(name, _)| (name.to_owned(), Shape::Any))
            .collect(),
    )
}
