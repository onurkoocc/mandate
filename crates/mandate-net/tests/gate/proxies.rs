use std::env::{current_exe, var};
use std::io::{Read, Write, copy};
use std::net::{Shutdown, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::thread::spawn;

use super::service::{OK, Service, take};
use super::world::{Fake, MODEL, ask, certificates, gate, model, permission, quick, refused, why};
use crate::gate::Gate;
use crate::outcome::{Kind, Route};
use crate::settings::{Proxy, Settings};

fn behind(settings: Settings, proxy: &Service) -> (Gate, Arc<Fake>) {
    let world = Arc::new(Fake::default());
    world.name("proxy.example", &["10.0.0.5"]);
    world.door("10.0.0.5:3128", proxy);
    let settings = Settings {
        proxy: Proxy::Http {
            host: "proxy.example".to_owned(),
            port: 3128,
        },
        ..settings
    };
    let gate = gate(settings, &world, certificates().store());
    (gate, world)
}

#[test]
fn the_proxy_of_the_settings_gets_the_name_and_nothing_else() {
    let service = Service::tls(certificates().server(true), OK);
    let to = service.at;
    let proxy = Service::raw(move |mut near, kept| {
        take(&mut near, kept);
        let mut far = TcpStream::connect(to).expect("the service");
        let _ = near.write_all(b"HTTP/1.1 200 Connection established\r\nA: b\r\n\r\n");
        let mut back = (
            far.try_clone().expect("a copy"),
            near.try_clone().expect("a copy"),
        );
        spawn(move || {
            let _ = copy(&mut back.0, &mut back.1);
            let _ = back.1.shutdown(Shutdown::Write);
        });
        let _ = copy(&mut near, &mut far);
    });
    let (gate, world) = behind(Settings::default(), &proxy);
    let answer = gate.send(&permission(MODEL), &ask()).expect("an answer");
    assert_eq!(answer.trace.route, Route::Proxy);
    assert_eq!(answer.trace.address.as_deref(), Some("10.0.0.5:3128"));
    assert_eq!(
        proxy.received(),
        "CONNECT model.example:443 HTTP/1.1\r\nHost: model.example:443\r\n\r\n"
    );
    assert!(service.received().contains("made-up"));
    assert_eq!(world.resolved(), ["proxy.example"]);
    assert_eq!(world.dialled(), ["10.0.0.5:3128"]);
}

#[test]
fn a_proxy_that_does_not_connect_gets_no_byte_of_the_request() {
    let cases: [(&[u8], Kind, &str); 9] = [
        (
            b"HTTP/1.1 407 No\r\n\r\n",
            Kind::Refused,
            "proxy_auth_required",
        ),
        (b"HTTP/1.1 403 No\r\n\r\n", Kind::Refused, "proxy_refused"),
        (
            b"HTTP/1.1 302 No\r\nLocation: http://a\r\n\r\n",
            Kind::Refused,
            "proxy_refused",
        ),
        (
            b"HTTP/1.1 502 No\r\n\r\n",
            Kind::NotSent,
            "proxy_unreachable",
        ),
        (
            b"HTTP/1.1 504 No\r\n\r\n",
            Kind::NotSent,
            "proxy_unreachable",
        ),
        (b"", Kind::NotSent, "proxy_unreachable"),
        (b"HTTP/1.1 200 OK\r\n", Kind::NotSent, "proxy_unreachable"),
        (b"SSH-2.0-made-up\r\n\r\n", Kind::Refused, "proxy_refused"),
        (b"HTTP/1.1 200 OK\r\n\r\n", Kind::NotSent, "tls_interrupted"),
    ];
    for (answer, kind, name) in cases {
        let proxy = Service::plain(answer);
        let (gate, _) = behind(quick(), &proxy);
        let failure = gate.send(&permission(MODEL), &ask()).expect_err("no");
        assert_eq!(failure.trace.route, Route::Proxy);
        assert_eq!(why(Err(failure)), (kind, name));
        assert!(!proxy.received().contains("made-up"));
        assert_eq!(proxy.connections(), 1);
    }
    let endless = Service::raw(|mut tcp, _| {
        while tcp
            .write_all(b"HTTP/1.1 200 OK\r\nA: aaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            .is_ok()
        {}
    });
    let (gate, _) = behind(Settings::default(), &endless);
    let failed = gate.send(&permission(MODEL), &ask());
    assert_eq!(why(failed), refused("proxy_refused"));
    let silent = Service::raw(|mut tcp, _| {
        let _ = tcp.read_to_end(&mut Vec::new());
    });
    let (gate, _) = behind(quick(), &silent);
    let failed = gate.send(&permission(MODEL), &ask());
    assert_eq!(why(failed), (Kind::NotSent, "proxy_unreachable"));
}

#[test]
fn a_proxy_that_is_away_is_not_gone_around() {
    let service = Service::tls(certificates().server(true), OK);
    let world = model(&service);
    let settings = Settings {
        proxy: Proxy::Http {
            host: "proxy.example".to_owned(),
            port: 3128,
        },
        ..Settings::default()
    };
    let gate = gate(settings, &world, certificates().store());
    let send = || why(gate.send(&permission(MODEL), &ask()));
    assert_eq!(send(), (Kind::NotSent, "proxy_unreachable"));
    world.name("proxy.example", &["10.0.0.5"]);
    assert_eq!(send(), (Kind::NotSent, "proxy_unreachable"));
    assert_eq!(world.dialled(), ["10.0.0.5:3128"]);
    assert_eq!(service.connections(), 0);
}

#[test]
fn a_private_address_is_refused_before_the_proxy_too() {
    let proxy = Service::plain(OK);
    let (gate, world) = behind(Settings::default(), &proxy);
    let failed = gate.send(&permission("https://169.254.169.254/v1"), &ask());
    assert_eq!(why(failed), refused("address_private"));
    assert!(world.is_untouched());
}

#[test]
fn a_program_of_this_computer_is_never_reached_through_a_proxy() {
    let proxy = Service::plain(OK);
    let service = Service::plain(OK);
    let (gate, world) = behind(Settings::default(), &proxy);
    world.door("127.0.0.1:11434", &service);
    let answer = gate.send(&permission("http://127.0.0.1:11434"), &ask());
    assert_eq!(answer.expect("an answer").trace.route, Route::Local);
    assert_eq!((proxy.connections(), service.connections()), (0, 1));
}

#[test]
fn a_proxy_that_only_a_script_knows_is_refused() {
    let service = Service::tls(certificates().server(true), OK);
    let world = model(&service);
    let settings = Settings {
        proxy: Proxy::Script,
        ..Settings::default()
    };
    let gate = gate(settings, &world, certificates().store());
    let failed = gate.send(&permission(MODEL), &ask());
    assert_eq!(why(failed), refused("proxy_unsupported"));
    assert!(world.is_untouched());
}

#[test]
fn a_proxy_without_a_usable_name_is_no_setting() {
    for host in ["", "a b", "http://proxy.example", "a\r\nb", "a@b"] {
        let settings = Settings {
            proxy: Proxy::Http {
                host: host.to_owned(),
                port: 3128,
            },
            ..Settings::default()
        };
        assert_eq!(Gate::new(settings).err(), Some("proxy"), "{host}");
    }
}

const CHILD: &str = "MANDATE_NET_CHILD";

#[test]
fn a_proxy_of_the_environment_is_not_taken() {
    let service = Service::tls(certificates().server(true), OK);
    let world = model(&service);
    let gate = gate(Settings::default(), &world, certificates().store());
    assert!(gate.send(&permission(MODEL), &ask()).is_ok());
    assert_eq!(world.dialled(), ["93.184.215.14:443"]);
    if var(CHILD).is_ok() {
        assert!(var("HTTPS_PROXY").is_ok());
        return;
    }
    let proxy = Service::plain(OK);
    let address = format!("http://{}", proxy.at);
    let mut child = Command::new(current_exe().expect("this test"));
    child.args([
        "--exact",
        "tests::proxies::a_proxy_of_the_environment_is_not_taken",
    ]);
    for name in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        child.env(name, &address);
    }
    let ended = child.env(CHILD, "1").output().expect("a child");
    assert!(ended.status.success());
    assert!(String::from_utf8_lossy(&ended.stdout).contains("1 passed"));
    assert_eq!(proxy.connections(), 0);
}
