use std::collections::HashMap;

use secret_service::blocking::{Collection, SecretService};
use secret_service::{EncryptionType, Error};

use crate::{Environment, Fault, Secret, Vault, check_name, check_value};

/// It connects anew for each call, after a look at the address, so that a
/// service that was started again is found.
pub(crate) struct System(Environment);

impl System {
    pub(crate) fn open(environment: Environment) -> Result<Self, Fault> {
        let system = Self(environment);
        with(&system.connect()?, |_| Ok(()))?;
        Ok(system)
    }

    fn connect(&self) -> Result<SecretService<'static>, Fault> {
        check_bus(self.0)?;
        SecretService::connect(EncryptionType::Dh).map_err(fault)
    }

    fn unlocked<T>(
        &self,
        work: impl FnOnce(&Collection<'_>) -> Result<T, Error>,
    ) -> Result<T, Fault> {
        with(&self.connect()?, |collection| {
            collection.ensure_unlocked()?;
            work(collection)
        })
    }
}

fn with<T>(
    service: &SecretService<'_>,
    work: impl FnOnce(&Collection<'_>) -> Result<T, Error>,
) -> Result<T, Fault> {
    let collection = service.get_default_collection().map_err(fault)?;
    collection.is_locked().map_err(fault)?;
    work(&collection).map_err(fault)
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

fn fault(error: Error) -> Fault {
    let locked = match &error {
        Error::Locked | Error::Prompt => true,
        Error::Zbus(_) | Error::ZbusFdo(_) => error
            .to_string()
            .contains("org.freedesktop.Secret.Error.IsLocked"),
        _ => false,
    };
    if locked {
        Fault::Locked
    } else {
        Fault::Unavailable
    }
}

fn attributes(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("mandate-entry", name)])
}

impl Vault for System {
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault> {
        check_name(name)?;
        let found = self.unlocked(|collection| {
            let items = collection.search_items(attributes(name))?;
            match items.as_slice() {
                [] => Ok(Ok(None)),
                [one] => one.get_secret().map(|value| Ok(Some(value))),
                _ => Ok(Err(Fault::Twice)),
            }
        })??;
        found.map(Secret::checked).transpose()
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault> {
        check_name(name)?;
        check_value(value)?;
        self.unlocked(|collection| {
            let items = collection.search_items(attributes(name))?;
            match items.as_slice() {
                [] => collection
                    .create_item(name, attributes(name), value, true, "text/plain")
                    .map(|_| Ok(())),
                [one] => one.set_secret(value, "text/plain").map(Ok),
                _ => Ok(Err(Fault::Twice)),
            }
        })?
    }

    fn delete(&self, name: &str) -> Result<bool, Fault> {
        check_name(name)?;
        self.unlocked(|collection| {
            let items = collection.search_items(attributes(name))?;
            for item in &items {
                item.delete()?;
            }
            Ok(!items.is_empty())
        })
    }

    fn unlock(&self) -> Result<(), Fault> {
        with(&self.connect()?, |collection| {
            if collection.is_locked()? {
                collection.unlock()?;
            }
            collection.ensure_unlocked()
        })
    }
}
