use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use zeroize::Zeroizing;

use crate::{Fault, Secret, Vault, check_name, check_value};

/// A store that is gone with the process, for tests. It can be made to refuse
/// as a real one does.
#[derive(Default)]
pub struct Memory(Mutex<State>);

#[derive(Default)]
struct State {
    entries: BTreeMap<String, Zeroizing<Vec<u8>>>,
    refusal: Option<Fault>,
}

impl Memory {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Refuses everything with `fault` from now on, or nothing any more.
    pub fn refuse(&self, fault: Option<Fault>) {
        if let Ok(mut state) = self.0.lock() {
            state.refusal = fault;
        }
    }

    fn state(&self) -> Result<MutexGuard<'_, State>, Fault> {
        let state = self.0.lock().map_err(|_| Fault::Unavailable)?;
        state.refusal.map_or(Ok(state), Err)
    }
}

impl Vault for Memory {
    fn get(&self, name: &str) -> Result<Option<Secret>, Fault> {
        check_name(name)?;
        let state = self.state()?;
        let value = state.entries.get(name);
        value.map(|v| Secret::checked(v.to_vec())).transpose()
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), Fault> {
        check_name(name)?;
        check_value(value)?;
        let value = Zeroizing::new(value.to_vec());
        self.state()?.entries.insert(name.to_owned(), value);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<bool, Fault> {
        check_name(name)?;
        Ok(self.state()?.entries.remove(name).is_some())
    }

    fn unlock(&self) -> Result<(), Fault> {
        self.state().map(|_| ())
    }
}
