use std::fmt::Write as _;

use ed25519_compact::{KeyPair, Noise, Seed};
use mandate_ir::{Map, Value, canonicalize};
use sha2::{Digest, Sha256};

const SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub(crate) const RP_ID: &str = "localhost";
pub(crate) const ORIGIN: &str = "http://localhost:56091";

pub(crate) fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

pub(crate) fn base64url(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .chain([0, 0].iter())
            .take(3)
            .fold(0_u32, |word, byte| (word << 8) | u32::from(*byte));
        let digits = chunk.len().saturating_add(1);
        for shift in [18, 12, 6, 0].into_iter().take(digits) {
            let index = usize::try_from((word >> shift) & 63).unwrap_or_default();
            text.push(char::from(ALPHABET.get(index).copied().unwrap_or(b'A')));
        }
    }
    text
}

/// The digest of a document, CAN-40.
pub(crate) fn digest(document: &Value) -> String {
    let format = document
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let message = format!("{format}\n{}", canonicalize(document));
    format!("sha256:{}", hex(&sha(message.as_bytes())))
}

/// The key of a made-up person.
pub(crate) struct Key {
    pair: KeyPair,
    pub(crate) alg: String,
    counter: u32,
}

impl Key {
    pub(crate) fn of(person: &str, alg: &str, counter: u32) -> Key {
        let seed = sha(format!("made-up {person}").as_bytes());
        Key {
            pair: KeyPair::from_seed(Seed::new(seed)),
            alg: alg.to_owned(),
            counter,
        }
    }

    fn spki(&self) -> Vec<u8> {
        [&SPKI[..], &self.pair.pk[..]].concat()
    }

    pub(crate) fn public(&self) -> String {
        base64url(&self.spki())
    }

    pub(crate) fn id(&self) -> String {
        format!("sha256:{}", hex(&sha(&self.spki())))
    }

    /// The public key and the signature over some bytes.
    pub(crate) fn sign(&self, bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        (self.spki(), self.pair.sk.sign(bytes, None).to_vec())
    }

    /// The envelope of `record`. Another `turn` gives another signature that
    /// is as valid.
    pub(crate) fn envelope(&self, record: &Value, turn: u8) -> Value {
        let format = record
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let message = format!("{format}\n{}", canonicalize(record)).into_bytes();
        let sign = |bytes: &[u8]| {
            let noise = Noise::new([turn; 16]);
            Value::from(base64url(&self.pair.sk.sign(bytes, Some(noise))[..]))
        };
        let mut signature = vec![("alg".to_owned(), Value::from(self.alg.as_str()))];
        if self.alg == "ed25519" {
            signature.push(("sig".to_owned(), sign(&message)));
        } else {
            let challenge = base64url(&sha(&message));
            let client = format!(
                r#"{{"type":"webauthn.get","challenge":"{challenge}","origin":"{ORIGIN}","crossOrigin":false}}"#
            );
            let data = [
                &sha(RP_ID.as_bytes())[..],
                &[5],
                &self.counter.to_be_bytes()[..],
            ]
            .concat();
            let signed = [&data[..], &sha(client.as_bytes())[..]].concat();
            signature.push(("sig".to_owned(), sign(&signed)));
            signature.push((
                "authenticator_data".to_owned(),
                Value::from(base64url(&data)),
            ));
            signature.push((
                "client_data_json".to_owned(),
                Value::from(base64url(client.as_bytes())),
            ));
        }
        let signature: Map = signature.into_iter().collect();
        let envelope: Map = [
            ("record", record.clone()),
            ("signature", Value::from(signature)),
        ]
        .into_iter()
        .collect();
        Value::from(envelope)
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, base64url, hex, sha};
    use ed25519_compact::Signature;
    use mandate_ir::{Value, canonicalize};
    use mandate_testkit::parse_json;

    #[test]
    fn bytes_are_written_as_base64url_without_padding() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(&[0xfb, 0xff, 0xfe]), "-__-");
        assert!(hex(&sha(b"abc")).starts_with("ba7816bf"));
    }

    #[test]
    fn another_signature_over_the_same_record_is_valid_too() {
        let key = Key::of("ana", "ed25519", 0);
        let record = parse_json(br#"{"format":"mandate/decision/1.0"}"#).unwrap_or(Value::Null);
        let message = format!("mandate/decision/1.0\n{}", canonicalize(&record));
        let made: Vec<_> = [1, 2]
            .map(|turn| {
                key.pair
                    .sk
                    .sign(&message, Some(super::Noise::new([turn; 16])))
            })
            .to_vec();
        assert_ne!(made.first(), made.last());
        for signature in made {
            let signature = Signature::from_slice(&signature[..]);
            assert!(signature.is_ok_and(|s| key.pair.pk.verify(&message, &s).is_ok()));
        }
        assert_ne!(
            canonicalize(&key.envelope(&record, 1)),
            canonicalize(&key.envelope(&record, 2))
        );
    }
}
