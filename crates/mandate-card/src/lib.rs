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

/// How the key is kept that signs a card (DEC-62).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// `software`: a file.
    Software,
    /// `authenticator`: a browser, a device or a password manager.
    Authenticator,
}

/// The card of an open question, from its stored request. `None` when the
/// request or the language is not known.
#[must_use]
pub fn question(request: &Json, setting: &Setting<'_>, kept: Kept, locale: &str) -> Option<Card> {
    let words = words_of(locale)?;
    let request = Request::read(request)?;
    let text = question::text(&request, setting, words);
    Some(made(locale, words, text, kept))
}

/// The label under which a row says what its reader noted.
#[must_use]
pub fn noted_label() -> &'static str {
    ENGLISH.noted
}

/// What a note of a reader says, by its name. A name that is not known here is
/// given as it is.
#[must_use]
pub fn noted(name: &str) -> String {
    let words = &ENGLISH;
    match name {
        "above_header" => words.noted_above,
        "formula" => words.noted_formula,
        "hidden_row" => words.noted_row,
        "hidden_column" => words.noted_column,
        "hidden_sheet" => words.noted_sheet,
        "merged_cells" => words.noted_merged,
        "picture" => words.noted_picture,
        "remark" => words.noted_remark,
        "amount_in_words" => words.noted_words,
        "payable_differs" => words.noted_payable,
        "tax_not_named" => words.noted_tax,
        other => return other.replace('_', " "),
    }
    .to_owned()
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
    kept: Kept,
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
    Some(made(locale, words, package::card(&given, words)?, kept))
}

/// The card on which the owner erases payloads.
#[must_use]
pub fn erasure(erasure: &Erasure<'_>, kept: Kept, locale: &str) -> Option<Card> {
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
    Some(made(locale, words, out.finish(), kept))
}

fn words_of(locale: &str) -> Option<&'static Words> {
    (locale == LOCALE).then_some(&ENGLISH)
}

fn made(locale: &str, words: &Words, mut text: String, kept: Kept) -> Card {
    text.push('\n');
    text.push_str(match kept {
        Kept::Software => words.kept_software,
        Kept::Authenticator => words.kept_authenticator,
    });
    text.push('\n');
    Card {
        locale: locale.to_owned(),
        template: words.digest(locale).as_str().to_owned(),
        text,
    }
}
