//! Language 0.8 in `mandate-ir` (spec/assurance.md "Version gating", "The IR
//! schema"). No TypeScript reads 0.8, so nothing here is held to a stored
//! result; each expectation is written by hand.
//!
//! - The schema the crate embeds is the file in `spec/`, and it differs from
//!   that of 0.7 in four members only: its `$id`, its `title`, its
//!   `description` and the `language` enum. A slice of 0.8 that adds a
//!   construct adds its pointers to the list.
//! - A program of 0.8 is read by the schema of 0.8, which is closed, and by
//!   no other; each earlier schema takes its own version alone. 0.8 has no
//!   lock format of its own: a lock chooses its schema by its own `lock`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use mandate_ir::{
    IR_0_7_SCHEMA_TEXT, IR_0_8_SCHEMA_TEXT, LOCK_FORMAT_0_7, Language, Value, canonicalize,
    ir_schema, ir_schema_0_6, ir_schema_0_7, ir_schema_0_8, ir_schema_of, load_json, lock_schema,
    lock_schema_0_6, lock_schema_0_7, lock_schema_of, parse, ptr_token,
};
use mandate_testkit::{read_json, read_text};

fn json(text: &str) -> Value {
    parse(text).expect("strict JSON").value
}

/// Every JSON Pointer at which `a` and `b` differ: a member one has and the
/// other not, or a value that is not the same (an array is compared whole,
/// at its pointer).
fn differences(a: &Value, b: &Value, pointer: &str, out: &mut Vec<String>) {
    match (a.as_object(), b.as_object()) {
        (Some(x), Some(y)) => {
            for (k, v) in x.iter() {
                let at = format!("{pointer}/{}", ptr_token(k));
                match y.get(k) {
                    Some(w) => differences(v, w, &at, out),
                    None => out.push(at),
                }
            }
            for (k, _) in y.iter() {
                if x.get(k).is_none() {
                    out.push(format!("{pointer}/{}", ptr_token(k)));
                }
            }
        }
        _ => {
            if canonicalize(a) != canonicalize(b) {
                out.push(pointer.to_owned());
            }
        }
    }
}

#[test]
fn the_embedded_schema_of_0_8_is_the_file_in_spec_and_prepares() {
    let file = "spec/ir-0.8.schema.json";
    assert!(
        read_text(file).expect("the file") == IR_0_8_SCHEMA_TEXT,
        "{file}"
    );
    read_json(file).expect("strict JSON");
    ir_schema_0_8().expect("the 0.8 IR schema");
}

