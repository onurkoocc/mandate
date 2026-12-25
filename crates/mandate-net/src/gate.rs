//! The one way out.

use std::fmt;
use std::io::Read;
use std::sync::Arc;

use rustls::RootCertStore;
use ureq::config::Config;
use ureq::{Agent, Body, http};

use crate::endpoint::{Endpoint, is_host};
use crate::errand::{Errand, Listing, QuestionWriter};
use crate::outcome::{Answer, Failure, Kind, Trace};
use crate::permission::{Class, Permission};
use crate::reach::{System, Way, World};
use crate::roots;
use crate::settings::{Proxy, Settings};
use crate::wire::{Line, Nowhere, Once, Stop, Tally, Wire, after, lost, refused};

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
        if !settings.roots.iter().all(roots::is_sound) {
            return Err("root_digest");
        }
        if let Proxy::Http { host, .. } = &settings.proxy
            && !is_host(host)
        {
            return Err("proxy");
        }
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
    pub fn send(&self, permission: &Permission, request: &Request<'_>) -> Result<Answer, Failure> {
        self.pass(&permission.endpoint, permission.max_class, request)
    }

    /// Asks a program of this computer for the list of its models.
    ///
    /// # Errors
    ///
    /// As [`Gate::send`].
    pub fn list(&self, listing: &Listing) -> Result<Answer, Failure> {
        let request = Request {
            body: None,
            path: LIST,
            headers: &[],
            class: Class::Public,
        };
        self.pass(&listing.endpoint, Class::Public, &request)
    }

    /// Puts one question of a set, counted from 0, to the model that a person
    /// agreed to. `key` is that of the service, and the same for each question.
    ///
    /// # Errors
    ///
    /// As [`Gate::send`]; `egress_spent` when as many requests have left as
    /// the person agreed to, and `model_request` when there is no such question
    /// or the key is none or another one than before.
    pub fn carry<Q: QuestionWriter>(
        &self,
        errand: &Errand<Q>,
        number: usize,
        key: Option<&str>,
    ) -> Result<Answer, Failure> {
        let is_key = |key: &str| key.len() <= KEY && key.bytes().all(|b| b.is_ascii_graphic());
        let no = |(kind, name)| {
            let trace = Trace::default();
            Err(Failure { kind, name, trace })
        };
        let Some(left) = errand.left.get().checked_sub(1) else {
            return no(refused("egress_spent"));
        };
        let written = Some(key)
            .filter(|key| key.is_none_or(is_key))
            .and_then(|key| Q::write(number, &errand.target, key))
            .filter(|_| errand.is_its_key(key));
        let Some(written) = written else {
            return no(refused("model_request"));
        };
        let headers = written.headers.iter();
        let headers: Vec<_> = headers
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let request = Request {
            body: Some(&written.body),
            path: &written.path,
            headers: &headers,
            class: Class::Public,
        };
        let answer = self.pass(errand.target.endpoint(), Class::Public, &request);
        let is_sent = match &answer {
            Ok(_) => true,
            Err(failure) => failure.trace.sent,
        };
        if is_sent {
            errand.left.set(left);
        }
        answer
    }

    fn pass(
        &self,
        endpoint: &str,
        max_class: Class,
        request: &Request<'_>,
    ) -> Result<Answer, Failure> {
        let mut trace = Trace::default();
        let tally = Arc::new(Tally::default());
        let answer = self.exchange((endpoint, max_class), request, &mut trace, &tally);
        tally.tell(&mut trace);
        match answer {
            Ok((status, headers, body)) => Ok(Answer {
                status,
                headers,
                body,
                trace,
            }),
            Err((kind, name)) => Err(Failure { kind, name, trace }),
        }
    }

    fn exchange(
        &self,
        (endpoint, max_class): (&str, Class),
        request: &Request<'_>,
        trace: &mut Trace,
        tally: &Arc<Tally>,
    ) -> Result<Whole, Stop> {
        let limits = &self.settings.limits;
        let endpoint = Endpoint::of(endpoint).ok_or(refused("endpoint"))?;
        if request.class > max_class {
            return Err(refused("egress_class"));
        }
        if !endpoint.takes(request.path) {
            return Err(refused("egress_path"));
        }
        if head(request) > HEAD || request.body.map_or(0, <[u8]>::len) > limits.request_bytes {
            return Err(refused("request_too_large"));
        }
        let asked = written(&endpoint, request).ok_or(refused("model_request"))?;
        let wire = self.reach(&endpoint, trace, tally)?;
        let agent = Agent::with_parts(config(&endpoint), Once::of(wire), Nowhere);
        let answered = match request.body {
            Some(body) => agent.run(asked.map(|()| body)),
            None => agent.run(asked),
        };
        read(answered, endpoint.is_secure, limits.answer_bytes)
            .map_err(|error| fault(&error, tally))?
    }

    fn reach(
        &self,
        endpoint: &Endpoint,
        trace: &mut Trace,
        tally: &Arc<Tally>,
    ) -> Result<Wire, Stop> {
        let limits = &self.settings.limits;
        let way = Way {
            world: self.world.as_ref(),
            settings: &self.settings,
            until: after(limits.reach),
            tally,
        };
        let tcp = way.open(endpoint, trace)?;
        let line = if endpoint.is_secure {
            Line::Tls(way.shield(tcp, &endpoint.host, &self.public, trace)?)
        } else {
            Line::Plain(tcp)
        };
        Ok(Wire::new(line, after(limits.answer), tally.clone()))
    }
}

