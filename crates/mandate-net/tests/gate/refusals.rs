use std::sync::Arc;

use super::service::{OK, Service};
use super::world::{MODEL, ask, certificates, gate, model, permission, refused, why};
use crate::gate::Request;
use crate::permission::Class;
use crate::settings::{Proxy, Settings};

struct Outside {
    service: Service,
    proxy: Service,
    world: Arc<super::world::Fake>,
}

impl Outside {
    fn new() -> Outside {
        let service = Service::tls(certificates().server(true), OK);
        let proxy = Service::plain(OK);
        let world = model(&service);
        world.name("proxy.example", &["10.0.0.5"]);
        world.door("10.0.0.5:3128", &proxy);
        Outside {
            service,
            proxy,
            world,
        }
    }

    fn holds(&self, endpoint: &str, request: &Request<'_>, name: &'static str) {
        for proxy in [
            Proxy::None,
            Proxy::Http {
                host: "proxy.example".to_owned(),
                port: 3128,
            },
        ] {
            let settings = Settings {
                proxy,
                ..Settings::default()
            };
            let gate = gate(settings, &self.world, certificates().store());
            let failure = gate.send(&permission(endpoint), request);
            let failure = failure.expect_err("no answer");
            assert_eq!((failure.trace.bytes_out, failure.trace.bytes_in), (0, 0));
            assert_eq!(why(Err(failure)), refused(name), "{endpoint} {request:?}");
        }
        assert!(self.world.is_untouched());
        assert_eq!(
            (self.service.connections(), self.proxy.connections()),
            (0, 0)
        );
    }
}

#[test]
fn what_the_permission_does_not_cover_opens_no_connection() {
    let outside = Outside::new();
    let above = Request {
        class: Class::Confidential,
        ..ask()
    };
    outside.holds(MODEL, &above, "egress_class");
    for path in [
        "",
        "v1/messages",
        "/",
        "/v2/messages",
        "/v10/messages",
        "/v1/../v2",
        "/v1/./messages",
        "/v1//messages",
        "/v1/%2e%2e/v2",
        "/v1/messages?key=made-up",
        "/v1/messages#a",
        "/v1/mess ages",
        "/v1/a\r\nb",
        "/v1\\..\\v2",
        "//elsewhere.example/v1",
        "/v1/ı",
    ] {
        outside.holds(MODEL, &Request { path, ..ask() }, "egress_path");
    }
}

#[test]
fn an_endpoint_that_the_lock_does_not_take_opens_no_connection() {
    let outside = Outside::new();
    for endpoint in [
        "",
        "model.example/v1",
        "http://model.example/v1",
        "HTTPS://model.example/v1",
        "ftp://model.example/v1",
        "https:///v1",
        "https://a@model.example/v1",
        "https://model.example:0/v1",
        "https://model.example:65536/v1",
        "https://model.example:/v1",
        "https://model.example:+443/v1",
        "https://model.example:443:443/v1",
        "https://model.example/v1?a",
        "https://model.example/v1#a",
        "https://model.example\\@elsewhere.example/v1",
        "https://model.example/v1/../v1",
        "https://mödel.example/v1",
        "https://[::1/v1",
        "https://[fe80::1%25eth0]/v1",
        "http://127.0.0.2/v1",
        "http://localhost.example/v1",
    ] {
        outside.holds(endpoint, &ask(), "endpoint");
    }
}

#[test]
fn a_request_that_could_become_another_opens_no_connection() {
    let outside = Outside::new();
    for headers in [
        [("host", "elsewhere.example")],
        [("Host", "elsewhere.example")],
        [("content-length", "0")],
        [("transfer-encoding", "chunked")],
        [("connection", "keep-alive")],
        [("proxy-authorization", "made-up")],
        [("cookie", "made-up")],
        [("referer", "made-up")],
        [("expect", "100-continue")],
        [("upgrade", "h2c")],
        [("te", "trailers")],
        [("trailer", "a")],
        [("keep-alive", "1")],
        [("accept-encoding", "gzip")],
        [("a b", "c")],
        [("", "c")],
        [("a", "b\r\nhost: elsewhere.example")],
        [("a", "b\0")],
    ] {
        let headers = &headers;
        outside.holds(MODEL, &Request { headers, ..ask() }, "model_request");
    }
    let body = vec![b'a'; Settings::default().limits.request_bytes + 1];
    let body = Some(body.as_slice());
    outside.holds(MODEL, &Request { body, ..ask() }, "request_too_large");
}
