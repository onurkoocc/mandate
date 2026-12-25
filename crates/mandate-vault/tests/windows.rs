//! Credential Manager itself: the contract, and a credential that stays on this
//! computer.

#![cfg(windows)]
#![allow(clippy::expect_used, clippy::arithmetic_side_effects, missing_docs)]

mod common;

use std::collections::HashMap;

use keyring_core::api::CredentialStoreApi;
use mandate_vault::{Fault, system};

#[test]
fn the_contract_holds() {
    let vault = system(std::env::var_os).expect("Credential Manager");
    common::holds(&*vault);
}

#[test]
fn a_credential_does_not_leave_this_computer() {
    let vault = system(std::env::var_os).expect("Credential Manager");
    let id = std::process::id();
    let name = format!("mandate/test/{id}/Local");
    let store = windows_native_keyring_store::Store::new().expect("a store");
    let at = |target: &str| {
        let how = HashMap::from([("target", target), ("persistence", "Enterprise")]);
        store.build("", "", Some(&how)).expect("an entry")
    };
    let raw = at(&format!("mandate/test/{id}/^local"));
    raw.set_secret(b"roams").expect("a credential that roams");

    let kept = vault.set(&name, b"made-up");
    let attributes = raw.get_attributes().expect("the credential itself");
    let value = raw.get_secret().expect("its value");
    raw.set_secret(b"").expect("an empty value");
    let empty = vault.get(&name).err();
    assert_eq!(vault.delete(&name), Ok(true));

    assert_eq!(kept, Ok(()));
    assert_eq!(
        attributes.get("persistence").map(String::as_str),
        Some("Local")
    );
    assert_eq!(value, b"made-up");
    assert_eq!(empty, Some(Fault::Value));
}
