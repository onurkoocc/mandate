//! The documents of `spec/v1/`: JSON, programs as text and as IR, packages,
//! bindings, manifests, decisions and exports.

use std::collections::BTreeSet;

use mandate_lang::adapter::Adapter;
use mandate_lang::binding::{Binding, Needs};
use mandate_lang::canonical::{Digest, digest};
use mandate_lang::lock::{Library, open_file, open_source};
use mandate_lang::{compile_ir, compile_text, print, program_digest, read_ir, read_text, to_json};
use mandate_runtime::{Json, Value};

use crate::harness::{file, files, fuzz, same};

fn member<'j>(json: &'j Json, name: &str) -> Option<&'j Json> {
    match json {
        Json::Object(members) => members.get(name),
        _ => None,
    }
}

/// The member of each case of a vector file.
fn members(path: &str, name: &str) -> Vec<Json> {
    let whole = Json::read(file(path).as_bytes()).unwrap_or_else(|e| panic!("{path}: {e}"));
    let Some(Json::List(cases)) = member(&whole, "cases") else {
        panic!("{path} has no cases");
    };
    cases
        .iter()
        .filter_map(|case| member(case, name).cloned())
        .collect()
}

fn bytes(json: Json) -> Vec<u8> {
    match json {
        Json::Text(text) => text.into_bytes(),
        other => other.to_canonical().into_bytes(),
    }
}

fn inputs(path: &str, name: &str) -> Vec<Vec<u8>> {
    members(path, name).into_iter().map(bytes).collect()
}

