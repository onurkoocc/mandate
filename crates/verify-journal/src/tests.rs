#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::crypto::{Key, base64url, commitment, digest, raw_digest, signed_bytes, to_base64url};
use crate::fault::{Check, fault, must};
use crate::format::format;
use crate::schema::schemas;
use crate::times::millis;
use crate::value::Value;
use crate::{decision, read, verify};

fn bytes(file: &str) -> Vec<u8> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vectors/v1");
    std::fs::read(root.join(file)).expect(file)
}

fn vectors(file: &str) -> Value {
    let vectors = read::read_loose(&bytes(file)).expect(file);
    assert!(!vectors.is_null());
    vectors
}

struct Differences(Vec<String>, usize);

impl Differences {
    fn judge(&mut self, name: &str, found: &str, wanted: &str) {
        self.1 += 1;
        if found != wanted {
            self.0.push(format!("{name}: {found}, not {wanted}"));
        }
    }

    fn none(self, least: usize) {
        assert!(self.1 >= least, "only {} cases", self.1);
        assert!(self.0.is_empty(), "\n{}\n", self.0.join("\n"));
    }
}

fn cases(file: &str, least: usize, judge: impl Fn(&Value) -> (String, String)) {
    let mut differences = Differences(Vec::new(), 0);
    for case in vectors(file).get("cases").items() {
        let (found, wanted) = judge(case);
        differences.judge(case.get("name").str(), &found, &wanted);
    }
    differences.none(least);
}

fn said(result: Check<String>) -> String {
    result.unwrap_or_else(|fault| fault.reason.to_owned())
}

fn wanted(case: &Value, member: &str) -> String {
    let refused = case.get("refused").text();
    refused.unwrap_or(case.get(member).str()).to_owned()
}

#[test]
fn documents_are_read_and_written_as_the_page_says() {
    let plain = |case: &Value| case.get("input").str().as_bytes().to_vec();
    cases("canonical/read.json", 36, |case| {
        let input = match case.get("base64").text() {
            Some(text) => {
                let text = text.trim_end_matches('=').replace('+', "-");
                base64url(&text.replace('/', "_")).expect("base64")
            }
            None => plain(case),
        };
        let found = read::read(&input).map(|value| value.to_string());
        (said(found), wanted(case, "canonical"))
    });
    cases("canonical/bytes.json", 6, |case| {
        let found = read::read(&plain(case)).and_then(|value| {
            let text = value.to_string();
            must(text.as_bytes() == plain(case), "not_canonical")?;
            Ok(text)
        });
        (said(found), wanted(case, "canonical"))
    });
}

#[test]
fn digests_commitments_and_times_are_those_of_the_page() {
    cases("canonical/digests.json", 7, |case| {
        let given = Value::from(case.get("digest").str());
        let formed = schemas().decision("digest", &given);
        let found = match (case.member("document"), case.get("bytes").text()) {
            (Some(document), _) => Ok(digest(document)),
            (_, Some(text)) => Ok(raw_digest(text.as_bytes())),
            _ => formed
                .map_err(|_| fault("digest"))
                .map(|()| given.str().to_owned()),
        };
        (said(found), wanted(case, "digest"))
    });
    cases("canonical/commitments.json", 6, |case| {
        let document = read::read(case.get("input").str().as_bytes()).expect("a document");
        let found = commitment_of(&document);
        (said(found), wanted(case, "digest"))
    });
    cases("canonical/values.json", 67, |case| {
        if case.member("refused").is_some() {
            return Default::default();
        }
        let value = case.get("value");
        let found = format!("{value} {}", commitment("test", &"0".repeat(64), value));
        let wanted = [case.get("canonical").str(), case.get("commitment").str()];
        (found, wanted.join(" "))
    });
    cases("canonical/times.json", 8, |case| {
        let time = case.get("time").str();
        let found = millis(time).map(|_| time.to_owned());
        (said(found.ok_or(fault("time"))), wanted(case, "time"))
    });
    assert_eq!(
        millis("1970-01-02T00:00:00.001Z")
            .zip(millis("1970-01-01T00:00:00.000Z"))
            .map(|(a, b)| a - b),
        Some(86_400_001)
    );
}

