use std::io::{Read, Write};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::service::{OK, Service, take};
use super::world::{certificates, quick, send_to, why};
use crate::outcome::Kind;
use crate::settings::Settings;

fn lost(name: &'static str) -> (Kind, &'static str) {
    (Kind::Lost, name)
}

fn answered(answer: &[u8]) -> (Kind, &'static str) {
    let service = Service::tls(certificates().server(true), answer);
    let failed = why(send_to(&service, quick()));
    assert_eq!(service.connections(), 1);
    failed
}

#[test]
fn a_cut_before_the_request_is_not_sent() {
    let cut = (Kind::NotSent, "tls_interrupted");
    let at_once = Service::raw(|tcp, _| drop(tcp));
    assert_eq!(why(send_to(&at_once, quick())), cut);
    let after_hello = Service::raw(|mut tcp, _| {
        let _ = tcp.read(&mut [0; 4096]);
    });
    assert_eq!(why(send_to(&after_hello, quick())), cut);
    let within_the_answer = Service::raw(|mut tcp, _| {
        let _ = tcp.read(&mut [0; 4096]);
        let _ = tcp.write_all(b"\x16\x03\x03\x00\x7a\x02\x00");
    });
    assert_eq!(why(send_to(&within_the_answer, quick())), cut);
    let silent = Service::raw(|mut tcp, _| {
        let _ = tcp.read_to_end(&mut Vec::new());
    });
    let began = Instant::now();
    assert_eq!(why(send_to(&silent, quick())), cut);
    assert!(began.elapsed() < Duration::from_secs(20));
    for service in [at_once, after_hello, within_the_answer, silent] {
        assert_eq!(service.connections(), 1);
    }
}

#[test]
fn a_cut_after_the_first_byte_is_lost() {
    let unread = Service::over_tls(certificates().server(true), |_, _| {});
    assert_eq!(why(send_to(&unread, quick())), lost("connection_lost"));
    let within = Service::over_tls(certificates().server(true), |stream, _| {
        let _ = stream.read(&mut [0; 16]);
    });
    assert_eq!(why(send_to(&within, quick())), lost("connection_lost"));
    let after = Service::over_tls(certificates().server(true), |stream, kept| {
        take(stream, kept);
    });
    assert_eq!(why(send_to(&after, quick())), lost("connection_lost"));
    assert!(after.received().ends_with("{\"a\":1}"));
    for service in [unread, within, after] {
        assert_eq!(service.connections(), 1);
    }
}

#[test]
fn an_answer_that_is_not_whole_is_lost() {
    for answer in [
        &b""[..],
        b"HTTP/1.1 200",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\no",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nok",
    ] {
        let name = String::from_utf8_lossy(answer).into_owned();
        assert_eq!(answered(answer), lost("connection_lost"), "{name}");
    }
}

#[test]
fn an_answer_without_a_length_is_whole_only_with_the_end_of_tls() {
    let answer = b"HTTP/1.1 200 OK\r\n\r\nok";
    let ended = Service::tls(certificates().server(true), answer);
    let whole = send_to(&ended, quick()).expect("an answer");
    assert_eq!(whole.body, b"ok");
    let cut = Service::over_tls(certificates().server(true), |stream, kept| {
        take(stream, kept);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\nok");
        let _ = stream.flush();
    });
    assert_eq!(why(send_to(&cut, quick())), lost("connection_lost"));
}

#[test]
fn an_answer_that_cannot_be_read_is_lost() {
    for answer in [
        &b"\x00\x01\x02\r\n\r\n"[..],
        b"HTTP/1.1 200 OK\r\nContent-Length: two\r\n\r\nok",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nok\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 2\r\n\r\nok",
    ] {
        let name = String::from_utf8_lossy(answer).into_owned();
        assert_eq!(answered(answer), lost("answer_unreadable"), "{name}");
    }
}

#[test]
fn an_answer_that_takes_too_long_is_lost() {
    let mute = Service::over_tls(certificates().server(true), |stream, kept| {
        take(stream, kept);
        let _ = stream.read(&mut [0; 16]);
    });
    assert_eq!(why(send_to(&mute, quick())), lost("answer_late"));
    let drip = Service::over_tls(certificates().server(true), |stream, kept| {
        take(stream, kept);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9999\r\n\r\n");
        while stream.write_all(b"a").is_ok() && stream.flush().is_ok() {
            sleep(Duration::from_millis(50));
        }
    });
    let began = Instant::now();
    assert_eq!(why(send_to(&drip, quick())), lost("answer_late"));
    assert!(began.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_request_that_was_handed_over_never_counts_as_not_sent() {
    let service = Service::tls(certificates().server(true), OK);
    let mut settings = quick();
    settings.limits.answer = Duration::ZERO;
    assert_eq!(why(send_to(&service, settings)), lost("answer_late"));
}

#[test]
fn an_answer_is_read_up_to_its_limit() {
    let send = |answer: &[u8], most: usize| {
        let mut settings = Settings::default();
        settings.limits.answer_bytes = most;
        let service = Service::tls(certificates().server(true), answer);
        send_to(&service, settings)
    };
    assert!(send(OK, 2).is_ok());
    assert_eq!(why(send(OK, 1)), lost("answer_too_large"));
    let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n";
    assert_eq!(send(chunked, 2).expect("an answer").body, b"ok");
    assert_eq!(why(send(chunked, 1)), lost("answer_too_large"));
    let mut head = b"HTTP/1.1 200 OK\r\nA: ".to_vec();
    head.extend(vec![b'a'; 1024 * 1024]);
    head.extend(b"\r\nContent-Length: 2\r\n\r\nok");
    assert_eq!(why(send(&head, 9)), lost("answer_too_large"));
    let mut long = b"HTTP/1.1 200 OK\r\nContent-Length: 3000000\r\n\r\n".to_vec();
    long.extend(vec![b'a'; 3_000_000]);
    assert_eq!(send(&long, 3_000_000).expect("it").body.len(), 3_000_000);
}
