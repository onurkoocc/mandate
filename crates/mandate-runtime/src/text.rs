//! Text functions (IR-94 to IR-96). A character is one Unicode scalar value,
//! and the rules are those of Unicode 16.0, whatever the compiler knows.

use std::cmp::Ordering;

use crate::unicode::{is_word, lower as lower_plain, lower_tr, upper_tr};
use crate::{Dec, Fault, Int, Value};

/// Without white space at both ends.
#[must_use]
pub fn trim(text: &str) -> &str {
    text.trim()
}

/// Capitals, by the Turkish rules.
#[must_use]
pub fn upper(text: &str) -> String {
    upper_tr(text)
}

/// Small letters, by the Turkish rules.
#[must_use]
pub fn lower(text: &str) -> String {
    lower_tr(text)
}

/// Small letters, by the rules without a language.
#[must_use]
pub fn lower_en(text: &str) -> String {
    lower_plain(text)
}

/// Trimmed, with one space for inner white space. Labels are compared so
/// (IR-40).
#[must_use]
pub fn level(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Trimmed, with one space for inner white space, in small letters.
#[must_use]
pub fn normalize(text: &str) -> String {
    lower_tr(&level(text))
}

/// Only `0` to `9`.
#[must_use]
pub fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// How many characters the text has.
///
/// # Errors
///
/// `overflow`.
pub fn len(text: &str) -> Result<Int, Fault> {
    Int::count(text.chars().count())
}

/// From character `a` up to `b`, counted from 0. What lies past the end is
/// not there.
///
/// # Errors
///
/// `slice_range` when `a` is negative or after `b`.
pub fn slice(text: &str, a: Int, b: Int) -> Result<String, Fault> {
    let from = usize::try_from(a.get()).map_err(|_| Fault::SliceRange)?;
    let to = usize::try_from(b.get()).map_err(|_| Fault::SliceRange)?;
    let count = to.checked_sub(from).ok_or(Fault::SliceRange)?;
    Ok(text.chars().skip(from).take(count).collect())
}

/// True when `part` is in the text. An empty one is nowhere.
#[must_use]
pub fn contains(text: &str, part: &str) -> bool {
    !part.is_empty() && text.contains(part)
}

/// True when the text starts with `part`. No text starts with an empty one.
#[must_use]
pub fn starts_with(text: &str, part: &str) -> bool {
    !part.is_empty() && text.starts_with(part)
}

/// `to` for every `from`. An empty `from` replaces nothing.
#[must_use]
pub fn replace(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_owned();
    }
    text.replace(from, to)
}

/// The texts of a list, with `separator` between them.
///
/// # Errors
///
/// `type_error` for what is no text, `not_accepted` for model output.
pub fn join(list: &[Value], separator: &str) -> Result<String, Fault> {
    let texts: Vec<&str> = list
        .iter()
        .map(|value| match value {
            Value::Text(text) => Ok(text.as_str()),
            Value::Inferred(_) => Err(Fault::NotAccepted),
            _ => Err(Fault::TypeError),
        })
        .collect::<Result<_, _>>()?;
    Ok(texts.join(separator))
}

const ALPHABET: &str = "abcçdefgğhıijklmnoöpqrsştuüvwxyz";
const CAPITALS: &str = "ABCÇDEFGĞHIİJKLMNOÖPQRSŞTUÜVWXYZ";

fn rank(c: char) -> ((u8, usize), u8) {
    let point = usize::try_from(u32::from(c)).unwrap_or(usize::MAX);
    let (letter, hat) = match c {
        'â' => ('a', 2),
        'Â' => ('A', 2),
        'î' => ('i', 2),
        'Î' => ('İ', 2),
        'û' => ('u', 2),
        'Û' => ('U', 2),
        c => (c, 0),
    };
    let place = |letters: &str| letters.chars().position(|l| l == letter);
    if let Some(place) = place(ALPHABET) {
        return ((2, place), hat);
    }
    if let Some(place) = place(CAPITALS) {
        return ((2, place), hat | 1);
    }
    let group = match c {
        '0'..='9' => 1,
        c if c.is_ascii() => 0,
        _ => 3,
    };
    ((group, point), 0)
}

/// The order of the Turkish alphabet (IR-96).
#[must_use]
pub fn compare(a: &str, b: &str) -> Ordering {
    let letters = |text: &'_ str| text.chars().map(|c| rank(c).0).collect::<Vec<_>>();
    let forms = |text: &'_ str| text.chars().map(|c| rank(c).1).collect::<Vec<_>>();
    letters(a)
        .cmp(&letters(b))
        .then_with(|| forms(a).cmp(&forms(b)))
}

/// True when the value stands in the text as a whole word (IR-95). A
/// combining mark belongs to the word it follows.
///
/// # Errors
///
/// `type_error` when the value is no text, number, amount or date, and
/// `not_accepted` for model output that was not released.
pub fn mentions(text: &str, value: &Value) -> Result<bool, Fault> {
    let forms = match value {
        Value::Text(word) => vec![word.clone()],
        Value::Date(day) => {
            let month = day.month();
            let turkish = format!("{:02}.{:02}.{:04}", day.day(), month.month(), month.year());
            vec![turkish, day.to_string()]
        }
        Value::Int(n) => number_forms((*n).into(), 2),
        Value::Dec(n) => number_forms(*n, 2),
        Value::Money(m) => number_forms(m.amount(), m.currency().digits()),
        Value::Inferred(_) => return Err(Fault::NotAccepted),
        _ => return Err(Fault::TypeError),
    };
    Ok(forms.iter().any(|form| stands_in(text, form)))
}

fn number_forms(n: Dec, places: u32) -> Vec<String> {
    let sign = if n.is_negative() { "-" } else { "" };
    let (whole, fraction) = n.split(places);
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && whole.len().saturating_sub(i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    let mut forms = Vec::new();
    if n.scale() == 0 {
        forms.push(format!("{sign}{whole}"));
        forms.push(format!("{sign}{grouped}"));
    }
    let shortest = n.split(0).1;
    for fraction in [fraction, shortest] {
        if fraction.is_empty() {
            continue;
        }
        forms.push(format!("{sign}{grouped},{fraction}"));
        forms.push(format!("{sign}{whole},{fraction}"));
        let reads_as_thousands = fraction.len() == 3 && whole != "0" && whole.len() <= 3;
        if !reads_as_thousands {
            forms.push(format!("{sign}{whole}.{fraction}"));
        }
    }
    forms
}

fn stands_in(text: &str, word: &str) -> bool {
    if word.trim().is_empty() {
        return false;
    }
    let starts_with_digit = word.starts_with(|c: char| c.is_ascii_digit());
    let ends_with_digit = word.ends_with(|c: char| c.is_ascii_digit());
    text.char_indices().any(|(at, _)| {
        let Some((before, rest)) = text.split_at_checked(at) else {
            return false;
        };
        let Some(after) = rest.strip_prefix(word) else {
            return false;
        };
        let mut before = before.chars().rev();
        let mut after = after.chars();
        let free_before = match (before.next(), before.next()) {
            (Some('-' | '\u{2212}'), _) => false,
            (Some('.' | ','), Some(c)) => !(starts_with_digit && c.is_ascii_digit()),
            (Some(c), _) => !is_word(c),
            (None, _) => true,
        };
        let free_after = match (after.next(), after.next()) {
            (Some('-'), Some(c)) => !is_word(c),
            (Some('.' | ','), Some(c)) => !(ends_with_digit && c.is_ascii_digit()),
            (Some(c), _) => !is_word(c),
            (None, _) => true,
        };
        free_before && free_after
    })
}
