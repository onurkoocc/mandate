use std::collections::{BTreeMap, BTreeSet};

use crate::crypto::{Key, base64url, commitment, digest, raw_digest, signed_bytes};
use crate::decision;
use crate::fault::{Check, Fault, fault, must, named};
use crate::format::{features, format, no_deeper_than_60};
use crate::price::KINDS_OF_TOKENS;
use crate::program::{Program, no_looser};
use crate::read::read;
use crate::schema::schemas;
use crate::times::in_range;
use crate::value::Value;

const LINE_BYTES: usize = 16 * 1024 * 1024;
const KINDS: [&str; 8] = [
    "header", "package", "event", "anchor", "decision", "evidence", "payload", "seal",
];

pub(crate) struct Stop {
    pub(crate) fault: Fault,
    pub(crate) unread: bool,
    pub(crate) seq: Option<i64>,
    pub(crate) line: Option<usize>,
}

pub(crate) type Step<T = ()> = Result<T, Stop>;

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        Self {
            fault,
            unread: false,
            seq: None,
            line: None,
        }
    }
}

pub(crate) trait At<T> {
    fn at(self, seq: i64) -> Step<T>;
    fn on(self, line: &Line) -> Step<T>;
}

impl<T> At<T> for Check<T> {
    fn at(self, seq: i64) -> Step<T> {
        self.map_err(|fault| Stop {
            seq: Some(seq),
            ..Stop::from(fault)
        })
    }

    fn on(self, line: &Line) -> Step<T> {
        self.map_err(|fault| Stop {
            line: Some(line.number),
            ..Stop::from(fault)
        })
    }
}

pub(crate) struct Line {
    pub(crate) number: usize,
    pub(crate) value: Value,
}

impl Line {
    fn kind(&self) -> &str {
        self.value.get("line").str()
    }

    fn rank(&self) -> usize {
        let rank = KINDS.iter().position(|kind| *kind == self.kind());
        rank.unwrap_or(KINDS.len())
    }
}

pub(crate) struct Export {
    lines: Vec<Line>,
    pub(crate) header: Value,
    pub(crate) package: Value,
    before_seal: usize,
    seal_digest: String,
}

pub(crate) fn read_lines(bytes: &[u8]) -> Step<Export> {
    let unread = |fault: Fault, number: usize| Stop {
        unread: true,
        line: Some(number),
        ..Stop::from(fault)
    };
    if let Some(name) = older(bytes) {
        return Err(unread(named("unsupported_format", &name), 1));
    }
    let mut lines = Vec::new();
    let mut before = 0_usize;
    let mut last = 0_usize;
    for (at, raw) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
        let number = at.saturating_add(1);
        let value = line(raw).map_err(|fault| unread(fault, number))?;
        lines.push(Line { number, value });
        before = before.saturating_add(last);
        last = raw.len();
    }
    if lines.is_empty() {
        return Err(unread(fault("syntax"), 1));
    }
    let first = |kind: &str| {
        let line = lines.iter().find(|line| line.kind() == kind);
        line.map_or(Value::Null, |line| line.value.clone())
    };
    Ok(Export {
        header: first("header"),
        package: first("package"),
        before_seal: lines.len().saturating_sub(1),
        seal_digest: raw_digest(bytes.get(..before).unwrap_or_default()),
        lines,
    })
}

fn older(bytes: &[u8]) -> Option<String> {
    let first = bytes.split(|byte| *byte == b'\n').next()?;
    let header = read(first).is_ok_and(|line| line.get("line").str() == "header");
    let start = String::from_utf8_lossy(bytes.get(..4096).unwrap_or(bytes)).into_owned();
    let (_, rest) = start.split_once("mandate/journal-export/")?;
    let version = rest.split(['"', '\\', '\n']).next().unwrap_or_default();
    (!header).then(|| format!("mandate/journal-export/{version}"))
}

