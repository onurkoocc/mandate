//! The Secret Service. What needs one is ignored here, and run on a real one by
//! `tests/secret-service.sh`.

#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]

mod bus;
mod common;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use bus::{Answer, Bus, COLLECTION, ITEM, asks, open_store, paths, yes_or_no};
use mandate_vault::{Fault, Vault, system};
use secret_service::EncryptionType;
use secret_service::blocking::SecretService;

const BUS: &str = "DBUS_SESSION_BUS_ADDRESS";
const CALLS: &str = "MANDATE_TEST_CALLS";
const NAME: &str = "mandate/test/faked";

fn vault() -> Result<Box<dyn Vault>, Fault> {
    system(std::env::var_os)
}

fn told(address: Option<&OsStr>) -> String {
    told_of(address, "", 25)
}

fn faked(bus: &Bus, calls: &str) -> String {
    told_of(Some(bus.address().as_ref()), calls, 50)
}

fn told_of(address: Option<&OsStr>, calls: &str, seconds: u64) -> String {
    let mut child = Command::new(std::env::current_exe().expect("this test"));
    child.args(["--ignored", "--exact", "say_what_it_is", "--nocapture"]);
    child.env("XDG_RUNTIME_DIR", "/nonexistent").env_remove(BUS);
    child.env(CALLS, calls);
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
    let text = hear.recv_timeout(Duration::from_secs(seconds));
    let _ = child.kill();
    child.wait().expect("the child is gone");
    let text = text.unwrap_or_else(|_| "told=nothing_in_time".to_owned());
    let said = text.split("told=").nth(1).expect("the child says it");
    said.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
#[ignore = "another test starts it as a process of its own"]
fn say_what_it_is() {
    let vault = match vault() {
        Ok(vault) => vault,
        Err(fault) => return println!("told={} ", fault.name()),
    };
    let calls = std::env::var(CALLS).unwrap_or_default();
    let mut said = vec!["open".to_owned()];
    for call in calls.split(',').filter(|call| !call.is_empty()) {
        let done = match call {
            "get" => vault.get(NAME).map(|found| found.is_some().to_string()),
            "set" => vault.set(NAME, b"made-up").map(|()| "ok".to_owned()),
            "delete" => vault.delete(NAME).map(|there| there.to_string()),
            _ => vault.unlock().map(|()| "ok".to_owned()),
        };
        said.push(done.unwrap_or_else(|fault| fault.name().to_owned()));
    }
    println!("told={} ", said.join(","));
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
fn a_store_that_does_not_answer_is_unavailable() {
    let (silent, _listener) = Bus::silent("silent");
    assert_eq!(
        told(Some(silent.address().as_ref())),
        "vault_unavailable",
        "a socket that says nothing"
    );
    for (name, unanswered) in [("session", "OpenSession"), ("alias", "ReadAlias")] {
        let bus = Bus::new(name, move |member, _| {
            if member == unanswered {
                Answer::Nothing
            } else {
                open_store(member)
            }
        });
        assert_eq!(faked(&bus, "get"), "vault_unavailable", "{unanswered}");
    }
}

#[test]
fn a_store_that_answers_again_is_found_again() {
    let asked = AtomicBool::new(false);
    let bus = Bus::new("again", move |member, _| match member {
        "SearchItems" if !asked.swap(true, Ordering::SeqCst) => Answer::Nothing,
        "SearchItems" => paths(&[]),
        _ => open_store(member),
    });
    assert_eq!(faked(&bus, "get,get"), "open,vault_unavailable,false");
}

#[test]
fn an_entry_that_is_locked_by_itself_is_told_apart_from_a_locked_store() {
    let bus = Bus::new("entry", |member, path| match member {
        "Get" => yes_or_no(path == ITEM),
        "GetSecret" | "SetSecret" => Answer::Error("org.freedesktop.Secret.Error.IsLocked"),
        _ => open_store(member),
    });
    assert_eq!(
        faked(&bus, "get,set,delete,unlock,get"),
        "open,vault_entry_locked,vault_entry_locked,vault_entry_locked,ok,vault_entry_locked"
    );
    let bus = Bus::new("store", |member, path| match member {
        "Get" => yes_or_no(path == COLLECTION),
        _ => open_store(member),
    });
    assert_eq!(
        faked(&bus, "get,set,delete"),
        "open,vault_locked,vault_locked,vault_locked"
    );
}

#[test]
fn an_entry_that_another_program_removed_is_not_there() {
    for gone in [
        "org.freedesktop.Secret.Error.NoSuchObject",
        "org.freedesktop.DBus.Error.UnknownObject",
        "org.freedesktop.DBus.Error.UnknownMethod",
    ] {
        for call in ["get", "delete"] {
            let searches = AtomicUsize::new(0);
            let bus = Bus::new("gone", move |member, path| match member {
                "SearchItems" if searches.fetch_add(1, Ordering::SeqCst) > 0 => paths(&[]),
                "GetSecret" | "Delete" => Answer::Error(gone),
                "Get" if path == ITEM => Answer::Error(gone),
                _ => open_store(member),
            });
            assert_eq!(faked(&bus, call), "open,false", "{call}: {gone}");
        }
        let created = Arc::new(AtomicBool::new(false));
        let (searches, seen) = (AtomicUsize::new(0), Arc::clone(&created));
        let bus = Bus::new("anew", move |member, _| match member {
            "SearchItems" if searches.fetch_add(1, Ordering::SeqCst) > 0 => paths(&[]),
            "SetSecret" => Answer::Error(gone),
            "CreateItem" => {
                seen.store(true, Ordering::SeqCst);
                bus::created()
            }
            _ => open_store(member),
        });
        assert_eq!(faked(&bus, "set"), "open,ok", "{gone}");
        assert!(created.load(Ordering::SeqCst), "it is made anew");
    }
    let bus = Bus::new("always", |member, _| match member {
        "GetSecret" => Answer::Error("org.freedesktop.Secret.Error.NoSuchObject"),
        _ => open_store(member),
    });
    assert_eq!(
        faked(&bus, "get"),
        "open,vault_unavailable",
        "an entry that is found each time is not missing"
    );
}

#[test]
fn a_store_that_refuses_is_not_told_as_missing() {
    let bus = Bus::new("denied", |member, _| match member {
        "GetSecret" | "SetSecret" | "Delete" => {
            Answer::Error("org.freedesktop.DBus.Error.AccessDenied")
        }
        _ => open_store(member),
    });
    assert_eq!(
        faked(&bus, "get,set,delete"),
        "open,vault_denied,vault_denied,vault_denied"
    );
    let bus = Bus::new("closed", |member, _| match member {
        "OpenSession" => Answer::Error("org.freedesktop.DBus.Error.AccessDenied"),
        _ => open_store(member),
    });
    assert_eq!(faked(&bus, ""), "vault_denied");
}

#[test]
fn a_person_who_is_asked_has_longer_than_the_store() {
    let bus = Bus::new("person", |member, _| match member {
        "Delete" => asks(),
        "Prompt" => Answer::Dismissed(Duration::from_secs(12)),
        _ => open_store(member),
    });
    assert_eq!(faked(&bus, "delete"), "open,vault_denied");
    let bus = Bus::new("unlock", |member, path| match member {
        "Get" => yes_or_no(path == COLLECTION),
        "Unlock" => bus::unlocking(),
        "Prompt" => Answer::Dismissed(Duration::from_secs(12)),
        _ => open_store(member),
    });
    assert_eq!(faked(&bus, "unlock"), "open,vault_locked");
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
fn another_program_may_set_and_remove_at_the_same_time() {
    let name = "mandate/test/churned";
    let other = thread::spawn(move || {
        let vault = vault().expect("the Secret Service");
        for _ in 0..150 {
            vault.set(name, b"made-up").expect("set");
            vault.delete(name).expect("deleted");
        }
    });
    let vault = vault().expect("the Secret Service");
    while !other.is_finished() {
        if let Some(found) = vault.get(name).expect("a value or none") {
            assert_eq!(found.expose(), b"made-up");
        }
    }
    other.join().expect("the other program is never refused");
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
