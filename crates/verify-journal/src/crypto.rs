use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U64, U4096};
use curve25519_dalek::edwards::{CompressedEdwardsY, EdwardsPoint};
use curve25519_dalek::scalar::Scalar;
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha256, Sha512};

use crate::fault::{Check, fault, must};
use crate::value::Value;

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn raw_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&sha256(bytes)))
}

pub(crate) fn signed_bytes(document: &Value) -> Vec<u8> {
    format!("{}\n{document}", document.get("format").str()).into_bytes()
}

pub(crate) fn digest(document: &Value) -> String {
    raw_digest(&signed_bytes(document))
}

pub(crate) fn commitment(purpose: &str, salt: &str, value: &Value) -> String {
    digest(&Value::object([
        ("format", Value::from("mandate/commitment/1.0")),
        ("of", Value::from(purpose)),
        ("salt", Value::from(salt)),
        ("value", value.clone()),
    ]))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub(crate) fn base64url(text: &str) -> Check<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    for chunk in text.as_bytes().chunks(4) {
        let mut bits = 0_u32;
        for at in 0..4 {
            let digit = match chunk.get(at) {
                Some(byte) => ALPHABET.iter().position(|b| b == byte),
                None => Some(0),
            };
            let digit = digit.and_then(|d| u32::try_from(d).ok());
            bits = (bits << 6) | digit.ok_or(fault("base64url"))?;
        }
        let [_, bytes @ ..] = bits.to_be_bytes();
        let length = chunk.len().saturating_sub(1);
        let (kept, unused) = bytes.split_at_checked(length).ok_or(fault("base64url"))?;
        must(length > 0 && unused.iter().all(|b| *b == 0), "base64url")?;
        out.extend_from_slice(kept);
    }
    Ok(out)
}

pub(crate) fn to_base64url(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let bits = (0..3).fold(0_u32, |bits, at| {
            (bits << 8) | chunk.get(at).copied().map_or(0, u32::from)
        });
        for at in 0..=chunk.len() {
            let shift = [18_u32, 12, 6, 0].get(at).copied().unwrap_or_default();
            let digit = usize::try_from((bits >> shift) & 63).ok();
            let letter = digit.and_then(|d| ALPHABET.get(d));
            out.extend(letter.map(|byte| char::from(*byte)));
        }
    }
    out
}

#[derive(Clone, Debug)]
pub(crate) enum Key {
    Ed25519([u8; 32]),
    P256(Box<VerifyingKey>),
    Rsa(Vec<u8>),
}

const ED25519: &[u8] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";
const P256: &[u8] = b"\x30\x59\x30\x13\x06\x07\x2a\x86\x48\xce\x3d\x02\x01\x06\x08\x2a\x86\x48\
    \xce\x3d\x03\x01\x07\x03\x42\x00";
const RSA: &[u8] = b"\x30\x0d\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x01\x05\x00";
const EXPONENT: &[u8] = b"\x02\x03\x01\x00\x01";

impl Key {
    pub(crate) fn from_spki(der: &[u8]) -> Check<Self> {
        if let Some(point) = der.strip_prefix(ED25519) {
            let point = point.try_into().map_err(|_| fault("bad_key"))?;
            return Ok(Self::Ed25519(point));
        }
        if let Some(point) = der.strip_prefix(P256) {
            must(point.len() == 65 && point.starts_with(b"\x04"), "bad_key")?;
            let key = VerifyingKey::from_sec1_bytes(point).map_err(|_| fault("bad_key"))?;
            return Ok(Self::P256(Box::new(key)));
        }
        rsa_modulus(der).map(Self::Rsa).ok_or(fault("bad_key"))
    }

    pub(crate) fn verify(&self, message: &[u8], signature: &[u8]) -> Check {
        let valid = match self {
            Self::Ed25519(key) => ed25519(key, message, signature),
            Self::P256(key) => {
                Signature::from_der(signature).is_ok_and(|s| key.verify(message, &s).is_ok())
            }
            Self::Rsa(modulus) => rsa(modulus, message, signature).is_some(),
        };
        must(valid, "signature_invalid")
    }
}

