//! Runs a target on the stored findings, on its own inputs and on damaged ones
//! made from a fixed seed, for a bounded time.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::mutate::mutate;
use crate::random::Random;

/// One damaged input may take this long; the time of a reader that grows
/// faster than its input is a finding too.
const SLOW: Duration = Duration::from_secs(10);
const CASES: u64 = 20_000;

fn number(name: &str, usual: u64) -> u64 {
    let given = std::env::var(name).ok();
    given.map_or(usual, |n| {
        n.parse().unwrap_or_else(|_| panic!("{name} is no number"))
    })
}

pub fn seconds() -> Duration {
    Duration::from_secs(number("MANDATE_FUZZ_SECONDS", 5))
}

fn is_long() -> bool {
    std::env::var_os("MANDATE_FUZZ_SECONDS").is_some()
}

/// The number of the case, mixed with the seed and the name of the target.
pub fn random_of(name: &str, case: u64) -> Random {
    let seed = number("MANDATE_FUZZ_SEED", 1);
    let name = name
        .bytes()
        .fold(seed, |all, b| all.wrapping_mul(257).wrapping_add(b.into()));
    Random::new(Random::new(name ^ case.wrapping_mul(0x9e37_79b9)).next())
}

/// Numbers of cases until the time is over; a short run ends at a fixed one.
pub fn cases() -> impl Iterator<Item = u64> {
    let start = Instant::now();
    let most = if is_long() { u64::MAX } else { CASES };
    let time = seconds();
    (0..most).take_while(move |_| start.elapsed() < time)
}

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

pub fn file(path: &str) -> String {
    std::fs::read_to_string(repo(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub fn files(folder: &str, wanted: impl Fn(&str) -> bool) -> Vec<Vec<u8>> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(repo(folder))
        .unwrap_or_else(|e| panic!("{folder}: {e}"))
        .map(|entry| entry.unwrap().path())
        .collect();
    found.sort();
    let named = |path: &PathBuf| {
        path.file_name()
            .is_some_and(|n| wanted(&n.to_string_lossy()))
    };
    found
        .into_iter()
        .filter(named)
        .map(|path| std::fs::read(path).unwrap())
        .collect()
}

/// What is wrong with the way a reader took an input.
type Wrong = Result<(), String>;

fn attempt(run: &mut dyn FnMut(&[u8]) -> Wrong, input: &[u8]) -> Wrong {
    let start = Instant::now();
    match catch_unwind(AssertUnwindSafe(|| run(input))) {
        Err(_) => Err("a panic".to_owned()),
        Ok(Ok(())) if start.elapsed() > SLOW => Err(format!("{:?}", start.elapsed())),
        Ok(result) => result,
    }
}

/// Leaves out parts for as long as the finding stays.
fn smaller(run: &mut dyn FnMut(&[u8]) -> Wrong, input: Vec<u8>) -> Vec<u8> {
    let end = Instant::now() + Duration::from_secs(30);
    let mut kept = input;
    let mut size = kept.len() / 2;
    while size > 0 {
        let mut at = 0;
        while at < kept.len() && Instant::now() < end {
            let mut less = kept.clone();
            less.drain(at..(at + size).min(kept.len()));
            if attempt(run, &less).is_err() {
                kept = less;
            } else {
                at += size;
            }
        }
        size /= 2;
    }
    kept
}

/// Fails with the first input, made smaller, for which `run` gives an error,
/// panics or is slow.
pub fn fuzz(name: &str, inputs: &[Vec<u8>], mut run: impl FnMut(&[u8]) -> Wrong) {
    let findings = repo("crates/mandate-proof/findings").join(name);
    let stored: Vec<PathBuf> = std::fs::read_dir(&findings)
        .map(|all| all.map(|entry| entry.unwrap().path()).collect())
        .unwrap_or_default();
    for path in &stored {
        let result = attempt(&mut run, &std::fs::read(path).unwrap());
        assert_eq!(result, Ok(()), "{}", path.display());
    }
    assert!(!inputs.is_empty(), "{name} has no input to start from");
    for (at, input) in inputs.iter().enumerate() {
        assert_eq!(attempt(&mut run, input), Ok(()), "input {at} of {name}");
    }
    let mut done = 0;
    for case in cases() {
        let input = mutate(&mut random_of(name, case), inputs);
        if let Err(wrong) = attempt(&mut run, &input) {
            let input = smaller(&mut run, input);
            let wrong = attempt(&mut run, &input).err().unwrap_or(wrong);
            let kept = findings.join(format!("case-{case}"));
            let stored =
                std::fs::create_dir_all(&findings).and_then(|()| std::fs::write(&kept, &input));
            panic!(
                "{name}, case {case}: {wrong}\n{} ({stored:?})\n{}",
                kept.display(),
                input.escape_ascii()
            );
        }
        done += 1;
    }
    println!(
        "{name}: {} stored findings, {} inputs and {done} damaged ones",
        stored.len(),
        inputs.len()
    );
}

/// Whether two results are the same.
pub fn same<T: PartialEq + std::fmt::Debug>(what: &str, a: T, b: T) -> Wrong {
    if a == b {
        return Ok(());
    }
    Err(format!("{what}: {a:?} and {b:?}"))
}
