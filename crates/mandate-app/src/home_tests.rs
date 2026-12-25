#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use mandate_ledger::Ledger;
use mandate_vault::{Fault, Memory, Secret, Vault};

use super::{Home, Key, System};
use crate::keys::{Keys, Opened, of_ledger, of_secret};
use crate::say::Fail;

const FAULTS: [Fault; 5] = [
    Fault::Unavailable,
    Fault::Locked,
    Fault::EntryLocked,
    Fault::Denied,
    Fault::BusRefused,
];

struct Place(PathBuf);

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Place {
    fn new() -> Place {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("mandate-home-{}-{n}", std::process::id());
        Place(std::env::temp_dir().join(name))
    }

    fn home(&self, vault: &Arc<impl Vault + 'static>) -> Home {
        Home::at(self.0.clone(), Keys::of(vault.clone())).unwrap()
    }

    fn id(&self) -> String {
        Ledger::standing(&self.0.join("ledger.db")).unwrap().id
    }

    fn is_sealed(&self) -> bool {
        Ledger::standing(&self.0.join("ledger.db")).unwrap().sealed
    }

    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}

/// A store that does something of its own when it is given a value.
struct Odd<F>(Memory, F);

impl<F: Fn(&Memory, &str, &[u8]) -> Result<(), Fault> + Send + Sync> Vault for Odd<F> {
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault> {
        self.0.get(name)
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault> {
        (self.1)(&self.0, name, value)
    }

    fn delete(&self, name: &str) -> Result<bool, Fault> {
        self.0.delete(name)
    }

    fn unlock(&self) -> Result<(), Fault> {
        self.0.unlock()
    }
}

fn refused(home: &Home) -> Fail {
    match home.system() {
        Ok((_, Opened::Shut(fault))) => fault.into(),
        found => found.map(|_| ()).unwrap_err(),
    }
}

fn reason(home: &Home) -> String {
    refused(home).reason
}

#[test]
fn a_new_ledger_is_sealed_and_only_the_key_store_has_its_key() {
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    let home = place.home(&vault);
    let (_, opened) = home.system().unwrap();
    let Opened::Key(key) = opened else {
        panic!("{opened:?}");
    };
    assert!(place.is_sealed());
    let kept = vault.get(&of_ledger(&place.id())).unwrap().unwrap();
    assert_eq!(kept.expose(), key.expose());
    for file in std::fs::read_dir(&place.0).unwrap() {
        let path = file.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            let is_in = bytes.windows(32).any(|part| part == key.expose());
            assert!(!is_in, "{}", path.display());
        }
    }
    let (_, again) = home.system().unwrap();
    assert!(matches!(again, Opened::Key(again) if again.expose() == key.expose()));
    assert!(!place.has("ledger.id.new"));
}

#[test]
fn a_store_that_refuses_makes_no_ledger_of_another_kind() {
    for fault in FAULTS {
        let (place, vault) = (Place::new(), Arc::new(Memory::new()));
        vault.refuse(Some(fault));
        let home = place.home(&vault);
        assert_eq!(reason(&home), fault.name());
        assert_eq!(reason(&home), fault.name(), "again");
        assert!(!place.has("ledger.key"));
        vault.refuse(None);
        home.system().unwrap();
        assert!(place.is_sealed(), "{}", fault.name());
    }
}

#[test]
fn a_key_that_does_not_come_back_seals_nothing() {
    let changes = |vault: &Memory, name: &str, value: &[u8]| {
        let other: Vec<u8> = value.iter().map(|byte| !byte).collect();
        vault.set(name, &other)
    };
    let forgets = |_: &Memory, _: &str, _: &[u8]| Ok(());
    let place = Place::new();
    let home = place.home(&Arc::new(Odd(Memory::new(), forgets)));
    assert_eq!(reason(&home), "payload_key_not_kept");
    assert!(!place.has("ledger.key") && !place.has("ledger.id.new"));
    let vault = Arc::new(Odd(Memory::new(), changes));
    assert_eq!(reason(&place.home(&vault)), "payload_key_not_kept");
    place.home(&Arc::new(Memory::new())).system().unwrap();
    assert!(place.is_sealed());
}