fn element(der: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (first, rest) = der.split_first()?;
    let (length, rest) = rest.split_first()?;
    let (length, rest) = match length {
        0..=0x7f => (usize::from(*length), rest),
        0x81 => {
            let (length, rest) = rest.split_first()?;
            (usize::from(*length), rest)
        }
        0x82 => {
            let (length, rest) = rest.split_first_chunk::<2>()?;
            (usize::from(u16::from_be_bytes(*length)), rest)
        }
        _ => return None,
    };
    (*first == tag).then(|| rest.split_at_checked(length))?
}

fn wrap(tag: u8, content: &[u8]) -> Option<Vec<u8>> {
    let length = u16::try_from(content.len()).ok()?;
    let [high, low] = length.to_be_bytes();
    let mut out = match length {
        0..=0x7f => vec![tag, low],
        0x80..=0xff => vec![tag, 0x81, low],
        _ => vec![tag, 0x82, high, low],
    };
    out.extend_from_slice(content);
    Some(out)
}

fn rsa_modulus(der: &[u8]) -> Option<Vec<u8>> {
    let (body, _) = element(der, 0x30)?;
    let (bits, _) = element(body.strip_prefix(RSA)?, 0x03)?;
    let (pair, _) = element(bits.strip_prefix(b"\x00")?, 0x30)?;
    let (number, _) = element(pair, 0x02)?;
    let modulus = number.strip_prefix(b"\x00").unwrap_or(number);

    let pair = [wrap(0x02, number)?, EXPONENT.to_vec()].concat();
    let bits = [vec![0], wrap(0x30, &pair)?].concat();
    let body = [RSA.to_vec(), wrap(0x03, &bits)?].concat();
    let positive = number.len() > modulus.len() && modulus.first()? >= &0x80
        || number.len() == modulus.len() && modulus.first()? < &0x80;
    let odd = modulus.last()? & 1 == 1;
    let size = modulus.len().checked_mul(8)?;
    let size = u32::try_from(size)
        .ok()?
        .checked_sub(modulus.first()?.leading_zeros())?;
    let fits = (2048..=4096).contains(&size) && positive && odd;
    (fits && wrap(0x30, &body)? == der).then(|| modulus.to_vec())
}

fn ed25519(key: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    let point = |bytes: &[u8; 32]| -> Option<EdwardsPoint> {
        let point = CompressedEdwardsY(*bytes).decompress_rfc8032()?;
        (!point.is_small_order()).then_some(point)
    };
    let verified = || -> Option<bool> {
        let (r, s) = signature.split_first_chunk::<32>()?;
        let s = Option::<Scalar>::from(Scalar::from_canonical_bytes(s.try_into().ok()?))?;
        let a = point(key)?;
        point(r)?;
        let hash = Sha512::new().chain_update(r).chain_update(key);
        let hash: [u8; 64] = hash.chain_update(message).finalize().into();
        let k = Scalar::from_bytes_mod_order_wide(&hash);
        let minus_a = std::ops::Neg::neg(a);
        let expected = EdwardsPoint::vartime_double_scalar_mul_basepoint(&k, &minus_a, &s);
        Some(expected.compress().to_bytes() == *r)
    };
    verified().unwrap_or(false)
}

const SHA256_INFO: &[u8] = b"\x30\x31\x30\x0d\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x01\x05\x00\
    \x04\x20";

fn wide(bytes: &[u8]) -> Option<U4096> {
    let mut whole = [0_u8; 512];
    let start = whole.len().checked_sub(bytes.len())?;
    whole.get_mut(start..)?.copy_from_slice(bytes);
    Some(U4096::from_be_slice(&whole))
}

fn rsa(modulus: &[u8], message: &[u8], signature: &[u8]) -> Option<()> {
    let (n, s) = (wide(modulus)?, wide(signature)?);
    if signature.len() != modulus.len() || s >= n {
        return None;
    }
    let params = FixedMontyParams::new_vartime(Option::from(Odd::new(n))?);
    let power = FixedMontyForm::new(&s, &params).pow_vartime(&U64::from_u32(65537));
    let tail = [&[0], SHA256_INFO, &sha256(message)].concat();
    let filling = modulus.len().checked_sub(tail.len())?.checked_sub(2)?;
    let wanted = [vec![0, 1], vec![0xff; filling], tail].concat();
    (power.retrieve() == wide(&wanted)?).then_some(())
}
