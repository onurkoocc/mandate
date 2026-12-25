#![allow(clippy::unwrap_used)]

use std::time::Duration;

use mandate_net::settings::{Limits, Proxy, Root, Settings};
use mandate_runtime::Json;

use super::read;

const DER: &[u8] = b"made-up certificate";
const PEM: &str = "a comment\n-----BEGIN CERTIFICATE-----\nbWFkZS11cCBj\nZXJ0aWZpY2F0ZQ==\n-----END CERTIFICATE-----\n";

fn settings(text: &str) -> Result<Settings, String> {
    read(&Json::read(text.as_bytes()).unwrap())
}

#[test]
fn without_a_word_the_way_is_direct_and_nothing_private_is_reached() {
    assert_eq!(read(&Json::Null), Ok(Settings::default()));
    assert_eq!(settings("{}"), Ok(Settings::default()));
}

#[test]
fn what_a_person_sets_reaches_the_gate() {
    let digest = mandate_lang::canonical::raw_digest(DER);
    let folder = std::env::temp_dir();
    for (name, bytes) in [("der", DER), ("pem", PEM.as_bytes())] {
        let file = folder.join(format!("mandate-root-{}-{name}", std::process::id()));
        std::fs::write(&file, bytes).unwrap();
        let path = Json::Text(file.to_string_lossy().into_owned()).to_canonical();
        let found = settings(&format!(
            r#"{{"proxy":"http://proxy.example:8080",
                "private_hosts":["models.example"],
                "roots":[{{"digest":"{digest}","certificate":{path}}},{{"digest":"{digest}"}}],
                "limits":{{"reach_seconds":5,"answer_seconds":60,"request_bytes":2048,"answer_bytes":4096}}}}"#,
            digest = digest.as_str(),
        ));
        std::fs::remove_file(&file).unwrap();
        let root = |certificate| Root {
            digest: digest.as_str().to_owned(),
            certificate,
        };
        let wanted = Settings {
            proxy: Proxy::Http {
                host: "proxy.example".to_owned(),
                port: 8080,
            },
            roots: vec![root(Some(DER.to_vec())), root(None)],
            private_hosts: vec!["models.example".to_owned()],
            limits: Limits {
                reach: Duration::from_secs(5),
                answer: Duration::from_secs(60),
                request_bytes: 2048,
                answer_bytes: 4096,
            },
        };
        assert_eq!(found, Ok(wanted), "{name}");
    }
}

#[test]
fn a_proxy_is_an_address_or_a_script_that_is_not_run() {
    let proxy = |text: &str| settings(&format!(r#"{{"proxy":"{text}"}}"#)).map(|one| one.proxy);
    let http = |host: &str, port| {
        Ok(Proxy::Http {
            host: host.to_owned(),
            port,
        })
    };
    assert_eq!(proxy("script"), Ok(Proxy::Script));
    assert_eq!(proxy("http://10.0.0.1:3128/"), http("10.0.0.1", 3128));
    assert_eq!(proxy("http://[fd00::1]:3128"), http("fd00::1", 3128));
    for wrong in [
        "",
        "proxy.example:8080",
        "http://proxy.example",
        "http://proxy.example:0",
        "http://proxy.example:+80",
        "http://proxy.example:99999",
        "http://:8080",
        "http://fd00::1:3128",
        "https://proxy.example:8080",
        "socks5://proxy.example:8080",
        "http://proxy.example:8080/path",
        "http://a b:8080",
        "PAC",
    ] {
        let told = proxy(wrong).unwrap_err();
        assert!(told.contains("http://HOST:PORT"), "{wrong}: {told}");
    }
    let told = proxy("http://me:made-up@proxy.example:8080").unwrap_err();
    assert!(told.contains("password"), "{told}");
    assert!(!told.contains("made-up"), "{told}");
}

#[test]
fn a_slip_in_the_settings_is_named() {
    let digest = format!("sha256:{}", "0".repeat(64));
    let other = std::env::temp_dir().join(format!("mandate-other-{}", std::process::id()));
    std::fs::write(&other, DER).unwrap();
    let path = Json::Text(other.to_string_lossy().into_owned()).to_canonical();
    for (text, part) in [
        (r#""direct""#.to_owned(), "network"),
        (r#"{"proxies":"script"}"#.to_owned(), "proxies"),
        (r#"{"proxy":7}"#.to_owned(), "proxy"),
        (
            r#"{"private_hosts":"a.example"}"#.to_owned(),
            "private_hosts",
        ),
        (
            r#"{"private_hosts":["*.example"]}"#.to_owned(),
            "private_hosts",
        ),
        (
            r#"{"private_hosts":["https://a.example"]}"#.to_owned(),
            "private_hosts",
        ),
        (r#"{"private_hosts":[""]}"#.to_owned(), "private_hosts"),
        (
            r#"{"private_hosts":["a.example:443"]}"#.to_owned(),
            "private_hosts",
        ),
        (r#"{"private_hosts":[1]}"#.to_owned(), "private_hosts"),
        (r#"{"roots":{}}"#.to_owned(), "roots"),
        (r#"{"roots":[{"digest":"sha256:12"}]}"#.to_owned(), "digest"),
        (r#"{"roots":[{"certificate":"/a"}]}"#.to_owned(), "digest"),
        (
            format!(r#"{{"roots":[{{"digest":"{digest}","file":"/a"}}]}}"#),
            "file",
        ),
        (
            format!(r#"{{"roots":[{{"digest":"{digest}","certificate":1}}]}}"#),
            "certificate",
        ),
        (
            format!(r#"{{"roots":[{{"digest":"{digest}","certificate":"root.pem"}}]}}"#),
            "whole path",
        ),
        (
            format!(r#"{{"roots":[{{"digest":"{digest}","certificate":{path}}}]}}"#),
            "digest",
        ),
        (r#"{"limits":[]}"#.to_owned(), "limits"),
        (r#"{"limits":{"seconds":5}}"#.to_owned(), "seconds"),
        (
            r#"{"limits":{"reach_seconds":0}}"#.to_owned(),
            "reach_seconds",
        ),
        (
            r#"{"limits":{"answer_seconds":3601}}"#.to_owned(),
            "answer_seconds",
        ),
        (
            r#"{"limits":{"request_bytes":"many"}}"#.to_owned(),
            "request_bytes",
        ),
        (
            r#"{"limits":{"answer_bytes":1}}"#.to_owned(),
            "answer_bytes",
        ),
    ] {
        let told = settings(&text).unwrap_err();
        assert!(told.contains(part), "{text}: {told}");
    }
    std::fs::remove_file(&other).unwrap();
}
