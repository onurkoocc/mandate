use std::sync::Arc;

use super::certificates::Certificates;
use super::service::{OK, Service};
use super::world::{Fake, MODEL, ask, certificates, gate, model, permission, refused, why};
use crate::settings::Settings;

#[test]
fn a_name_with_one_private_address_is_refused() {
    let service = Service::tls(certificates().server(true), OK);
    for addresses in [
        &["93.184.215.14", "10.1.2.3"][..],
        &["10.1.2.3", "93.184.215.14"],
        &["127.0.0.1"],
        &["2606:4700::1111", "::ffff:169.254.169.254"],
    ] {
        let world = Arc::new(Fake::default());
        world.door("93.184.215.14:443", &service);
        world.name("model.example", addresses);
        let gate = gate(Settings::default(), &world, certificates().store());
        let failed = gate.send(&permission(MODEL), &ask());
        assert_eq!(why(failed), refused("address_private"), "{addresses:?}");
        assert!(world.dialled().is_empty());
    }
    let mut many = vec!["93.184.215.14"; 40];
    many.push("10.1.2.3");
    let world = Arc::new(Fake::default());
    world.name("model.example", &many);
    let gate = gate(Settings::default(), &world, certificates().store());
    let failed = gate.send(&permission(MODEL), &ask());
    assert_eq!(why(failed), refused("address_private"));
    assert_eq!(service.connections(), 0);
}

#[test]
fn an_address_in_the_endpoint_is_judged_without_a_name_service() {
    for endpoint in [
        "https://10.0.0.1/v1",
        "https://169.254.169.254/v1",
        "https://127.0.0.2/v1",
        "https://[fd00::1]/v1",
        "https://[::ffff:127.0.0.1]/v1",
    ] {
        let world = Arc::new(Fake::default());
        let gate = gate(Settings::default(), &world, certificates().store());
        let failed = gate.send(&permission(endpoint), &ask());
        assert_eq!(why(failed), refused("address_private"), "{endpoint}");
        assert!(world.is_untouched());
    }
    let made = Certificates::of("93.184.215.14");
    let service = Service::tls(made.server(true), OK);
    let world = model(&service);
    let gate = gate(Settings::default(), &world, made.store());
    let sent = gate.send(&permission("https://93.184.215.14/v1"), &ask());
    assert!(sent.is_ok(), "{sent:?}");
    assert!(world.resolved().is_empty());
}

#[test]
fn the_name_is_resolved_once_and_the_checked_address_is_dialled() {
    let service = Service::tls(certificates().server(true), OK);
    let world = model(&service);
    world.name("model.example", &["127.0.0.1"]);
    let gate = gate(Settings::default(), &world, certificates().store());
    assert!(gate.send(&permission(MODEL), &ask()).is_ok());
    assert_eq!(world.resolved(), ["model.example"]);
    assert_eq!(world.dialled(), ["93.184.215.14:443"]);
    let failed = gate.send(&permission(MODEL), &ask());
    assert_eq!(why(failed), refused("address_private"));
    assert_eq!(world.dialled().len(), 1);
}

#[test]
fn the_next_address_is_dialled_when_the_first_does_not_answer() {
    let service = Service::tls(certificates().server(true), OK);
    let world = Arc::new(Fake::default());
    world.name("model.example", &["2606:4700::1111", "93.184.215.14"]);
    world.door("93.184.215.14:443", &service);
    let gate = gate(Settings::default(), &world, certificates().store());
    assert!(gate.send(&permission(MODEL), &ask()).is_ok());
    assert_eq!(
        world.dialled(),
        ["[2606:4700::1111]:443", "93.184.215.14:443"]
    );
}

#[test]
fn a_host_of_the_company_needs_an_exception_by_name() {
    let service = Service::tls(certificates().server(true), OK);
    let send = |excepted: &str, address: &str| {
        let world = Arc::new(Fake::default());
        world.name("model.example", &[address]);
        world.door("10.1.2.3:443", &service);
        let settings = Settings {
            private_hosts: vec![excepted.to_owned()],
            ..Settings::default()
        };
        gate(settings, &world, certificates().store()).send(&permission(MODEL), &ask())
    };
    assert!(send("model.example", "10.1.2.3").is_ok());
    assert!(send("Model.Example", "10.1.2.3").is_ok());
    for (excepted, address) in [
        ("example", "10.1.2.3"),
        ("other.example", "10.1.2.3"),
        ("*", "10.1.2.3"),
        ("model.example", "127.0.0.1"),
        ("model.example", "169.254.169.254"),
        ("model.example", "100.100.100.200"),
        ("model.example", "fd00:ec2::254"),
        ("model.example", "fd00:c1::a9fe:a9fe"),
    ] {
        let failed = send(excepted, address);
        assert_eq!(why(failed), refused("address_private"), "{address}");
    }
}
