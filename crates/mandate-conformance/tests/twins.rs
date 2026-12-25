//! Twins: programs of 1.0 that do what a program of the old runtime did in a
//! trace of `vectors/run-traces/`, given the same answers from outside. What
//! a twin has to do is read from the trace, and each difference has a name.

#![cfg(not(target_family = "wasm"))]
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]

mod engine;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mandate_conformance::{Act, Case, Outcome, Reply, Runtime, Source, World, run_case};
use mandate_ir::{Map, Value};
use mandate_testkit::{files, parse_json, path, read_json, read_text};

use engine::{OnEngine, verifier};

const TWINS: &str = "crates/mandate-conformance/tests/twins";
const TRACES: &str = "vectors/run-traces";
const WRITE: &str = "adapters.csv.write_new_csv";

/// What the 0.1 journal says and 1.0 does not: `format-journal`.
const NOT_SAID: [&str; 12] = [
    "envelope_approved",
    "operation_scope",
    "operation_confirmed",
    "reconcile_requested",
    "lease_acquired",
    "lease_revoked",
    "command_dispatched",
    "command_completed",
    "map_started",
    "map_ended",
    "charge_pending",
    "charge_settled",
];

/// The steps of a trace that act on a run.
const ACTS: [&str; 12] = [
    "start",
    "resume",
    "cancel",
    "reconcile",
    "decide",
    "answer",
    "raise_limits",
    "halt",
    "lift",
    "advance",
    "tick",
    "review",
];

fn text<'v>(value: &'v Value, member: &str) -> &'v str {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn list<'v>(value: &'v Value, member: &str) -> &'v [Value] {
    value
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_default()
}

fn members(value: Option<&Value>) -> impl Iterator<Item = (&str, &Value)> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::iter)
}

fn texts(value: &Value, member: &str) -> Vec<String> {
    let all = list(value, member).iter().filter_map(Value::as_str);
    all.map(str::to_owned).collect()
}

fn set(value: &mut Value, member: &str, new: impl Into<Value>) {
    if let Value::Object(map) = value {
        map.insert(member, new);
    }
}

fn json(text: &str) -> Value {
    parse_json(text.as_bytes()).unwrap()
}

/// What a twin says of its own write and of the mode of a run.
#[derive(Clone, Copy)]
struct How<'t> {
    /// The write has a business key.
    keyed: bool,
    retry: &'t str,
    /// The mode needs an approved package.
    approved: bool,
}

