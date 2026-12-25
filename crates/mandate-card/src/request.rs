use std::collections::BTreeMap;

use mandate_runtime::{Dec, Int, Json, Record, Sources, Value};

/// What a person is asked. It is stored as the request of the question, as a
/// value of the language, and the card is made from what is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// A question of the program.
    Ask {
        /// The question, already written out.
        question: String,
        /// The row that it is about.
        shown: Vec<Shown>,
        /// What an answer may be.
        answer: AnswerForm,
    },
    /// Whether a criterion holds.
    Criterion {
        /// The label of the criterion.
        label: String,
        /// The values of the contract.
        shown: Vec<Shown>,
    },
    /// Whether a file may be written.
    Write {
        /// The label of the output.
        output: String,
        /// The name of the file.
        file: String,
        /// Everything that is written.
        shown: Vec<Shown>,
        /// Whether it cannot be taken back.
        irreversible: bool,
    },
    /// Whether these rows, which no person decided, are right.
    Sample {
        /// The rows.
        rows: Vec<Sight>,
        /// How many there are in all.
        of: i64,
    },
    /// Whether the limits may be raised.
    Budget {
        /// The limit that the next step does not fit into.
        dimension: String,
        /// The limits in force, as the journal has them.
        limits: Json,
        /// What is used.
        used: Json,
    },
    /// What became of a write without an answer.
    Reconcile {
        /// The label of the output.
        output: String,
        /// The name of the file.
        file: String,
        /// Everything that was to be written.
        shown: Vec<Shown>,
    },
    /// Whether the run may go on with another model.
    Retest {
        /// The model that was approved.
        approved: String,
        /// The one that answers now.
        found: String,
    },
}

/// A value under its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The label.
    pub label: String,
    /// The value.
    pub value: Sight,
}

/// A value as a card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sight {
    /// A `Text`, `Int`, `Dec`, `Money`, `Currency`, `Date`, `Month`,
    /// `Bool`, `SourceRef` or `Receipt`. An enum value is a `Text`, its label.
    Plain(Value),
    /// `None`.
    Nothing,
    /// Several values or rows.
    List(Vec<Sight>),
    /// The fields of a record, in the order of the program.
    Fields(Vec<Shown>),
    /// The fields of a row, with where it came from.
    Row(Vec<Shown>, Sources),
    /// Model output that nobody has accepted.
    Unaccepted(Box<Sight>),
}

/// What an answer may be (IR-93).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerForm {
    /// Yes or no.
    Bool,
    /// A whole number.
    Int,
    /// A text.
    Text,
    /// A day.
    Date,
    /// An amount in this currency.
    Money(String),
    /// A value of an enum of the program.
    Enum {
        /// The enum.
        ty: String,
        /// Its values, in the order of the program.
        choices: Vec<Choice>,
    },
}

/// A value of an enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The name.
    pub name: String,
    /// The label, or the name when it has none.
    pub label: String,
}

impl AnswerForm {
    /// Whether a value is such an answer.
    #[must_use]
    pub fn takes(&self, answer: &Value) -> bool {
        match (self, answer) {
            (AnswerForm::Bool, Value::Bool(_))
            | (AnswerForm::Int, Value::Int(_))
            | (AnswerForm::Text, Value::Text(_))
            | (AnswerForm::Date, Value::Date(_)) => true,
            (AnswerForm::Money(currency), Value::Money(money)) => {
                money.currency().code() == currency
            }
            (AnswerForm::Enum { ty, choices }, Value::Enum(value)) => {
                value.ty() == ty && choices.iter().any(|one| one.name == value.name())
            }
            _ => false,
        }
    }

    fn write(&self) -> Value {
        let name = |name: &str| ("is", text(name));
        match self {
            AnswerForm::Bool => record([name("bool")]),
            AnswerForm::Int => record([name("int")]),
            AnswerForm::Text => record([name("text")]),
            AnswerForm::Date => record([name("date")]),
            AnswerForm::Money(currency) => record([name("money"), ("currency", text(currency))]),
            AnswerForm::Enum { ty, choices } => {
                let choices = choices.iter();
                let choices = choices
                    .map(|one| record([("name", text(&one.name)), ("label", text(&one.label))]));
                record([
                    name("enum"),
                    ("ty", text(ty)),
                    ("choices", Value::List(choices.collect())),
                ])
            }
        }
    }