fn line(raw: &[u8]) -> Check<Value> {
    must(raw.len() <= LINE_BYTES, "too_large")?;
    let text = raw.strip_suffix(b"\n").ok_or(fault("bad_line_end"))?;
    let value = read(text).map_err(|found| match found.reason {
        "duplicate_name" | "lone_surrogate" | "number_form" | "number_range" => {
            fault("not_canonical")
        }
        "byte_order_mark" => fault("syntax"),
        _ => found,
    })?;
    must(value.to_string().as_bytes() == text, "not_canonical")?;

    let part = |name: &str| value.get(name);
    match part("line").str() {
        "header" => {
            format(&value, "mandate/export/1.0")?;
            features(&value)?;
        }
        "package" => {
            format(part("document"), "mandate/package/1.0")?;
            format(part("program"), "mandate/program/1.0")?;
            no_deeper_than_60(part("program"))?;
        }
        "event" => event(part("event"))?,
        "anchor" => format(part("statement"), "mandate/anchor/1.0")?,
        "seal" => format(part("statement"), "mandate/seal/1.0")?,
        "decision" => decision::shape(part("envelope"))?,
        "evidence" => {
            format(part("record"), "mandate/evidence/1.0")?;
            features(part("record"))?;
        }
        "payload" => no_deeper_than_60(part("value"))?,
        _ => {}
    }
    schemas().journal("line", &value)?;
    if part("line").str() == "package" && part("program").member("format").is_none() {
        return Err(named("missing_field", "format"));
    }
    Ok(value)
}

fn event(event: &Value) -> Check {
    format(event, "mandate/event/1.0")?;
    let data = event.get("data");
    let kind = event.get("type").str();
    if kind == "run_accepted" {
        features(data)?;
    }
    if kind.starts_with("x_") {
        return noted(data);
    }
    let known = event.get("type").text().is_none() || EVENTS.contains(&kind);
    if known {
        Ok(())
    } else {
        Err(named("unknown_event", kind))
    }
}

fn noted(value: &Value) -> Check {
    if is_slot(value) {
        schemas()
            .journal("slot", value)
            .map_err(|_| fault("shape"))?;
    }
    value.items().iter().try_for_each(noted)?;
    value.members().try_for_each(|(_, inner)| noted(inner))
}

fn is_slot(value: &Value) -> bool {
    let has = |name: &str| value.member(name).is_some();
    has("commit") && has("of") && has("class")
}

pub(crate) const ANCHORED: [&str; 12] = [
    "run_accepted",
    "run_running",
    "run_waiting",
    "run_attention_required",
    "run_succeeded",
    "run_failed",
    "run_cancelled",
    "package_approved",
    "egress_approved",
    "decision_received",
    "action_committed",
    "payload_erased",
];

pub(crate) const EVENTS: [&str; 48] = [
    "run_accepted",
    "run_running",
    "run_waiting",
    "run_attention_required",
    "run_succeeded",
    "run_failed",
    "run_cancelled",
    "package_approved",
    "egress_approved",
    "tariff_recorded",
    "lease_acquired",
    "lease_revoked",
    "cancel_requested",
    "command_dispatched",
    "command_completed",
    "command_throttled",
    "charge_possible",
    "charge_settled",
    "map_started",
    "map_ended",
    "budget_exceeded",
    "limits_raised",
    "asks_exhausted",
    "violation",
    "wait_opened",
    "card_shown",
    "decision_received",
    "decision_refused",
    "wait_expired",
    "wait_closed",
    "evidence_recorded",
    "action_prepared",
    "action_authorized",
    "action_committed",
    "action_confirmed",
    "action_rejected",
    "action_not_sent",
    "action_unknown",
    "action_reconciled",
    "action_cancelled",
    "action_would_apply",
    "operation_claimed",
    "operation_taken_over",
    "operation_reused",
    "operation_conflict",
    "operation_held",
    "operation_reconciled",
    "payload_erased",
];

pub(crate) struct Trust {
    ledger: Value,
    keys: BTreeMap<String, Key>,
    pub(crate) members: Vec<Value>,
}

impl Trust {
    pub(crate) fn read(document: &Value) -> Check<Self> {
        format(document, "mandate/trust/1.0")?;
        schemas().journal("trust", document)?;
        let mut keys = BTreeMap::new();
        for entry in document.get("ledger_keys").items() {
            let der = base64url(entry.get("public_key").str())?;
            let key = Key::from_spki(&der)?;
            let id = raw_digest(&der);
            let sound = id == entry.get("key").str() && matches!(key, Key::Ed25519(_));
            must(sound, "bad_key")?;
            keys.insert(id, key);
        }
        Ok(Self {
            ledger: document.get("ledger").clone(),
            keys,
            members: document.get("member_keys").items().to_vec(),
        })
    }

    fn verify(&self, statement: &Value, sig: &Value) -> Check {
        let key = self.keys.get(statement.get("key").str());
        let key = key.ok_or(fault("unknown_key"))?;
        key.verify(&signed_bytes(statement), &base64url(sig.str())?)
    }
}

