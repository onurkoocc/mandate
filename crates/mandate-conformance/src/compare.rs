use std::collections::BTreeMap;

use mandate_ir::{Value, canonicalize};
use mandate_testkit::parse_json;

const QUIET: [&str; 8] = [
    "lease_acquired",
    "lease_revoked",
    "tariff_recorded",
    "command_dispatched",
    "command_completed",
    "map_started",
    "map_ended",
    "card_shown",
];

/// An export, opened for comparison and not verified.
pub(crate) struct Export {
    pub(crate) events: Vec<Value>,
    pub(crate) events_text: String,
    pub(crate) package_text: String,
    values: BTreeMap<String, Option<Value>>,
    decisions: BTreeMap<String, Value>,
    evidence: BTreeMap<String, Value>,
}

fn text<'v>(value: &'v Value, member: &str) -> &'v str {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

impl Export {
    pub(crate) fn read(bytes: &[u8]) -> Result<Export, String> {
        let mut export = Export {
            events: Vec::new(),
            events_text: String::new(),
            package_text: String::new(),
            values: BTreeMap::new(),
            decisions: BTreeMap::new(),
            evidence: BTreeMap::new(),
        };
        for bytes in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
            let line = parse_json(bytes)?;
            let part = |member| line.get(member).cloned().unwrap_or(Value::Null);
            match text(&line, "line") {
                "event" => {
                    export.events_text.push_str(&String::from_utf8_lossy(bytes));
                    export.events_text.push('\n');
                    export.events.push(part("event"));
                }
                "package" => export.package_text = String::from_utf8_lossy(bytes).into_owned(),
                "payload" => {
                    let there = text(&line, "state") == "present";
                    let value = there.then(|| part("value"));
                    export
                        .values
                        .insert(text(&line, "commit").to_owned(), value);
                }
                "decision" => {
                    let record = line.get("envelope").and_then(|e| e.get("record"));
                    let record = record.cloned().unwrap_or(Value::Null);
                    export
                        .decisions
                        .insert(text(&line, "id").to_owned(), record);
                }
                "evidence" => {
                    export
                        .evidence
                        .insert(text(&line, "id").to_owned(), part("record"));
                }
                _ => {}
            }
        }
        Ok(export)
    }

    fn last(&self, prefix: &str) -> Option<&Value> {
        let mut events = self.events.iter().rev();
        events.find(|event| text(event, "type").starts_with(prefix))
    }

    pub(crate) fn state(&self) -> String {
        let last = self.last("run_").map(|event| text(event, "type"));
        last.and_then(|name| name.strip_prefix("run_"))
            .unwrap_or("none")
            .to_owned()
    }

    pub(crate) fn has_result(&self, expected: &Value) -> bool {
        let slot = self
            .last("run_succeeded")
            .and_then(|event| event.get("data"))
            .and_then(|data| data.get("result"));
        slot.is_some_and(|slot| self.fits(expected, slot))
    }

    /// Whether a write that may be neither repeated nor looked up is open.
    pub(crate) fn rests_for_a_person(&self) -> bool {
        self.state() == "attention_required"
            && self.events.iter().any(|event| {
                let data = event.get("data").unwrap_or(&Value::Null);
                text(event, "type") == "action_prepared"
                    && text(data, "retry") == "non_retryable"
                    && self.has_open_visit(text(data, "command"))
            })
    }

    fn has_open_visit(&self, command: &str) -> bool {
        let mut open: Vec<String> = Vec::new();
        for event in &self.events {
            let data = event.get("data").unwrap_or(&Value::Null);
            if text(data, "command") != command {
                continue;
            }
            let visit = data.get("visit").map(canonicalize).unwrap_or_default();
            match text(event, "type") {
                "action_committed" => open.push(visit),
                "action_not_sent" => open.retain(|one| *one != visit),
                "action_confirmed" | "action_rejected" => open.clear(),
                "action_reconciled"
                    if text(data, "answer") != "unknown" || text(data, "source") == "person" =>
                {
                    open.clear();
                }
                _ => {}
            }
        }
        !open.is_empty()
    }

    /// Whether `actual`, a part of an event, is what `expected` says of it.
    fn fits(&self, expected: &Value, actual: &Value) -> bool {
        let commit = actual.get("commit").and_then(Value::as_str);
        if let Some(value) = commit.and_then(|commit| self.values.get(commit)) {
            return match value {
                Some(value) => canonicalize(value) == canonicalize(expected),
                None => true,
            };
        }
        match (expected, actual) {
            (Value::Object(wanted), Value::Object(there)) => wanted.iter().all(|(name, value)| {
                there
                    .get(name)
                    .is_some_and(|actual| self.fits(value, actual))
            }),
            (Value::Array(wanted), Value::Array(there)) => {
                wanted.len() == there.len()
                    && wanted.iter().zip(there).all(|(w, t)| self.fits(w, t))
            }
            _ => canonicalize(expected) == canonicalize(actual),
        }
    }

    fn part<'e>(&'e self, kind: &str, data: &'e Value, member: &str) -> Option<&'e Value> {
        let record = match (kind, member) {
            ("decision_received", "kind" | "terms") => self.decisions.get(text(data, "decision")),
            ("evidence_recorded", "subject") => self.evidence.get(text(data, "evidence")),
            _ => None,
        };
        record.unwrap_or(data).get(member)
    }

    /// The first difference between the journal and what a case expects.
    pub(crate) fn difference(&self, expected: &[Value]) -> Option<String> {
        let kind = |entry: &Value| match entry.as_str() {
            Some(name) => name.to_owned(),
            None => text(entry, "type").to_owned(),
        };
        let named: Vec<String> = expected.iter().map(kind).collect();
        let mut events = self.events.iter().filter(|event| {
            let name = text(event, "type");
            let quiet = QUIET.contains(&name) || name.starts_with("x_");
            !quiet || named.iter().any(|one| one == name)
        });
        let mut bound: BTreeMap<String, String> = BTreeMap::new();
        for (n, (entry, name)) in expected.iter().zip(&named).enumerate() {
            let at = format!("event {} of the case", n.saturating_add(1));
            let Some(event) = events.next() else {
                return Some(format!("{at}: {name} did not come"));
            };
            let actual = text(event, "type");
            if actual != name {
                return Some(format!("{at}: {actual} came and not {name}"));
            }
            let nothing = Value::Null;
            let data = event.get("data").unwrap_or(&nothing);
            let wanted = entry.get("data").and_then(Value::as_object);
            for (member, value) in wanted.iter().flat_map(|members| members.iter()) {
                let there = self.part(name, data, member).unwrap_or(&nothing);
                let symbol = match member {
                    "command" | "action" | "operation" => {
                        value.as_str().filter(|text| text.starts_with('$'))
                    }
                    _ => None,
                };
                let fits = match (symbol, there.as_str()) {
                    (Some(symbol), Some(actual)) => {
                        bound
                            .entry(symbol.to_owned())
                            .or_insert_with(|| actual.to_owned())
                            == actual
                    }
                    (Some(_), None) => false,
                    (None, _) => self.fits(value, there),
                };
                if !fits {
                    let there = canonicalize(there);
                    return Some(format!("{at}: {name} has another {member}: {there}"));
                }
            }
        }
        events
            .next()
            .map(|event| format!("{} came and nothing more was expected", text(event, "type")))
    }
}
