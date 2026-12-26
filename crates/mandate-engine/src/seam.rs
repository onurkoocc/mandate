//! Between the evaluator and the core. The evaluator walks the program from
//! its start in every drive and calls the [`Core`] for whatever is not pure.
//! The core gives back what the journal already holds, and does the rest.
//!
//! A command id starts with `/`, has at most 900 characters of `!` to `~`, is
//! made from the place in the program, and is given to one call of one method
//! in a run. The core makes ids of its own by adding `/` and a word.

use std::collections::BTreeSet;

use mandate_card::{AnswerForm, Shown, Sight};
use mandate_lang::ir::Class;
use mandate_runtime::{Json, Origin, Value};

/// Why the evaluation does not go on.
#[derive(Debug)]
pub enum Stop {
    /// The run fails.
    Fault(Fault),
    /// The core rests or ends the run by itself. The evaluator passes it on.
    Core(Halted),
}

/// A named end of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The name, such as `stopped`, `contract_unmet` or `overflow`.
    pub name: String,
    /// The command it happened in.
    pub command: Option<String>,
    /// More, such as the reason of a `stop`, with its class.
    pub detail: Option<Box<(Value, Class)>>,
}

impl Stop {
    /// A fault with its name alone.
    #[must_use]
    pub fn fault(name: &str) -> Stop {
        Stop::Fault(Fault {
            name: name.to_owned(),
            command: None,
            detail: None,
        })
    }
}

impl From<mandate_runtime::Fault> for Stop {
    fn from(fault: mandate_runtime::Fault) -> Stop {
        Stop::fault(fault.name())
    }
}

/// Why the core stopped. Only the core makes and reads it.
#[derive(Debug)]
pub struct Halted(pub(crate) Why);

#[derive(Debug)]
pub(crate) enum Why {
    /// The run rests or has ended; everything is written.
    Rest,
    /// Another worker took the run in the journal that is replayed: the drive
    /// starts again.
    Again,
    /// The run was cancelled, or the ledger is halted.
    Stopping,
    /// A value that is needed is erased.
    Erased,
    /// Nothing more may be written.
    Error(Box<crate::Error>),
}

/// Makes a value of the language from what came from outside, or gives the
/// name of the reason why it is none.
pub type Fit<'a> = &'a dyn Fn(&[u8]) -> Result<Value, String>;

/// A read of an input.
pub struct Read<'a> {
    /// The command.
    pub command: &'a str,
    /// The adapter, such as `adapters.csv`.
    pub adapter: &'a str,
    /// The operation, such as `read_csv`.
    pub operation: &'a str,
    /// `{"input": name}`, with `sheet` and other constants of the call. Without
    /// a `sheet` the workbook has only one, and the answer names it.
    pub params: Json,
    /// The columns of the rows that the program wants, for a reader that
    /// needs their types: a list of objects with `label`, `kind` and
    /// `optional`, and `currency`, `currency_label` or `values` where
    /// the kind has them. `other_labels` and `other_currency_labels` are the
    /// other names that the columns may have in the file. They follow from the
    /// program and no journal has them.
    pub columns: Option<&'a Json>,
    /// The class of the input.
    pub class: Class,
    /// Makes the value that is stored and given back. An error fails the run
    /// under its name.
    pub fit: Fit<'a>,
}

/// One question to a model for each row, `infer_each`.
pub struct Infer<'a> {
    /// The command of the whole; the core adds `/` and the number of the row.
    pub command: &'a str,
    /// The name that `let` gives the step (LOCK-57).
    pub step: &'a str,
    /// The fixed prompt.
    pub prompt: &'a str,
    /// The JSON schema of an answer.
    pub schema: Json,
    /// What `give` returns for each row.
    pub give: Vec<Value>,
    /// The highest class of what is given.
    pub class: Class,
    /// Makes the value of one answer. An error puts its row aside.
    pub fit: Fit<'a>,
}

/// A question of the program to a person.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The command of this question.
    pub command: String,
    /// The role.
    pub role: String,
    /// The question, written out.
    pub question: String,
    /// The row it is about; empty for `ask`.
    pub shown: Vec<Shown>,
    /// What an answer may be.
    pub answer: AnswerForm,
    /// The highest class of the question and the row.
    pub class: Class,
}

