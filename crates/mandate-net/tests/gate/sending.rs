use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use super::service::{OK, Service};
use super::world::{Fake, MODEL, ask, certificates, gate, model, permission, quick, refused, why};
use crate::gate::{Gate, Request};
use crate::outcome::{Kind, Route, Trust};
use crate::permission::Mode;
use crate::reach::{System, World};
use crate::settings::Settings;

#[test]
fn one_request_goes_to_the_endpoint_and_its_answer_comes_back() {
    let answer = b"HTTP/1.1 429 Too Many\r\nRetry-After: 7\r\nContent-Length: 2\r\n\r\nno";
    let service = Service::tls(certificates().server(true), answer);
    let world = model(&service);
    let gate = gate(Settings::default(), &world, certificates().store());
    let answer = gate.send(&permission(MODEL), &ask()).expect("an answer");
    assert_eq!((answer.status, answer.body.as_slice()), (429, &b"no"[..]));
    let retry = ("retry-after".to_owned(), "7".to_owned());
    assert!(answer.headers.contains(&retry));

    let request = service.received();
    assert!(request.starts_with("POST /v1/messages HTTP/1.1\r\n"));
    assert!(request.ends_with("\r\n\r\n{\"a\":1}"));
    let (head, _) = request.split_once("\r\n\r\n").expect("a head");
    let mut lines: Vec<String> = head.lines().skip(1).map(str::to_lowercase).collect();
    lines.sort();
    assert_eq!(
        lines,
        [
            "accept-encoding: identity",
            "accept: */*",
            "connection: close",
            "content-length: 7",
            "content-type: application/json",
            "host: model.example",
            "user-agent: mandate",
            "x-api-key: made-up",
        ]
    );
    assert_eq!(service.connections(), 1);
    assert_eq!(world.resolved(), ["model.example"]);
    assert_eq!(world.dialled(), ["93.184.215.14:443"]);
    let trace = answer.trace;
    assert_eq!(
        (trace.route, trace.trust),
        (Route::Direct, Some(Trust::Public))
    );
    assert_eq!(trace.address.as_deref(), Some("93.184.215.14:443"));
    assert!(trace.sent && trace.bytes_out > 300 && trace.bytes_in > 300);
}

#[test]
fn each_request_has_a_connection_of_its_own() {
    let service = Service::tls(certificates().server(true), OK);
    let world = model(&service);
    let gate = gate(Settings::default(), &world, certificates().store());
    for _ in 0..2 {
        assert!(gate.send(&permission(MODEL), &ask()).is_ok());
    }
    assert_eq!(service.connections(), 2);
    assert_eq!(world.resolved().len(), 2);
}

#[test]
fn a_program_of_this_computer_is_reached_without_a_name_service() {
    let service = Service::plain(OK);
    let world = Arc::new(Fake::default());
    world.door("127.0.0.1:11434", &service);
    let gate = gate(Settings::default(), &world, certificates().store());
    let tags = Request {
        body: None,
        path: "/api/tags",
        headers: &[],
        ..ask()
    };
    let local = permission("http://localhost:11434/v1");
    let answer = gate.send(&local, &tags).expect("an answer");
    assert_eq!(
        (answer.trace.route, answer.trace.trust),
        (Route::Local, None)
    );
    let request = service.received();
    assert!(request.starts_with("GET /api/tags HTTP/1.1\r\n"));
    assert!(request.to_lowercase().contains("host: localhost:11434\r\n"));
    assert!(!request.to_lowercase().contains("content-length"));

    let v6 = Service::plain(OK);
    let world = Arc::new(Fake::default());
    world.door("[::1]:80", &v6);
    let gate = super::world::gate(Settings::default(), &world, certificates().store());
    assert!(gate.send(&permission("http://localhost"), &tags).is_ok());
    assert!(gate.send(&permission("http://[::1]"), &tags).is_ok());
    assert!(world.resolved().is_empty());
    assert_eq!(world.dialled(), ["127.0.0.1:80", "[::1]:80", "[::1]:80"]);
}

#[test]
fn the_gate_of_this_computer_opens_nothing_until_it_sends() {
    let service = Service::plain(OK);
    let gate = Gate::new(Settings::default()).expect("a gate");
    assert_eq!(service.connections(), 0);
    let local = permission(&format!("http://{}", service.at));
    let answer = gate.send(&local, &ask()).expect("an answer");
    assert_eq!(answer.body, b"ok");
    assert_eq!(service.connections(), 1);
}

#[test]
fn the_name_service_of_this_computer_is_asked() {
    let found = System.resolve("localhost", Duration::from_secs(20));
    let found = found.expect("the hosts file");
    assert!(!found.is_empty());
    assert!(
        found
            .iter()
            .all(|ip| *ip == Ipv4Addr::LOCALHOST || *ip == Ipv6Addr::LOCALHOST)
    );
}

#[test]
fn a_permission_shows_what_it_is_for() {
    let permission = permission(MODEL);
    assert_eq!(permission.package(), "sha256:package");
    assert_eq!(permission.binding(), "sha256:binding");
    assert_eq!(permission.endpoint(), MODEL);
    assert_eq!(permission.mode(), Mode::Supervised);
    assert_eq!(permission.max_class(), ask().class);
}

#[test]
fn a_network_that_is_away_is_not_sent() {
    let world = Arc::new(Fake::default());
    let gate = gate(quick(), &world, certificates().store());
    let send = || why(gate.send(&permission(MODEL), &ask()));
    assert_eq!(send(), (Kind::NotSent, "name_unresolved"));
    world.name("model.example", &[]);
    assert_eq!(send(), (Kind::NotSent, "name_unresolved"));
    world.name("model.example", &["93.184.215.14", "93.184.215.15"]);
    assert_eq!(send(), (Kind::NotSent, "name_unresolved"));
    assert_eq!(send(), (Kind::NotSent, "unreachable"));
    assert_eq!(world.dialled(), ["93.184.215.14:443", "93.184.215.15:443"]);
    let literal = gate.send(&permission("https://10.0.0.1"), &ask());
    assert_eq!(why(literal), refused("address_private"));
}
