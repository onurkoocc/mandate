//! The key vault of Mandate 1.0: a value under a name, in the credential store
//! of the system.
//!
//! | System | Store |
//! |---|---|
//! | Windows | Credential Manager, a generic credential that stays on this computer |
//! | Linux | Secret Service, the default collection |
//! | others | none: `vault_unavailable` |
//!
//! A store that is missing or locked is refused by its name; no other place is
//! taken instead. [`Memory`] is a store of its own for tests, which a caller has
//! to name.
//!
//! The store keeps a value from other accounts, and from a copy of the disk. It
//! does not keep it from another program of the same account.

mod memory;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

use std::ffi::OsString;
use std::fmt;

use chacha20poly1305 as _;
use getrandom as _;
use zeroize::Zeroizing;

pub use memory::Memory;

/// The most bytes that a value may have: what Credential Manager holds.
pub const MAX_VALUE: usize = 2560;

/// The most bytes that a name may have.
pub const MAX_NAME: usize = 200;

/// What every name begins with, so that no name reaches an entry of another
/// program.
pub const PREFIX: &str = "mandate/";

/// Why the vault did not do what was asked. The text holds neither a value nor
/// what the system said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// There is no store here, or it does not answer as it should.
    Unavailable,
    /// The store is there and locked.
    Locked,
    /// `DBUS_SESSION_BUS_ADDRESS` names something else than one Unix socket.
    BusRefused,
    /// The name does not begin with [`PREFIX`], is too long, or holds a
    /// character that is not allowed.
    Name,
    /// The value is empty or has more than [`MAX_VALUE`] bytes.
    Value,
    /// The store holds more than one entry of this name.
    Twice,
}

impl Fault {
    /// The name of the refusal.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unavailable => "vault_unavailable",
            Self::Locked => "vault_locked",
            Self::BusRefused => "vault_bus_refused",
            Self::Name => "vault_name",
            Self::Value => "vault_value",
            Self::Twice => "vault_twice",
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let told = match self {
            Self::Unavailable => {
                "the credential store of this system is missing or does not answer"
            }
            Self::Locked => "the credential store of this system is locked",
            Self::BusRefused => "DBUS_SESSION_BUS_ADDRESS is not the address of one Unix socket",
            Self::Name => "this is not a name of an entry of Mandate",
            Self::Value => "the value is empty or longer than 2560 bytes",
            Self::Twice => "the credential store holds this entry more than once",
        };
        write!(f, "{}: {told}", self.name())
    }
}

impl std::error::Error for Fault {}

/// A value from the vault. It is wiped from memory when it is dropped, and
/// `{:?}` does not show it.
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    /// The bytes themselves.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    fn checked(value: Vec<u8>) -> Result<Self, Fault> {
        let value = Self(Zeroizing::new(value));
        check_value(value.expose())?;
        Ok(value)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// A store of values under names.
pub trait Vault: Send + Sync {
    /// The value of `name`, or `None` when there is no such entry.
    ///
    /// # Errors
    ///
    /// A [`Fault`]; a store that is locked is never taken for a missing entry.
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault>;

    /// Keeps `value` under `name`, in place of the one that was there.
    ///
    /// # Errors
    ///
    /// A [`Fault`]; the entry is then as it was.
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault>;

    /// Removes `name` and says whether it was there.
    ///
    /// # Errors
    ///
    /// A [`Fault`].
    fn delete(&self, name: &str) -> Result<bool, Fault>;

    /// Asks the person to unlock the store, in the window of the system, and
    /// waits for the answer. The other functions never ask.
    ///
    /// # Errors
    ///
    /// [`Fault::Locked`] when it stays locked, or another [`Fault`].
    fn unlock(&self) -> Result<(), Fault>;
}

/// How the vault reads a variable of the environment: a caller gives
/// `std::env::var_os`, since this crate names no environment of its own. It
/// must be the one of this process, which the D-Bus client reads by itself.
pub type Environment = fn(&'static str) -> Option<OsString>;

/// The credential store of this system, after it has answered once. It may be
/// locked.
///
/// # Errors
///
/// [`Fault::Unavailable`] where there is none, and [`Fault::BusRefused`].
pub fn system(environment: Environment) -> Result<Box<dyn Vault>, Fault> {
    #[cfg(any(target_os = "linux", windows))]
    return Ok(Box::new(native::System::open(environment)?));
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = environment;
        Err(Fault::Unavailable)
    }
}

fn check_name(name: &str) -> Result<(), Fault> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._/-@:+".contains(&b);
    let own = name.strip_prefix(PREFIX).is_some_and(|own| !own.is_empty());
    if own && name.len() <= MAX_NAME && name.bytes().all(allowed) {
        Ok(())
    } else {
        Err(Fault::Name)
    }
}

fn check_value(value: &[u8]) -> Result<(), Fault> {
    if value.is_empty() || value.len() > MAX_VALUE {
        Err(Fault::Value)
    } else {
        Ok(())
    }
}
