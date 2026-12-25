//! Every case of `conformance/run/`, run on the engine. The engine is empty on
//! WebAssembly, and so is this test.

#![cfg(not(target_family = "wasm"))]
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]

mod engine;

use mandate_conformance::{Case, Outcome, run_case};

use engine::{OnEngine, verifier};

/// `MANDATE_RUN_CASES` names the cases to run, with spaces between them; all
/// of them when it is not set.
#[test]
fn every_case_passes_on_the_engine() {
    let mut ids = Case::ids().expect("the cases");
    if let Ok(only) = std::env::var("MANDATE_RUN_CASES") {
        ids.retain(|id| only.split(' ').any(|one| one == id));
    }
    let next = std::sync::Mutex::new(ids.iter());
    let work = || {
        let mut done = Vec::new();
        while let Some(id) = { next.lock().unwrap().next() } {
            let outcome = match Case::read(id) {
                Err(why) => Outcome::Failed(why),
                Ok(case) => run_case(&case, &|| Box::new(OnEngine::new()), Some(verifier)),
            };
            if outcome != Outcome::Passed {
                println!("{id}: {outcome:?}");
            }
            done.push((id, outcome));
        }
        done
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut all: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    all.sort_by_key(|(id, _)| *id);
    let of = |outcome: &Outcome| all.iter().filter(|(_, o)| o == outcome).count();
    let (passed, pending) = (of(&Outcome::Passed), of(&Outcome::Pending));
    let rest = all
        .iter()
        .filter(|(_, outcome)| *outcome != Outcome::Passed);
    let rest: Vec<_> = rest
        .map(|(id, outcome)| format!("{id}: {outcome:?}"))
        .collect();
    println!(
        "run cases: {passed} passed, {pending} pending, {} failed",
        rest.len().saturating_sub(pending)
    );
    assert!(rest.is_empty(), "{}", rest.join("\n"));
    assert!(!ids.is_empty());
}
