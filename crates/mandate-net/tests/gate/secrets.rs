use super::service::Service;
use super::world::{ask, certificates, quick, send_to};

#[test]
fn what_is_printed_holds_nothing_of_the_request_or_the_answer() {
    for answer in [
        "HTTP/1.1 401 made-up\r\nmade-up: made-up\r\nContent-Length: 7\r\n\r\nmade-up",
        "HTTP/1.1 302 made-up\r\nLocation: https://made-up/\r\nContent-Length: 7\r\n\r\nmade-up",
        "HTTP/1.1 200 made-up\r\nmade-up: made-up\r\nContent-Length: 9\r\n\r\nmade-up",
        "made-up made-up\r\n\r\n",
    ] {
        let service = Service::tls(certificates().server(true), answer.as_bytes());
        let printed = format!("{:?}", send_to(&service, quick()));
        assert!(service.received().contains("made-up"), "{printed}");
        assert!(!printed.contains("made-up"), "{printed}");
    }
    let printed = format!("{:?}", ask());
    assert!(printed.contains("x-api-key"));
    assert!(!printed.contains("made-up") && !printed.contains("{\"a\""));
}
