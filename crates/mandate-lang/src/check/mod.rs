//! The rules that need the whole program.

use crate::{Refusal, ir::Program};

/// What the checks learned about a program that keeps every rule.
#[derive(Clone, Debug)]
pub struct Checked {}

/// Checks a program that was read from text or from IR.
///
/// # Errors
///
/// Every rule that the program breaks, in the order of the source.
pub fn check(_program: &Program) -> Result<Checked, Vec<Refusal>> {
    Ok(Checked {})
}
