//! The texts a person sees, by `spec/v1/decision.md` (DEC-62 to DEC-66). A
//! card is made from what is stored, a language and a template. The same
//! input gives the same text.

mod request;

pub use request::{AnswerForm, Choice, Request, Shown, Sight};

use mandate_lang::ir::{Program, Type};
use mandate_runtime::{Json, Value};

/// A text that a person signs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// The language of the words that the template adds.
    pub locale: String,
    /// The digest of the template.
    pub template: String,
    /// The full text.
    pub text: String,
}

/// What an erasure takes away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Erasure<'a> {
    /// How many payloads of each purpose, by the name of the purpose.
    pub purposes: &'a [(String, usize)],
    /// The runs that cite them.
    pub runs: &'a [String],
    /// The runs without an end whose payloads wait for that end.
    pub waiting: &'a [String],
}

/// What the journal says of a question beside its request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting<'a> {
    /// The label of the role that is asked.
    pub role: &'a str,
    /// The workflow of the run.
    pub workflow: &'a str,
    /// The deadline, as the journal writes a time.
    pub deadline: Option<&'a str>,
}

/// The card of an open question, from its stored request. `None` when the
/// request or the language is not known.
#[must_use]
pub fn question(request: &Json, setting: &Setting<'_>, locale: &str) -> Option<Card> {
    let _ = (request, setting, locale);
    None
}

/// The card on which the owner approves a package and a binding in a mode:
/// the documents of `spec/v1/lock.md`, the program, and the manifest of each
/// adapter that the package pins. `None` also when one of them is missing.
#[must_use]
pub fn package(
    package: &Json,
    program: &Json,
    binding: &Json,
    manifests: &[Json],
    mode: &str,
    locale: &str,
) -> Option<Card> {
    let _ = (package, program, binding, manifests, mode, locale);
    None
}

/// The card on which the owner erases payloads.
#[must_use]
pub fn erasure(erasure: &Erasure<'_>, locale: &str) -> Option<Card> {
    let _ = (erasure, locale);
    None
}

/// A value as a card shows it, with the labels of the program: the fields of
/// a record in the order of its type, the label of an enum value, the origins
/// of a row. Without the type the fields stand by name.
#[must_use]
pub fn sight(program: &Program, ty: Option<&Type>, value: &Value) -> Sight {
    let _ = (program, ty);
    Sight::Plain(value.clone())
}
