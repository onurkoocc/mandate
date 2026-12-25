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
//! in the very same way, says that it passed. It also says how many exams that
//! model failed before.
//!
//! An exam does not show two things. The questions are the same each time, and
//! they are in the public source of Mandate with their key beside them. A model
//! that has learned them passes, and nothing here notices. And a model that
//! sits again and again passes some day by luck: one that is wrong in 5
//! invoices of 100 passes one exam in 22, but in ten exams it passes at least
//! once with a chance of 38%.

mod mark;
mod questions;
mod record;
mod sit;
#[cfg(test)]
mod tests;

pub use questions::{Questions, set_digest};
pub use record::{Counts, Failure, Identity, Qualified, Record, Refusal, Why, qualified};
pub use sit::{Exam, Leave, Seen, Unfinished};

/// The questions of the contract.
pub const CONTRACT: usize = 12;
/// The invoices.
pub const WORK: usize = 60;
/// How many invoices in a hundred may be wrong in one field at most when none
/// of the 60 was, with a confidence of 95%. It holds for a single exam, and only
/// if the documents are like the invoices and the model has not seen them before.
pub const MOST_WRONG_PERCENT: u32 = 5;