/// The 0.8 IR schema is the 0.7 one under the new version, with the mark
/// `irreversible` of a connector's tool (spec/assurance.md, "A connector's
/// irreversible write tool"), and nothing else.
#[test]
fn the_0_8_ir_schema_differs_from_the_0_7_one_only_where_listed() {
    let (old, new) = (json(IR_0_7_SCHEMA_TEXT), json(IR_0_8_SCHEMA_TEXT));
    let mut changed = Vec::new();
    differences(&old, &new, "", &mut changed);
    changed.sort();
    assert_eq!(
        changed,
        [
            "/$defs/Tool/properties/irreversible",
            "/$id",
            "/description",
            "/properties/language/enum",
            "/title"
        ]
    );
    assert_eq!(
        new.get("$id").and_then(Value::as_str),
        Some("https://mandate.dev/spec/ir/0.8/schema.json")
    );
    assert_eq!(
        new.get("title").and_then(Value::as_str),
        Some("Mandate canonical IR 0.8")
    );
    assert_eq!(
        new.get("properties")
            .and_then(|p| p.get("language"))
            .map(canonicalize)
            .as_deref(),
        Some(r#"{"enum":["mandate/0.8"]}"#)
    );
    assert_eq!(
        new.get("$defs")
            .and_then(|d| d.get("Tool"))
            .and_then(|t| t.get("properties"))
            .and_then(|p| p.get("irreversible"))
            .map(canonicalize)
            .as_deref(),
        Some(r#"{"const":true}"#)
    );
}

/// A minimal program of `language`, with `extra` members at its root.
fn program(language: &str, extra: &str) -> String {
    format!(
        r#"{{"language":"{language}","module":"example.minimal","version":"0.1"{extra},"defs":{{"Greeting":{{"kind":"type","type":{{"ref":"Text"}}}}}}}}"#
    )
}

/// What `load_json` gives, as `code at path` lines.
fn loaded(text: &str) -> Vec<String> {
    load_json(text)
        .diagnostics
        .iter()
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect()
}

/// The keyword and path of each raw error `schema` gives for `v`.
fn refused(schema: &mandate_ir::Schema, v: &Value) -> Vec<String> {
    schema
        .errors(v)
        .iter()
        .map(|e| format!("{} {}", e.keyword, e.instance_path))
        .collect()
}

#[test]
fn a_program_of_0_8_is_read_by_the_schema_of_0_8() {
    assert_eq!(loaded(&program("mandate/0.8", "")), Vec::<String>::new());
    let read = load_json(&program("mandate/0.8", ""));
    assert_eq!(
        read.program
            .as_ref()
            .and_then(|p| p.get("language"))
            .and_then(Value::as_str),
        Some("mandate/0.8")
    );
    // Closed in 0.8 too.
    assert_eq!(
        loaded(&program("mandate/0.8", r#","extra":1"#)),
        ["MDT-E0104 at /extra"]
    );
    // Each schema takes its own version alone.
    let v08 = json(&program("mandate/0.8", ""));
    let v07 = json(&program("mandate/0.7", ""));
    let v06 = json(&program("mandate/0.6", ""));
    let v05 = json(&program("mandate/0.5", ""));
    for earlier in [
        ir_schema().unwrap(),
        ir_schema_0_6().unwrap(),
        ir_schema_0_7().unwrap(),
    ] {
        assert_eq!(refused(earlier, &v08), ["enum /language"]);
    }
    for other in [&v07, &v06, &v05] {
        assert_eq!(refused(ir_schema_0_8().unwrap(), other), ["enum /language"]);
    }
    // The choice is by the exact value; anything else, an unknown version
    // included, goes to the schema of 0.1 to 0.5.
    let same = |a: &mandate_ir::Schema, b: &mandate_ir::Schema| std::ptr::eq(a, b);
    assert!(same(ir_schema_of(&v08).unwrap(), ir_schema_0_8().unwrap()));
    assert!(same(ir_schema_of(&v07).unwrap(), ir_schema_0_7().unwrap()));
    assert!(same(ir_schema_of(&v06).unwrap(), ir_schema_0_6().unwrap()));
    let v09 = json(&program("mandate/0.9", ""));
    assert!(same(ir_schema_of(&v09).unwrap(), ir_schema().unwrap()));
    // An unknown version is E0103, which names 0.8 as the last version read.
    let unknown = load_json(&program("mandate/0.9", ""));
    assert_eq!(unknown.diagnostics.len(), 1);
    let d = &unknown.diagnostics[0];
    assert_eq!(d.code, "MDT-E0103");
    assert!(
        d.message
            .contains("or \"mandate/0.7\" or \"mandate/0.8\". Use an explicit migration"),
        "{}",
        d.message
    );
    assert_eq!(Language::NEWEST, Language::V0_8);
}

/// 0.8 has no lock format of its own: the schema of a lock is chosen by its
/// own `lock`, the program's language does not choose it.
#[test]
fn a_lock_chooses_its_schema_by_its_own_format_in_0_8_too() {
    let same = |a: &mandate_ir::Schema, b: &mandate_ir::Schema| std::ptr::eq(a, b);
    let lock = |format: &str| json(&format!(r#"{{"lock":"{format}","modules":{{}}}}"#));
    assert!(same(
        lock_schema_of(&lock(LOCK_FORMAT_0_7)).unwrap(),
        lock_schema_0_7().unwrap()
    ));
    assert!(same(
        lock_schema_of(&lock("mandate/lock/0.6")).unwrap(),
        lock_schema_0_6().unwrap()
    ));
    // A lock format of 0.8 does not exist: it is read by the oldest schema,
    // which refuses what it does not know.
    assert!(same(
        lock_schema_of(&lock("mandate/lock/0.8")).unwrap(),
        lock_schema().unwrap()
    ));
}