/// The events that 1.0 writes for the events of a run in a trace.
fn translated(events: &[Value], how: How<'_>) -> Vec<Value> {
    let scheme = events.iter().any(|e| text(e, "type") == "operation_scope");
    let mut out: Vec<Value> = Vec::new();
    let mut state = "";
    let mut prepared: BTreeSet<&str> = BTreeSet::new();
    let mut open: BTreeSet<&str> = BTreeSet::new();
    let mut unknown: BTreeSet<&str> = BTreeSet::new();
    let mut sent: BTreeSet<&str> = BTreeSet::new();
    let mut lost: BTreeSet<&str> = BTreeSet::new();
    let mut last = "";
    let mut waits = 0_usize;
    let plain = |kind: &str| Value::from(kind);
    for event in events {
        let kind = text(event, "type");
        let named = text(event, "operation");
        let operation = if named.is_empty() { last } else { named };
        match kind {
            "run_running" if state == "run_running" => lost.append(&mut sent),
            "action_committed" => {
                sent.insert(operation);
                out.push(plain(kind));
            }
            "run_accepted" => {
                out.push(plain(kind));
                if how.approved {
                    out.push(plain("package_approved"));
                }
            }
            "action_prepared" => {
                last = operation;
                if prepared.insert(operation) {
                    if how.keyed && !scheme {
                        out.push(plain("operation_claimed"));
                    }
                    out.push(plain(kind));
                } else {
                    out.push(plain("action_reconciled"));
                }
                open.insert(operation);
                unknown.remove(operation);
            }
            "action_authorized" => {
                let by = if text(event, "by") == "policy" {
                    "policy"
                } else {
                    "person"
                };
                out.push(json(&format!(
                    r#"{{"type":"{kind}","data":{{"by":"{by}"}}}}"#
                )));
            }
            "action_confirmed" => {
                // JNL-83 and JNL-33: a worker that died left no answer.
                let died = lost.remove(operation);
                let asks = died && how.retry == "reconcilable";
                if died && how.retry == "idempotent" {
                    out.push(plain("action_committed"));
                }
                let looked = unknown.remove(operation) || asks;
                out.push(plain(if looked { "action_reconciled" } else { kind }));
                open.remove(operation);
                sent.remove(operation);
            }
            "action_unknown_outcome" => {
                unknown.insert(operation);
                open.remove(operation);
                sent.remove(operation);
                out.push(plain("action_unknown"));
                // JNL-89: the adapter can not be asked, so a person is.
                if how.retry != "reconcilable" {
                    out.push(plain("wait_opened"));
                }
            }
            "action_rejected" | "action_cancelled" | "action_would_apply" => {
                open.remove(operation);
                sent.remove(operation);
                out.push(plain(kind));
            }
            "wait_opened" => {
                waits = waits.saturating_add(1);
                out.push(plain(kind));
            }
            "wait_expired" => {
                waits = waits.saturating_sub(1);
                out.push(plain(kind));
            }
            "criterion_approved" | "criterion_denied" => out.push(plain("evidence_recorded")),
            "decision_received" | "input_received" => {
                waits = waits.saturating_sub(1);
                let rests_on_it = out.last().is_some_and(|before| {
                    let by = before.get("data").map(|data| text(data, "by"));
                    ["evidence_recorded", "limits_raised"]
                        .iter()
                        .any(|kind| before.as_str() == Some(kind))
                        || by == Some("person")
                });
                let at = out.len().saturating_sub(usize::from(rests_on_it));
                out.insert(at, plain("decision_received"));
            }
            "run_cancelled" | "run_failed" => {
                for _ in std::mem::take(&mut open) {
                    out.push(plain("action_cancelled"));
                }
                for _ in 0..std::mem::take(&mut waits) {
                    out.push(plain("wait_closed"));
                }
                out.push(plain(kind));
            }
            _ if NOT_SAID.contains(&kind) => {}
            _ => out.push(plain(kind)),
        }
        if ["run_running", "run_waiting", "run_attention_required"].contains(&kind) {
            state = kind;
        }
    }
    rested(out)
}

/// A state is written when it changes: a run that is taken up and rests again
/// at the same place writes nothing about it.
fn rested(events: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for event in events {
        let kind = name(&event).to_owned();
        if ["run_waiting", "run_attention_required"].contains(&kind.as_str()) {
            let before = |n: usize| {
                let at = out.len().checked_sub(n)?;
                out.get(at).map(name)
            };
            match before(1) {
                Some("run_running") if before(2) == Some(&kind) => {
                    out.pop();
                    continue;
                }
                Some("cancel_requested") if before(2) == Some(&kind) => continue,
                Some(same) if same == kind => continue,
                _ => {}
            }
        }
        out.push(event);
    }
    out
}

fn name(event: &Value) -> &str {
    event.as_str().unwrap_or_else(|| text(event, "type"))
}

/// Replaces the first place at which `seen` stands by `twin`.
fn differ(events: &mut Vec<Value>, seen: &[String], twin: &[Value]) -> Result<(), String> {
    let at = events.windows(seen.len().max(1)).position(|part| {
        let mut names = part.iter().map(name);
        seen.iter().all(|one| names.next() == Some(one))
    });
    let at = at.ok_or_else(|| {
        let there: Vec<&str> = events.iter().map(name).collect();
        format!("{seen:?} does not stand in {there:?}")
    })?;
    let end = at.saturating_add(seen.len());
    events.splice(at..end, twin.iter().cloned());
    Ok(())
}

/// The ids of the rows of `deviations.json` and of the rules of `spec/v1/`.
fn reasons() -> BTreeSet<String> {
    let rows = read_json(&format!("{TRACES}/deviations.json")).unwrap();
    let rows = list(&rows, "deviations").iter();
    let mut all: BTreeSet<String> = rows.map(|row| text(row, "id").to_owned()).collect();
    for page in ["ir", "lock", "decision", "journal", "canonical"] {
        let page = read_text(&format!("spec/v1/{page}.md")).unwrap();
        let bold = page.split("**").skip(1).step_by(2);
        all.extend(bold.map(str::to_owned));
    }
    all
}

