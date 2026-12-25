//! Every reader of 1.0 on damaged input, and exact arithmetic against rational
//! numbers. `README.md` of the crate says how to run it for longer.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "a test fails by a panic"
)]

mod documents;
mod exact;
mod files;
mod harness;
mod mutate;
mod outside;
#[allow(dead_code, reason = "the invoices use the rest")]
#[path = "../invoices/random.rs"]
mod random;
mod rational;
#[path = "../invoices/zip.rs"]
mod zip;
