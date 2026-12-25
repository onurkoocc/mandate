use std::time::Duration;

use rustls::RootCertStore;

use super::certificates::Certificates;
use super::service::{OK, Service};
use super::world::{MODEL, ask, certificates, gate, model, permission, refused, why};
use crate::gate::Gate;
use crate::outcome::{Answer, Failure, Trust};
use crate::settings::{Limits, Root, Settings};

fn mozilla() -> RootCertStore {
    RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    }
}

fn send(service: &Service, roots: Vec<Root>) -> Result<Answer, Failure> {
    let settings = Settings {
        roots,
        limits: Limits {
            reach: Duration::from_secs(5),
            ..Limits::default()
        },
        ..Settings::default()
    };
    let gate = gate(settings, &model(service), mozilla());
    gate.send(&permission(MODEL), &ask())
}

fn root(made: &Certificates, with_certificate: bool) -> Vec<Root> {
    vec![Root {
        digest: made.root_digest(),
        certificate: with_certificate.then(|| made.root.to_vec()),
    }]
}

#[test]
fn a_root_that_nobody_named_gets_no_byte_of_the_request() {
    let made = certificates();
    let service = Service::tls(made.server(true), OK);
    let failure = send(&service, Vec::new()).expect_err("no answer");
    assert_eq!(failure.trace.offered_root, Some(made.root_digest()));
    assert_eq!(failure.trace.trust, None);
    assert_eq!(why(Err(failure)), refused("tls_private_root"));
    assert_eq!(service.connections(), 1);
    assert_eq!(service.received(), "");
}

#[test]
fn a_root_that_a_person_named_is_taken_and_told() {
    let made = certificates();
    let service = Service::tls(made.server(true), OK);
    let answer = send(&service, root(&made, false)).expect("an answer");
    assert_eq!(answer.trace.trust, Some(Trust::Private));

    let bare = Service::tls(made.server(false), OK);
    let failed = send(&bare, root(&made, false));
    assert_eq!(why(failed), refused("tls_private_root"));
    assert_eq!(bare.received(), "");
    let answer = send(&bare, root(&made, true)).expect("an answer");
    assert_eq!(answer.trace.trust, Some(Trust::Private));
}

#[test]
fn a_named_root_forgives_nothing_else() {
    for made in [
        Certificates::of("elsewhere.example"),
        Certificates::until("model.example", 2020),
    ] {
        let service = Service::tls(made.server(true), OK);
        for with_certificate in [false, true] {
            let failed = send(&service, root(&made, with_certificate));
            assert_eq!(why(failed), refused("tls_certificate"));
        }
        assert_eq!(service.received(), "");
    }
    let other = Root {
        digest: format!("sha256:{}", "0".repeat(64)),
        certificate: None,
    };
    let service = Service::tls(certificates().server(true), OK);
    let failed = send(&service, vec![other]);
    assert_eq!(why(failed), refused("tls_private_root"));
    assert_eq!(service.received(), "");
}

#[test]
fn a_public_root_stays_public_beside_a_named_one() {
    let made = certificates();
    let service = Service::tls(made.server(true), OK);
    let settings = Settings {
        roots: root(&made, true),
        ..Settings::default()
    };
    let gate = gate(settings, &model(&service), made.store());
    let answer = gate.send(&permission(MODEL), &ask()).expect("an answer");
    assert_eq!(answer.trace.trust, Some(Trust::Public));
}

#[test]
fn a_root_without_its_own_digest_is_no_setting() {
    let made = certificates();
    let own = made.root_digest();
    let hex = own.trim_start_matches("sha256:").to_owned();
    let other = format!("sha256:{}", "0".repeat(64));
    for (digest, certificate) in [
        (String::new(), None),
        (hex.clone(), None),
        (format!("sha256:{}", hex.to_uppercase()), None),
        (format!("sha256:{}", &hex[1..]), None),
        (other, Some(made.root.to_vec())),
    ] {
        let settings = Settings {
            roots: vec![Root {
                digest,
                certificate,
            }],
            ..Settings::default()
        };
        assert_eq!(Gate::new(settings).err(), Some("root_digest"));
    }
}

#[test]
fn a_service_that_does_not_speak_tls_gets_no_byte_of_the_request() {
    let service = Service::raw(|mut tcp, _| {
        let _ = std::io::Write::write_all(&mut tcp, b"HTTP/1.1 400 Bad Request\r\n\r\n");
        let _ = std::io::Read::read_to_end(&mut tcp, &mut Vec::new());
    });
    assert_eq!(why(send(&service, Vec::new())), refused("tls_refused"));
}
