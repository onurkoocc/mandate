use std::io::IsTerminal as _;
use std::sync::Arc;

use mandate_ledger::Access;
use mandate_vault::{Fault, Secret, Vault, system};

/// What `secret set` stores a value under, in the key store.
pub(crate) const SECRET: &str = "mandate/secret/";
const LEDGER: &str = "mandate/ledger/";
const LONGEST: usize = 180;

/// The entry of the key store that holds the key of a ledger.
pub(crate) fn of_ledger(id: &str) -> String {
    format!("{LEDGER}{id}")
}

/// The entry of the key store for a name that a person chose.
pub(crate) fn of_secret(name: &str) -> Result<String, Fault> {
    let is_in = |b: u8| b.is_ascii_alphanumeric() || b"._/-@:+".contains(&b);
    if (1..=LONGEST).contains(&name.len()) && name.bytes().all(is_in) {
        Ok(format!("{SECRET}{name}"))
    } else {
        Err(Fault::Name)
    }
}

/// How the ledger of this computer is opened.
#[derive(Debug)]
pub(crate) enum Opened {
    /// A person chose a ledger that is not encrypted.
    Plain,
    Key(mandate_ledger::Key),
    /// It is encrypted, and the key store has no key or another one.
    Lost,
    /// It is encrypted, and the key store does not give its key now.
    Shut(Fault),
}

impl Opened {
    /// Whether the key is there or none is needed.
    pub(crate) fn is_open(&self) -> bool {
        matches!(self, Opened::Plain | Opened::Key(_))
    }

    pub(crate) fn access(&self) -> Access<'_> {
        match self {
            Opened::Plain => Access::Plain,
            Opened::Key(key) => Access::Key(key),
            Opened::Lost | Opened::Shut(_) => Access::KeyLost,
        }
    }
}

/// The key store of the system, which is looked for only when it is needed.
struct OfSystem;

impl Vault for OfSystem {
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault> {
        system(std::env::var_os)?.get(name)
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault> {
        system(std::env::var_os)?.set(name, value)
    }

    fn delete(&self, name: &str) -> Result<bool, Fault> {
        system(std::env::var_os)?.delete(name)
    }

    fn unlock(&self) -> Result<(), Fault> {
        system(std::env::var_os)?.unlock()
    }
}

/// The key store as the commands use it. Where it is locked and a person is at
/// the terminal, it is unlocked once in its own window.
#[derive(Clone)]
pub(crate) struct Keys(Arc<dyn Vault>);

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(..)")
    }
}

impl Keys {
    pub(crate) fn of_system() -> Keys {
        Keys(Arc::new(OfSystem))
    }

    #[cfg(test)]
    pub(crate) fn of(vault: Arc<dyn Vault>) -> Keys {
        Keys(vault)
    }

    fn open<T>(&self, work: impl Fn(&dyn Vault) -> Result<T, Fault>) -> Result<T, Fault> {
        let is_person = || std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
        match work(&*self.0) {
            Err(Fault::Locked) if is_person() => {
                eprintln!("The key store of this computer is locked. Unlock it in its window.");
                self.0.unlock()?;
                work(&*self.0)
            }
            done => done,
        }
    }

    pub(crate) fn get(&self, entry: &str) -> Result<Option<Secret>, Fault> {
        self.open(|vault| vault.get(entry))
    }

    pub(crate) fn delete(&self, entry: &str) -> Result<bool, Fault> {
        self.open(|vault| vault.delete(entry))
    }

    /// Keeps a value and gives back what the store then returns for it: some
    /// stores take a value and do not give it back.
    pub(crate) fn keep(&self, entry: &str, value: &[u8]) -> Result<Option<Secret>, Fault> {
        self.open(|vault| vault.set(entry, value))?;
        self.get(entry)
    }
}