pub(crate) struct Slots(BTreeMap<String, Cited>);

struct Cited {
    slot: Value,
    seq: Option<i64>,
}

impl Slots {
    fn cite(&mut self, value: &Value, seq: Option<i64>) -> Check {
        if is_slot(value) {
            let commit = value.get("commit").str();
            if let Some(cited) = self.0.get(commit) {
                return must(cited.slot == *value, "payload_mismatch");
            }
            let slot = value.clone();
            self.0.insert(commit.to_owned(), Cited { slot, seq });
            return Ok(());
        }
        for inner in value.items() {
            self.cite(inner, seq)?;
        }
        value
            .members()
            .try_for_each(|(_, inner)| self.cite(inner, seq))
    }
}

impl Export {
    pub(crate) fn of(&self, kind: &'static str) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(move |line| line.kind() == kind)
    }

    pub(crate) fn events(&self) -> impl Iterator<Item = (&Value, &str)> {
        let events = self.of("event").map(|line| &line.value);
        events.map(|line| (line.get("event"), line.get("hash").str()))
    }

    pub(crate) fn accepted(&self) -> Check<&Value> {
        let first = self.events().next().map(|(event, _)| event);
        let first = first.filter(|event| event.get("type").str() == "run_accepted");
        first
            .map(|event| event.get("data"))
            .ok_or(fault("run_order"))
    }

