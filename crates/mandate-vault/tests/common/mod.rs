use mandate_vault::{Fault, MAX_NAME, MAX_VALUE, Vault};

fn value(vault: &dyn Vault, name: &str) -> Option<Vec<u8>> {
    let found = vault.get(name).expect("the store answers");
    found.map(|secret| secret.expose().to_vec())
}

pub fn holds(vault: &dyn Vault) {
    let own = format!("mandate/test/{}", std::process::id());
    let (small, capital) = (format!("{own}/key"), format!("{own}/KEY"));

    vault.unlock().expect("an open store stays open");
    assert_eq!(value(vault, &small), None);
    assert_eq!(vault.delete(&small), Ok(false));

    vault.set(&small, b"made-up").expect("set");
    assert_eq!(value(vault, &small).as_deref(), Some(&b"made-up"[..]));
    vault.set(&small, b"made-up too").expect("set again");
    assert_eq!(value(vault, &small).as_deref(), Some(&b"made-up too"[..]));

    assert_eq!(value(vault, &capital), None, "capitals are told apart");
    vault.set(&capital, b"another").expect("set");
    assert_eq!(value(vault, &small).as_deref(), Some(&b"made-up too"[..]));
    assert_eq!(vault.delete(&capital), Ok(true));
    assert_eq!(value(vault, &small).as_deref(), Some(&b"made-up too"[..]));

    let bytes: Vec<u8> = (0..=u8::MAX).cycle().take(MAX_VALUE).collect();
    vault
        .set(&small, &bytes)
        .expect("any bytes, up to the limit");
    assert_eq!(value(vault, &small), Some(bytes.clone()));
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(vault.set(&small, &long), Err(Fault::Value));
    assert_eq!(vault.set(&small, b""), Err(Fault::Value));
    assert_eq!(
        value(vault, &small),
        Some(bytes),
        "a refusal changes nothing"
    );

    let longest = format!("{own}/{}", "n".repeat(MAX_NAME - own.len() - 1));
    vault.set(&longest, b"made-up").expect("the longest name");
    assert_eq!(vault.delete(&longest), Ok(true));

    for name in [
        "",
        "mandate/",
        "other/key",
        "mandate/a b",
        "mandate/a^b",
        "mandate/a*",
        "mandate/\u{131}",
        "mandate/a\0b",
        &format!("{longest}n"),
    ] {
        assert_eq!(vault.set(name, b"made-up"), Err(Fault::Name), "{name:?}");
        assert_eq!(vault.get(name).err(), Some(Fault::Name), "{name:?}");
        assert_eq!(vault.delete(name), Err(Fault::Name), "{name:?}");
    }

    assert_eq!(vault.delete(&small), Ok(true));
    assert_eq!(value(vault, &small), None);
    assert_eq!(vault.delete(&small), Ok(false));
}

#[allow(dead_code)]
pub fn refuses(vault: &dyn Vault, fault: Fault) {
    let name = "mandate/test/refused";
    assert_eq!(vault.get(name).err(), Some(fault));
    assert_eq!(vault.set(name, b"made-up"), Err(fault));
    assert_eq!(vault.delete(name), Err(fault));
    assert_eq!(vault.unlock(), Err(fault));
}