/// The result of a static criterion.
#[derive(Clone, Debug)]
pub struct Proof {
    /// The contract.
    pub contract: String,
    /// The criterion.
    pub criterion: String,
    /// Whether it held.
    pub passed: bool,
    /// What was judged.
    pub subject: Value,
    /// Its class.
    pub class: Class,
}

/// What a contract over two rows came to in `match_exact`, which leaves no
/// evidence.
#[derive(Clone, Debug)]
pub struct Judged {
    /// The contract.
    pub contract: String,
    /// Each criterion, and whether it held.
    pub criteria: Vec<(String, bool)>,
    /// Where the two rows come from.
    pub origins: BTreeSet<Origin>,
}

/// A human criterion.
#[derive(Clone, Debug)]
pub struct Approval {
    /// The command of this criterion.
    pub command: String,
    /// The contract.
    pub contract: String,
    /// The criterion.
    pub criterion: String,
    /// The label of the criterion.
    pub label: String,
    /// The role.
    pub role: String,
    /// What is judged.
    pub subject: Value,
    /// Every value of the contract.
    pub shown: Vec<Shown>,
    /// The highest class of them.
    pub class: Class,
}

/// What a person said of a criterion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Whether they approved.
    pub passed: bool,
    /// The id of the evidence.
    pub evidence: String,
}

/// A file that is written when the body has ended.
#[derive(Clone, Debug)]
pub struct Write {
    /// The command.
    pub command: String,
    /// The adapter, such as `adapters.csv`.
    pub adapter: String,
    /// The operation, such as `write_new_csv`.
    pub operation: String,
    /// The output of the program.
    pub output: String,
    /// Its label.
    pub label: String,
    /// The name of the file, not yet looked at (IR-66).
    pub file: String,
    /// `{"output","name",…}`, as the adapter gets it. Amounts, decimals and
    /// dates are texts (LOCK-46).
    pub params: Json,
    /// Everything that is written, for the person who approves it.
    pub shown: Vec<Shown>,
    /// The highest class of the content.
    pub class: Class,
    /// The ids of the passed evidence that the content rests on.
    pub evidence: Vec<String>,
}

/// What the workflow returns.
#[derive(Clone, Debug)]
pub enum Returned {
    /// A value and its class.
    Value(Value, Class),
    /// The receipt of the write with this place in the list, from 0.
    Receipt(usize),
}

/// The end of the body.
#[derive(Clone, Debug)]
pub struct Ended {
    /// The files, in order.
    pub writes: Vec<Write>,
    /// The result.
    pub result: Returned,
    /// Rows that a contract accepted and no person decided (LOCK-17), each
    /// with its class, in order.
    pub undecided: Vec<(Sight, Class)>,
}

/// What the evaluator may ask for.
pub trait Core {
    /// Reads an input.
    ///
    /// # Errors
    ///
    /// The stop to pass on.
    fn read(&mut self, read: &Read<'_>) -> Result<Value, Stop>;

    /// Asks the model about each row, in order. A row that failed has the
    /// name of its reason.
    ///
    /// # Errors
    ///
    /// The stop to pass on.
    fn infer(&mut self, infer: &Infer<'_>) -> Result<Vec<Result<Value, String>>, Stop>;

    /// Puts questions, all at once, and gives the answers in their order.
    ///
    /// # Errors
    ///
    /// The stop to pass on, also while an answer is missing.
    fn ask(&mut self, asks: &[Ask]) -> Result<Vec<Value>, Stop>;

    /// Records the results of the static criteria that one `check`, `verify`
    /// or `match_exact` came to, all of them in order, and gives the ids of
    /// the evidence. It is called once for a command.
    ///
    /// # Errors
    ///
    /// The stop to pass on.
    fn prove(&mut self, command: &str, proofs: &[Proof]) -> Result<Vec<String>, Stop>;

    /// Asks whether a human criterion holds and records what the person said.
    ///
    /// # Errors
    ///
    /// The stop to pass on, also while the answer is missing.
    fn approve(&mut self, approval: &Approval) -> Result<Verdict, Stop>;

    /// Tells what the contract of one `match_exact` came to for each pair that
    /// it judged. Nothing is written down of it.
    fn judged(&mut self, _pairs: &[Judged]) {}
}