/// The sends of a write in the steps of the trace that have a twin.
fn sends(trace: &Value, taken: &BTreeSet<i64>) -> i64 {
    let seen = trace.get("seen").unwrap();
    let effects: BTreeSet<&str> = list(seen, "actions")
        .iter()
        .map(|action| text(action, "effect"))
        .collect();
    let world = seen.get("world").unwrap_or(&Value::Null);
    let sent = list(world, "calls").iter().filter(|call| {
        let on = text(call, "on");
        let ours = |effect: &&str| *effect == on || effect.rsplit('.').next() == Some(on);
        let step = call.get("step").and_then(Value::as_i64);
        step.is_some_and(|step| taken.contains(&step))
            && ["execute", "tools/call"].contains(&text(call, "do"))
            && effects.iter().any(ours)
    });
    i64::try_from(sent.count()).unwrap()
}

/// A step of the twin, held to what the same step of the trace gave.
/// `taken` gathers the numbers of the steps that have a twin.
fn step(
    step: &Value,
    trace: &Value,
    reasons: &BTreeSet<String>,
    taken: &mut BTreeSet<i64>,
) -> Result<Value, String> {
    let mut step = step.clone();
    let rule = step.get("rule").and_then(Value::as_str).map(str::to_owned);
    if let Some(rule) = &rule
        && !reasons.contains(rule)
    {
        return Err(format!("{rule} is no reason"));
    }
    if let Value::Object(map) = &mut step {
        map.remove("rule");
    }
    if step.get("meanwhile").is_some() {
        let inner = list(&step, "meanwhile").iter();
        let inner: Result<Vec<Value>, String> = inner
            .map(|one| self::step(one, trace, reasons, taken))
            .collect();
        set(&mut step, "meanwhile", inner?);
    }
    let Some(of) = step.get("of").and_then(Value::as_i64) else {
        return Ok(step);
    };
    taken.insert(of);
    let at = usize::try_from(of).unwrap().saturating_sub(1);
    let seen = trace.get("seen").map(|seen| list(seen, "steps"));
    let seen = seen.and_then(|steps| steps.get(at));
    let seen = seen.ok_or_else(|| format!("the trace has no step {of}"))?;
    if let Value::Object(map) = &mut step {
        map.remove("of");
    }
    let refused = seen.get("refused").or_else(|| seen.get("code")).is_some();
    let state = seen.get("result").map(|result| text(result, "state"));
    let state = state.filter(|state| !state.is_empty() && text(&step, "do") != "tick");
    let given = step.get("expect").cloned();
    let ours = given.as_ref().map(|expect| expect.get("refused").is_some());
    if refused != (ours == Some(true)) && rule.is_none() {
        return Err(format!(
            "step {of} is refused in one of the two and no rule is named"
        ));
    }
    if given.is_some() {
        if !refused && rule.is_none() {
            return Err(format!("step {of} expects something and names no rule"));
        }
        return Ok(step);
    }
    if seen.get("crashed").is_some() {
        set(&mut step, "expect", json(r#"{"died":true}"#));
    } else if let Some(state) = state {
        set(
            &mut step,
            "expect",
            json(&format!(r#"{{"state":"{state}"}}"#)),
        );
    }
    Ok(step)
}

/// The text of a trace with its numbers cut to whole ones: a program of 0.8
/// may hold a fraction, and no twin compares a number of a trace.
fn whole(text: &str) -> String {
    let (mut out, mut quoted, mut escaped, mut cut) = (String::new(), false, false, false);
    for c in text.chars() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else {
            quoted = c == '"';
            cut = c == '.' || cut && c.is_ascii_digit();
            if cut {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// The case of a twin, whose expectations are those of its trace.
fn case(id: &str, twin: &Value, reasons: &BTreeSet<String>) -> Result<Case, String> {
    let trace = parse_json(whole(&read_text(&format!("{TRACES}/{id}.json"))?).as_bytes())?;
    let given = trace.get("given").unwrap();
    let mut steps = Vec::new();
    let mut taken: BTreeSet<i64> = BTreeSet::new();
    let mut runs: BTreeMap<String, bool> = BTreeMap::new();
    for one in list(twin, "steps") {
        let step = step(one, &trace, reasons, &mut taken)?;
        let refused = step.get("expect").and_then(|e| e.get("refused")).is_some();
        if text(&step, "do") == "start" && !refused {
            let approved = !["test", "dry_run"].contains(&text(&step, "mode"));
            runs.insert(text(&step, "run").to_owned(), approved);
        }
        steps.push(step);
    }
    let calls = sends(&trace, &taken);
    for left in list(twin, "leaves_out") {
        if text(left, "why").is_empty() {
            return Err("a step is left out and nobody says why".to_owned());
        }
        taken.extend(left.get("of").and_then(Value::as_i64));
    }
    for (n, step) in list(given, "steps").iter().enumerate() {
        let n = i64::try_from(n).unwrap().saturating_add(1);
        if ACTS.contains(&text(step, "do")) && !taken.contains(&n) {
            return Err(format!("step {n} of the trace has no twin"));
        }
    }
    let empty = Value::from(Map::new());
    let setup = twin.get("setup").unwrap_or(&empty);
    let write = setup.get("adapters").and_then(|a| a.get(WRITE));
    let retry = write.map_or("", |write| text(write, "retry"));
    let how = |approved| How {
        keyed: write.is_some_and(|write| write.get("key").is_some()),
        retry: if retry.is_empty() {
            "non_retryable"
        } else {
            retry
        },
        approved,
    };
    let mut expected = Map::new();
    for (run, seen) in members(trace.get("seen").and_then(|s| s.get("runs"))) {
        let Some(approved) = runs.get(run) else {
            continue;
        };
        let mut events = translated(list(seen, "events"), how(*approved));
        for one in list(twin, "differs")
            .iter()
            .filter(|d| text(d, "run") == run)
        {
            if !reasons.contains(text(one, "rule")) {
                return Err(format!("{} is no reason", text(one, "rule")));
            }
            differ(&mut events, &texts(one, "seen"), list(one, "twin"))?;
        }
        let state = events.iter().map(name).rfind(|name| {
            name.strip_prefix("run_")
                .is_some_and(|state| !state.is_empty())
        });
        let state = state.and_then(|name| name.strip_prefix("run_"));
        let mut run_of = Map::new();
        run_of.insert("state", state.unwrap_or_default());
        run_of.insert("journal", events);
        if let Some(result) = twin.get("results").and_then(|all| all.get(run)) {
            run_of.insert("result", result.clone());
        }
        expected.insert(run, Value::from(run_of));
    }
    let known = expected.keys().count();
    if known != runs.len() || known == 0 {
        return Err(format!(
            "the runs of the twin are not of the trace: {runs:?}"
        ));
    }
    let mut expect = twin.get("expect").cloned().unwrap_or(empty.clone());
    set(&mut expect, "runs", expected);
    let mut calls = calls;
    if let Some(sent) = twin.get("sends") {
        if !reasons.contains(text(sent, "rule")) {
            return Err("the sends differ and no rule is named".to_owned());
        }
        calls = sent.get("twin").and_then(Value::as_i64).unwrap_or(calls);
    }
    let world = json(&format!(r#"{{"{WRITE}":{{"calls":{calls}}}}}"#));
    set(&mut expect, "world", world);
    let program = text(twin, "program");
    let mut value = setup.clone();
    set(&mut value, "$schema", "../case.schema.json");
    set(&mut value, "format", "mandate/run-case/1.0");
    set(&mut value, "id", "D00");
    set(&mut value, "title", id);
    set(&mut value, "rules", Vec::new());
    set(&mut value, "steps", steps);
    set(&mut value, "expect", expect);
    let source = |name: &str, program: &str| {
        read_text(&format!("{TWINS}/{program}.mdt")).map(|text| Source {
            name: name.to_owned(),
            text,
            is_ir: false,
        })
    };
    let mut sources = vec![source("main", program)?];
    if !text(twin, "other").is_empty() {
        sources.push(source("other", text(twin, "other"))?);
    }
    Case::of(value, sources)
}

/// The engine, whose exports are kept to show what a run did.
struct Watched {
    engine: OnEngine,
    seen: Rc<RefCell<BTreeMap<String, String>>>,
}

impl Runtime for Watched {
    fn act(&self, worker: u32, act: &Act<'_>, world: &World<'_>) -> Reply {
        let reply = self.engine.act(worker, act, world);
        if let (Act::Export(run), Reply::Done(answer)) = (act, &reply) {
            let lines = answer.bytes.split(|b| *b == b'\n');
            let lines = lines.filter_map(|line| parse_json(line).ok());
            let events = lines.filter_map(|line| line.get("event").cloned());
            let names: Vec<String> = events
                .map(|event| text(&event, "type").to_owned())
                .filter(|name| !NOT_SAID.contains(&name.as_str()))
                .collect();
            let mut seen = self.seen.borrow_mut();
            seen.insert((*run).to_owned(), names.join(" "));
        }
        reply
    }
}

fn twins() -> Value {
    read_json(&format!("{TWINS}/twins.json")).unwrap()
}

/// `MANDATE_TWINS` is a part of the ids to run; all of them when it is not
/// set.
#[test]
fn every_twin_does_what_its_trace_shows() {
    let twins = twins();
    let reasons = reasons();
    let only = std::env::var("MANDATE_TWINS").unwrap_or_default();
    let all: Vec<_> = members(twins.get("twins"))
        .filter(|(id, _)| id.contains(&only))
        .collect();
    let next = std::sync::Mutex::new(all.iter());
    let work = || {
        let mut failed = Vec::new();
        while let Some((id, twin)) = { next.lock().unwrap().next() } {
            let seen = Rc::new(RefCell::new(BTreeMap::new()));
            let case = match case(id, twin, &reasons) {
                Ok(case) => case,
                Err(why) => {
                    failed.push(format!("{id}: {why}"));
                    continue;
                }
            };
            let make = || -> Box<dyn Runtime> {
                Box::new(Watched {
                    engine: OnEngine::new(),
                    seen: Rc::clone(&seen),
                })
            };
            let outcome = run_case(&case, &make, Some(verifier));
            if outcome != Outcome::Passed {
                let seen = seen.borrow();
                failed.push(format!("{id}: {outcome:?}\n  the twin did {seen:?}"));
            }
        }
        failed
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let failed: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    println!(
        "twins: {} of {} do what their traces show",
        all.len().saturating_sub(failed.len()),
        all.len()
    );
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert!(!all.is_empty());
}

/// Every kept behaviour of this phase has a twin or stands in the list of
/// those without one, with the reason.
#[test]
fn a_kept_behaviour_has_a_twin_or_is_listed_without_one() {
    let twins = twins();
    let index = read_json(&format!("{TRACES}/index.json")).unwrap();
    let kept: BTreeSet<String> = list(&index, "traces")
        .iter()
        .filter(|trace| {
            text(trace, "class") == "kept"
                && text(trace, "use") == "oracle"
                && trace.get("phase").and_then(Value::as_i64) == Some(1)
        })
        .map(|trace| text(trace, "id").to_owned())
        .collect();
    let mut named: BTreeSet<String> = BTreeSet::new();
    let with = members(twins.get("twins")).map(|(id, _)| id.to_owned());
    let without = list(&twins, "without")
        .iter()
        .flat_map(|group| texts(group, "traces"));
    for id in with.chain(without) {
        assert!(
            kept.contains(&id),
            "{id} is no kept behaviour of this phase"
        );
        assert!(named.insert(id.clone()), "{id} is named twice");
    }
    let left: Vec<_> = kept.difference(&named).collect();
    assert!(left.is_empty(), "nobody speaks of {left:?}");
    for group in list(&twins, "without") {
        assert!(!text(group, "why").is_empty());
    }
    let programs: BTreeSet<&str> = members(twins.get("twins"))
        .flat_map(|(_, twin)| [text(twin, "program"), text(twin, "other")])
        .collect();
    for file in files(TWINS).unwrap() {
        let used = file
            .strip_suffix(".mdt")
            .is_none_or(|p| programs.contains(p));
        assert!(
            used,
            "{} is used by no twin",
            path(TWINS).join(&file).display()
        );
    }
}
