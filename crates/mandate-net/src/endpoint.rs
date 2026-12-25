use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use rustls::pki_types::ServerName;

const V4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const V6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);

#[derive(Debug)]
pub(crate) struct Endpoint {
    pub(crate) is_secure: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) authority: String,
    pub(crate) ip: Option<IpAddr>,
    pub(crate) local: &'static [IpAddr],
    path: String,
}

impl Endpoint {
    pub(crate) fn of(text: &str) -> Option<Endpoint> {
        let (scheme, rest) = text.split_once("://")?;
        let (authority, path) = match rest.find('/') {
            Some(at) => rest.split_at_checked(at)?,
            None => (rest, ""),
        };
        let path = path.strip_suffix('/').unwrap_or(path);
        let end = authority.rfind(']').map_or(0, |at| at.saturating_add(1));
        let (bracketed, rest) = authority.split_at_checked(end)?;
        let (name, port) = match rest.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (rest, None),
        };
        let (host, ip) = if bracketed.is_empty() {
            let host = name.to_ascii_lowercase();
            let ip = host.parse::<Ipv4Addr>().ok().map(IpAddr::V4);
            (host, ip)
        } else if name.is_empty() {
            let inner = bracketed.strip_prefix('[')?.strip_suffix(']')?;
            let ip = inner.parse::<Ipv6Addr>().ok()?;
            (ip.to_string(), Some(IpAddr::V6(ip)))
        } else {
            return None;
        };
        let local: &'static [IpAddr] = match (bracketed, name) {
            ("[::1]", _) => &[V6],
            (_, "localhost") => &[V4, V6],
            (_, "127.0.0.1") => &[V4],
            _ => &[],
        };
        let is_secure = match scheme {
            "https" => true,
            "http" if !local.is_empty() => false,
            _ => return None,
        };
        let port = match port {
            Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => port.parse().ok()?,
            Some(_) => return None,
            None if is_secure => 443,
            None => 80,
        };
        let is_named = is_host(&host)
            && ServerName::try_from(host.as_str()).is_ok()
            && (!local.is_empty() || !is_of_this_computer(&host));
        let fits = is_named && port != 0 && (path.is_empty() || is_plain(path));
        fits.then(|| Endpoint {
            is_secure,
            host,
            port,
            authority: authority.to_owned(),
            ip,
            local,
            path: path.to_owned(),
        })
    }

    pub(crate) fn takes(&self, path: &str) -> bool {
        let below = path.strip_prefix(self.path.as_str());
        is_plain(path)
            && (!self.local.is_empty()
                || below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    }
}

pub(crate) fn is_host(text: &str) -> bool {
    let name = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-');
    text.parse::<Ipv6Addr>().is_ok() || (!text.is_empty() && text.bytes().all(name))
}

fn is_of_this_computer(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    host == "localhost" || host.ends_with(".localhost")
}

fn is_plain(path: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~:@+".contains(&b);
    path.strip_prefix('/').is_some_and(|rest| {
        rest.split('/')
            .all(|part| !matches!(part, "" | "." | "..") && part.bytes().all(plain))
    })
}
