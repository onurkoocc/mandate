//! The one way out.

use std::fmt;
use std::sync::Arc;

use rustls::RootCertStore;

use crate::outcome::{Answer, Failure, Kind, Trace};
use crate::permission::{Class, Permission};
use crate::reach::{System, World};
use crate::settings::Settings;

/// What is asked of a service.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    /// `None` for a `GET`, the body for a `POST`.
    pub body: Option<&'a [u8]>,
    /// The path, from the first `/`. It is that of the endpoint or lies below
    /// it; on this computer it may be any.
    pub path: &'a str,
    /// The headers. Those that the connection needs are not taken.
    pub headers: &'a [(&'a str, &'a str)],
    /// The highest class of what the request carries.
    pub class: Class,
}

impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| *name).collect();
        f.debug_struct("Request")
            .field("path", &self.path)
            .field("headers", &names)
            .field("body", &self.body.map(<[u8]>::len))
            .field("class", &self.class)
            .finish()
    }
}

/// The gate. To make it opens nothing.
#[derive(Debug)]
pub struct Gate {
    settings: Settings,
    world: Box<dyn World>,
    public: Arc<RootCertStore>,
}

impl Gate {
    /// The gate of this computer.
    ///
    /// # Errors
    ///
    /// `root_digest` when a root's digest is not one, or not that of its
    /// certificate; `proxy` when the proxy's host is no name or address.
    pub fn new(settings: Settings) -> Result<Gate, &'static str> {
        let roots = webpki_roots::TLS_SERVER_ROOTS.to_vec();
        Gate::over(settings, Box::new(System), RootCertStore { roots })
    }

    pub(crate) fn over(
        settings: Settings,
        world: Box<dyn World>,
        public: RootCertStore,
    ) -> Result<Gate, &'static str> {
        Ok(Gate {
            settings,
            world,
            public: Arc::new(public),
        })
    }

    /// Sends one request over a connection of its own and waits for the whole
    /// answer. It follows no redirect and tries nothing twice.
    ///
    /// # Errors
    ///
    /// The [`Failure`], which says whether the request may have been carried
    /// out.
    pub fn send(&self, _: &Permission, _: &Request<'_>) -> Result<Answer, Failure> {
        let _ = (&self.settings, &self.world, &self.public);
        Err(Failure {
            kind: Kind::Refused,
            name: "unbuilt",
            trace: Trace::default(),
        })
    }
}
