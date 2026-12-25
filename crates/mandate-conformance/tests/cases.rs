//! Every case of `conformance/run/`, run on the runtime that there is.

#![allow(clippy::expect_used)]

use mandate_conformance::{Case, NotImplemented, Outcome, run_case};

#[test]
fn every_case_is_pending_until_a_runtime_exists() {
    let ids = Case::ids().expect("the cases");
    let mut problems = Vec::new();
    let mut pending = Vec::new();
    for id in &ids {
        match Case::read(id) {
            Err(why) => problems.push(why),
            Ok(case) => match run_case(&case, &|| Box::new(NotImplemented), None) {
                Outcome::Pending => pending.push(id.as_str()),
                other => problems.push(format!("{id}: {other:?}")),
            },
        }
    }
    println!(
        "run cases: 0 passed, {} pending: {}",
        pending.len(),
        pending.join(" ")
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(!ids.is_empty());
    assert_eq!(pending.len(), ids.len());
}