type Whole = (u16, Vec<(String, String)>, Vec<u8>);

const RESERVED: &[&str] = &[
    "accept-encoding",
    "connection",
    "content-length",
    "cookie",
    "expect",
    "host",
    "keep-alive",
    "referer",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

const HEAD: usize = 64 * 1024;
const KEY: usize = 1024;
const LIST: &str = "/api/tags";

fn head(request: &Request<'_>) -> usize {
    let lines = request.headers.iter();
    lines.fold(request.path.len(), |sum, (name, value)| {
        let line = name.len().saturating_add(value.len()).saturating_add(4);
        sum.saturating_add(line)
    })
}

fn written(endpoint: &Endpoint, request: &Request<'_>) -> Option<http::Request<()>> {
    let scheme = if endpoint.is_secure { "https" } else { "http" };
    let method = if request.body.is_some() {
        "POST"
    } else {
        "GET"
    };
    let uri = format!("{scheme}://{}{}", endpoint.authority, request.path);
    let mut asked = http::Request::builder().method(method).uri(uri);
    for (name, value) in request.headers {
        let small = name.to_ascii_lowercase();
        if RESERVED.contains(&small.as_str()) || small.starts_with("proxy-") {
            return None;
        }
        asked = asked.header(*name, *value);
    }
    asked.header("connection", "close").body(()).ok()
}

fn config(endpoint: &Endpoint) -> Config {
    Agent::config_builder()
        .https_only(endpoint.is_secure)
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .max_idle_connections(0)
        .user_agent("mandate")
        .accept_encoding("identity")
        .build()
}

fn is_readable(answer: &http::Response<Body>, is_secure: bool) -> bool {
    let headers = answer.headers();
    let is = |name: &str, coding: &str| {
        let mut values = headers.get_all(name).iter();
        values.all(|value| value.as_bytes().eq_ignore_ascii_case(coding.as_bytes()))
    };
    if !is("content-encoding", "identity") || !is("transfer-encoding", "chunked") {
        return false;
    }
    match headers.get_all("transfer-encoding").iter().count() {
        0 => {
            is_secure
                || headers.contains_key("content-length")
                || answer.status() == http::StatusCode::NO_CONTENT
        }
        1 => answer.version() == http::Version::HTTP_11,
        _ => false,
    }
}

fn read(
    answered: Result<http::Response<Body>, ureq::Error>,
    is_secure: bool,
    most: usize,
) -> Result<Result<Whole, Stop>, ureq::Error> {
    let mut answer = answered?;
    if answer.status().is_redirection() {
        return Ok(Err(lost("model_redirected")));
    }
    if !is_readable(&answer, is_secure) {
        return Ok(Err(lost("answer_unreadable")));
    }
    let headers = answer.headers().iter().filter_map(|(name, value)| {
        let value = value.to_str().ok()?;
        Some((name.as_str().to_owned(), value.to_owned()))
    });
    let headers = headers.collect();
    let status = answer.status().as_u16();
    let reader = answer.body_mut().with_config().limit(u64::MAX).reader();
    let past = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let mut body = Vec::new();
    let _ = reader.take(past).read_to_end(&mut body)?;
    if body.len() > most {
        return Ok(Err(lost("answer_too_large")));
    }
    Ok(Ok((status, headers, body)))
}

fn fault(error: &ureq::Error, tally: &Tally) -> Stop {
    use ureq::Error::{BadUri, Http, LargeResponseHeader, Protocol};
    let is_sent = tally.is_sent();
    match error {
        Http(_) | BadUri(_) | Protocol(_) if !is_sent => refused("model_request"),
        _ if !is_sent => (Kind::NotSent, "unreachable"),
        _ if tally.is_late() => lost("answer_late"),
        LargeResponseHeader(..) => lost("answer_too_large"),
        Http(_) | Protocol(_) => lost("answer_unreadable"),
        _ => lost("connection_lost"),
    }
}