fn commitment_of(document: &Value) -> Check<String> {
    format(document, "mandate/commitment/1.0")?;
    let members = ["format", "of", "salt", "value"];
    let unknown = document.members().all(|(name, _)| members.contains(&name));
    must(unknown, "unknown_field")?;
    let whole = members.iter().all(|name| document.member(name).is_some());
    must(whole, "missing_field")?;
    let text = |name: &str| document.get(name).str();
    Ok(commitment(text("of"), text("salt"), document.get("value")))
}

#[test]
fn ed25519_signatures_are_judged_in_the_strict_form() {
    cases("canonical/signatures.json", 14, |case| {
        let judge = || {
            let der = base64url(case.get("public_key").str())?;
            let signature = base64url(case.get("signature").str())?;
            let key = Key::from_spki(&der).map_err(|_| fault("signature_invalid"))?;
            let message = signed_bytes(case.get("statement"));
            key.verify(&message, &signature)?;
            Ok(format!("{} {}", to_base64url(&message), raw_digest(&der)))
        };
        let wanted = case.get("refused").text().map(str::to_owned);
        let valid = || {
            format!(
                "{} {}",
                case.get("signed_bytes").str(),
                case.get("key_id").str()
            )
        };
        (said(judge()), wanted.unwrap_or_else(valid))
    });
}

#[test]
fn the_digests_of_packages_are_those_of_the_lock() {
    cases("lock/packages.json", 1, |case| {
        if case.member("refused").is_some() || case.member("document").is_none() {
            return Default::default();
        }
        let found = digest(case.get("document"));
        (found, case.get("package_digest").str().to_owned())
    });
}

#[test]
fn every_decision_vector_gets_its_answer() {
    let document = vectors("decision/cases.json");
    cases("decision/cases.json", 65, |case| {
        let keys = document.get("keys").get(case.get("keys").str()).items();
        let found = decision::check(case.get("envelope"), keys, case.get("context"));
        let expect = case.get("expect");
        let wanted = expect
            .get("reason")
            .text()
            .unwrap_or(expect.get("id").str());
        (said(found), wanted.to_owned())
    });
}

#[test]
fn signatures_of_a_real_browser_are_valid() {
    let document = vectors("decision/browser.json");
    let signatures = document.get("signatures").items();
    assert_eq!(signatures.len(), 3);
    for signature in signatures {
        let part = |name: &str| base64url(signature.get(name).str()).expect(name);
        let key = Key::from_spki(&part("public_key")).expect("a key");
        let client = crate::crypto::sha256(&part("client_data_json"));
        let mut message = [part("authenticator_data"), client.to_vec()].concat();
        assert_eq!(key.verify(&message, &part("sig")), Ok(()));
        message[33] ^= 1;
        assert!(key.verify(&message, &part("sig")).is_err());
    }
}

fn holders<'a>(case: &'a Value, bindings: &'a Value) -> &'a Value {
    let run = case.get("run");
    let own = match case.get("kind").str() {
        "erase" | "reconcile" => {
            let mut approvals = case.get("approvals").items().iter().rev();
            let latest = approvals.find(|a| a.get("package") == run.get("package"));
            latest.unwrap_or(run)
        }
        _ => case,
    };
    let binding = bindings.get(own.get("binding").str());
    binding.get("roles").get(case.get("role").str())
}

#[test]
fn the_keys_that_count_are_those_of_the_binding() {
    let document = vectors("decision/bindings.json");
    cases("decision/bindings.json", 6, |case| {
        let found = holders(case, document.get("bindings"));
        (found.to_string(), case.get("expect").to_string())
    });
}

fn trust() -> Value {
    read(&bytes("journal/trust.json")).expect("trust.json")
}

#[test]
fn every_journal_vector_gets_its_answer() {
    let index = vectors("journal/index.json");
    let trust = trust();
    let mut differences = Differences(Vec::new(), 0);
    for case in index.get("cases").items() {
        let file = case.get("file").str();
        let report = verify(&bytes(&format!("journal/{file}")), &trust);
        let expect = case.get("expect");
        for (name, value) in expect.members() {
            differences.judge(
                file,
                &format!("{name} {}", report.get(name)),
                &format!("{name} {value}"),
            );
        }
    }
    differences.none(200);
}

