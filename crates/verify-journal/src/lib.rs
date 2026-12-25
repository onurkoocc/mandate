//! Verifies an export of a Mandate run from its bytes and a trust document
//! alone, as `spec/v1/journal.md` specifies: a second reader of the permanent
//! formats, written from their pages. It shares no code with the compiler or
//! the runtime.
//!
//! ```
//! let trust = verify_journal::read(b"{}").unwrap_or(verify_journal::Value::Null);
//! let report = verify_journal::verify(b"", &trust);
//! assert_eq!(report.get("result").text(), Some("unreadable"));
//! assert_eq!(verify_journal::exit_code(&report), 2);
//! ```

mod crypto;
mod decision;
mod export;
mod fault;
mod format;
mod pattern;
mod price;
mod program;
mod read;
mod replay;
mod schema;
#[cfg(test)]
mod tests;
mod times;
mod value;

use export::{ANCHORED, Export, Step, Stop, Trust, read_lines};
use replay::{Replay, is_end, replay};
pub use value::{Members, Value};

/// Reads one JSON document (CAN-1 to CAN-7).
///
/// # Errors
///
/// The reason of the page that refuses the bytes.
pub fn read(bytes: &[u8]) -> Result<Value, &'static str> {
    read::read(bytes).map_err(|fault| fault.reason)
}

/// Verifies an export with a trust document and gives the report. `result` is
/// `verified`, `broken`, `unreadable` or `unsupported` (JNL-72); without
/// `verified` there is a `reason` and, where one is known, a `seq` or `line`.
#[must_use]
pub fn verify(export: &[u8], trust: &Value) -> Value {
    checked(export, trust).unwrap_or_else(|stop| refusal(&stop))
}

/// The exit code of a report: 0 for `verified`, 1 for `broken`, 2 for the rest.
#[must_use]
pub fn exit_code(report: &Value) -> u8 {
    match report.get("result").str() {
        "verified" => 0,
        "broken" => 1,
        _ => 2,
    }
}

fn checked(bytes: &[u8], trust: &Value) -> Step<Value> {
    let trust = Trust::read(trust).map_err(|fault| Stop {
        unread: true,
        ..Stop::from(fault)
    })?;
    let export = read_lines(bytes)?;
    export.seal(&trust)?;
    export.chain(&trust)?;
    export.packaged()?;
    export.anchors(&trust)?;
    export.payloads()?;
    export.evidence(&trust)?;
    export.decided()?;
    let run = replay(&export, &trust)?;
    Ok(report(&export, &trust, &run))
}

fn refusal(stop: &Stop) -> Value {
    let reason = stop.fault.reason;
    let result = match reason {
        "unsupported_format" | "unsupported_feature" | "unknown_event" => "unsupported",
        _ if stop.unread => "unreadable",
        _ => "broken",
    };
    let known = [
        ("name", stop.fault.name.as_deref().map(Value::from)),
        ("seq", stop.seq.map(Value::Int)),
        ("line", stop.line.map(Value::from)),
    ];
    let known = known.into_iter().filter_map(|(name, v)| Some((name, v?)));
    let said = [
        ("result", Value::from(result)),
        ("reason", Value::from(reason)),
    ];
    Value::object(said.into_iter().chain(known))
}

fn report(export: &Export, trust: &Trust, run: &Replay) -> Value {
    let anchored = export.events().enumerate().filter_map(|(at, (event, _))| {
        let anchored = ANCHORED.contains(&event.get("type").str());
        anchored.then_some(at.saturating_add(1))
    });
    let last = anchored.last().unwrap_or_default();
    let events = export.of("event").count();
    let payloads = |state: &str| {
        let lines = export.of("payload").map(|line| line.value.get("state"));
        Value::from(lines.filter(|found| found.str() == state).count())
    };
    let bare = export.of("payload").filter(|line| {
        let file = line.value.get("of").str() == "file";
        file && line.value.get("state").str() == "present" && line.value.get("data").is_null()
    });
    let protected = |protection: &str| {
        let keys = export.of("decision").filter(|line| {
            let used = line.value.get("envelope").get("record").get("key");
            let mut listed = trust.members.iter();
            let key = listed.find(|key| key.get("key") == used);
            key.is_some_and(|key| key.get("protection").str() == protection)
        });
        Value::from(keys.count())
    };
    let same = |name: &'static str| (name, export.header.get(name).clone());
    Value::object([
        ("result", Value::from("verified")),
        same("ledger"),
        same("run"),
        same("package"),
        ("state", Value::from(run.state)),
        ("final", Value::Bool(is_end(run.state))),
        ("events", Value::from(events)),
        ("anchored_through", Value::from(last)),
        ("unanchored", Value::from(events.saturating_sub(last))),
        ("payloads_present", payloads("present")),
        ("payloads_erased", payloads("erased")),
        ("payloads_withheld", payloads("withheld")),
        ("payloads_digest_only", Value::from(bare.count())),
        ("erased", payloads("erased")),
        ("decisions", Value::from(export.of("decision").count())),
        (
            "protection",
            Value::object([
                ("authenticator", protected("authenticator")),
                ("software", protected("software")),
            ]),
        ),
        ("evidence", Value::from(export.of("evidence").count())),
        ("unknown_outcomes", Value::from(run.unknown_outcomes)),
        ("unused_decisions", Value::from(run.unused_decisions())),
        ("unknown_costs", Value::from(run.unknown_costs())),
        ("unchecked_costs", Value::from(run.unchecked_costs)),
        ("notes", Value::from(run.notes)),
    ])
}
