//! The diagnostic vectors of language 0.8, `vectors/diagnostics-0.8/`: the
//! whole result the Rust compiler gives for every compile case of 0.8 in
//! `conformance/` (whose `language` is `mandate/0.8`) and for the checks of
//! every 0.8 program of `fixtures/assurance/`, in the layout and formats of
//! `vectors/diagnostics-0.6/` (`rust_diagnostics`). No TypeScript reads
//! 0.8, so the Rust writes them.
//!
//! A normal run makes them again and fails when one differs from the
//! committed file; `MANDATE_UPDATE_0_8=1` writes them instead
//! (`mandate_testkit::rust_vectors`). They catch a change of a message or a
//! span; the conformance cases of 0.8 say which codes and paths are right.

#![allow(clippy::expect_used, missing_docs)]

mod common;
mod outputs;
mod rust_diagnostics;

use mandate_testkit::rust_vectors::{DIAGNOSTICS_0_8, pin_0_8, programs_0_8};

#[test]
fn the_diagnostic_vectors_of_0_8_are_what_the_rust_gives() {
    rust_diagnostics::hold(&rust_diagnostics::Vectors {
        language: "mandate/0.8",
        version: "0.8",
        dir: DIAGNOSTICS_0_8,
        programs: programs_0_8().expect("the 0.8 programs"),
        pin: pin_0_8,
    });
}
