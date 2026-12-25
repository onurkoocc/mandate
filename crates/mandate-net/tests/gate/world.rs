use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::RootCertStore;

use super::certificates::Certificates;
use super::service::Service;
use crate::gate::{Gate, Request};
use crate::outcome::{Answer, Failure, Kind};
use crate::permission::{Class, Mode, Permission};
use crate::reach::World;
use crate::settings::Settings;

pub const MODEL: &str = "https://model.example/v1";
pub const PUBLIC: &str = "93.184.215.14";

/// A name service and a network of the test's own. Everything that is asked of
/// either is kept.
#[derive(Debug, Default)]
pub struct Fake {
    names: Mutex<HashMap<String, Vec<Vec<IpAddr>>>>,
    doors: Mutex<HashMap<SocketAddr, SocketAddr>>,
    pub resolved: Mutex<Vec<String>>,
    pub dialled: Mutex<Vec<String>>,
}

impl Fake {
    pub fn name(&self, host: &str, addresses: &[&str]) {
        let addresses = addresses.iter().map(|a| a.parse().expect("an address"));
        let mut names = self.names.lock().expect("names");
        let answers = names.entry(host.to_owned()).or_default();
        answers.push(addresses.collect());
    }

    pub fn door(&self, at: &str, service: &Service) {
        let at = at.parse().expect("an address and a port");
        self.doors.lock().expect("doors").insert(at, service.at);
    }

    pub fn resolved(&self) -> Vec<String> {
        self.resolved.lock().expect("names").clone()
    }

    pub fn dialled(&self) -> Vec<String> {
        self.dialled.lock().expect("dials").clone()
    }

    pub fn is_untouched(&self) -> bool {
        self.resolved().is_empty() && self.dialled().is_empty()
    }
}

impl World for Arc<Fake> {
    fn resolve(&self, host: &str, _: Duration) -> io::Result<Vec<IpAddr>> {
        self.resolved.lock().expect("names").push(host.to_owned());
        let mut names = self.names.lock().expect("names");
        let answers = names.get_mut(host).ok_or(ErrorKind::NotFound)?;
        Ok(if answers.len() > 1 {
            answers.remove(0)
        } else {
            answers[0].clone()
        })
    }

    fn dial(&self, to: SocketAddr, _: Duration) -> io::Result<TcpStream> {
        self.dialled.lock().expect("dials").push(to.to_string());
        let doors = self.doors.lock().expect("doors");
        TcpStream::connect(doors.get(&to).ok_or(ErrorKind::ConnectionRefused)?)
    }
}

pub fn permission(endpoint: &str) -> Permission {
    Permission {
        package: "sha256:package".to_owned(),
        binding: "sha256:binding".to_owned(),
        endpoint: endpoint.to_owned(),
        max_class: Class::Internal,
        mode: Mode::Supervised,
    }
}

pub fn ask() -> Request<'static> {
    Request {
        body: Some(b"{\"a\":1}"),
        path: "/v1/messages",
        headers: &[
            ("content-type", "application/json"),
            ("x-api-key", "made-up"),
        ],
        class: Class::Internal,
    }
}

pub fn gate(settings: Settings, world: &Arc<Fake>, public: RootCertStore) -> Gate {
    Gate::over(settings, Box::new(world.clone()), public).expect("settings")
}

pub fn quick() -> Settings {
    let mut settings = Settings::default();
    settings.limits.reach = Duration::from_secs(1);
    settings.limits.answer = Duration::from_secs(1);
    settings
}

/// `model.example` at a public address, behind which `service` answers.
pub fn model(service: &Service) -> Arc<Fake> {
    let world = Arc::new(Fake::default());
    world.name("model.example", &[PUBLIC]);
    world.door("93.184.215.14:443", service);
    world
}

pub fn certificates() -> Certificates {
    Certificates::of("model.example")
}

/// Sends [`ask`] to `model.example`, whose root counts as public.
pub fn send_to(service: &Service, settings: Settings) -> Result<Answer, Failure> {
    let gate = gate(settings, &model(service), certificates().store());
    gate.send(&permission(MODEL), &ask())
}

pub fn why(failed: Result<Answer, Failure>) -> (Kind, &'static str) {
    let failure = failed.expect_err("no answer");
    let is_sent = failure.trace.sent;
    match failure.kind {
        Kind::NotSent => assert!(!is_sent),
        Kind::Lost => assert!(is_sent),
        Kind::Refused => assert_eq!(is_sent, failure.name == "model_redirected"),
    }
    (failure.kind, failure.name)
}

pub fn refused(name: &'static str) -> (Kind, &'static str) {
    (Kind::Refused, name)
}
