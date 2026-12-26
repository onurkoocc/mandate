#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::path::PathBuf;

use super::*;
use crate::bytes::members;

/// Reasons that another step gives: reading, the seal, the chain, the
/// anchors, the payload lines, the signatures and what only an export has.
const ELSEWHERE: [&str; 30] = [
    "anchor_mismatch",
    "anchor_missing",
    "anchor_unreferenced",
    "bad_line_end",
    "count_mismatch",
    "decision_missing",
    "decision_unreferenced",
    "depth",
    "erasure_unrecorded",
    "evidence_unreferenced",
    "hash_mismatch",
    "invalid_utf8",
    "key_ended",
    "ledger_mismatch",
    "line_order",
    "missing_field",
    "not_canonical",
    "payload_after_erase",
    "payload_missing",
    "payload_unreferenced",
    "prev_mismatch",
    "revision_mismatch",
    "run_mismatch",
    "seal_invalid",
    "seal_missing",
    "seq_gap",
    "signature_invalid",
    "unknown_key",
    "unsupported_format",
    "user_not_verified",
];

/// Exports whose fault is in the first event or in a line of a payload, a
/// decision, the package or the header, which this test does not replay. The
/// amount of a cost follows from the tariff and the request, which are payloads,
/// and so does what a question asks and what a person answered.
const NOT_IN_EVENTS: [&str; 45] = [
    "asks-over-limit-by-budget.ndjson",
    "asks-over-limit-by-criterion.ndjson",
    "asks-over-limit.ndjson",
    "begins-running.ndjson",
    "card-not-text.ndjson",
    "changed-decision-id.ndjson",
    "changed-file.ndjson",
    "changed-payload.ndjson",
    "changed-salt.ndjson",
    "cost-by-two-tariffs.ndjson",
    "cost-finer-than-millionths.ndjson",
    "cost-of-other-amount.ndjson",
    "cost-of-other-band.ndjson",
    "cost-of-other-model.ndjson",
    "cost-of-other-provider.ndjson",
    "late-cost-of-other-amount.ndjson",
    "manifest-names-a-role.ndjson",
    "manifest-of-other-form.ndjson",
    "manifest-with-more.ndjson",
    "manifest-without-a-name.ndjson",
    "odd-request-and-forged-evidence.ndjson",
    "other-binding.ndjson",
    "other-package-shape.ndjson",
    "request-of-empty-model.ndjson",
    "request-of-nothing.ndjson",
    "request-with-more.ndjson",
    "request-without-model.ndjson",
    "sample-answered-in-words.ndjson",
    "sample-asked-twice.ndjson",
    "sample-expired-and-succeeded.ndjson",
    "sample-of-other-role.ndjson",
    "sample-open-and-written.ndjson",
    "sample-refused-and-succeeded.ndjson",
    "sample-refused-and-written.ndjson",
    "tariff-of-no-day.ndjson",
    "tariff-of-other-form.ndjson",
    "tariff-of-year-zero.ndjson",
    "tariff-out-of-range.ndjson",
    "tariff-with-gap.ndjson",
    "tariff-with-overlap.ndjson",
    "unknown-export-feature.ndjson",
    "value-with-bytes.ndjson",
    "withheld-as-other-purpose.ndjson",
    "withheld-with-bytes.ndjson",
    "withheld-with-value.ndjson",
];

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vectors/v1/journal")
}

fn replay(bytes: &[u8]) -> Result<Run, (String, i64)> {
    let lines: Vec<Json> = bytes
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| Json::read(line).map_err(|fault| (fault.name().to_owned(), 0)))
        .collect::<Result<_, _>>()?;
    let of = |kind: &'static str| lines.iter().filter(move |line| text(line, "line") == kind);
    let by_id = |kind: &'static str, id: &str| of(kind).find(|line| text(line, "id") == id);
    let package = of("package").next().unwrap();
    let first = get(of("event").next().unwrap(), "event");
    let mut run = Run::new(text(first, "ledger"), text(first, "run"));
    let at = |reason: &str, event: &Json| (reason.to_owned(), int(event, "seq"));
    if !list(get(get(first, "data"), "features")).is_empty() {
        return Err(at("unsupported_feature", first));
    }
    for line in of("event") {
        let event = get(line, "event");
        if let Some(fault) = event_fault(event) {
            return Err(at(fault, event));
        }
    }
    run.follow_package(
        get(first, "data"),
        get(package, "document"),
        get(package, "program"),
    )
    .map_err(|reason| at(reason, first))?;
    for line in of("event") {
        let event = get(line, "event");
        let data = get(event, "data");
        let decision = by_id("decision", text(data, "decision"));
        let evidence = by_id("evidence", text(data, "evidence"));
        let named = Named {
            envelope: decision.map(|line| get(line, "envelope")),
            evidence: evidence.map(|line| get(line, "record")),
        };
        run.apply(event, text(line, "hash"), named)
            .map_err(|reason| at(reason, event))?;
    }
    Ok(run)
}

