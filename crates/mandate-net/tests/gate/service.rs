use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::spawn;

use rustls::{ServerConfig, ServerConnection, StreamOwned};

pub const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

pub trait Stream: Read + Write {}

impl<T: Read + Write> Stream for T {}

/// A server of this computer that counts its connections and keeps every byte
/// that reaches its application.
pub struct Service {
    pub at: SocketAddr,
    connections: Arc<Mutex<usize>>,
    received: Arc<Mutex<Vec<u8>>>,
}

impl Service {
    pub fn raw(serve: impl Fn(TcpStream, &Mutex<Vec<u8>>) + Send + 'static) -> Service {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let at = listener.local_addr().expect("an address");
        let connections = Arc::new(Mutex::new(0));
        let received = Arc::new(Mutex::new(Vec::new()));
        let (count, kept) = (connections.clone(), received.clone());
        spawn(move || {
            while let Ok((tcp, _)) = listener.accept() {
                *count.lock().expect("a count") += 1;
                serve(tcp, &kept);
            }
        });
        Service {
            at,
            connections,
            received,
        }
    }

    pub fn plain(answer: &[u8]) -> Service {
        let answer = answer.to_vec();
        Service::raw(move |mut tcp, kept| {
            take(&mut tcp, kept);
            let _ = tcp.write_all(&answer);
        })
    }

    pub fn tls(config: Arc<ServerConfig>, answer: &[u8]) -> Service {
        let answer = answer.to_vec();
        Service::over_tls(config, move |stream, kept| {
            take(stream, kept);
            let _ = stream.write_all(&answer);
            stream.conn.send_close_notify();
            let _ = stream.flush();
        })
    }

    pub fn over_tls(
        config: Arc<ServerConfig>,
        serve: impl Fn(&mut StreamOwned<ServerConnection, TcpStream>, &Mutex<Vec<u8>>) + Send + 'static,
    ) -> Service {
        Service::raw(move |mut tcp, kept| {
            let mut conn = ServerConnection::new(config.clone()).expect("a connection");
            while conn.is_handshaking() {
                if conn.complete_io(&mut tcp).is_err() {
                    return;
                }
            }
            serve(&mut StreamOwned::new(conn, tcp), kept);
        })
    }

    pub fn connections(&self) -> usize {
        *self.connections.lock().expect("a count")
    }

    pub fn received(&self) -> String {
        let received = self.received.lock().expect("the bytes");
        String::from_utf8_lossy(&received).into_owned()
    }
}

/// Reads one request: its head, and the body that `Content-Length` names.
pub fn take(stream: &mut impl Stream, kept: &Mutex<Vec<u8>>) {
    let mut part = [0; 1024];
    let mut request = Vec::new();
    while !is_whole(&request) {
        match stream.read(&mut part) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                request.extend_from_slice(&part[..n]);
                let mut kept = kept.lock().expect("the bytes");
                kept.extend_from_slice(&part[..n]);
            }
        }
    }
}

fn is_whole(request: &[u8]) -> bool {
    let text = String::from_utf8_lossy(request).to_lowercase();
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return false;
    };
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .map_or(0, |length| length.parse().expect("a length"));
    body.len() >= length
}
