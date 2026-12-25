//! The headless Mandate 1.0 on one computer: everything that the engine needs
//! from outside, and the commands of a person.

mod cli;
mod core;
mod desk;
mod example;
mod home;
mod json;
mod keys;
mod local;
pub mod mcp;
mod network;
mod program;
mod reasons;
mod rights;
mod say;
mod session;
mod target;
mod terminal;
mod why;

pub use cli::run;
pub use local::GUARD;
