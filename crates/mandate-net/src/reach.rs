use std::fmt::Debug;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread::Builder;
use std::time::{Duration, Instant};

use rustls::client::Resumption;
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::addresses::{is_company, is_public};
use crate::endpoint::Endpoint;
use crate::outcome::{Kind, Route, Trace};
use crate::roots::{Judge, Judged};
use crate::settings::{Proxy, Settings};
use crate::wire::{Stop, Tally, Timed, refused};

pub(crate) trait World: Debug + Send + Sync {
    fn resolve(&self, host: &str, within: Duration) -> io::Result<Vec<IpAddr>>;

    fn dial(&self, to: SocketAddr, within: Duration) -> io::Result<TcpStream>;
}

#[derive(Debug)]
pub(crate) struct System;

impl World for System {
    fn resolve(&self, host: &str, within: Duration) -> io::Result<Vec<IpAddr>> {
        let (tell, told) = sync_channel(1);
        let host = host.to_owned();
        Builder::new().spawn(move || {
            let found = (host.as_str(), 0).to_socket_addrs();
            let _ = tell.send(found.map(|all| all.map(|one| one.ip()).collect()));
        })?;
        told.recv_timeout(within)
            .unwrap_or_else(|_| Err(ErrorKind::TimedOut.into()))
    }

    fn dial(&self, to: SocketAddr, within: Duration) -> io::Result<TcpStream> {
        TcpStream::connect_timeout(&to, within)
    }
}

const PROXY_HEAD: usize = 8 * 1024;

fn not_sent(name: &'static str) -> Stop {
    (Kind::NotSent, name)
}

pub(crate) struct Way<'a> {
    pub(crate) world: &'a dyn World,
    pub(crate) settings: &'a Settings,
    pub(crate) until: Instant,
    pub(crate) tally: &'a Arc<Tally>,
}

impl Way<'_> {
    pub(crate) fn open(&self, endpoint: &Endpoint, trace: &mut Trace) -> Result<Timed, Stop> {
        let port = endpoint.port;
        if !endpoint.local.is_empty() {
            trace.route = Route::Local;
            let tcp = self.dial(endpoint.local, port, trace);
            return tcp.ok_or(not_sent("unreachable"));
        }
        if let Some(ip) = endpoint.ip {
            self.check(&endpoint.host, &[ip])?;
        }
        match &self.settings.proxy {
            Proxy::Script => Err(refused("proxy_unsupported")),
            Proxy::Http { host, port } => {
                trace.route = Route::Proxy;
                let away = not_sent("proxy_unreachable");
                let all = match host.parse() {
                    Ok(ip) => vec![ip],
                    Err(_) => self.resolve(host).ok_or(away)?,
                };
                let mut tcp = self.dial(&all, *port, trace).ok_or(away)?;
                through(&mut tcp, endpoint)?;
                Ok(tcp)
            }
            Proxy::None => {
                let all = match endpoint.ip {
                    Some(ip) => vec![ip],
                    None => self
                        .resolve(&endpoint.host)
                        .ok_or(not_sent("name_unresolved"))?,
                };
                self.check(&endpoint.host, &all)?;
                let tcp = self.dial(&all, port, trace);
                tcp.ok_or(not_sent("unreachable"))
            }
        }
    }

    fn left(&self) -> Option<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    fn resolve(&self, host: &str) -> Option<Vec<IpAddr>> {
        let found = self.world.resolve(host, self.left()?).ok()?;
        (!found.is_empty()).then_some(found)
    }

    fn check(&self, host: &str, all: &[IpAddr]) -> Result<(), Stop> {
        let excepted = &self.settings.private_hosts;
        let is_excepted = excepted.iter().any(|one| one.eq_ignore_ascii_case(host));
        let may = |ip: &IpAddr| is_public(*ip) || (is_excepted && is_company(*ip));
        if all.iter().all(may) {
            Ok(())
        } else {
            Err(refused("address_private"))
        }
    }

    fn dial(&self, all: &[IpAddr], port: u16, trace: &mut Trace) -> Option<Timed> {
        for (at, ip) in all.iter().enumerate() {
            let others = u32::try_from(all.len().saturating_sub(at)).ok()?;
            let share = self.left()?.checked_div(others)?;
            let to = SocketAddr::new(*ip, port);
            if let Ok(tcp) = self.world.dial(to, share.max(Duration::from_millis(1))) {
                trace.address = Some(to.to_string());
                let _ = tcp.set_nodelay(true);
                return Some(Timed::new(tcp, self.until, self.tally.clone()));
            }
        }
        None
    }

    pub(crate) fn shield(
        &self,
        mut tcp: Timed,
        host: &str,
        public: &Arc<RootCertStore>,
        trace: &mut Trace,
    ) -> Result<Box<StreamOwned<ClientConnection, Timed>>, Stop> {
        let provider = Arc::new(default_provider());
        let judge = Arc::new(Judge {
            provider: provider.clone(),
            public: public.clone(),
            named: self.settings.roots.clone(),
            judged: Mutex::new(Judged::default()),
        });
        let unusable = refused("tls_refused");
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| unusable)?
            .dangerous()
            .with_custom_certificate_verifier(judge.clone())
            .with_no_client_auth();
        config.resumption = Resumption::disabled();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let name = ServerName::try_from(host.to_owned()).map_err(|_| refused("endpoint"))?;
        let mut tls = ClientConnection::new(Arc::new(config), name).map_err(|_| unusable)?;
        while tls.is_handshaking() {
            if let Err(error) = tls.complete_io(&mut tcp) {
                let judged = judge.judged();
                trace.offered_root.clone_from(&judged.offered);
                let is_tls = error.get_ref().is_some_and(|e| e.is::<rustls::Error>());
                return Err(match judged.refusal {
                    Some(name) => refused(name),
                    None if is_tls => unusable,
                    None => not_sent("tls_interrupted"),
                });
            }
        }
        trace.trust = judge.judged().trust;
        Ok(Box::new(StreamOwned::new(tls, tcp)))
    }
}

fn through(tcp: &mut Timed, endpoint: &Endpoint) -> Result<(), Stop> {
    let away = |_| not_sent("proxy_unreachable");
    let host = match endpoint.ip {
        Some(IpAddr::V6(ip)) => format!("[{ip}]"),
        _ => endpoint.host.clone(),
    };
    let to = format!("{host}:{}", endpoint.port);
    let head = format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n\r\n");
    tcp.write_all(head.as_bytes()).map_err(away)?;
    let mut answer = Vec::new();
    let mut byte = [0];
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() == PROXY_HEAD {
            return Err(refused("proxy_refused"));
        }
        tcp.read_exact(&mut byte).map_err(away)?;
        answer.extend_from_slice(&byte);
    }
    let status = answer
        .strip_prefix(b"HTTP/1.")
        .and_then(|rest| rest.get(1..5));
    match status {
        Some([b' ', b'2', _, _]) => Ok(()),
        Some(b" 407") => Err(refused("proxy_auth_required")),
        Some([b' ', b'5', _, _]) => Err(not_sent("proxy_unreachable")),
        _ => Err(refused("proxy_refused")),
    }
}
