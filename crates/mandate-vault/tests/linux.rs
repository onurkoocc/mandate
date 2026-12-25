//! The Secret Service. What needs one is ignored here, and run on a real one by
//! `tests/secret-service.sh`.

#![cfg(target_os = "linux")]
#![allow(clippy::expect_used, clippy::arithmetic_side_effects, missing_docs)]

mod common;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mandate_vault::{Fault, Vault, system};
use secret_service::EncryptionType;
use secret_service::blocking::SecretService;

const BUS: &str = "DBUS_SESSION_BUS_ADDRESS";

fn vault() -> Result<Box<dyn Vault>, Fault> {
    system(std::env::var_os)
}

fn told(address: Option<&OsStr>) -> String {
    let mut child = Command::new(std::env::current_exe().expect("this test"));
    child.args(["--ignored", "--exact", "say_what_it_is", "--nocapture"]);
    child.env("XDG_RUNTIME_DIR", "/nonexistent").env_remove(BUS);
    if let Some(address) = address {
        child.env(BUS, address);
    }
    let mut child = child
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child runs");
    let mut out = child.stdout.take().expect("its output");
    let (say, hear) = mpsc::channel();
    thread::spawn(move || {
        let mut text = String::new();
        out.read_to_string(&mut text).expect("text");
        say.send(text)
    });
    let text = hear.recv_timeout(Duration::from_secs(20));
    let _ = child.kill();
    child.wait().expect("the child is gone");
    let text = text.unwrap_or_else(|_| "told=nothing in 20 seconds".to_owned());
    let said = text.split("told=").nth(1).expect("the child says it");
    said.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
#[ignore = "another test starts it as a process of its own"]
fn say_what_it_is() {
    println!("told={} ", vault().err().map_or("none", Fault::name));
}

#[test]
fn only_a_unix_socket_is_connected_to() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    listener.set_nonblocking(true).expect("no waiting");
    let port = listener.local_addr().expect("an address").port();
    let tcp = format!("tcp:host=127.0.0.1,port={port}");
    let refused = [
        tcp.clone(),
        format!("nonce-tcp:host=127.0.0.1,port={port},noncefile=/dev/null"),
        format!("{tcp};unix:path=/nonexistent"),
        format!("unix:path=/nonexistent;{tcp}"),
        "unix:path=/nonexistent;unix:path=/nonexistent".to_owned(),
        "unixexec:path=/bin/false".to_owned(),
        "autolaunch:".to_owned(),
        "launchd:env=X".to_owned(),
        "systemd:".to_owned(),
        "UNIX:path=/nonexistent".to_owned(),
        " unix:path=/nonexistent".to_owned(),
        "/nonexistent".to_owned(),
        String::new(),
    ];
    for address in refused {
        let told = told(Some(address.as_ref()));
        assert!(listener.accept().is_err(), "{address:?} was connected to");
        assert_eq!(told, "vault_bus_refused", "{address:?}");
    }
    let no_utf8 = OsStr::from_bytes(b"unix:path=/\xff");
    assert_eq!(told(Some(no_utf8)), "vault_bus_refused");
}

#[test]
fn without_a_bus_the_vault_is_unavailable() {
    assert_eq!(told(None), "vault_unavailable");
    for address in ["unix:path=/nonexistent", "unix:", "unix:tmpdir=/tmp"] {
        assert_eq!(
            told(Some(address.as_ref())),
            "vault_unavailable",
            "{address}"
        );
    }
}

#[test]
#[ignore = "needs a bus without a Secret Service, or one without a default collection"]
fn it_is_unavailable() {
    assert_eq!(vault().err(), Some(Fault::Unavailable));
}

#[test]
#[ignore = "needs a Secret Service that is unlocked"]
fn the_contract_holds() {
    let vault = vault().expect("the Secret Service");
    common::holds(&*vault);
}

#[test]
#[ignore = "needs a Secret Service that is unlocked"]
fn an_entry_that_is_there_twice_is_refused() {
    let vault = vault().expect("the Secret Service");
    let name = "mandate/test/twice";
    vault.set(name, b"made-up").expect("set");
    let service = SecretService::connect(EncryptionType::Dh).expect("connected");
    let collection = service.get_default_collection().expect("a collection");
    let one = collection
        .search_items(HashMap::from([("mandate-entry", name)]))
        .expect("found");
    let attributes = one.first().expect("one").get_attributes().expect("read");
    let shown = format!("{attributes:?}");
    assert!(
        shown.contains(name) && !shown.contains("made-up"),
        "{shown}"
    );
    let attributes = attributes.iter().map(|(k, v)| (&**k, &**v)).collect();
    collection
        .create_item("second", attributes, b"another", false, "text/plain")
        .expect("a second one");
    assert_eq!(vault.get(name).err(), Some(Fault::Twice));
    assert_eq!(vault.set(name, b"made-up"), Err(Fault::Twice));
    assert_eq!(vault.delete(name), Ok(true));
    assert!(vault.get(name).expect("get").is_none());
}

#[test]
#[ignore = "needs a Secret Service that is unlocked"]
fn keep_an_entry() {
    let vault = vault().expect("the Secret Service");
    vault.set("mandate/test/refused", b"made-up").expect("set");
}

#[test]
#[ignore = "needs a Secret Service that is unlocked, after a restart"]
fn the_entry_is_still_there() {
    let vault = vault().expect("the Secret Service");
    let kept = vault
        .get("mandate/test/refused")
        .expect("get")
        .expect("kept");
    assert_eq!(kept.expose(), b"made-up");
}

#[test]
#[ignore = "needs a Secret Service that is locked, and nobody to unlock it"]
fn it_is_locked() {
    let vault = vault().expect("a locked store is there");
    common::refuses(&*vault, Fault::Locked);
    let absent = vault.get("mandate/test/never-there").err();
    assert_eq!(absent, Some(Fault::Locked), "locked is not missing");
}
