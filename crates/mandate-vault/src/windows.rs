use std::collections::HashMap;
use std::sync::Arc;

use keyring_core::api::CredentialStoreApi;
use keyring_core::{Entry, Error};
use windows_native_keyring_store::Store;

use crate::{Environment, Fault, Secret, Vault, check_name, check_value};

/// How the store crate writes `ERROR_ACCESS_DENIED`.
const ACCESS_DENIED: &str = "Windows error code 5";

pub(crate) struct System(Arc<Store>);

impl System {
    pub(crate) fn open(_: Environment) -> Result<Self, Fault> {
        let system = Self(Store::new().map_err(fault)?);
        system.get("mandate/is-it-there")?;
        Ok(system)
    }

    fn entry(&self, name: &str) -> Result<Entry, Fault> {
        check_name(name)?;
        let target = target(name);
        let how = HashMap::from([("target", target.as_str()), ("persistence", "Local")]);
        self.0.build("", "", Some(&how)).map_err(fault)
    }
}

/// Credential Manager does not tell capitals from small letters, so a capital
/// is written as `^` and its small letter. No name holds a `^`.
fn target(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('^');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

fn fault(error: Error) -> Fault {
    match error {
        Error::TooLong(..) => Fault::Value,
        Error::NoStorageAccess(_) => Fault::Denied,
        Error::PlatformFailure(why) if why.to_string() == ACCESS_DENIED => Fault::Denied,
        _ => Fault::Unavailable,
    }
}

impl Vault for System {
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault> {
        match self.entry(name)?.get_secret() {
            Ok(value) => Secret::checked(value).map(Some),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(fault(error)),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault> {
        let entry = self.entry(name)?;
        check_value(value)?;
        entry.set_secret(value).map_err(fault)
    }

    fn delete(&self, name: &str) -> Result<bool, Fault> {
        match self.entry(name)?.delete_credential() {
            Ok(()) => Ok(true),
            Err(Error::NoEntry) => Ok(false),
            Err(error) => Err(fault(error)),
        }
    }

    fn unlock(&self) -> Result<(), Fault> {
        self.get("mandate/is-it-there").map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_not_a_store_that_is_missing() {
        let failure = |text: &str| fault(Error::PlatformFailure(text.into()));
        assert_eq!(failure(ACCESS_DENIED), Fault::Denied);
        assert_eq!(failure("Windows error code 50"), Fault::Unavailable);
        let no_session = "Windows ERROR_NO_SUCH_LOGON_SESSION".into();
        assert_eq!(fault(Error::NoStorageAccess(no_session)), Fault::Denied);
    }
}
