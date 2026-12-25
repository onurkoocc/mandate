//! Digests, times, commitments and binary text of `spec/v1/canonical.md`.

use std::fmt;

use mandate_runtime::{Date, Json};
use sha2::{Digest as _, Sha256};

use crate::Refusal;
use crate::node::{Node, Result, fault};
use crate::write::{object, text};

/// `sha256:` and 64 lower case hex digits (CAN-42).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest(String);

impl Digest {
    /// The digest that `text` spells, or `None`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Digest> {
        let digits = text.strip_prefix("sha256:")?;
        let fits = digits.len() == 64 && is_hex(digits);
        fits.then(|| Digest(text.to_owned()))
    }

    /// The text of the digest.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn is_hex(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The digest of raw bytes (CAN-41).
#[must_use]
pub fn raw_digest(bytes: &[u8]) -> Digest {
    let mut out = String::from("sha256:");
    for byte in Sha256::digest(bytes) {
        for digit in [byte >> 4, byte & 15] {
            out.extend(char::from_digit(u32::from(digit), 16));
        }
    }
    Digest(out)
}

/// The bytes that a digest hashes and a signature covers (CAN-40, CAN-50).
#[must_use]
pub fn signed_bytes(format: &str, document: &Json) -> Vec<u8> {
    format!("{format}\n{}", document.to_canonical()).into_bytes()
}

/// The digest of a document whose `format` member is `format` (CAN-40).
#[must_use]
pub fn digest(format: &str, document: &Json) -> Digest {
    raw_digest(&signed_bytes(format, document))
}

pub(crate) fn digest_of(node: &Node) -> Result<Digest> {
    Digest::parse(node.text()?).ok_or_else(|| {
        fault(mandate_runtime::Fault::Digest, node.at).naming(node.text().unwrap_or_default())
    })
}

/// Whether `text` is a point in time in a document (CAN-29).
#[must_use]
pub fn is_time(text: &str) -> bool {
    let Some((date, clock)) = text.split_once('T') else {
        return false;
    };
    let digits = |part: &str, below: u32| {
        part.bytes().all(|b| b.is_ascii_digit()) && part.parse().is_ok_and(|n: u32| n < below)
    };
    let clock = clock
        .strip_suffix('Z')
        .and_then(|c| c.split_once('.'))
        .map(|(c, ms)| (c.split(':').collect::<Vec<_>>(), ms));
    let Some((clock, ms)) = clock else {
        return false;
    };
    let [h, m, s] = clock.as_slice() else {
        return false;
    };
    Date::parse(date).is_ok()
        && [(h, 24), (m, 60), (s, 60)]
            .into_iter()
            .all(|(part, below)| part.len() == 2 && digits(part, below))
        && ms.len() == 3
        && digits(ms, 1000)
}

pub(crate) fn time_of(node: &Node) -> Result<String> {
    let written = node.text()?;
    if is_time(written) {
        return Ok(written.to_owned());
    }
    Err(Refusal::new(
        "time",
        node.at,
        "Write the time in UTC with milliseconds, as 2026-12-25T10:00:00.000Z.",
    )
    .naming(written))
}

const COMMITMENT: &str = "mandate/commitment/1.0";

/// The salted commitment to `value` (CAN-43). `salt` is 64 lower case hex
/// digits; the caller draws it.
///
/// # Errors
///
/// `wrong_shape` for a purpose or a salt in another form.
pub fn commitment(of: &str, salt: &str, value: Json) -> Result<Digest> {
    let document = object([
        ("format", text(COMMITMENT)),
        ("of", text(of)),
        ("salt", text(salt)),
        ("value", value),
    ]);
    read_commitment(&document)
}

/// The digest of a commitment document.
///
/// # Errors
///
/// `unsupported_format`, `unknown_field`, `missing_field` or `wrong_shape`.
pub fn read_commitment(document: &Json) -> Result<Digest> {
    let node = Node::new(document);
    node.format(COMMITMENT)?;
    node.only(&["format", "of", "salt", "value"])?;
    node.need("value")?;
    node.need("of")?
        .shaped(is_purpose, "a purpose of small letters, digits and _")?;
    node.need("salt")?
        .shaped(|s| s.len() == 64 && is_hex(s), "64 lower case hex digits")?;
    Ok(digest(COMMITMENT, document))
}

pub(crate) fn is_purpose(text: &str) -> bool {
    text.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The bytes that base64url text without padding stands for (CAN-51).
#[must_use]
pub fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut held: u32 = 0;
    let mut bits: u32 = 0;
    for b in text.bytes() {
        let six = match b {
            b'A'..=b'Z' => b.wrapping_sub(b'A'),
            b'a'..=b'z' => b.wrapping_sub(b'a').wrapping_add(26),
            b'0'..=b'9' => b.wrapping_sub(b'0').wrapping_add(52),
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        held = held.wrapping_shl(6) | u32::from(six);
        bits = bits.wrapping_add(6);
        if bits >= 8 {
            bits = bits.wrapping_sub(8);
            out.push(held.wrapping_shr(bits).to_le_bytes()[0]);
            held &= 1u32.wrapping_shl(bits).wrapping_sub(1);
        }
    }
    (bits < 6 && held == 0).then_some(out)
}

pub(crate) fn base64url_of(node: &Node) -> Result<Vec<u8>> {
    from_base64url(node.text()?).ok_or_else(|| {
        Refusal::new(
            "base64url",
            node.at,
            "Write the bytes as base64url without padding and without unused bits.",
        )
    })
}
