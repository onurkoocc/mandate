//! The headless Mandate 1.0 on one computer: everything that the engine needs
//! from outside, and the commands of a person.
//!
//! The crate is empty on WebAssembly.
#![cfg(not(target_family = "wasm"))]

mod cli;
mod core;
mod desk;
mod example;
mod home;
mod json;
mod local;
pub mod mcp;
mod program;
mod reasons;
mod say;
mod session;
mod terminal;

pub use cli::run;
pub use local::GUARD;
