//! The evaluator of `spec/v1/ir.md`. It is pure but for the [`Core`]: every
//! drive walks the body of the workflow from its start, and the core gives
//! back what the journal already holds for a command.
//!
//! What an adapter answers to a read is one JSON object, whose cells are
//! `null`, `true`, `false`, whole numbers or texts:
//!
//! - `read_csv` and `read_sheet`: `file`, and `rows`, each an object of cells
//!   by the header of the column. `columns`, the headers in order, and
//!   `numbers`, the number of each row in the file, may be left out; the first
//!   row is then row 2. A column has one of the names that the program gives
//!   it. `sheet` is the name of the sheet that was read; it is there when the
//!   program names none.
//! - `read_efatura`: `rows`, each with `file`, the fields of `EInvoice` as
//!   texts, `remarks` as a list of them, and `currency`.
//! - `read_text_folder`: `texts`, the text of each file by its name.
//!
//! Each may have `rejected`, a list of `file`, `row`, `reason` and `raw`, of
//! which `reason` alone is always there, and `notes` (IR-108), a list of
//! `note`, a name in small letters, `count` and `places`, texts. `rows`, a list
//! of the first and the last number of each run of rows, or `files`, a list of
//! names, says what the note is about; without both it is about everything.
//!
//! A write is given `output`, `name`, and `columns` and `rows`, or `sheets`
//! with a `name`, `columns` and `rows` each. A column has a `name`, a `type`
//! and, for amounts of one currency, a `currency`.
//!
//! An answer of a model is the JSON value that the schema describes.

mod answers;
mod calls;
mod files;
mod line;
mod noted;
mod show;
mod types;
mod walk;

use mandate_lang::check::Checked;
use mandate_lang::ir::{DefinitionKind, Program, Workflow};
use mandate_runtime::{Json, Value};

use crate::seam::{Core, Ended, Stop};
use walk::{Eval, Halt};

fn workflow(program: &Program) -> Option<(&str, &Workflow)> {
    program.defs.iter().find_map(|(name, d)| match &d.kind {
        DefinitionKind::Workflow(workflow) => Some((name.as_str(), workflow)),
        _ => None,
    })
}

/// Holds the parameters of a start to the workflow (IR-45, IR-46): each once,
/// of its type, within its `where`. Gives them as canonical values by name.
///
/// # Errors
///
/// `missing_input`, `unknown_input`, `wrong_input`, `refinement_failed`, or
/// the fault that a `where` came to.
pub fn bind(program: &Program, input: &Json) -> Result<Json, String> {
    let wrong = || "wrong_input".to_owned();
    let (_, workflow) = workflow(program).ok_or_else(|| "workflow_count".to_owned())?;
    let Json::Object(given) = input else {
        return Err(wrong());
    };
    if given
        .keys()
        .any(|name| !workflow.params.iter().any(|p| p.name == *name))
    {
        return Err("unknown_input".to_owned());
    }
    line::deep(|| {
        let mut eval = Eval::new(program, None, None);
        let mut out = std::collections::BTreeMap::new();
        for param in &workflow.params {
            let json = given
                .get(&param.name)
                .ok_or_else(|| "missing_input".to_owned())?;
            let value = Value::from_json(json).map_err(|_| wrong())?;
            let shape = eval.shape(&param.ty);
            let value = eval.outside(value, &shape).map_err(|_| wrong())?;
            match eval.refused(&value, &shape) {
                Ok(None) => {}
                Ok(Some(_)) => return Err("refinement_failed".to_owned()),
                Err(halt) => return Err(halt.name()),
            }
            let json = Json::read(value.to_canonical().as_bytes()).map_err(|_| wrong())?;
            out.insert(param.name.clone(), json);
        }
        Ok(Json::Object(out))
    })
    .unwrap_or_else(|| Err("no_memory".to_owned()))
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
    line::between(program, checked, core, |line| {
        let mut eval = Eval::new(program, Some(checked), Some(line));
        eval.workflow(input).map_err(Halt::into_stop)
    })
}

/// How a template writes a value (IR-77).
///
/// # Errors
///
/// `type_error` or `not_accepted`.
pub fn written(program: &Program, value: &Value) -> Result<String, mandate_runtime::Fault> {
    show::text(program, value)
}
