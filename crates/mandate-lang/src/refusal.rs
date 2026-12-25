use crate::characters;
use crate::ir::At;

/// A check stops telling after so many refusals. One is enough to refuse a
/// program, and a hostile one could give a million.
pub(crate) const MAX_REFUSALS: usize = 100;
const MAX_LISTED: usize = 12;
const MAX_SHOWN: usize = 64;
const MAX_NAME: usize = 160;

/// Why a document is not accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The reason name of the specification.
    pub reason: &'static str,
    /// What the reason is about, where the specification asks for its name.
    pub name: Option<String>,
    /// Where in the bytes that were read.
    pub at: At,
    /// One plain sentence that says what to change.
    pub message: String,
}

impl Refusal {
    /// A refusal without a name.
    #[must_use]
    pub fn new(reason: &'static str, at: At, message: impl Into<String>) -> Refusal {
        Refusal {
            reason,
            name: None,
            at,
            message: message.into(),
        }
    }

    /// The same refusal about `name`.
    #[must_use]
    pub fn naming(mut self, name: impl Into<String>) -> Refusal {
        self.name = Some(cut(&name.into(), MAX_NAME));
        self
    }
}

pub(crate) fn add(refusals: &mut Vec<Refusal>, refusal: Refusal) {
    if refusals.len() < MAX_REFUSALS {
        refusals.push(refusal);
    }
}

/// A text of the refused document as a message may quote it: short, on one
/// line, and with the characters that a reader does not see as their code.
pub(crate) fn shown(text: &str) -> String {
    cut(text, MAX_SHOWN)
}

pub(crate) fn cut(text: &str, most: usize) -> String {
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i == most {
            out.push('…');
            break;
        }
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if characters::is_unseen(c) => {
                out.push_str(&format!("[U+{:04X}]", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

/// The first of these names, and how many more there are.
pub(crate) fn listed(names: &[&str]) -> String {
    let first = names.get(..MAX_LISTED).unwrap_or(names).join(", ");
    match names.len().saturating_sub(MAX_LISTED) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}
