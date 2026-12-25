//! The engine of `mandate @ 1.0`, by `spec/v1/ir.md`, `journal.md` and
//! `decision.md`. It evaluates a program in one thread, writes every step to
//! the ledger before and after it happens, and finds its place again after a
//! death by evaluating the program once more over what is stored.
//!
//! What is outside comes in through [`Outside`]. No transaction of the ledger
//! is open during a call.
//!
//! The crate is empty on WebAssembly.
#![cfg(not(target_family = "wasm"))]

#[cfg(test)]
extern crate self as mandate_engine;

mod act;
mod decide;
mod drive;
mod engine;
pub mod eval;
mod journal;
mod json;
mod keys;
mod log;
mod outside;
mod params;
mod schema;
pub mod seam;
mod start;

pub use engine::{Alter, Deed, Engine, Error, Form, Prepared, Report, Settings};
pub use outside::{Adapters, Asked, Call, Called, Found, Model, Outside, Places};
