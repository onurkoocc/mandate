//! Runs the cases of `conformance/run/` against a runtime of Mandate 1.0.
//!
//! A runtime is one implementation of [`Runtime`]. It gets everything that is
//! outside it from the [`World`]: the time, random texts, the adapters, the
//! model, and the order to die. [`run_case`] drives it through the steps of a
//! [`Case`] and judges only its answers, its calls and its exports.

#![forbid(unsafe_code)]

mod case;
mod compare;
mod keys;
mod run;
mod runtime;
mod schema;
mod world;

pub use case::{Case, Source};
pub use run::{Outcome, Verifier, run_case};
pub use runtime::{Act, Answer, Form, NotImplemented, Reply, Runtime};
pub use world::{Called, Member, Modelled, Moment, Revision, World};
