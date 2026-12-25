//! The compiler of `mandate @ 1.0`, by `spec/v1/ir.md`, `spec/v1/lock.md` and
//! `spec/v1/canonical.md`. It uses no file, process, network, clock or
//! environment.
//!
//! Reading, from text or from IR, holds every rule that one node or one list
//! shows on its own: shape, names, order, size, depth, characters, literals
//! and templates. [`check`] holds the rules that need the whole program.

pub mod adapter;
pub mod binding;
pub mod canonical;
mod characters;
pub mod check;
pub mod ir;
mod lex;
pub mod library;
pub mod lock;
pub mod names;
mod node;
mod parse;
mod place;
mod print;
mod read;
mod refusal;
pub mod signature;
pub mod tariff;
mod write;

pub use characters::is_unseen;
pub use check::{Checked, check};
pub use lex::comments;
pub use parse::{Reading, read_text};
pub use place::{Position, Problem};
pub use print::{print, print_expr, print_type};
pub use read::read_ir;
pub use refusal::Refusal;
pub use write::{definition_digest, expr as expr_json, program_digest, to_json};

/// Reads a program text and checks it.
///
/// # Errors
///
/// The first thing the reader refuses, or everything the check refuses.
pub fn compile_text(bytes: &[u8]) -> Result<(Reading, Checked), Vec<Problem>> {
    let here = |refusal| Problem::in_text(bytes, refusal);
    let reading = read_text(bytes).map_err(|refusal| vec![here(refusal)])?;
    match check(&reading.program) {
        Ok(checked) => Ok((reading, checked)),
        Err(all) => Err(all.into_iter().map(here).collect()),
    }
}

/// Reads the IR of a program and checks it.
///
/// # Errors
///
/// The first thing the reader refuses, or everything the check refuses.
pub fn compile_ir(bytes: &[u8]) -> Result<(ir::Program, Checked), Vec<Problem>> {
    if bytes.len() > node::MAX_BYTES {
        let refusal = node::too_large("A program");
        return Err(vec![Problem::in_text(bytes, refusal)]);
    }
    let json = read::json(bytes).map_err(|refusal| vec![Problem::in_text(bytes, refusal)])?;
    let here = |refusal| Problem::in_json(&json, refusal);
    let program = read::read_json(&json).map_err(|refusal| vec![here(refusal)])?;
    match check(&program) {
        Ok(checked) => Ok((program, checked)),
        Err(all) => Err(all.into_iter().map(here).collect()),
    }
}
