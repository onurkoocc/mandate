//! The HTTP and TLS crates work together on every system, against a server
//! of this computer: a pinned root is accepted, and a server whose root is
//! not among Mozilla's gets no byte of the request.

#![allow(clippy::expect_used, clippy::indexing_slicing, missing_docs)]

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::thread::{JoinHandle, spawn};
use std::time::Duration;

use ed25519_compact::{KeyPair, Seed};
use rcgen::{
    CertificateParams, PKCS_ED25519, PublicKeyData, SerialNumber, SignatureAlgorithm, SigningKey,
};
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use ureq::Agent;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

struct Key(KeyPair);

impl Key {
    fn pkcs8(&self) -> PrivatePkcs8KeyDer<'static> {
        let mut der = b"\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20".to_vec();
        der.extend_from_slice(self.0.sk.seed().as_ref());
        der.into()
    }
}

impl PublicKeyData for Key {
    fn der_bytes(&self) -> &[u8] {
        self.0.pk.as_ref()
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ED25519
    }
}

impl SigningKey for Key {
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        Ok(self.0.sk.sign(msg, None).to_vec())
    }
}

struct Server {
    url: String,
    root: Certificate<'static>,
    received: JoinHandle<Vec<u8>>,
}

fn server() -> Server {
    let key = Key(KeyPair::from_seed(Seed::new([7; 32])));
    let mut params = CertificateParams::new(["127.0.0.1".to_owned()]).expect("a name");
    params.serial_number = Some(SerialNumber::from(1));
    let made = params.self_signed(&key).expect("a certificate");
    let root = Certificate::from_der(made.der()).to_owned();
    let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .expect("the versions of TLS")
        .with_no_client_auth()
        .with_single_cert(vec![made.der().clone()], key.pkcs8().into())
        .expect("a server");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let url = format!("https://{}/", listener.local_addr().expect("an address"));
    let received = spawn(move || {
        let (tcp, _) = listener.accept().expect("a client");
        let tls = ServerConnection::new(Arc::new(config)).expect("a connection");
        let mut stream = StreamOwned::new(tls, tcp);
        let mut request = Vec::new();
        let mut part = [0; 1024];
        while !request.ends_with(b"\r\n\r\n") {
            match stream.read(&mut part) {
                Ok(0) | Err(_) => return request,
                Ok(n) => request.extend_from_slice(&part[..n]),
            }
        }
        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
        stream.write_all(answer).expect("an answer");
        stream.conn.send_close_notify();
        stream.flush().expect("the end");
        request
    });
    Server {
        url,
        root,
        received,
    }
}

fn agent(roots: RootCerts) -> Agent {
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(default_provider()))
        .root_certs(roots)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

#[test]
fn a_pinned_root_is_accepted() {
    let server = server();
    let roots = RootCerts::from(vec![server.root].into_iter());
    let mut answer = agent(roots).get(&server.url).call().expect("an answer");
    let body = answer.body_mut().read_to_string().expect("a body");
    assert_eq!(body, "ok");
    let request = server.received.join().expect("the server");
    assert!(request.starts_with(b"GET / HTTP/1.1\r\n"));
}

#[test]
fn an_unknown_root_gets_no_byte_of_the_request() {
    let server = server();
    let refused = agent(RootCerts::WebPki).get(&server.url).call();
    let why = refused.expect_err("no answer").to_string();
    assert!(why.contains("UnknownIssuer"), "{why}");
    assert!(server.received.join().expect("the server").is_empty());
}
