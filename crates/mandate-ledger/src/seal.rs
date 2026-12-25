use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::Error;

const NONCE: usize = 24;
const TAG: usize = 16;

pub(crate) const SEALED_SECRET: usize = NONCE + 32 + TAG;

/// The key that the payloads and the secret of one ledger are sealed under.
/// The ledger draws it once, when it is made, and never keeps it: whoever opens
/// the ledger gives it. `{:?}` does not show it, and its bytes are overwritten
/// when it is dropped.
pub struct Key(Box<[u8; 32]>);

impl Key {
    /// The key of these bytes, or `None` when they are not 32.
    #[must_use]
    pub fn new(bytes: &[u8]) -> Option<Key> {
        Some(Key(Box::new(bytes.try_into().ok()?)))
    }

    /// The bytes themselves, for the store that keeps them.
    #[must_use]
    pub fn expose(&self) -> &[u8; 32] {
        &self.0
    }

    pub(crate) fn draw() -> Result<Key, Error> {
        let mut key = Key(Box::new([0; 32]));
        getrandom::fill(&mut key.0[..]).map_err(|_| Error::Host("no_random"))?;
        Ok(key)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}

/// How a ledger is opened.
#[derive(Clone, Copy, Debug)]
pub enum Access<'k> {
    /// A ledger that is not sealed: whoever can read the file reads the
    /// payloads.
    Plain,
    /// A sealed ledger and its key.
    Key(&'k Key),
    /// A sealed ledger whose key is lost. The events can be read, and exported
    /// with the payloads withheld. A payload, a write and the value of an
    /// operation are refused as `payload_key_lost`.
    KeyLost,
}

pub(crate) enum Seal {
    Plain,
    Key(XChaCha20Poly1305),
    Lost,
}

impl Seal {
    pub(crate) fn of(access: Access<'_>) -> Seal {
        match access {
            Access::Plain => Seal::Plain,
            Access::Key(key) => Seal::Key(XChaCha20Poly1305::new(key.expose().into())),
            Access::KeyLost => Seal::Lost,
        }
    }

    pub(crate) fn is_lost(&self) -> bool {
        matches!(self, Seal::Lost)
    }

    /// The bytes to store: a new nonce and the sealed value. `bound` has to be
    /// the same when they are opened.
    pub(crate) fn close(&self, bound: &str, value: Vec<u8>) -> Result<Vec<u8>, Error> {
        let cipher = match self {
            Seal::Plain => return Ok(value),
            Seal::Key(cipher) => cipher,
            Seal::Lost => return Err(Error::KeyLost),
        };
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce).map_err(|_| Error::Host("no_random"))?;
        let with = Payload {
            msg: &value,
            aad: bound.as_bytes(),
        };
        let sealed = cipher.encrypt(&XNonce::from(nonce), with);
        let sealed = sealed.map_err(|_| Error::refused("too_large"))?;
        Ok([&nonce[..], &sealed].concat())
    }

    /// The value of stored bytes, or `None` when they are not what was stored
    /// here under this key.
    pub(crate) fn open(&self, bound: &str, stored: Vec<u8>) -> Result<Option<Vec<u8>>, Error> {
        let cipher = match self {
            Seal::Plain => return Ok(Some(stored)),
            Seal::Key(cipher) => cipher,
            Seal::Lost => return Err(Error::KeyLost),
        };
        let Some((nonce, sealed)) = stored.split_first_chunk::<NONCE>() else {
            return Ok(None);
        };
        let with = Payload {
            msg: sealed,
            aad: bound.as_bytes(),
        };
        Ok(cipher.decrypt(&XNonce::from(*nonce), with).ok())
    }
}

pub(crate) fn of_secret(ledger: &str) -> String {
    format!("mandate/ledger/secret/1\n{ledger}")
}

/// What a sealed payload is bound to, so that no row takes the place of
/// another.
pub(crate) fn of_payload(ledger: &str, commit: &str, of: &str, class: &str) -> String {
    format!("mandate/ledger/payload/1\n{ledger}\n{commit}\n{of}\n{class}")
}

const SALT: usize = 64;

pub(crate) fn pack(salt: &str, value: &str, data: Option<&[u8]>) -> Vec<u8> {
    let size = u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes();
    let has_data = [u8::from(data.is_some())];
    [
        salt.as_bytes(),
        &size,
        value.as_bytes(),
        &has_data,
        data.unwrap_or_default(),
    ]
    .concat()
}

pub(crate) fn unpack(body: &[u8]) -> Option<(String, String, Option<Vec<u8>>)> {
    let (salt, rest) = body.split_at_checked(SALT)?;
    let (size, rest) = rest.split_first_chunk::<8>()?;
    let size = usize::try_from(u64::from_be_bytes(*size)).ok()?;
    let (value, rest) = rest.split_at_checked(size)?;
    let data = match rest.split_first()? {
        (0, []) => None,
        (1, data) => Some(data.to_vec()),
        _ => return None,
    };
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
    Some((text(salt)?, text(value)?, data))
}
