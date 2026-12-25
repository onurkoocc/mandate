#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::collections::BTreeSet;

use crate::crypto::{Key, base64url, commitment, digest, raw_digest, signed_bytes, to_base64url};
use crate::fault::{Check, fault, must};
use crate::format::format;
use crate::schema::schemas;
use crate::times::millis;
use crate::value::Value;
use crate::{decision, read};

macro_rules! file {
    ($path:literal) => {
        include_bytes!(concat!("../../../vectors/v1/", $path))
    };
}

fn vectors(bytes: &[u8]) -> Value {
    let vectors = read::read_loose(bytes).expect("vectors");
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

fn cases(file: &[u8], least: usize, judge: impl Fn(&Value) -> (String, String)) {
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
    cases(file!("canonical/read.json"), 36, |case| {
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
    cases(file!("canonical/bytes.json"), 6, |case| {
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
    cases(file!("canonical/digests.json"), 7, |case| {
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
    cases(file!("canonical/commitments.json"), 6, |case| {
        let document = read::read(case.get("input").str().as_bytes()).expect("a document");
        let found = commitment_of(&document);
        (said(found), wanted(case, "digest"))
    });
    cases(file!("canonical/values.json"), 67, |case| {
        if case.member("refused").is_some() {
            return Default::default();
        }
        let value = case.get("value");
        let found = format!("{value} {}", commitment("test", &"0".repeat(64), value));
        let wanted = [case.get("canonical").str(), case.get("commitment").str()];
        (found, wanted.join(" "))
    });
    cases(file!("canonical/times.json"), 8, |case| {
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
    must(matches!(document, Value::Object(_)), "wrong_shape")?;
    format(document, "mandate/commitment/1.0")?;
    let members = ["format", "of", "salt", "value"];
    let unknown = document.members().all(|(name, _)| members.contains(&name));
    must(unknown, "unknown_field")?;
    let whole = members.iter().all(|name| document.member(name).is_some());
    must(whole, "missing_field")?;
    let text = |name: &str| document.get(name).str();
    let (of, salt) = (text("of"), text("salt"));
    let small = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let purpose = of.starts_with(|c: char| c.is_ascii_lowercase())
        && of.bytes().all(|b| small(b) || b == b'_');
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    must(
        purpose && salt.len() == 64 && salt.bytes().all(hex),
        "wrong_shape",
    )?;
    Ok(commitment(text("of"), text("salt"), document.get("value")))
}

#[test]
fn ed25519_signatures_are_judged_in_the_strict_form() {
    cases(file!("canonical/signatures.json"), 14, |case| {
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
    cases(file!("lock/packages.json"), 1, |case| {
        if case.member("refused").is_some() || case.member("document").is_none() {
            return Default::default();
        }
        let found = digest(case.get("document"));
        (found, case.get("package_digest").str().to_owned())
    });
}

#[test]
fn every_decision_vector_gets_its_answer() {
    let document = vectors(file!("decision/cases.json"));
    cases(file!("decision/cases.json"), 65, |case| {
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
    let document = vectors(file!("decision/browser.json"));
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
    let document = vectors(file!("decision/bindings.json"));
    cases(file!("decision/bindings.json"), 6, |case| {
        let found = holders(case, document.get("bindings"));
        (found.to_string(), case.get("expect").to_string())
    });
}

#[test]
fn an_event_type_is_known_exactly_when_the_schema_knows_it() {
    let schema: Value =
        crate::read(include_bytes!("../../../spec/v1/journal.schema.json")).expect("json");
    let named = schema.get("$defs").members();
    let named: BTreeSet<&str> = named.filter_map(|(n, _)| n.strip_prefix("data_")).collect();
    assert_eq!(
        crate::export::EVENTS.into_iter().collect::<BTreeSet<_>>(),
        named
    );
}
