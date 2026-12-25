//! The texts a person sees, by `spec/v1/decision.md` (DEC-62 to DEC-66). A
//! card is made from what is stored, a language and a template. The same
//! input gives the same text.

mod package;
pub mod page;
mod printed;
mod question;
mod request;
mod sight;
mod text;
mod walk;
mod words;

pub use printed::printed;
pub use request::{AnswerForm, Choice, Request, Shown, Sight};
pub use sight::sight;

use mandate_runtime::Json;

use text::Lines;
use words::{ENGLISH, Words};

/// The language of the cards of this release.
pub const LOCALE: &str = "en";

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
    /// The label of the role that decides, the owner of the program.
    pub owner: &'a str,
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
    let words = words_of(locale)?;
    let request = Request::read(request)?;
    Some(made(
        locale,
        words,
        question::text(&request, setting, words),
    ))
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
    let words = words_of(locale)?;
    let given = package::Given {
        package,
        program,
        binding,
        manifests,
        mode,
    };
    Some(made(locale, words, package::card(&given, words)?))
}

/// The card on which the owner erases payloads.
#[must_use]
pub fn erasure(erasure: &Erasure<'_>, locale: &str) -> Option<Card> {
    let words = words_of(locale)?;
    let mut out = Lines::new(words);
    out.put(0, words.erase_title, &[erasure.owner]);
    out.part(words.erase_what, &[]);
    for (purpose, count) in erasure.purposes {
        let what = words.purpose(purpose);
        out.put(1, words.labelled, &[what, &count.to_string()]);
    }
    for (word, runs) in [
        (words.erase_runs, erasure.runs),
        (words.erase_waiting, erasure.waiting),
    ] {
        if !runs.is_empty() {
            out.part(word, &[]);
            runs.iter().for_each(|run| out.line(1, run));
        }
    }
    out.part(words.erase_stays, &[]);
    for word in [words.erase_copies, words.erase_key, words.erase_chain] {
        out.put(1, word, &[]);
    }
    Some(made(locale, words, out.finish()))
}

fn words_of(locale: &str) -> Option<&'static Words> {
    (locale == LOCALE).then_some(&ENGLISH)
}

fn made(locale: &str, words: &Words, text: String) -> Card {
    Card {
        locale: locale.to_owned(),
        template: words.digest(locale).as_str().to_owned(),
        text,
    }
}
