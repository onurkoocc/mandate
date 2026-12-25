//! The words of the language that a definition cannot take, and the forms of
//! names.

/// The keywords of the text form (IR-21).
pub const KEYWORDS: [&str; 14] = [
    "against", "and", "else", "false", "if", "ignore", "in", "let", "not", "or", "stop", "switch",
    "true", "verify",
];

/// The rounding modes.
pub const ROUNDING: [&str; 3] = ["down", "half_even", "half_up"];

pub(crate) const NAME: &str =
    "a name of up to 64 ASCII letters, digits and _ that starts with a small letter";
pub(crate) const VALUE_NAME: &str =
    "a name that starts with a small letter, or a constant written all in capitals,";
pub(crate) const TYPE_NAME: &str =
    "a name of up to 64 ASCII letters, digits and _ that starts with a capital letter";
pub(crate) const PATH: &str = "a dotted name of small letters with at least two parts";
pub(crate) const VERSION: &str = "a version such as 1.0 or 1.0.2";

fn word(text: &str, first: fn(&u8) -> bool, rest: fn(&u8) -> bool) -> bool {
    text.len() <= 64
        && text
            .as_bytes()
            .split_first()
            .is_some_and(|(a, b)| first(a) && b.iter().all(rest))
}

fn in_word(b: &u8) -> bool {
    b.is_ascii_alphanumeric() || *b == b'_'
}

/// Whether `text` is a name that starts with a small letter.
#[must_use]
pub fn is_name(text: &str) -> bool {
    word(text, u8::is_ascii_lowercase, in_word)
}

/// Whether `text` is a name that starts with a capital.
#[must_use]
pub fn is_type_name(text: &str) -> bool {
    word(text, u8::is_ascii_uppercase, in_word)
}

/// Whether `text` can name a value: a small first letter, or all capitals.
#[must_use]
pub fn is_value_name(text: &str) -> bool {
    is_name(text)
        || word(text, u8::is_ascii_uppercase, |b| {
            b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_'
        })
}

pub(crate) fn is_path(text: &str) -> bool {
    text.contains('.')
        && text.split('.').all(|part| {
            part.as_bytes().split_first().is_some_and(|(a, b)| {
                a.is_ascii_lowercase()
                    && b.iter()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
            })
        })
}

pub(crate) fn is_version(text: &str) -> bool {
    let number = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
    };
    matches!(text.split('.').count(), 2 | 3) && text.split('.').all(number)
}