    fn read(value: &Value) -> Option<AnswerForm> {
        Some(match text_of(value, "is")?.as_str() {
            "bool" => AnswerForm::Bool,
            "int" => AnswerForm::Int,
            "text" => AnswerForm::Text,
            "date" => AnswerForm::Date,
            "money" => AnswerForm::Money(text_of(value, "currency")?),
            "enum" => AnswerForm::Enum {
                ty: text_of(value, "ty")?,
                choices: list_of(value, "choices")?
                    .iter()
                    .map(|one| {
                        Some(Choice {
                            name: text_of(one, "name")?,
                            label: text_of(one, "label")?,
                        })
                    })
                    .collect::<Option<_>>()?,
            },
            _ => return None,
        })
    }
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

fn record<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let fields = fields.map(|(name, value)| (name.to_owned(), value));
    Value::Record(Record::new(fields).unwrap_or_default())
}

fn get<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    match value {
        Value::Record(record) => record.get(name),
        _ => None,
    }
}

fn text_of(value: &Value, name: &str) -> Option<String> {
    match get(value, name)? {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn list_of<'v>(value: &'v Value, name: &str) -> Option<&'v [Value]> {
    match get(value, name)? {
        Value::List(items) => Some(items),
        _ => None,
    }
}

fn shown(all: &[Shown]) -> Value {
    let one = |one: &Shown| record([("label", text(&one.label)), ("value", one.value.write())]);
    Value::List(all.iter().map(one).collect())
}

fn read_shown(value: &Value, name: &str) -> Option<Vec<Shown>> {
    let one = |one: &Value| {
        Some(Shown {
            label: text_of(one, "label")?,
            value: Sight::read(get(one, "value")?),
        })
    };
    list_of(value, name)?.iter().map(one).collect()
}

impl Sight {
    fn write(&self) -> Value {
        match self {
            Sight::Plain(value) => value.clone(),
            Sight::Nothing => Value::Option(None),
            Sight::List(items) => Value::List(items.iter().map(Sight::write).collect()),
            Sight::Fields(fields) => record([("fields", shown(fields))]),
            Sight::Row(fields, from) => record([
                ("fields", shown(fields)),
                ("from", Value::Source(from.clone())),
            ]),
            Sight::Unaccepted(value) => Value::Inferred(Box::new(value.accepted().write())),
        }
    }

    /// Without a mark inside a mark, which no value has (CAN-28).
    fn accepted(&self) -> Sight {
        let all = |all: &[Shown]| {
            let one = |one: &Shown| Shown {
                label: one.label.clone(),
                value: one.value.accepted(),
            };
            all.iter().map(one).collect()
        };
        match self {
            Sight::Unaccepted(value) => value.accepted(),
            Sight::List(items) => Sight::List(items.iter().map(Sight::accepted).collect()),
            Sight::Fields(fields) => Sight::Fields(all(fields)),
            Sight::Row(fields, from) => Sight::Row(all(fields), from.clone()),
            plain => plain.clone(),
        }
    }

    fn read(value: &Value) -> Sight {
        match value {
            Value::Option(None) => Sight::Nothing,
            Value::List(items) => Sight::List(items.iter().map(Sight::read).collect()),
            Value::Inferred(value) => Sight::Unaccepted(Box::new(Sight::read(value))),
            value => match (read_shown(value, "fields"), get(value, "from")) {
                (Some(fields), Some(Value::Source(from))) => Sight::Row(fields, from.clone()),
                (Some(fields), _) => Sight::Fields(fields),
                (None, _) => Sight::Plain(value.clone()),
            },
        }
    }
}

/// Limits as values of the language, whose field names are no currencies.
fn amounts(json: &Json) -> Option<Value> {
    let Json::Object(members) = json else {
        return None;
    };
    let mut out = Vec::new();
    for (name, amount) in members {
        match amount {
            Json::Number(n) => {
                let amount = Value::Int(Int::parse(n).ok()?);
                out.push(record([("name", text(name)), ("amount", amount)]));
            }
            Json::Object(spend) => {
                for (currency, amount) in spend {
                    let Json::Text(amount) = amount else {
                        return None;
                    };
                    out.push(record([
                        ("name", text(name)),
                        ("currency", text(currency)),
                        ("amount", Value::Dec(Dec::parse(amount).ok()?)),
                    ]));
                }
            }
            _ => return None,
        }
    }
    Some(Value::List(out))
}

