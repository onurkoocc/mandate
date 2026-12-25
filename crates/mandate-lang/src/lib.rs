//! The compiler of `mandate @ 1.0`, by `spec/v1/ir.md`, `spec/v1/lock.md` and
//! `spec/v1/canonical.md`. It uses no file, process, network, clock or
//! environment.
//!
//! Reading, from text or from IR, holds every rule that one node or one list
//! shows on its own: shape, names, order, size, depth, characters, literals
//! and templates. [`check`] holds the rules that need the whole program.

pub mod check;
pub mod ir;
mod refusal;

pub use check::{Checked, check};
pub use refusal::Refusal;