    pub(crate) fn program(&self) -> Program<'_> {
        Program(self.package.get("program"))
    }

    pub(crate) fn seal(&self, trust: &Trust) -> Step {
        let mut rank = 0;
        for line in &self.lines {
            let next = line.rank();
            let once = matches!(line.kind(), "header" | "package" | "seal");
            let first = line.number == next.saturating_add(1);
            let fits = match next {
                0 | 1 => first,
                _ => line.number > 2 && next >= rank && !(once && next == rank),
            };
            must(fits, "line_order").on(line)?;
            rank = next;
        }
        for (kind, name) in [("anchor", "statement"), ("payload", "commit")] {
            let lines: Vec<&Line> = self.of(kind).collect();
            for (a, b) in lines.iter().zip(lines.iter().skip(1)) {
                let (one, two) = (a.value.get(name), b.value.get(name));
                let sorted = match kind {
                    "anchor" => one.get("seq").num() < two.get("seq").num(),
                    _ => one.str() < two.str(),
                };
                must(sorted, "line_order").on(b)?;
            }
        }
        for (name, count) in self.header.get("counts").members() {
            let kind = match name {
                "events" => "event",
                "anchors" => "anchor",
                "decisions" => "decision",
                "payloads" => "payload",
                _ => "evidence",
            };
            must(
                *count == Value::from(self.of(kind).count()),
                "count_mismatch",
            )?;
        }
        let seal = self.of("seal").next().ok_or(fault("seal_missing"))?;
        let statement = seal.value.get("statement");
        let kept = statement.get("digest").str() == self.seal_digest
            && *statement.get("lines") == Value::from(self.before_seal)
            && statement.get("ledger") == self.header.get("ledger")
            && statement.get("run") == self.header.get("run");
        must(kept, "seal_invalid").on(seal)?;
        let verified = trust.verify(statement, seal.value.get("sig"));
        let verified = verified.map_err(|found| match found.reason {
            "signature_invalid" => fault("seal_invalid"),
            _ => found,
        });
        verified.on(seal)
    }

    pub(crate) fn chain(&self, trust: &Trust) -> Step {
        must(
            *self.header.get("ledger") == trust.ledger,
            "ledger_mismatch",
        )?;
        let mut before = Value::Null;
        let mut wanted = 0_i64;
        let mut revision = 0_i64;
        for (event, hash) in self.events() {
            wanted = wanted.saturating_add(1);
            let seq = wanted;
            must(event.get("seq").num() == seq, "seq_gap").at(seq)?;
            for (name, reason) in [("ledger", "ledger_mismatch"), ("run", "run_mismatch")] {
                must(event.get(name) == self.header.get(name), reason).at(seq)?;
            }
            must(*event.get("prev") == before, "prev_mismatch").at(seq)?;
            must(digest(event) == hash, "hash_mismatch").at(seq)?;
            if event.get("type").str().starts_with("run_") {
                revision = revision.saturating_add(1);
            }
            must(event.get("revision").num() == revision, "revision_mismatch").at(seq)?;
            before = Value::from(hash);
        }
        Ok(())
    }

    pub(crate) fn packaged(&self) -> Step {
        let accepted = self.accepted().at(1)?;
        let (document, program) = (self.package.get("document"), self.package.get("program"));
        let whole = digest(document) == self.header.get("package").str()
            && digest(program) == document.get("program").str()
            && ["package", "binding"]
                .iter()
                .all(|name| self.header.get(name) == accepted.get(name));
        must(whole, "package_mismatch").at(1)?;
        self.program().runs(accepted).at(1)?;
        let strict = no_looser(accepted.get("assurance"), document.get("assurance"));
        must(strict, "assurance_loosened").at(1)
    }

    pub(crate) fn anchors(&self, trust: &Trust) -> Step {
        let mut anchors = self.of("anchor").peekable();
        for (event, hash) in self.events() {
            let seq = event.get("seq").num();
            let anchor = anchors.next_if(|a| a.value.get("statement").get("seq").num() <= seq);
            let wanted = ANCHORED.contains(&event.get("type").str());
            let Some(anchor) = anchor else {
                must(!wanted, "anchor_missing").at(seq)?;
                continue;
            };
            let statement = anchor.value.get("statement");
            must(
                wanted && statement.get("seq").num() == seq,
                "anchor_unreferenced",
            )
            .at(seq)?;
            let same = ["ledger", "run", "at"]
                .iter()
                .all(|name| statement.get(name) == event.get(name));
            must(
                same && statement.get("hash").str() == hash,
                "anchor_mismatch",
            )
            .at(seq)?;
            trust.verify(statement, anchor.value.get("sig")).at(seq)?;
        }
        match anchors.next() {
            Some(anchor) => Err(fault("anchor_unreferenced")).on(anchor),
            None => Ok(()),
        }
    }

    pub(crate) fn payloads(&self) -> Step {
        let mut slots = Slots(BTreeMap::new());
        for (event, _) in self.events() {
            let seq = event.get("seq").num();
            slots.cite(event.get("data"), Some(seq)).at(seq)?;
        }
        for line in self.of("evidence") {
            slots.cite(line.value.get("record"), None).on(line)?;
        }
        let mut erased: BTreeMap<&str, i64> = BTreeMap::new();
        for (event, _) in self.events() {
            if event.get("type").str() != "payload_erased" {
                continue;
            }
            let seq = event.get("seq").num();
            let commits = event.get("data").get("commits").items();
            let sorted = commits.is_sorted_by(|a, b| a.str() < b.str());
            let cited = || commits.iter().filter_map(|c| slots.0.get(c.str()));
            let later = cited().any(|cited| cited.seq >= Some(seq));
            let fits = sorted && cited().next().is_some() && !later;
            must(fits, "erasure_mismatch").at(seq)?;
            erased.extend(commits.iter().map(|commit| (commit.str(), seq)));
        }
        let places = self.program().places();
        let mut found = BTreeMap::new();
        for line in self.of("payload") {
            let commit = line.value.get("commit").str();
            let cited = slots.0.get(commit).ok_or(fault("payload_unreferenced"));
            let cited = cited.on(line)?;
            let erased = erased.get(commit).copied();
            let same = cited.slot.get("of") == line.value.get("of");
            let judged = must(same, "payload_mismatch");
            let judged = judged.and_then(|()| payload(&line.value, erased.is_some(), &places));
            judged.on(line).map_err(|stop| Stop {
                seq: erased.or(cited.seq),
                ..stop
            })?;
            found.insert(commit, &line.value);
        }
        for (commit, cited) in &slots.0 {
            if !found.contains_key(commit.as_str()) {
                let mut stop = Stop::from(fault("payload_missing"));
                stop.seq = cited.seq;
                return Err(stop);
            }
        }
        for (event, _) in self.events() {
            let data = event.get("data");
            let asks = event.get("type").str() == "command_dispatched"
                && data.get("kind").str() == "infer";
            let request = found.get(data.get("request").get("commit").str());
            let request = request.filter(|line| asks && line.get("state").str() == "present");
            let formed = request.is_none_or(|line| is_asking(line.get("value")));
            must(formed, "payload_mismatch").at(event.get("seq").num())?;
        }
        Ok(())
    }

    pub(crate) fn evidence(&self, trust: &Trust) -> Step {
        let mut recorded = BTreeMap::new();
        let mut order = Vec::new();
        for (event, _) in self.events() {
            if event.get("type").str() == "evidence_recorded" {
                let seq = event.get("seq").num();
                let id = event.get("data").get("evidence").str();
                let again = recorded.insert(id, event).is_some();
                must(!again, "evidence_mismatch").at(seq)?;
                order.push(id);
            }
        }
        let accepted = self.accepted()?;
        let mut seen = Vec::new();
        for line in self.of("evidence") {
            let (id, record) = (line.value.get("id").str(), line.value.get("record"));
            must(digest(record) == id, "evidence_mismatch").on(line)?;
            trust.verify(record, line.value.get("sig")).on(line)?;
            let event = recorded.remove(id).ok_or(fault("evidence_unreferenced"));
            let event = event.on(line)?;
            let seq = event.get("seq").num();
            let data = event.get("data");
            let agrees = [
                "command",
                "contract",
                "criterion",
                "method",
                "passed",
                "decision",
            ]
            .iter()
            .all(|name| data.get(name) == record.get(name));
            let ours = record.get("ledger") == self.header.get("ledger")
                && record.get("run") == self.header.get("run")
                && record.get("package") == accepted.get("package")
                && record.get("at").str() <= event.get("at").str();
            must(agrees && ours, "evidence_mismatch").at(seq)?;
            let by = self.program().criterion(record).at(seq)?;
            let method = match by.get("method").str() {
                "human" => "human.approve",
                method => method,
            };
            must(record.get("method").str() == method, "contract_mismatch").at(seq)?;
            seen.push(id);
        }
        if let Some(event) = recorded.values().next() {
            return Err(fault("evidence_missing")).at(event.get("seq").num());
        }
        Ok(must(seen == order, "line_order")?)
    }

    pub(crate) fn decided(&self) -> Step {
        for line in self.of("decision") {
            let record = line.value.get("envelope").get("record");
            must(
                digest(record) == line.value.get("id").str(),
                "decision_mismatch",
            )
            .on(line)?;
        }
        Ok(())
    }
}