#[test]
fn a_line_that_is_not_canonical_json_is_unreadable() {
    let export = String::from_utf8(full()).expect("text");
    for (from, to, reason) in [
        (
            "\"counts\":{",
            "\"counts\":{\"anchors\":1.5,",
            "not_canonical",
        ),
        (
            "\"counts\":{",
            "\"counts\":{\"anchors\":-0,",
            "not_canonical",
        ),
        (
            "\"counts\":{",
            "\"counts\":{\"\\ud800\":1,",
            "not_canonical",
        ),
        ("\"counts\":{", "\"counts\":{\"events\":1,", "not_canonical"),
        ("{", "\u{feff}{", "syntax"),
        ("{", "[", "syntax"),
    ] {
        let report = verify(export.replacen(from, to, 1).as_bytes(), &trust());
        assert_eq!(report.get("result").str(), "unreadable", "{to}");
        assert_eq!(report.get("reason").str(), reason, "{to}");
        assert_eq!(report.get("line").int(), Some(1), "{to}");
    }
}

fn full() -> Vec<u8> {
    bytes("journal/full.ndjson")
}

fn any_changed_byte_is_found(stride: usize) {
    let (export, trust) = (full(), trust());
    assert_eq!(verify(&export, &trust).get("result").str(), "verified");
    let mut reasons = BTreeMap::<String, usize>::new();
    for at in (0..export.len()).step_by(stride) {
        let mut changed = export.clone();
        changed[at] ^= 1;
        let report = verify(&changed, &trust);
        assert_ne!(report.get("result").str(), "verified", "byte {at}");
        *reasons
            .entry(report.get("reason").str().to_owned())
            .or_default() += 1;
    }
    println!("{reasons:?}");
}

#[test]
fn a_changed_byte_is_found() {
    any_changed_byte_is_found(211);
}

#[test]
#[ignore = "takes minutes; run it with --release"]
fn every_changed_byte_is_found() {
    any_changed_byte_is_found(1);
}

#[test]
fn a_dropped_a_repeated_and_a_swapped_line_is_found() {
    let (export, trust) = (full(), trust());
    let lines: Vec<&[u8]> = export.split_inclusive(|b| *b == b'\n').collect();
    let bad = |lines: &[&[u8]], what: &str| {
        let report = verify(&lines.concat(), &trust);
        assert_ne!(report.get("result").str(), "verified", "{what}");
    };
    for at in 0..lines.len() {
        let mut changed = lines.clone();
        changed.remove(at);
        bad(&changed, &format!("without line {at}"));
        changed.insert(at, lines[at]);
        changed.insert(at, lines[at]);
        bad(&changed, &format!("line {at} twice"));
        if at > 0 {
            let mut changed = lines.clone();
            changed.swap(at - 1, at);
            bad(&changed, &format!("line {at} swapped"));
        }
        bad(&lines[..at], &format!("cut at line {at}"));
    }
}

#[test]
fn a_trust_document_that_does_not_fit_is_refused() {
    let read = |text: &str| read(text.as_bytes()).expect("a document");
    for (trust, reason) in [
        (Value::Null, "shape"),
        (
            read(r#"{"format":"mandate/trust/2.0"}"#),
            "unsupported_format",
        ),
        (read(r#"{"format":"mandate/trust/1.0"}"#), "missing_field"),
    ] {
        let report = verify(&full(), &trust);
        assert_eq!(report.get("reason").str(), reason);
        assert_eq!(crate::exit_code(&report), 2);
    }
}

#[test]
fn an_event_type_is_known_exactly_when_the_schema_knows_it() {
    let schema: Value = read(include_bytes!("../../../spec/v1/journal.schema.json")).expect("json");
    let named = schema.get("$defs").members();
    let named: BTreeSet<&str> = named.filter_map(|(n, _)| n.strip_prefix("data_")).collect();
    assert_eq!(
        crate::export::EVENTS.into_iter().collect::<BTreeSet<_>>(),
        named
    );
}
