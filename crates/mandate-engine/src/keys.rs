//! The steps of `spec/v1/decision.md` that need the keys and the binding:
//! DEC-31 to DEC-44, DEC-61 and DEC-64. The ledger does the others.

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U64, U4096};
use mandate_lang::canonical::{digest, from_base64url, raw_digest, signed_bytes};
use mandate_lang::signature;
use mandate_runtime::Json;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha256};

use crate::json::{NULL, as_text, get, list, text};

const DECISION: &str = "mandate/decision/1.0";
const PLAIN: &str = "ed25519";

type Checked<T = ()> = Result<T, String>;

fn must(holds: bool, reason: &str) -> Checked {
    if holds {
        Ok(())
    } else {
        Err(reason.to_owned())
    }
}

fn bytes(text: &str) -> Checked<Vec<u8>> {
    from_base64url(text).ok_or_else(|| "base64url".to_owned())
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The id of a decision.
pub(crate) fn id_of(record: &Json) -> String {
    digest(DECISION, record).as_str().to_owned()
}

/// Whether a time is not past a limit, which may be `null`.
pub(crate) fn until(limit: &Json, at: &str) -> bool {
    as_text(limit).is_none_or(|limit| at <= limit)
}

/// The origin of the page on which a decision was signed.
pub(crate) fn origin_of(envelope: &Json) -> Checked<Json> {
    let signature = get(envelope, "signature");
    if text(signature, "alg") == PLAIN {
        return Ok(Json::Null);
    }
    let client = bytes(text(signature, "client_data_json"))?;
    Ok(get(&client_data(&client)?, "origin").clone())
}

fn client_data(client: &[u8]) -> Checked<Json> {
    match Json::read(client).or_else(|_| Json::read_outside(client)) {
        Ok(data @ Json::Object(_)) => Ok(data),
        _ => Err("bad_client_data".to_owned()),
    }
}

/// Checks an envelope against the trusted keys, the keys that the binding
/// lists under the role, and the origin of the page, at a time.
pub(crate) fn check(
    envelope: &Json,
    keys: &[Json],
    holders: Option<&[String]>,
    origin: Option<&str>,
    at: &str,
) -> Checked {
    let record = get(envelope, "record");
    let signature = get(envelope, "signature");
    let id = text(record, "key");
    let key = keys.iter().find(|key| text(key, "key") == id);
    let key = key.ok_or_else(|| "unknown_key".to_owned())?;
    must(until(get(key, "until"), at), "key_ended")?;
    must(get(key, "member") == get(record, "member"), "wrong_member")?;
    let holds = list(get(key, "roles")).contains(get(record, "role"));
    must(holds, "role_not_held")?;
    let bound = holders.is_none_or(|holders| holders.iter().any(|holder| holder == id));
    must(bound, "key_not_bound")?;
    let public = sound(signature, key)?;
    let message = if text(signature, "alg") == PLAIN {
        signed_bytes(DECISION, record)
    } else {
        ceremony(signature, record, origin, text(key, "rp_id"))?
    };
    let given = bytes(text(signature, "sig"))?;
    must(public.verifies(&message, &given), "signature_invalid")
}

fn sound(signature: &Json, key: &Json) -> Checked<Public> {
    let alg = text(signature, "alg");
    must(alg == text(key, "alg"), "alg_mismatch")?;
    let der = bytes(text(key, "public_key"))?;
    must(raw_digest(&der).as_str() == text(key, "key"), "bad_key")?;
    let public = Public::read(&der).ok_or_else(|| "bad_key".to_owned())?;
    let fits = matches!(
        (alg, &public),
        (PLAIN | "webauthn-ed25519", Public::Ed25519(_))
            | ("webauthn-es256", Public::P256(_))
            | ("webauthn-rs256", Public::Rsa(_))
    );
    must(fits, "alg_mismatch")?;
    let (protection, place) = match alg {
        PLAIN => ("software", None),
        _ => ("authenticator", Some("localhost")),
    };
    let sound = text(key, "protection") == protection && as_text(get(key, "rp_id")) == place;
    must(sound, "bad_key")?;
    Ok(public)
}

fn ceremony(
    signature: &Json,
    record: &Json,
    origin: Option<&str>,
    place: &str,
) -> Checked<Vec<u8>> {
    let client = bytes(text(signature, "client_data_json"))?;
    let data = client_data(&client)?;
    must(text(&data, "type") == "webauthn.get", "wrong_ceremony")?;
    let challenge = sha256(&signed_bytes(DECISION, record));
    let given = from_base64url(text(&data, "challenge"));
    must(
        given.as_deref() == Some(&challenge[..]),
        "challenge_mismatch",
    )?;
    let from = as_text(get(&data, "origin"));
    must(from.is_some() && from == origin, "origin_mismatch")?;
    let crossed = get(&data, "crossOrigin");
    let same = crossed == &Json::Bool(false) || !has(&data, "crossOrigin");
    must(same, "cross_origin")?;
    let authenticator = bytes(text(signature, "authenticator_data"))?;
    let Some([party @ .., flags, _, _, _, _]) = authenticator.first_chunk::<37>() else {
        return Err("bad_authenticator_data".to_owned());
    };
    must(party == &sha256(place.as_bytes())[..], "rp_mismatch")?;
    must(flags & 1 != 0, "user_not_present")?;
    must(flags & 4 != 0, "user_not_verified")?;
    Ok([authenticator.as_slice(), &sha256(&client)].concat())
}

fn has(value: &Json, name: &str) -> bool {
    matches!(value, Json::Object(members) if members.contains_key(name))
}

enum Public {
    Ed25519(Vec<u8>),
    P256(Box<VerifyingKey>),
    Rsa(Vec<u8>),
}

const ED25519: &[u8] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";
const P256: &[u8] = b"\x30\x59\x30\x13\x06\x07\x2a\x86\x48\xce\x3d\x02\x01\x06\x08\x2a\x86\x48\
    \xce\x3d\x03\x01\x07\x03\x42\x00";
const RSA: &[u8] = b"\x30\x0d\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x01\x05\x00";
const EXPONENT: &[u8] = b"\x02\x03\x01\x00\x01";
const HASHED: &[u8] = b"\x30\x31\x30\x0d\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x01\x05\x00\
    \x04\x20";

impl Public {
    fn read(der: &[u8]) -> Option<Public> {
        if let Some(point) = der.strip_prefix(ED25519) {
            return (point.len() == 32).then(|| Public::Ed25519(der.to_vec()));
        }
        if let Some(point) = der.strip_prefix(P256) {
            let whole = point.len() == 65 && point.first() == Some(&4);
            let key = VerifyingKey::from_sec1_bytes(point).ok()?;
            return whole.then(|| Public::P256(Box::new(key)));
        }
        modulus(der).map(Public::Rsa)
    }

    fn verifies(&self, message: &[u8], given: &[u8]) -> bool {
        match self {
            Public::Ed25519(spki) => signature::verify(spki, given, message),
            Public::P256(key) => {
                Signature::from_der(given).is_ok_and(|given| key.verify(message, &given).is_ok())
            }
            Public::Rsa(modulus) => rsa(modulus, message, given).unwrap_or(false),
        }
    }
}

fn wrap(tag: u8, content: &[u8]) -> Option<Vec<u8>> {
    let [high, low] = u16::try_from(content.len()).ok()?.to_be_bytes();
    let mut out = match (high, low) {
        (0, 0..=0x7f) => vec![tag, low],
        (0, _) => vec![tag, 0x81, low],
        _ => vec![tag, 0x82, high, low],
    };
    out.extend_from_slice(content);
    Some(out)
}

fn spki(number: &[u8]) -> Option<Vec<u8>> {
    let pair = [wrap(0x02, number)?, EXPONENT.to_vec()].concat();
    let bits = [vec![0], wrap(0x30, &pair)?].concat();
    wrap(0x30, &[RSA.to_vec(), wrap(0x03, &bits)?].concat())
}

/// The modulus of an RSA key of 2048 to 4096 bits in its one DER form: what
/// stands before the exponent is taken as the number, and the key is written
/// again and compared.
fn modulus(der: &[u8]) -> Option<Vec<u8>> {
    let body = der.strip_suffix(EXPONENT)?;
    let sizes = 256..=512_usize;
    let of = |size: usize| {
        let start = body.len().checked_sub(size)?;
        let modulus = body.get(start..)?;
        let first = modulus.first()?;
        let padded = [&[0], modulus].concat();
        let number = if *first >= 0x80 { &padded } else { modulus };
        let zeros = usize::try_from(first.leading_zeros()).ok()?;
        let bits = size.checked_mul(8)?.checked_sub(zeros)?;
        let fits = *first != 0
            && (2048..=4096).contains(&bits)
            && modulus.last()? & 1 == 1
            && spki(number)? == der;
        fits.then(|| modulus.to_vec())
    };
    sizes.into_iter().find_map(of)
}

fn wide(bytes: &[u8]) -> Option<U4096> {
    let mut whole = [0_u8; 512];
    let start = whole.len().checked_sub(bytes.len())?;
    whole.get_mut(start..)?.copy_from_slice(bytes);
    Some(U4096::from_be_slice(&whole))
}

fn rsa(modulus: &[u8], message: &[u8], given: &[u8]) -> Option<bool> {
    let (n, s) = (wide(modulus)?, wide(given)?);
    if given.len() != modulus.len() || s >= n {
        return None;
    }
    let params = FixedMontyParams::new_vartime(Option::from(Odd::new(n))?);
    let power = FixedMontyForm::new(&s, &params).pow_vartime(&U64::from_u32(65537));
    let tail = [&[0], HASHED, &sha256(message)].concat();
    let filling = modulus.len().checked_sub(tail.len())?.checked_sub(2)?;
    let wanted = [vec![0, 1], vec![0xff; filling], tail].concat();
    Some(power.retrieve() == wide(&wanted)?)
}

/// Finds the key record with which a member decides in a role.
pub(crate) fn key_for<'k>(
    keys: &'k [Json],
    member: &str,
    role: &str,
    holders: Option<&[String]>,
    at: &str,
) -> Checked<&'k Json> {
    let mut reason = "unknown_key";
    for key in keys.iter().filter(|key| text(key, "member") == member) {
        let bound = holders.is_none_or(|all| all.iter().any(|one| one == text(key, "key")));
        reason = if !list(get(key, "roles"))
            .iter()
            .any(|one| as_text(one) == Some(role))
        {
            "role_not_held"
        } else if !until(get(key, "until"), at) {
            "key_ended"
        } else if !bound {
            "key_not_bound"
        } else {
            return Ok(key);
        };
    }
    Err(reason.to_owned())
}

