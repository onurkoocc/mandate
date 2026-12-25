//! The rules that need the whole program.

mod calls;
mod files;
mod flow;
mod functions;
mod names;
mod shape;
mod types;
mod values;

use std::collections::BTreeMap;

use mandate_runtime::table::SumOf;

use crate::Refusal;
use crate::ir::{Class, Definition, Program};

pub use files::{file_problem, sheet_problem};
pub use shape::Shape;

/// What the checks know of a place at which data leaves the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The highest class of the data that leaves here (IR-52).
    pub class: Class,
    /// The type of a row of the table that is given.
    pub row: Shape,
}

/// What the checks learned about a program that keeps every rule.
#[derive(Clone, Debug)]
pub struct Checked {
    /// What each call of `sum` adds up, by the position of the call. The sum
    /// of an empty table needs it.
    pub sums: BTreeMap<u32, SumOf>,
    /// The calls of `ask`, `ask_each`, `infer_each`, `check`, `match_exact`, `sheet` and
    /// the writes, and each `verify`, by their positions. The class is that of
    /// a question and its row, of what a model is given, of the rows, or of
    /// all arguments. That of a write covers the name of the file and the rows
    /// that it is given itself.
    pub places: BTreeMap<u32, Place>,
    /// The class of the reason of each `stop` and `must`, by the position of
    /// the reason.
    pub reasons: BTreeMap<u32, Class>,
    /// The class of what the workflow returns.
    pub result: Class,
}

/// Checks a program that was read from text or from IR.
///
/// # Errors
///
/// The rules that the program breaks. The names are looked at first, then
/// what the program says of itself, then the types; a later step is not taken
/// when an earlier one refuses. Within a step they stand in the order of the
/// definitions. A check stops telling after a hundred.
pub fn check(program: &Program) -> Result<Checked, Vec<Refusal>> {
    let mut names = names::Names::of(program);
    if names.refusals.is_empty() {
        names.whole();
    }
    if !names.refusals.is_empty() {
        return Err(names.refusals);
    }
    values::check(program)
}

fn in_order(program: &Program) -> Vec<(&str, &Definition)> {
    let mut all: Vec<_> = program.defs.iter().map(|(n, d)| (n.as_str(), d)).collect();
    all.sort_by_key(|(_, d)| d.at.0);
    all
}
