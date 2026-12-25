//! The rules that need the whole program.

mod calls;
mod files;
mod flow;
mod functions;
mod names;
mod types;
mod values;

use std::collections::BTreeMap;

use mandate_runtime::table::SumOf;

use crate::Refusal;
use crate::ir::{Definition, Program};

/// What the checks learned about a program that keeps every rule.
#[derive(Clone, Debug)]
pub struct Checked {
    /// What each call of `sum` adds up, by the position of the call. The sum
    /// of an empty table needs it.
    pub sums: BTreeMap<u32, SumOf>,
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
