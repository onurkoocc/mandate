//! The frozen golden, program and span gates hold different outputs of the
//! same sources. Each source must still reach all three gates.

#![allow(clippy::expect_used, missing_docs)]

use mandate_ir::Value;
use mandate_testkit::{files, golden::Golden, read_json, read_text};

fn vector_sources(dir: &str) -> Vec<String> {
    let mut sources = Vec::new();
    for name in files(dir).expect("the vector directory") {
        let vector = read_json(&format!("{dir}/{name}")).expect("a stored vector");
        let source = vector
            .get("source")
            .and_then(Value::as_str)
            .expect("the vector's source path");
        read_text(source).expect("the source the vector names");
        sources.push(source.to_owned());
    }
    sources.sort();
    sources
}

#[test]
fn golden_programs_have_one_program_vector_and_one_span_vector_each() {
    let golden = Golden::load().expect("the frozen golden file");
    let mut sources: Vec<String> = golden.programs().map(str::to_owned).collect();
    sources.sort();
    assert!(!sources.is_empty(), "the golden file lists its sources");
    assert_eq!(vector_sources("vectors/programs"), sources);
    assert_eq!(vector_sources("vectors/spans"), sources);
}
