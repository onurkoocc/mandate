use std::fmt::Write as _;

use mandate_runtime::{Date, Int, Json};
use sha2::{Digest, Sha256};

use crate::Error;

const SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const DAY: i64 = 86_400_000;

pub(crate) static NULL: Json = Json::Null;

pub(crate) fn sha(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Binary data in a document (CAN-51).
#[must_use]
pub fn base64url(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .chain([0, 0].iter())
            .take(3)
            .fold(0_u32, |word, byte| (word << 8) | u32::from(*byte));
        for shift in [18, 12, 6, 0]
            .into_iter()
            .take(chunk.len().saturating_add(1))
        {
            let index = usize::try_from((word >> shift) & 63).unwrap_or_default();
            text.push(char::from(ALPHABET.get(index).copied().unwrap_or(b'A')));
        }
    }
    text
}

pub(crate) fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let mut bytes = vec![];
    let (mut word, mut bits) = (0_u32, 0_u32);
    for letter in text.bytes() {
        let value = ALPHABET.iter().position(|known| *known == letter)?;
        word = ((word & 0xff) << 6) | u32::try_from(value).ok()?;
        bits = bits.saturating_add(6);
        if let Some(rest) = bits.checked_sub(8) {
            bits = rest;
            bytes.push(u8::try_from((word >> bits) & 0xff).ok()?);
        }
    }
    (base64url(&bytes) == text).then_some(bytes)
}

/// The digest of raw bytes (CAN-41).
#[must_use]
pub fn raw_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&sha(&[bytes])))
}

pub(crate) fn framed(document: &Json) -> Vec<u8> {
    format!("{}\n{}", text(document, "format"), document.to_canonical()).into_bytes()
}

/// The digest of a document (CAN-40).
#[must_use]
pub fn digest(document: &Json) -> String {
    raw_digest(&framed(document))
}

pub(crate) fn commitment(of: &str, salt: &str, value: &Json) -> String {
    digest(&object([
        ("format", word("mandate/commitment/1.0")),
        ("of", word(of)),
        ("salt", word(salt)),
        ("value", value.clone()),
    ]))
}

pub(crate) fn hmac(secret: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let pad = |with: u8| {
        let mut block = [with; 64];
        for (byte, key) in block.iter_mut().zip(secret) {
            *byte ^= key;
        }
        block
    };
    sha(&[&pad(0x5c), &sha(&[&pad(0x36), message])])
}

/// The keyed value of an operation (JNL-13) with `name` `operation`, or the
/// key that another system gets (JNL-14) with `idempotency`.
#[must_use]
pub fn operation_key(
    secret: &[u8; 32],
    name: &str,
    destination: &str,
    effect: &str,
    key: &str,
) -> String {
    let statement = object([
        ("destination", word(destination)),
        ("effect", word(effect)),
        ("format", word(&format!("mandate/{name}/1.0"))),
        ("key", word(key)),
    ]);
    format!("hmac-sha256:{}", hex(&hmac(secret, &framed(&statement))))
}

pub(crate) fn spki(key: &[u8; 32]) -> Vec<u8> {
    [&SPKI[..], &key[..]].concat()
}

pub(crate) fn word(text: &str) -> Json {
    Json::Text(text.to_owned())
}

pub(crate) fn number(n: i64) -> Json {
    Json::Number(n.to_string())
}

pub(crate) fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

pub(crate) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

pub(crate) fn get<'a>(value: &'a Json, name: &str) -> &'a Json {
    match value {
        Json::Object(members) => members.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

pub(crate) fn as_text(value: &Json) -> Option<&str> {
    match value {
        Json::Text(text) => Some(text),
        _ => None,
    }
}

pub(crate) fn text<'a>(value: &'a Json, name: &str) -> &'a str {
    as_text(get(value, name)).unwrap_or_default()
}

pub(crate) fn as_int(value: &Json) -> Option<i64> {
    match value {
        Json::Number(digits) => digits.parse().ok(),
        _ => None,
    }
}

pub(crate) fn int(value: &Json, name: &str) -> i64 {
    as_int(get(value, name)).unwrap_or_default()
}

pub(crate) fn is(value: &Json, name: &str) -> bool {
    get(value, name) == &Json::Bool(true)
}

