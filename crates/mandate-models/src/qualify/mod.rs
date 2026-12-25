//! The exam that a model has to pass before a run may ask it.
//!
//! It has two parts, all of them made up. The contract has 12 questions, and
//! one wrong answer ends it: every type, blanks, Turkish letters and amounts,
//! an order hidden in the data, a long list, an answer that is cut off and the
//! longest page. Every answer has to say its tokens, and its revision where
//! the service names one. The work is 60 invoices with a key for every field:
//! not one value may be wrong without a sign, and at most one invoice in ten
//! may have a blank in the place of a value.
//!
//! What came of it is a [`Record`], which is kept on this computer. It holds
//! names, counts and costs, and nothing that the model wrote. [`qualified`]
//! lets a model pass only when the newest record of the very same model, asked
//! in the very same way, says that it passed.

mod mark;
mod questions;
mod record;
mod sit;
#[cfg(test)]
mod tests;

pub use questions::{Questions, set_digest};
pub use record::{Counts, Failure, Identity, Record, Refusal, Why, qualified};
pub use sit::{Exam, Leave, Seen, Unfinished};

/// The questions of the contract.
pub const CONTRACT: usize = 12;
/// The invoices.
pub const WORK: usize = 60;
/// How many invoices in a hundred may be wrong in one field at most when none
/// of the 60 was, with a confidence of 95%, if the documents are like them.
pub const MOST_WRONG_PERCENT: u32 = 5;