/// Whether a value is a tariff whose bands cover the day once (LOCK-60).
fn is_tariff(value: &Value) -> bool {
    let bands = value.get("bands").items();
    let mut prices = bands
        .iter()
        .flat_map(|band| KINDS_OF_TOKENS.map(|kind| band.get(kind).str()));
    let end = bands.iter().try_fold(0, |start, band| {
        let (from, to) = (band.get("from").num(), band.get("to").num());
        (from == start && from < to).then_some(to)
    });
    schemas().lock("Tariff", value).is_ok() && prices.all(in_range) && end == Some(1440)
}

/// Whether a request is one to a model: what it is asked, and which step asks
/// which model (LOCK-64).
fn is_asking(request: &Value) -> bool {
    let names = request.members().map(|(name, _)| name);
    let mut filled = ["model", "provider", "step"].iter();
    names.eq(["give", "model", "prompt", "provider", "schema", "step"])
        && filled.all(|name| {
            request
                .get(name)
                .text()
                .is_some_and(|text| !text.is_empty())
        })
}

/// Whether a value gives a place to each of these names and to no other.
fn is_manifest(value: &Value, places: &BTreeSet<&str>) -> bool {
    let named = value.get("paths").members().map(|(name, _)| name);
    schemas().journal("manifest", value).is_ok() && named.collect::<BTreeSet<_>>() == *places
}

fn payload(line: &Value, erased: bool, places: &BTreeSet<&str>) -> Check {
    let (value, salt, data) = (line.get("value"), line.get("salt"), line.get("data"));
    let of = line.get("of").str();
    match line.get("state").str() {
        "present" => {
            must(!erased, "payload_after_erase")?;
            let fits = salt.text().is_some() && (data.is_null() || of == "file");
            must(fits, "shape")?;
            let formed = match of {
                "file" => schemas().decision("digest", value).is_ok(),
                "card" => value.text().is_some(),
                "tariff" => is_tariff(value),
                "manifest" => is_manifest(value, places),
                _ => true,
            };
            must(formed, "payload_mismatch")?;
            let commit = commitment(of, salt.str(), value);
            must(commit == line.get("commit").str(), "payload_mismatch")?;
            match data.text() {
                Some(data) => {
                    let bytes = base64url(data)?;
                    must(raw_digest(&bytes) == value.str(), "payload_mismatch")
                }
                None => Ok(()),
            }
        }
        state => {
            let empty = salt.is_null() && value.is_null() && data.is_null();
            must(empty, "shape")?;
            if state == "erased" {
                must(erased, "erasure_unrecorded")
            } else {
                must(!erased, "erasure_mismatch")
            }
        }
    }
}