fn read_amounts(value: &Value, name: &str) -> Option<Json> {
    let mut members: BTreeMap<String, Json> = BTreeMap::new();
    for one in list_of(value, name)? {
        let name = text_of(one, "name")?;
        match (get(one, "amount")?, text_of(one, "currency")) {
            (Value::Int(n), None) => {
                members.insert(name, Json::Number(n.to_string()));
            }
            (Value::Dec(n), Some(currency)) => {
                let spend = members.entry(name).or_insert(Json::Object(BTreeMap::new()));
                let Json::Object(spend) = spend else {
                    return None;
                };
                spend.insert(currency, Json::Text(n.to_string()));
            }
            _ => return None,
        }
    }
    Some(Json::Object(members))
}

impl Request {
    /// The value that is stored.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let nothing = Value::Option(None);
        let value = match self {
            Request::Ask {
                question,
                shown: row,
                answer,
            } => record([
                ("ask", text("question")),
                ("question", text(question)),
                ("shown", shown(row)),
                ("answer", answer.write()),
            ]),
            Request::Criterion {
                label,
                shown: values,
            } => record([
                ("ask", text("criterion")),
                ("label", text(label)),
                ("shown", shown(values)),
            ]),
            Request::Write {
                output,
                file,
                shown: content,
                irreversible,
            } => record([
                ("ask", text("write")),
                ("output", text(output)),
                ("file", text(file)),
                ("shown", shown(content)),
                ("irreversible", Value::Bool(*irreversible)),
            ]),
            Request::Sample { rows, of } => record([
                ("ask", text("sample")),
                ("rows", Value::List(rows.iter().map(Sight::write).collect())),
                ("of", Int::new(*of).map_or(nothing, Value::Int)),
            ]),
            Request::Budget {
                dimension,
                limits,
                used,
            } => record([
                ("ask", text("budget")),
                ("dimension", text(dimension)),
                ("limits", amounts(limits).unwrap_or_else(|| nothing.clone())),
                ("used", amounts(used).unwrap_or(nothing)),
            ]),
            Request::Reconcile {
                output,
                file,
                shown: content,
            } => record([
                ("ask", text("reconcile")),
                ("output", text(output)),
                ("file", text(file)),
                ("shown", shown(content)),
            ]),
            Request::Retest { approved, found } => record([
                ("ask", text("retest")),
                ("approved", text(approved)),
                ("found", text(found)),
            ]),
        };
        Json::read(value.to_canonical().as_bytes()).unwrap_or(Json::Null)
    }

    /// Reads what [`Request::to_json`] wrote; `None` for anything else.
    #[must_use]
    pub fn read(json: &Json) -> Option<Request> {
        let value = &Value::from_json(json).ok()?;
        Some(match text_of(value, "ask")?.as_str() {
            "question" => Request::Ask {
                question: text_of(value, "question")?,
                shown: read_shown(value, "shown")?,
                answer: AnswerForm::read(get(value, "answer")?)?,
            },
            "criterion" => Request::Criterion {
                label: text_of(value, "label")?,
                shown: read_shown(value, "shown")?,
            },
            "write" => Request::Write {
                output: text_of(value, "output")?,
                file: text_of(value, "file")?,
                shown: read_shown(value, "shown")?,
                irreversible: get(value, "irreversible")? == &Value::Bool(true),
            },
            "sample" => Request::Sample {
                rows: list_of(value, "rows")?.iter().map(Sight::read).collect(),
                of: match get(value, "of")? {
                    Value::Int(n) => n.get(),
                    _ => return None,
                },
            },
            "budget" => Request::Budget {
                dimension: text_of(value, "dimension")?,
                limits: read_amounts(value, "limits")?,
                used: read_amounts(value, "used")?,
            },
            "reconcile" => Request::Reconcile {
                output: text_of(value, "output")?,
                file: text_of(value, "file")?,
                shown: read_shown(value, "shown")?,
            },
            "retest" => Request::Retest {
                approved: text_of(value, "approved")?,
                found: text_of(value, "found")?,
            },
            _ => return None,
        })
    }
}
