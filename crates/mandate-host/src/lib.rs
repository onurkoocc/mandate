//! What Mandate 1.0 has outside: the files a run reads and writes, and the
//! adapters it calls. The engine is not known here, and what a file means is
//! read elsewhere.
//!
//! The crate is empty on WebAssembly.
#![cfg(not(target_family = "wasm"))]

pub mod adapter;
pub mod files;
pub mod guard;
mod refused;

pub use refused::Refused;