#[test]
fn a_key_of_no_ledger_is_removed_again() {
    let place = Place::new();
    let given = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (names, folder) = (Arc::clone(&given), place.0.clone());
    let another_is_first = move |vault: &Memory, name: &str, value: &[u8]| {
        names.lock().unwrap().push(name.to_owned());
        vault.set(name, value)?;
        let system = System(Key::read(&folder.join("ledger.key.new")).unwrap().unwrap());
        Ledger::create_sealed(&folder.join("ledger.db"), &system, |id, key| {
            vault.set(&of_ledger(id), key.expose()).unwrap();
            mandate_ledger::Key::new(key.expose()).ok_or("no_key")
        })
        .unwrap();
        Ok(())
    };
    let vault = Arc::new(Odd(Memory::new(), another_is_first));
    let (_, opened) = place.home(&vault).system().unwrap();
    assert!(matches!(opened, Opened::Key(_)));
    let given = given.lock().unwrap();
    let [orphan] = given.as_slice() else {
        panic!("{given:?}");
    };
    assert_ne!(*orphan, of_ledger(&place.id()));
    assert!(vault.get(orphan).unwrap().is_none(), "the orphan is there");
    assert!(vault.get(&of_ledger(&place.id())).unwrap().is_some());
}

#[test]
fn a_key_that_a_dead_process_left_is_removed_at_the_next_start() {
    let place = Place::new();
    let vault = Arc::new(Odd(
        Memory::new(),
        |vault: &Memory, name: &str, value: &[u8]| {
            vault.set(name, value)?;
            vault.refuse(Some(Fault::Unavailable));
            Ok(())
        },
    ));
    let home = place.home(&vault);
    assert_eq!(reason(&home), "vault_unavailable");
    let id = std::fs::read_to_string(place.0.join("ledger.id.new")).unwrap();
    vault.0.refuse(None);
    assert!(vault.get(&of_ledger(&id)).unwrap().is_some());
    let good = Arc::new(Memory::new());
    good.set(&of_ledger(&id), b"left").unwrap();
    place.home(&good).system().unwrap();
    assert!(good.get(&of_ledger(&id)).unwrap().is_none());
    assert_ne!(place.id(), id);
    std::fs::write(place.0.join("ledger.id.new"), place.id()).unwrap();
    let (_, opened) = place.home(&good).system().unwrap();
    assert!(matches!(opened, Opened::Key(_)), "its own key is kept");
}

#[test]
fn a_start_that_died_before_its_last_step_goes_on_with_its_ledger() {
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    let home = place.home(&vault);
    home.system().unwrap();
    let id = place.id();
    std::fs::rename(place.0.join("ledger.key"), place.0.join("ledger.key.new")).unwrap();
    std::fs::write(place.0.join("ledger.id.new"), &id).unwrap();
    let (_, opened) = home.system().unwrap();
    assert!(matches!(opened, Opened::Key(_)));
    assert_eq!(place.id(), id);
    assert!(place.has("ledger.key") && !place.has("ledger.id.new"));
}

#[test]
fn a_lost_key_is_told_apart_from_a_store_that_does_not_open() {
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    let home = place.home(&vault);
    home.system().unwrap();
    for fault in FAULTS {
        vault.refuse(Some(fault));
        assert_eq!(reason(&home), fault.name());
    }
    vault.refuse(None);
    let entry = of_ledger(&place.id());
    for other in [&[7; 32][..], b"short"] {
        vault.set(&entry, other).unwrap();
        assert!(matches!(home.system().unwrap().1, Opened::Lost));
    }
    vault.delete(&entry).unwrap();
    assert!(matches!(home.system().unwrap().1, Opened::Lost));
}

