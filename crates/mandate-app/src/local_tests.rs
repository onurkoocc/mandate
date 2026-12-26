#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use mandate_engine::{Model as _, Places as _};
use mandate_vault::Memory;

use super::Local;
use crate::home::Home;
use crate::json::{NULL, number, object, word};
use crate::keys::Keys;
use crate::say::Fail;

#[test]
fn each_run_that_is_not_taken_up_is_refused_for_its_own_model() {
    let place = std::env::temp_dir().join(format!("mandate-local-{}", std::process::id()));
    let home = Home::at(place.clone(), Keys::of(Arc::new(Memory::default()))).unwrap();
    let local = Local::new(&home).unwrap();
    assert_eq!(local.secret("nothing"), None);
    for name in ["first:1", "second:1"] {
        let model = object([
            ("effort", NULL),
            ("endpoint", word("http://127.0.0.1:1/v1")),
            ("max_output_tokens", number(4096)),
            ("model", word(name)),
            ("provider", word("ollama")),
            ("revision", word("0".repeat(64))),
        ]);
        let reason = local.takes_up(&object([("model", model)])).unwrap_err();
        assert_eq!(reason, "model_not_qualified");
        if name == "second:1" {
            let told = local.explained(Fail::named(&reason)).message;
            assert!(told.contains("second:1"), "{told}");
        }
    }
    drop(local);
    std::fs::remove_dir_all(place).unwrap();
}
