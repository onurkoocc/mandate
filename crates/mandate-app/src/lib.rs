//! The headless Mandate 1.0 on one computer: everything that the engine needs
//! from outside, and the commands of a person.
//!
//! The crate is empty on WebAssembly.
#![cfg(not(target_family = "wasm"))]

pub mod mcp;
