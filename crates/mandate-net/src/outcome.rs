//! What came of a request.

use std::fmt;

/// An answer, whatever its status is.
#[derive(Clone, PartialEq, Eq)]
pub struct Answer {
    /// The status, never one of 300 to 399.
    pub status: u16,
    /// The headers, their names in small letters. One that is not text is
    /// left out.
    pub headers: Vec<(String, String)>,
    /// The body, complete. An answer whose end is not told, or whose body is
    /// still coded, is `answer_unreadable`.
    pub body: Vec<u8>,
    /// How it went.
    pub trace: Trace,
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer")
            .field("status", &self.status)
            .field("headers", &self.headers.len())
            .field("body", &self.body.len())
            .field("trace", &self.trace)
            .finish()
    }
}

/// Whether a request that failed may have been carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// No byte of the request left this computer. It may be tried again.
    NotSent,
    /// It will not pass until something is changed. No byte of the request left
    /// this computer, and nothing was carried out.
    Refused,
    /// The request left, in part at least, and no complete answer came, or one
    /// that points elsewhere. It may have been carried out.
    Lost,
}

/// Why there is no answer. It repeats nothing that the other side said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Whether the request may have been carried out.
    pub kind: Kind,
    /// The name of the reason.
    ///
    /// `NotSent`: `name_unresolved`, `unreachable`, `proxy_unreachable`,
    /// `tls_interrupted`.
    ///
    /// `Refused`: `endpoint`, `model_request`, `egress_class`, `egress_path`,
    /// `egress_spent`,
    /// `request_too_large`, `address_private`, `proxy_unsupported`,
    /// `proxy_auth_required`, `proxy_refused`, `tls_private_root`,
    /// `tls_certificate`, `tls_refused`.
    ///
    /// `Lost`: `answer_late`, `answer_too_large`, `answer_unreadable`,
    /// `connection_lost`, `model_redirected`.
    pub name: &'static str,
    /// How far it went.
    pub trace: Trace,
}

/// The way that a request took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    /// To a program of this computer.
    Local,
    /// Straight to the endpoint.
    #[default]
    Direct,
    /// Through the proxy of the settings.
    Proxy,
}

/// The root that the endpoint's certificate leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// One of Mozilla's.
    Public,
    /// One of the settings. Whoever holds its key can read what is sent.
    Private,
}

/// How a request went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    /// The way.
    pub route: Route,
    /// The address and port that were connected to: the proxy's behind a
    /// proxy.
    pub address: Option<String>,
    /// The root, once the certificate is accepted. `None` without TLS.
    pub trust: Option<Trust>,
    /// The digest of the last certificate that a server without a known root
    /// sent. A person compares it with what their company gave them.
    pub offered_root: Option<String>,
    /// Whether a byte of the request was handed over to be sent.
    pub sent: bool,
    /// All bytes that left, with those of the proxy and of TLS.
    pub bytes_out: u64,
    /// All bytes that came.
    pub bytes_in: u64,
}