#[test]
fn the_exports_of_the_vectors_are_judged_as_they_say() {
    let index = std::fs::read(vectors().join("index.json")).unwrap();
    let index = Json::read(&index).unwrap();
    let mut problems = vec![];
    let (mut good, mut bad, mut elsewhere) = (0, 0, 0);
    for case in list(get(&index, "cases")) {
        let file = text(case, "file");
        let expect = get(case, "expect");
        let reason = text(expect, "reason");
        if ELSEWHERE.contains(&reason) || NOT_IN_EVENTS.contains(&file) {
            elsewhere += 1;
            continue;
        }
        let bytes = std::fs::read(vectors().join(file)).unwrap();
        let got = replay(&bytes);
        if text(expect, "result") == "verified" {
            good += 1;
            match got {
                Ok(run) if ["", run.state().name()].contains(&text(expect, "state")) => {}
                other => problems.push(format!("{file}: {:?}", other.map(|r| r.state()))),
            }
        } else {
            bad += 1;
            let wanted = (reason.to_owned(), int(expect, "seq"));
            match got {
                Err((reason, seq)) if reason == wanted.0 && (wanted.1 == 0 || seq == wanted.1) => {}
                other => {
                    let other = other.map(|r| r.state());
                    problems.push(format!("{file}: {wanted:?} and not {other:?}"));
                }
            }
        }
    }
    println!("{good} good and {bad} bad exports judged, {elsewhere} left to another step");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(good >= 25 && bad >= 50);
}

#[test]
fn an_attempt_that_does_not_fit_names_the_limit_that_it_passes() {
    let limits = r#"{"seconds":60,"spend":{"USD":"1"},"tokens":100}"#;
    let limits = Amounts::read(&Json::read(limits.as_bytes()).unwrap()).unwrap();
    let read = |text: &str| Amounts::read(&Json::read(text.as_bytes()).unwrap()).unwrap();
    let used = read(r#"{"spend":{"USD":"0.6"},"tokens":90}"#);
    for (more, over) in [
        (r#"{"tokens":10}"#, None),
        (r#"{"tokens":11}"#, Some("tokens")),
        (r#"{"spend":{"USD":"0.4"}}"#, None),
        (r#"{"spend":{"USD":"0.41"}}"#, Some("spend")),
        (r#"{"spend":{"EUR":"9"},"steps":9}"#, None),
        ("{}", None),
    ] {
        assert_eq!(read(more).passes(&used, &limits), over, "{more}");
    }
}

#[test]
fn an_amount_that_cannot_be_read_is_not_left_out() {
    let nines = "9".repeat(45);
    for (spend, reason) in [
        (format!("\"{nines}\""), "decimal_range"),
        ("\"0.50\"".to_owned(), "decimal_form"),
        ("5".to_owned(), "shape"),
    ] {
        let text = format!("{{\"spend\":{{\"USD\":{spend}}}}}");
        let read = Amounts::read(&Json::read(text.as_bytes()).unwrap());
        assert_eq!(read, Err(reason), "{text}");
    }
    let read = Amounts::read(&Json::read(b"{\"tokens\":\"5\"}").unwrap());
    assert_eq!(read, Err("shape"));
}

#[test]
fn every_type_of_the_page_is_allowed_somewhere() {
    let schema = include_bytes!("../../../../spec/v1/journal.schema.json");
    let schema = Json::read(schema).unwrap();
    let types: Vec<&str> = members(get(&schema, "$defs"))
        .filter_map(|(name, _)| name.strip_prefix("data_"))
        .collect();
    assert_eq!(types.len(), 48);
    let states = [
        State::Accepted,
        State::Running,
        State::Waiting,
        State::AttentionRequired,
        State::Succeeded,
    ];
    for kind in types {
        let somewhere = State::of(kind).is_some() || states.iter().any(|s| s.allows(kind));
        assert!(somewhere, "{kind}");
    }
}
