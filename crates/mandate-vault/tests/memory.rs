//! The store in memory keeps the contract, refuses as a real one does, and no
//! text shows a value.

#![allow(clippy::expect_used, clippy::arithmetic_side_effects, missing_docs)]

mod common;

use mandate_vault::{Fault, Memory, Vault};

const FAULTS: [Fault; 8] = [
    Fault::Unavailable,
    Fault::Locked,
    Fault::EntryLocked,
    Fault::Denied,
    Fault::BusRefused,
    Fault::Name,
    Fault::Value,
    Fault::Twice,
];

#[test]
fn the_contract_holds() {
    common::holds(&Memory::new());
}

#[test]
fn a_store_that_refuses_is_not_an_empty_one() {
    let vault = Memory::new();
    vault.set("mandate/test/kept", b"made-up").expect("set");
    for fault in [Fault::Unavailable, Fault::Locked] {
        vault.refuse(Some(fault));
        common::refuses(&vault, fault);
    }
    vault.refuse(None);
    let kept = vault.get("mandate/test/kept").expect("open again");
    assert_eq!(kept.expect("kept").expose(), b"made-up");
}

#[test]
fn no_text_shows_a_value() {
    let vault = Memory::new();
    vault.set("mandate/test/shown", b"made-up").expect("set");
    let secret = vault.get("mandate/test/shown").expect("get").expect("one");
    let bytes = format!("{:?}", b"made-up");
    let value = "made-up ".repeat(400);
    let mut texts = vec![format!("{secret:?}"), format!("{secret:#?}")];
    let refused = [
        vault.set("mandate/test/shown", value.as_bytes()),
        vault.set(&value, b"made-up"),
    ];
    for fault in refused
        .into_iter()
        .map(|r| r.expect_err("refused"))
        .chain(FAULTS)
    {
        texts.extend([format!("{fault:?}"), fault.to_string()]);
    }
    for text in texts {
        assert!(
            !text.contains("made-up") && !text.contains(&bytes),
            "{text}"
        );
    }
}

#[test]
fn every_refusal_has_its_own_name() {
    let names = FAULTS.map(Fault::name);
    assert_eq!(
        names,
        [
            "vault_unavailable",
            "vault_locked",
            "vault_entry_locked",
            "vault_denied",
            "vault_bus_refused",
            "vault_name",
            "vault_value",
            "vault_twice"
        ]
    );
    for fault in FAULTS {
        assert!(
            fault
                .to_string()
                .starts_with(&format!("{}: ", fault.name()))
        );
    }
}
