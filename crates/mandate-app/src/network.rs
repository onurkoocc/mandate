use std::path::Path;
use std::time::Duration;

use mandate_lang::canonical::from_base64url;
use mandate_net::gate::Gate;
use mandate_net::settings::{Limits, Proxy, Root, Settings};
use mandate_runtime::Json;

use crate::json::{NULL, as_text, get, int, members};

const LONGEST_SECONDS: i64 = 3600;
const FEWEST_BYTES: i64 = 1024;
const MOST_BYTES: i64 = 64 << 20;
const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

type Read<T> = Result<T, String>;

fn known(json: &Json, place: &str, names: &[&str]) -> Read<()> {
    if !matches!(json, Json::Object(_) | Json::Null) {
        return Err(format!("{place} is no object"));
    }
    match members(json).find(|(name, _)| !names.contains(name)) {
        Some((name, _)) => Err(format!("{name:?} is not a member of {place}")),
        None => Ok(()),
    }
}

fn each<'j>(json: &'j Json, name: &str) -> Read<&'j [Json]> {
    match get(json, name) {
        Json::Null => Ok(&[]),
        Json::List(all) => Ok(all),
        _ => Err(format!("{name} of network is no list")),
    }
}

/// The member `network` of settings.json, or what is wrong with it. The text
/// never holds a value, which could be a password.
pub(crate) fn read(network: &Json) -> Read<Settings> {
    let names = ["limits", "private_hosts", "proxy", "roots"];
    known(network, "network", &names)?;
    let hosts = each(network, "private_hosts")?.iter().map(host);
    let roots = each(network, "roots")?.iter().map(root);
    let settings = Settings {
        proxy: proxy(get(network, "proxy"))?,
        roots: roots.collect::<Read<_>>()?,
        private_hosts: hosts.collect::<Read<_>>()?,
        limits: limits(get(network, "limits"))?,
    };
    match Gate::new(settings.clone()) {
        Ok(_) => Ok(settings),
        Err("root_digest") => Err(
            "the digest of a root is not `sha256:` with 64 small hexadecimal digits, or not that of its certificate"
                .to_owned(),
        ),
        Err(_) => Err(wrong_proxy()),
    }
}

fn wrong_proxy() -> String {
    "proxy is neither \"script\" nor an address like http://HOST:PORT".to_owned()
}

fn proxy(json: &Json) -> Read<Proxy> {
    if json == &NULL {
        return Ok(Proxy::None);
    }
    let text = as_text(json).ok_or_else(wrong_proxy)?;
    if text == "script" {
        return Ok(Proxy::Script);
    }
    if text.contains('@') {
        return Err("proxy holds a name or a password, which is not supported".to_owned());
    }
    let read = || {
        let place = text.strip_prefix("http://")?;
        let place = place.strip_suffix('/').unwrap_or(place);
        let (host, port) = place.rsplit_once(':')?;
        let inner = host.strip_prefix('[').and_then(|one| one.strip_suffix(']'));
        if inner.is_none() && host.contains(':') {
            return None;
        }
        let is_number = port.bytes().all(|b| b.is_ascii_digit());
        let port = port.parse().ok().filter(|port| is_number && *port != 0)?;
        let host = inner.unwrap_or(host).to_owned();
        Some(Proxy::Http { host, port })
    };
    read().ok_or_else(wrong_proxy)
}

/// Whether the gate takes a text for a host, by the check of a proxy's.
fn is_host(text: &str) -> bool {
    let proxy = Proxy::Http {
        host: text.to_owned(),
        port: 1,
    };
    let settings = Settings {
        proxy,
        ..Settings::default()
    };
    Gate::new(settings).is_ok()
}

fn host(json: &Json) -> Read<String> {
    let host = as_text(json).map(str::to_owned);
    host.filter(|host| is_host(host)).ok_or_else(|| {
        "private_hosts holds something else than the name or address of a host".to_owned()
    })
}

fn root(json: &Json) -> Read<Root> {
    known(json, "a root", &["certificate", "digest"])?;
    let digest = as_text(get(json, "digest")).ok_or("a root has no digest")?;
    let certificate = match get(json, "certificate") {
        Json::Null => None,
        path => Some(certificate(as_text(path).unwrap_or_default())?),
    };
    Ok(Root {
        digest: digest.to_owned(),
        certificate,
    })
}

fn certificate(path: &str) -> Read<Vec<u8>> {
    if !Path::new(path).is_absolute() {
        return Err("certificate of a root is not the whole path of a file".to_owned());
    }
    let bytes = std::fs::read(path)
        .map_err(|error| format!("the certificate of a root cannot be read: {error}"))?;
    let Some(text) = std::str::from_utf8(&bytes)
        .ok()
        .filter(|t| t.contains(BEGIN))
    else {
        return Ok(bytes);
    };
    let coded = text
        .split_once(BEGIN)
        .and_then(|(_, rest)| rest.split_once(END));
    let coded = coded.map_or("", |(coded, _)| coded);
    let coded = coded.replace('+', "-").replace('/', "_");
    let coded = coded.replace(['=', '\r', '\n', ' '], "");
    from_base64url(&coded).ok_or_else(|| "the certificate of a root is damaged".to_owned())
}

fn limits(json: &Json) -> Read<Limits> {
    let names = [
        "answer_bytes",
        "answer_seconds",
        "reach_seconds",
        "request_bytes",
    ];
    known(json, "limits", &names)?;
    let count = |name: &str, least: i64, most: i64| match get(json, name) {
        Json::Null => Ok(None),
        _ => int(json, name)
            .filter(|n| (least..=most).contains(n))
            .map(i64::unsigned_abs)
            .map(Some)
            .ok_or_else(|| format!("{name} is no whole number from {least} to {most}")),
    };
    let time = |name, usual| {
        let seconds = count(name, 1, LONGEST_SECONDS)?;
        Ok::<_, String>(seconds.map_or(usual, Duration::from_secs))
    };
    let size = |name, usual| {
        let bytes = count(name, FEWEST_BYTES, MOST_BYTES)?;
        let bytes = bytes.and_then(|bytes| usize::try_from(bytes).ok());
        Ok::<_, String>(bytes.unwrap_or(usual))
    };
    let usual = Limits::default();
    Ok(Limits {
        reach: time("reach_seconds", usual.reach)?,
        answer: time("answer_seconds", usual.answer)?,
        request_bytes: size("request_bytes", usual.request_bytes)?,
        answer_bytes: size("answer_bytes", usual.answer_bytes)?,
    })
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