#[test]
fn json_is_read_alike_by_two_readers() {
    let mut seeds = inputs("vectors/v1/canonical/read.json", "input");
    seeds.extend(inputs("vectors/v1/canonical/values.json", "canonical"));
    seeds.extend(inputs("vectors/v1/canonical/outside.json", "input"));
    seeds.push(br#"{"a":[{"$dec":"0.5"},null,true,-12],"b":{"$some":"\u0131\n"}}"#.to_vec());
    fuzz("json", &seeds, |input| {
        let (ours, theirs) = (Json::read(input), verify_journal::read(input));
        same("a refusal", ours.is_ok(), theirs.is_ok())?;
        let _ = Json::read_outside(input);
        let (Ok(ours), Ok(theirs)) = (ours, theirs) else {
            return Ok(());
        };
        let text = ours.to_canonical();
        same("canonical text", &text, &theirs.to_string())?;
        same(
            "the text read again",
            Json::read_canonical(text.as_bytes()),
            Ok(ours.clone()),
        )?;
        if let Ok(value) = Value::from_json(&ours) {
            same("the value", value.to_canonical(), text)?;
        }
        Ok(())
    });
}

fn programs() -> Vec<Vec<u8>> {
    let mut seeds = inputs("vectors/v1/ir/texts.json", "text");
    seeds.push(file("vectors/v1/ir/tour.mdt").into_bytes());
    seeds.push(file("vectors/v1/ir/freight.mdt").into_bytes());
    seeds
}

#[test]
fn a_program_text_is_read_or_refused() {
    fuzz("program_text", &programs(), |input| {
        let Ok(reading) = read_text(input) else {
            return Ok(());
        };
        let program = reading.program;
        let ir = to_json(&program).to_canonical();
        same(
            "the program as IR",
            read_ir(ir.as_bytes()),
            Ok(program.clone()),
        )?;
        if compile_text(input).is_ok() {
            same(
                "the check of the IR",
                compile_ir(ir.as_bytes()).is_ok(),
                true,
            )?;
            let again = read_text(print(&program).as_bytes()).map(|r| r.program);
            same("the program printed", again, Ok(program))?;
        }
        Ok(())
    });
}

#[test]
fn an_ir_is_read_or_refused() {
    fuzz(
        "ir",
        &inputs("vectors/v1/ir/programs.json", "program"),
        |input| {
            let Ok(program) = read_ir(input) else {
                return same(
                    "a check of what is not read",
                    compile_ir(input).is_ok(),
                    false,
                );
            };
            let canonical = Json::read(input).map(|json| json.to_canonical());
            same(
                "the canonical text",
                canonical,
                Ok(to_json(&program).to_canonical()),
            )?;
            if compile_ir(input).is_ok() {
                let text = print(&program);
                let again = compile_text(text.as_bytes()).map(|(reading, _)| reading.program);
                same("the program printed", again, Ok(program))?;
            }
            Ok(())
        },
    );
}

#[test]
fn a_package_file_is_opened_or_refused() {
    let std = [Library::std_table()];
    let seeds = inputs("vectors/v1/lock/files.json", "text");
    fuzz("package_file", &seeds, |input| {
        let Ok(package) = open_file(input, &std) else {
            return Ok(());
        };
        let digest = package
            .portable
            .package_digest(&program_digest(&package.program));
        same("the package digest", digest, package.package_digest)
    });
    let seeds = inputs("vectors/v1/lock/sources.json", "document");
    fuzz("package_source", &seeds, |input| {
        let Ok(package) = open_source(input, &std) else {
            return Ok(());
        };
        let digest = package
            .portable
            .package_digest(&program_digest(&package.program));
        same("the package digest", digest, package.package_digest)
    });
}

fn needs(json: &Json) -> Option<Needs> {
    let texts = |list: &Json| match list {
        Json::List(items) => items
            .iter()
            .map(|item| match item {
                Json::Text(text) => text.clone(),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let Json::Text(package) = member(json, "package")? else {
        return None;
    };
    let Json::Object(secrets) = member(json, "adapter_secrets")? else {
        return None;
    };
    Some(Needs {
        package: Digest::parse(package)?,
        model: texts(member(json, "features")?).contains(&"infer".to_owned()),
        steps: member(json, "steps").map(texts).unwrap_or_default(),
        roles: texts(member(json, "roles")?),
        secrets: secrets
            .iter()
            .map(|(name, all)| (name.clone(), texts(all)))
            .collect(),
    })
}

#[test]
fn a_binding_is_read_or_refused() {
    let path = "vectors/v1/lock/bindings.json";
    let all: Vec<Needs> = members(path, "needs").iter().filter_map(needs).collect();
    assert!(!all.is_empty());
    fuzz("binding", &inputs(path, "binding"), |input| {
        let Ok(json) = Json::read(input) else {
            return Ok(());
        };
        for needs in &all {
            if let Ok(binding) = Binding::read(&json, needs) {
                same(
                    "the digest",
                    binding.digest,
                    digest("mandate/binding/1.0", &json),
                )?;
                same("the package", &binding.package, &needs.package)?;
            }
        }
        Ok(())
    });
}

#[test]
fn a_manifest_is_read_or_refused() {
    let seeds = inputs("vectors/v1/lock/adapters.json", "manifest");
    fuzz("manifest", &seeds, |input| {
        let Ok(json) = Json::read(input) else {
            return Ok(());
        };
        match Adapter::read(&json) {
            Ok(adapter) => same(
                "the digest",
                adapter.digest,
                digest("mandate/adapter/1.0", &json),
            ),
            Err(_) => Ok(()),
        }
    });
}

/// No export but an unchanged one is verified.
#[test]
fn an_export_is_verified_only_as_it_was_made() {
    let trust = file("vectors/v1/journal/trust.json");
    let trust = verify_journal::read(trust.as_bytes()).unwrap();
    let is_verified = |export: &[u8]| {
        verify_journal::verify(export, &trust).get("result").text() == Some("verified")
    };
    let mut seeds = files("vectors/v1/journal", |name| name.ends_with(".ndjson"));
    seeds.retain(|export| is_verified(export));
    assert!(seeds.len() > 20, "{}", seeds.len());
    let whole: BTreeSet<Vec<u8>> = seeds.iter().cloned().collect();
    fuzz("export", &seeds, |input| {
        same("verified", is_verified(input), whole.contains(input))
    });
}

/// Every line of a small export, with one byte changed at each place in turn.
#[test]
fn no_single_byte_of_an_export_can_change() {
    let trust = file("vectors/v1/journal/trust.json");
    let trust = verify_journal::read(trust.as_bytes()).unwrap();
    let export = file("vectors/v1/journal/assurance-stricter.ndjson").into_bytes();
    let result = |export: &[u8]| {
        verify_journal::verify(export, &trust)
            .get("result")
            .text()
            .map(str::to_owned)
    };
    assert_eq!(result(&export).as_deref(), Some("verified"));
    for at in 0..export.len() {
        let mut changed = export.clone();
        changed[at] ^= 1;
        assert_ne!(result(&changed).as_deref(), Some("verified"), "byte {at}");
    }
}

/// An envelope that is signed for a waiting engine, and those of the decision
/// vectors, which are signed for nobody it knows.
#[test]
fn a_decision_is_taken_only_as_it_was_signed() {
    let desk = crate::outside::Desk::new("decision");
    let mut engine = desk.engine();
    let signed = desk.signed(&mut engine);
    let mut seeds = vec![signed.to_canonical().into_bytes(); 3];
    seeds.extend(
        members("vectors/v1/decision/cases.json", "envelope")
            .into_iter()
            .map(bytes),
    );
    fuzz("decision", &seeds, |input| {
        let Ok(json) = Json::read(input) else {
            return Ok(());
        };
        if json == signed {
            return Ok(());
        }
        match engine.decide(&json, None) {
            Ok(_) => Err("another envelope was taken".to_owned()),
            Err(error) if error.reason().is_empty() => Err("no reason".to_owned()),
            Err(_) => Ok(()),
        }
    });
    assert!(engine.decide(&signed, None).is_ok());
}