pub(crate) fn list(value: &Json) -> &[Json] {
    match value {
        Json::List(items) => items,
        _ => &[],
    }
}

pub(crate) fn texts(value: &Json) -> Vec<&str> {
    list(value).iter().filter_map(as_text).collect()
}

pub(crate) fn members(value: &Json) -> impl Iterator<Item = (&str, &Json)> {
    let members = match value {
        Json::Object(members) => Some(members),
        _ => None,
    };
    members
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.as_str(), value))
}

pub(crate) fn deeper(value: &Json, than: usize) -> bool {
    let Some(rest) = than.checked_sub(1) else {
        return true;
    };
    match value {
        Json::List(items) => items.iter().any(|item| deeper(item, rest)),
        Json::Object(members) => members.values().any(|item| deeper(item, rest)),
        _ => false,
    }
}

fn epoch() -> Result<Date, Error> {
    Date::parse("1970-01-01").map_err(|_| Error::Host("clock_out_of_range"))
}

/// A point in time as a document writes it (CAN-29), from milliseconds since
/// 1970.
///
/// # Errors
///
/// `clock_out_of_range` outside the years 1 to 9999.
pub fn time_text(ms: i64) -> Result<String, Error> {
    let out = Error::Host("clock_out_of_range");
    let day = Int::new(ms.div_euclid(DAY)).ok_or(out.clone())?;
    let date = epoch()?.add_days(day).map_err(|_| out)?;
    let rest = ms.rem_euclid(DAY);
    Ok(format!(
        "{date}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    ))
}

/// The milliseconds since 1970 of a time in a document.
#[must_use]
pub fn time_ms(time: &str) -> Option<i64> {
    let part = |from: usize, to: usize| time.get(from..to)?.parse::<i64>().ok();
    let date = Date::parse(time.get(..10)?).ok()?;
    let days = mandate_runtime::days_between(epoch().ok()?, date).get();
    let (hours, minutes) = (part(11, 13)?, part(14, 16)?);
    let (seconds, ms) = (part(17, 19)?, part(20, 23)?);
    if hours > 23 || minutes > 59 || seconds > 59 {
        return None;
    }
    let minutes = hours.checked_mul(60)?.checked_add(minutes)?;
    let seconds = minutes.checked_mul(60)?.checked_add(seconds)?;
    let ms = seconds.checked_mul(1000)?.checked_add(ms)?;
    days.checked_mul(DAY)?.checked_add(ms)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_and_read_back() {
        for (ms, text) in [
            (0, "1970-01-01T00:00:00.000Z"),
            (-1, "1969-12-31T23:59:59.999Z"),
            (1_798_704_000_001, "2026-12-31T08:00:00.001Z"),
            (951_782_400_000, "2000-02-29T00:00:00.000Z"),
        ] {
            assert_eq!(time_text(ms).unwrap(), text);
            assert_eq!(time_ms(text), Some(ms));
        }
        assert_eq!(time_ms("2026-12-31T24:00:00.000Z"), None);
        assert!(time_text(i64::MAX).is_err());
    }

    #[test]
    fn the_keyed_values_are_those_of_the_vectors() {
        let stored = include_bytes!("../../../vectors/v1/journal/keyed.json");
        let stored = Json::read(stored).unwrap();
        let secret = sha(&[text(&stored, "words").as_bytes()]);
        let values = list(get(&stored, "values"));
        assert_eq!(values.len(), 2);
        for value in values {
            let s = get(value, "statement");
            let name = text(s, "format").split('/').nth(1).unwrap();
            let got = operation_key(
                &secret,
                name,
                text(s, "destination"),
                text(s, "effect"),
                text(s, "key"),
            );
            assert_eq!(got, text(value, "result"));
        }
    }

    #[test]
    fn base64url_has_no_padding() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(&[0xfb, 0xff, 0xff]), "-___");
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"\xfb\xff\xff\x00\x01"] {
            assert_eq!(from_base64url(&base64url(bytes)).as_deref(), Some(bytes));
        }
        for bad in ["Zh", "Z", "Zg==", "Zm+v"] {
            assert_eq!(from_base64url(bad), None, "{bad}");
        }
    }
}
