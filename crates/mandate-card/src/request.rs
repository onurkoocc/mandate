use mandate_runtime::{Json, Sources, Value};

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
        let _ = answer;
        false
    }
}

impl Request {
    /// The value that is stored.
    #[must_use]
    pub fn to_json(&self) -> Json {
        Json::Null
    }

    /// Reads what [`Request::to_json`] wrote; `None` for anything else.
    #[must_use]
    pub fn read(json: &Json) -> Option<Request> {
        let _ = json;
        None
    }
}
