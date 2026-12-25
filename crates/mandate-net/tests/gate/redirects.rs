use super::service::{OK, Service};
use super::world::{MODEL, ask, certificates, gate, model, permission, why};
use crate::gate::Request;
use crate::outcome::Kind;
use crate::settings::Settings;

#[test]
fn a_redirect_is_not_followed_and_the_request_counts_as_lost() {
    for status in [300, 301, 302, 303, 304, 307, 308] {
        for body in [None, ask().body] {
            for host in ["elsewhere.example", "model.example"] {
                let answer = format!(
                    "HTTP/1.1 {status} Moved\r\nLocation: https://{host}/v1/other\r\nContent-Length: 0\r\n\r\n"
                );
                let service = Service::tls(certificates().server(true), answer.as_bytes());
                let other = Service::tls(certificates().server(true), OK);
                let world = model(&service);
                world.name("elsewhere.example", &["93.184.215.15"]);
                world.door("93.184.215.15:443", &other);
                let gate = gate(Settings::default(), &world, certificates().store());
                let failed = gate.send(&permission(MODEL), &Request { body, ..ask() });
                assert_eq!(why(failed), (Kind::Lost, "model_redirected"), "{status}");
                assert_eq!((service.connections(), other.connections()), (1, 0));
                assert_eq!(world.resolved(), ["model.example"]);
                assert_eq!(world.dialled(), ["93.184.215.14:443"]);
            }
        }
    }
}
