use std::collections::HashMap;
use std::error::Error as _;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use secret_service::blocking::{Collection, Item, SecretService};
use secret_service::{EncryptionType, Error};
use zeroize::Zeroizing;

use crate::{Environment, Fault, Secret, Vault, check_name, check_value};

/// How long the store may take over a call.
const STORE: Duration = Duration::from_secs(10);

/// How long a person may take over the window of the store.
const PERSON: Duration = Duration::from_secs(120);

/// How often an entry is searched for that is gone when it is asked for.
const SEARCHES: usize = 3;

/// It connects anew for each call, after a look at the address, so that a
/// service that was started again is found.
pub(crate) struct System(Environment);

impl System {
    pub(crate) fn open(environment: Environment) -> Result<Self, Fault> {
        let system = Self(environment);
        system.with(|_, _| Ok(()))?;
        Ok(system)
    }

    /// `work` calls its second argument before the store may ask a person, with
    /// what it means when nobody answers.
    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Collection<'_>, &dyn Fn(Fault)) -> Result<T, Fault> + Send + 'static,
    ) -> Result<T, Fault> {
        check_bus(self.0)?;
        within(STORE, PERSON, move |asks| {
            let service = SecretService::connect(EncryptionType::Dh).map_err(|e| fault(&e))?;
            let collection = service.get_default_collection().map_err(|e| fault(&e))?;
            collection.is_locked().map_err(|e| fault(&e))?;
            work(&collection, asks)
        })
    }
}

enum Said<T> {
    Asks(Fault),
    Done(Result<T, Fault>),
}

/// The D-Bus client waits for an answer without a limit, so `work` runs on a
/// thread of its own, which is left behind when the time is over.
fn within<T: Send + 'static>(
    store: Duration,
    person: Duration,
    work: impl FnOnce(&dyn Fn(Fault)) -> Result<T, Fault> + Send + 'static,
) -> Result<T, Fault> {
    let (say, hear) = mpsc::channel();
    thread::Builder::new()
        .name("mandate-vault".to_owned())
        .spawn(move || {
            let done = work(&|unanswered| {
                let _ = say.send(Said::Asks(unanswered));
            });
            let _ = say.send(Said::Done(done));
        })
        .map_err(|_| Fault::Unavailable)?;
    let (mut limit, mut late) = (store, Fault::Unavailable);
    loop {
        match hear.recv_timeout(limit) {
            Ok(Said::Done(done)) => return done,
            Ok(Said::Asks(unanswered)) => (limit, late) = (person, unanswered),
            Err(RecvTimeoutError::Timeout) => return Err(late),
            Err(RecvTimeoutError::Disconnected) => return Err(Fault::Unavailable),
        }
    }
}

/// Does `work` on the entries of `name`, and again on what is there then when
/// another program removes one in between.
fn on_entries<T>(
    collection: &Collection<'_>,
    name: &str,
    mut work: impl FnMut(&[Item<'_>]) -> Result<T, Error>,
) -> Result<T, Fault> {
    for _ in 0..SEARCHES {
        collection.ensure_unlocked().map_err(|e| fault(&e))?;
        let items = collection
            .search_items(attributes(name))
            .map_err(|e| fault(&e))?;
        let error = match work(&items) {
            Ok(done) => return Ok(done),
            Err(error) => error,
        };
        if gone(&error) {
            continue;
        }
        let fault_of_entry = fault(&error);
        if fault_of_entry == Fault::Locked && !collection.is_locked().map_err(|e| fault(&e))? {
            return Err(Fault::EntryLocked);
        }
        return Err(fault_of_entry);
    }
    Err(Fault::Unavailable)
}

/// The D-Bus client would also connect over TCP. Without the variable it takes
/// the socket in the runtime directory of the user; with one that is not UTF-8
/// it would do the same without a word, so that is refused too.
fn check_bus(environment: Environment) -> Result<(), Fault> {
    let Some(address) = environment("DBUS_SESSION_BUS_ADDRESS") else {
        return Ok(());
    };
    match address.to_str() {
        Some(one) if one.starts_with("unix:") && !one.contains(';') => Ok(()),
        _ => Err(Fault::BusRefused),
    }
}

/// The name that the service gave its refusal. The text after it is not read.
fn refusal(error: &Error) -> Option<String> {
    let told = error.source()?.to_string();
    told.split(':').next().map(str::to_owned)
}

fn gone(error: &Error) -> bool {
    matches!(
        refusal(error).as_deref(),
        Some(
            "org.freedesktop.Secret.Error.NoSuchObject"
                | "org.freedesktop.DBus.Error.UnknownObject"
                | "org.freedesktop.DBus.Error.UnknownInterface"
                | "org.freedesktop.DBus.Error.UnknownMethod"
        )
    )
}

fn fault(error: &Error) -> Fault {
    match error {
        Error::Locked => return Fault::Locked,
        Error::Prompt => return Fault::Denied,
        _ => {}
    }
    match refusal(error).as_deref() {
        Some("org.freedesktop.Secret.Error.IsLocked") => Fault::Locked,
        Some(
            "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.DBus.Error.AuthFailed",
        ) => Fault::Denied,
        _ => Fault::Unavailable,
    }
}

fn attributes(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("mandate-entry", name)])
}

impl Vault for System {
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault> {
        check_name(name)?;
        let name = name.to_owned();
        self.with(move |collection, _| {
            on_entries(collection, &name, |items| match items {
                [] => Ok(Ok(None)),
                [one] => one
                    .get_secret()
                    .map(|value| Secret::checked(value).map(Some)),
                _ => Ok(Err(Fault::Twice)),
            })?
        })
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault> {
        check_name(name)?;
        check_value(value)?;
        let (name, value) = (name.to_owned(), Zeroizing::new(value.to_vec()));
        self.with(move |collection, asks| {
            on_entries(collection, &name, |items| match items {
                [] => {
                    asks(Fault::Unavailable);
                    collection
                        .create_item(&name, attributes(&name), &value, true, "text/plain")
                        .map(|_| Ok(()))
                }
                [one] => one.set_secret(&value, "text/plain").map(Ok),
                _ => Ok(Err(Fault::Twice)),
            })?
        })
    }

    fn delete(&self, name: &str) -> Result<bool, Fault> {
        check_name(name)?;
        let name = name.to_owned();
        self.with(move |collection, asks| {
            let mut there = false;
            on_entries(collection, &name, |items| {
                for item in items {
                    asks(Fault::Unavailable);
                    item.delete()?;
                    there = true;
                }
                Ok(())
            })?;
            Ok(there)
        })
    }

    fn unlock(&self) -> Result<(), Fault> {
        self.with(|collection, asks| {
            if collection.is_locked().map_err(|e| fault(&e))? {
                asks(Fault::Locked);
                collection.unlock().map_err(|error| match error {
                    Error::Prompt => Fault::Locked,
                    error => fault(&error),
                })?;
            }
            collection.ensure_unlocked().map_err(|e| fault(&e))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(60);

    fn stuck(asks: Option<Fault>) -> impl FnOnce(&dyn Fn(Fault)) -> Result<(), Fault> {
        move |ask| {
            if let Some(unanswered) = asks {
                ask(unanswered);
            }
            thread::sleep(LONG);
            Ok(())
        }
    }

    #[test]
    fn no_wait_is_without_an_end() {
        let store = within(SHORT, LONG, stuck(None));
        assert_eq!(store, Err(Fault::Unavailable));
        let person = within(LONG, SHORT, stuck(Some(Fault::Locked)));
        assert_eq!(person, Err(Fault::Locked));
    }
}
