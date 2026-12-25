//! The evaluator of `spec/v1/ir.md`. It is pure but for the [`Core`].

use mandate_lang::check::Checked;
use mandate_lang::ir::Program;
use mandate_runtime::Json;

use crate::seam::{Core, Ended, Stop};

/// Holds the parameters of a start to the workflow (IR-45, IR-46): each once,
/// of its type, within its `where`. Gives them as canonical values by name.
///
/// # Errors
///
/// `missing_input`, `unknown_input`, `wrong_input` or `refinement_failed`.
pub fn bind(program: &Program, input: &Json) -> Result<Json, String> {
    let _ = (program, input);
    Err("wrong_input".to_owned())
}

/// Evaluates the body of the workflow over parameters that [`bind`] gave.
///
/// # Errors
///
/// The fault of the program, or the stop that the core gave.
pub fn run(
    program: &Program,
    checked: &Checked,
    input: &Json,
    core: &mut dyn Core,
) -> Result<Ended, Stop> {
    let _ = (program, checked, input, core);
    Err(Stop::fault("not_implemented"))
}