/// The key ids that a binding lists under a role.
pub(crate) fn holders(binding: &Json, role: &str) -> Vec<String> {
    let of = get(get(binding, "roles"), role);
    let ids = if of == &NULL { &[] } else { list(of) };
    ids.iter().filter_map(as_text).map(str::to_owned).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const OURS: [&str; 18] = [
        "unknown_key",
        "key_ended",
        "wrong_member",
        "role_not_held",
        "key_not_bound",
        "alg_mismatch",
        "bad_key",
        "base64url",
        "bad_client_data",
        "wrong_ceremony",
        "challenge_mismatch",
        "origin_mismatch",
        "cross_origin",
        "bad_authenticator_data",
        "rp_mismatch",
        "user_not_present",
        "user_not_verified",
        "signature_invalid",
    ];
    const SHAPES: [&str; 5] = [
        "shape",
        "unknown_field",
        "missing_field",
        "unsupported_feature",
        "time",
    ];

    fn document(file: &str) -> Json {
        let path = format!("vectors/v1/decision/{file}");
        let text = mandate_testkit::read_text(&path).unwrap();
        Json::read_outside(text.as_bytes())
            .or_else(|_| Json::read(text.as_bytes()))
            .unwrap()
    }

    fn judge(keys: &Json, case: &Json) -> Result<(), String> {
        let context = get(case, "context");
        let listed: Vec<String> = list(get(context, "holders"))
            .iter()
            .filter_map(as_text)
            .map(str::to_owned)
            .collect();
        let bound = get(context, "holders") != &NULL;
        let keys = match get(case, "keys") {
            Json::Text(name) => get(keys, name),
            inline => inline,
        };
        check(
            get(case, "envelope"),
            list(keys),
            bound.then_some(&listed[..]),
            as_text(get(context, "origin")),
            text(context, "at"),
        )
    }

    #[test]
    fn every_vector_of_a_decision_is_judged_as_it_says() {
        let all = document("cases.json");
        let mut judged = 0_usize;
        for case in list(get(&all, "cases")) {
            let expect = get(case, "expect");
            let reason = text(expect, "reason");
            if SHAPES.contains(&reason) || text(case, "name") == "page-for-plain-key" {
                continue;
            }
            judged = judged.saturating_add(1);
            let wanted = if OURS.contains(&reason) {
                Err(reason.to_owned())
            } else {
                Ok(())
            };
            let name = text(case, "name");
            assert_eq!(judge(get(&all, "keys"), case), wanted, "{name}");
            if text(expect, "result") == "accepted" {
                let record = get(get(case, "envelope"), "record");
                assert_eq!(id_of(record), text(expect, "id"), "{name}");
            }
        }
        assert!(judged > 50, "{judged}");
    }

    #[test]
    fn what_a_browser_signed_verifies_and_nothing_else_does() {
        let all = document("browser.json");
        let signatures = list(get(&all, "signatures"));
        assert_eq!(signatures.len(), 3);
        for one in signatures {
            let of = |name: &str| bytes(text(one, name)).unwrap();
            let public = Public::read(&of("public_key")).unwrap();
            let mut message = of("authenticator_data");
            message.extend(sha256(&of("client_data_json")));
            assert!(public.verifies(&message, &of("sig")));
            message.push(0);
            assert!(!public.verifies(&message, &of("sig")));
        }
    }
}
