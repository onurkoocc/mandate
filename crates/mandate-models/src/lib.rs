//! The model services of Mandate 1.0. It turns a question of the engine into
//! the request of one service, sends it through `mandate-net` with the
//! engine's permit, and turns the answer back.
//!
//! It asks once and never again by itself. It asks for no tool, no stream and
//! no second model, and it knows no path that counts tokens, because such a
//! path would get the document too. What it knows of a service is dated data in
//! `profiles/`, with the page that each fact was read on.

mod answer;
mod ask;
mod body;
mod exam;
mod fields;
mod local;
mod models;
mod profile;
pub mod qualify;
mod status;
pub mod tariff;
#[cfg(test)]
mod tests;

pub use exam::{QuestionSet, Set, target};
pub use models::Models;
pub use profile::{Offer, Outcome, Place, Profile, Protocol, Revision, Runs, Schema, Source};
