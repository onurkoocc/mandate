//! The ledger of Mandate 1.0, by `spec/v1/journal.md`: one SQLite file that
//! holds the events of every run, their payloads, the operations, leases and
//! reservations, and that writes the signed export.
//!
//! An event and the change of state that it tells are one transaction
//! ([`Ledger::write`]), and an event that the page forbids is refused by its
//! reason. The clock, the random source and the signing key come from a
//! [`Host`]. Nothing outside may be called while a transaction is open: a
//! closure given to [`Ledger::write`] only reads and writes the [`Tx`].
//!
//! The crate is empty on WebAssembly.
#![cfg(not(target_family = "wasm"))]

mod amounts;
mod bytes;
mod error;
mod export;
mod host;
mod ledger;
mod place;
mod rules;
mod shape;
mod store;
mod tx;

pub use amounts::Amounts;
pub use bytes::{base64url, digest, operation_key, raw_digest, time_ms, time_text};
pub use error::Error;
pub use export::Export;
pub use host::{Host, Moment};
pub use ledger::{BUSY_WAIT, Ledger, OLDEST_SQLITE};
pub use rules::{Action, Run, State, Wait};
pub use tx::{Class, Evidence, Grant, Lease, Owner, Payload, Purpose, RunInfo, Slot, Tx};
