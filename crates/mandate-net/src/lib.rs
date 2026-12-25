//! The network gate of Mandate 1.0: the only place of the product that opens a
//! connection. The [`gate::Gate`] is the only way out. What a run asks goes with
//! a [`permission::Permission`], which no code outside this crate can make. What
//! no run asks is an [`errand`], whose callers hand over no document.
//!
//! No other crate names `std::net` or depends on the HTTP and TLS crates. One
//! dependency elsewhere could connect: the D-Bus client of `mandate-vault`,
//! which must be given a Unix socket only. This crate passes no name of its
//! dependencies on, and none of their values.
//!
//! What it does not do: it does not see what an adapter that a person
//! installed sends, nor where a program of this computer passes on what it is
//! given. It does not learn that a certificate was revoked. Behind a proxy the
//! proxy resolves the name, so the addresses of the name are not checked.

mod addresses;
mod endpoint;
pub mod errand;
pub mod gate;
pub mod outcome;
pub mod permission;
mod reach;
mod roots;
pub mod settings;
mod wire;

#[cfg(test)]
#[path = "../tests/gate/mod.rs"]
mod tests;
