//! What a person sets for this computer.

use std::time::Duration;

/// How this computer reaches the outside. The default is a direct way, the
/// roots of Mozilla and no private address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The proxy. It is never read from the environment.
    pub proxy: Proxy,
    /// The roots that are trusted beside those of Mozilla.
    pub roots: Vec<Root>,
    /// The hosts that may have an address of the company's own network. An
    /// address of this computer, of the link or of the metadata service of a
    /// cloud that this crate knows stays refused.
    pub private_hosts: Vec<String>,
    /// The limits of one request.
    pub limits: Limits,
}

/// The proxy between this computer and the outside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Proxy {
    /// None.
    #[default]
    None,
    /// An HTTP proxy that takes `CONNECT`.
    Http {
        /// Its name or address.
        host: String,
        /// Its port.
        port: u16,
    },
    /// A proxy that only a script (PAC, WPAD) knows. Nothing is sent then.
    Script,
}

/// A root that a person trusts by its digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    /// `sha256:` and the SHA-256 of the certificate in DER.
    pub digest: String,
    /// The certificate in DER, for a server that does not send its root.
    pub certificate: Option<Vec<u8>>,
}

/// The limits of one request. A time of more than a year counts as a year. The
/// path and the headers together have a fixed limit of 64 KiB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The time to find the address, to connect and to agree on TLS.
    pub reach: Duration,
    /// The time from the first byte of the request to the last of the answer.
    pub answer: Duration,
    /// The most bytes of a request's body.
    pub request_bytes: usize,
    /// The most bytes of an answer's body.
    pub answer_bytes: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            reach: Duration::from_secs(20),
            answer: Duration::from_secs(600),
            request_bytes: 1024 * 1024,
            answer_bytes: 8 * 1024 * 1024,
        }
    }
}