#[test]
fn a_store_that_does_not_open_keeps_nobody_from_stopping() {
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    let home = place.home(&vault);
    assert!(!home.stop(None).unwrap(), "there is no ledger yet");
    home.system().unwrap();
    for fault in FAULTS {
        vault.refuse(Some(fault));
        let (system, opened) = home.system().unwrap();
        assert!(matches!(opened, Opened::Shut(found) if found == fault));
        assert!(home.stop(None).unwrap());
        let unknown = home.stop(Some("run_made_up")).unwrap_err();
        assert_eq!(unknown.reason, "unknown_run");
        let path = place.0.join("ledger.db");
        let wait = mandate_ledger::BUSY_WAIT;
        let mut ledger = Ledger::open_as(&path, &system, opened.access(), wait).unwrap();
        assert!(ledger.read(|tx| tx.is_halted()).unwrap());
    }
}

#[test]
fn only_a_persons_word_makes_a_ledger_that_is_not_sealed() {
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    vault.refuse(Some(Fault::Unavailable));
    let home = place.home(&vault);
    let told = refused(&home).message;
    assert!(told.contains("ledger new --plain"), "{told}");
    assert!(!home.new_ledger(true).unwrap());
    assert!(!place.is_sealed());
    assert!(matches!(home.system().unwrap().1, Opened::Plain));
    for plain in [true, false] {
        let again = home.new_ledger(plain).unwrap_err();
        assert_eq!(again.reason, "ledger_exists");
    }
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    assert!(place.home(&vault).new_ledger(false).unwrap());
    assert!(place.is_sealed());
}

#[test]
fn a_secret_comes_from_the_key_store_by_its_name() {
    let (place, vault) = (Place::new(), Arc::new(Memory::new()));
    let home = place.home(&vault);
    home.save_secret("adapters.csv.TOKEN", "vault:erp").unwrap();
    let missing = home.secret("adapters.csv.TOKEN").unwrap_err();
    assert_eq!(missing.reason, "missing_secret");
    assert!(missing.message.contains("secret set erp"), "{missing:?}");
    home.keep_secret("erp", "made-up").unwrap();
    assert_eq!(home.secret("adapters.csv.TOKEN").unwrap(), "made-up");
    let kept = std::fs::read_to_string(place.0.join("secrets.json")).unwrap();
    assert!(!kept.contains("made-up"), "{kept}");
    for fault in FAULTS {
        vault.refuse(Some(fault));
        let refused = home.secret("adapters.csv.TOKEN").unwrap_err();
        assert_eq!(refused.reason, fault.name());
        let refused = home.keep_secret("erp", "made-up").unwrap_err();
        assert_eq!(refused.reason, fault.name());
    }
}

#[test]
fn a_secret_that_does_not_come_back_is_said() {
    let place = Place::new();
    let home = place.home(&Arc::new(Odd(
        Memory::new(),
        |_: &Memory, _: &str, _: &[u8]| Ok(()),
    )));
    let refused = home.keep_secret("erp", "made-up").unwrap_err();
    assert_eq!(refused.reason, "secret_not_kept");
    assert!(!refused.message.contains("made-up"));
}

#[test]
fn a_name_that_the_key_store_cannot_hold_is_refused_without_its_text() {
    let place = Place::new();
    let home = place.home(&Arc::new(Memory::new()));
    let long = "a".repeat(181);
    for name in ["", "a b", "TOKEN=made-up", "ş", long.as_str()] {
        assert_eq!(of_secret(name), Err(Fault::Name), "{name}");
        let refused = home.keep_secret(name, "made-up").unwrap_err();
        assert_eq!(refused.reason, "vault_name");
        assert!(!refused.message.contains("made-up"));
    }
    for value in [String::new(), "a".repeat(2561)] {
        let refused = home.keep_secret("erp", &value).unwrap_err();
        assert_eq!(refused.reason, "vault_value");
    }
    assert_eq!(of_secret(&"a".repeat(180)).unwrap().len(), 195);
}
