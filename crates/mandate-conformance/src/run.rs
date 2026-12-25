use std::collections::BTreeMap;

use mandate_testkit::{Map, Value, canonicalize, parse_json};

use crate::case::Case;
use crate::compare::Export;
use crate::keys::{Key, digest};
use crate::runtime::{Act, Answer, Form, Reply, Runtime};
use crate::world::{World, span};

/// Verifies an export against a trust file and gives the report of
/// `spec/v1/journal.md`.
pub type Verifier = fn(&[u8], &Value) -> Value;

/// How a case ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Everything was as expected.
    Passed,
    /// Something that the case needs does not exist yet.
    Pending,
    /// The first thing that was not as expected.
    Failed(String),
}

enum Stop {
    Pending,
    Failed(String),
}

type Checked<T = ()> = Result<T, Stop>;

fn failed<T>(why: impl Into<String>) -> Checked<T> {
    Err(Stop::Failed(why.into()))
}

fn text<'v>(value: &'v Value, member: &str) -> Option<&'v str> {
    value.get(member).and_then(Value::as_str)
}

fn members(value: Option<&Value>) -> impl Iterator<Item = (&str, &Value)> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::iter)
}

fn texts(value: Option<&Value>) -> impl Iterator<Item = &str> {
    value
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
}

/// Runs `case` on the runtimes that `make` gives, each with an empty store.
/// Without a verifier no case passes.
pub fn run_case(
    case: &Case,
    make: &dyn Fn() -> Box<dyn Runtime>,
    verifier: Option<Verifier>,
) -> Outcome {
    match all_runs(case, make, verifier) {
        Ok(()) => Outcome::Passed,
        Err(Stop::Pending) => Outcome::Pending,
        Err(Stop::Failed(why)) => Outcome::Failed(why),
    }
}

fn all_runs(
    case: &Case,
    make: &dyn Fn() -> Box<dyn Runtime>,
    verifier: Option<Verifier>,
) -> Checked {
    let boundaries = one_run(case, &*make(), verifier, None)?;
    let times: Vec<&str> = texts(case.get("sweep").and_then(|s| s.get("down_for"))).collect();
    for boundary in (0..boundaries).filter(|_| !times.is_empty()) {
        for time in &times {
            let result = one_run(case, &*make(), verifier, Some((boundary, span(time))));
            if let Err(Stop::Failed(why)) = result {
                return failed(format!("death {boundary}, back after {time}: {why}"));
            }
            result?;
        }
    }
    Ok(())
}

fn one_run(
    case: &Case,
    runtime: &dyn Runtime,
    verifier: Option<Verifier>,
    death: Option<(u32, i64)>,
) -> Checked<u32> {
    let world = World::new(case, runtime, verifier, death.map(|(boundary, _)| boundary));
    let judge = Judge {
        world: &world,
        down: death.map(|(_, down)| down),
    };
    for (n, step) in case.list("steps").iter().enumerate() {
        let n = n.saturating_add(1);
        let done = judge.step(step, Some(n));
        if world.state.borrow().pending {
            return Err(Stop::Pending);
        }
        done.map_err(|stop| match stop {
            Stop::Failed(why) => Stop::Failed(format!("step {n}: {why}")),
            Stop::Pending => Stop::Pending,
        })?;
    }
    let boundaries = world.state.borrow().boundaries;
    judge.end()?;
    Ok(boundaries)
}

/// The steps of others while a call is under way or right after a commit.
pub(crate) fn meanwhile(world: &World<'_>, steps: &Value) {
    let judge = Judge { world, down: None };
    let mine = world.state.borrow().worker;
    for step in steps.as_array().unwrap_or_default() {
        world.state.borrow_mut().worker = mine.saturating_add(1000);
        match judge.step(step, None) {
            Ok(()) => {}
            Err(Stop::Pending) => world.state.borrow_mut().pending = true,
            Err(Stop::Failed(why)) => world.problem(format!("meanwhile: {why}")),
        }
    }
    world.state.borrow_mut().worker = mine;
}

struct Judge<'w, 'a> {
    world: &'w World<'a>,
    down: Option<i64>,
}

impl Judge<'_, '_> {
    fn act(&self, act: &Act<'_>) -> Checked<Reply> {
        let worker = self.world.state.borrow().worker;
        let reply = self.world.runtime.act(worker, act, self.world);
        let dead = self.world.state.borrow().dead;
        match reply {
            Reply::NotImplemented => Err(Stop::Pending),
            Reply::Died if !dead => failed("the process died and was not told to"),
            Reply::Done(_) | Reply::Refused(_) if dead => {
                failed("the process was told to die and answered")
            }
            reply => Ok(reply),
        }
    }

    fn step(&self, step: &Value, n: Option<usize>) -> Checked {
        let what = text(step, "do").unwrap_or_default();
        match what {
            "advance" => {
                let by = span(text(step, "by").unwrap_or_default());
                self.advance(by);
                return Ok(());
            }
            "restart" => {
                self.new_process();
                return Ok(());
            }
            "verify" => return self.verify(step),
            _ => {}
        }
        let known = self.world.state.borrow().sent.len();
        let reply = self.perform(step, n)?;
        if let (Reply::Died, Some(down)) = (&reply, self.down) {
            return self.recover(step, known, down);
        }
        if matches!(reply, Reply::Died) {
            self.new_process();
        }
        self.expect(step.get("expect"), &reply)
    }

    fn advance(&self, by: i64) {
        let mut state = self.world.state.borrow_mut();
        state.now = state.now.saturating_add(by);
    }

    fn new_process(&self) {
        let mut state = self.world.state.borrow_mut();
        state.worker = state.worker.saturating_add(1);
        state.dead = false;
    }

    /// What people do after a crash: the same thing again, unless it is
    /// known to have been taken.
    fn recover(&self, step: &Value, known: usize, down: i64) -> Checked {
        self.new_process();
        self.advance(down);
        let run = text(step, "run");
        if text(step, "do") == Some("decide") {
            let sent = self.world.state.borrow().sent.get(known).cloned();
            match sent {
                Some((envelope, payload, _)) => {
                    let payload = payload.as_ref();
                    let envelope = &envelope;
                    self.act(&Act::Decide { envelope, payload })?;
                }
                None => {
                    self.perform(step, None)?;
                }
            }
        }
        let Some(run) = run else {
            self.perform(step, None)?;
            return Ok(());
        };
        let reply = self.act(&Act::Resume(run))?;
        if matches!(&reply, Reply::Refused(name) if name == "unknown_run") {
            self.perform(step, None)?;
        }
        Ok(())
    }

    fn perform(&self, step: &Value, n: Option<usize>) -> Checked<Reply> {
        let case = self.world.case;
        let run = text(step, "run").unwrap_or_default();
        let by = text(step, "by").unwrap_or_default();
        let source = || {
            let name = text(step, "program").unwrap_or("main");
            case.source(name)
                .ok_or_else(|| Stop::Failed(format!("the case has no program {name}")))
        };
        if text(step, "worker").is_some() {
            let mut state = self.world.state.borrow_mut();
            state.worker = state.worker.saturating_add(1);
        }
        match text(step, "do").unwrap_or_default() {
            "check" => self.act(&Act::Check(source()?)),
            "print" => self.print(step),
            "start" => {
                let source = source()?;
                let mode = text(step, "mode").unwrap_or("live");
                if let Some(refusal) = self.approve(source, mode)? {
                    return Ok(refusal);
                }
                let empty = Value::from(Map::new());
                self.act(&Act::Start {
                    run,
                    source,
                    mode,
                    input: step.get("input").unwrap_or(&empty),
                })
            }
            "resume" => self.act(&Act::Resume(run)),
            "reconcile" => self.act(&Act::Reconcile(run)),
            "cancel" => self.act(&Act::Cancel(run)),
            "tick" => self.act(&Act::Tick),
            "halt" => self.act(&Act::Halt),
            "lift" => self.act(&Act::Lift),
            "replay" => self.act(&Act::Replay {
                run,
                changed: step.get("change").is_some(),
            }),
            "page" => self.act(&Act::Page(text(step, "which").unwrap_or_default())),
            "approve_package" => {
                let mode = text(step, "mode").unwrap_or("live");
                let source = source()?;
                self.decide(by, Form::Package { source, mode }, step, n)
            }
            "erase" => {
                let what = text(step, "what").unwrap_or_default();
                self.decide(by, Form::Erasure { run, what }, step, n)
            }
            "decide" => {
                let nth = step.get("nth").and_then(Value::as_i64).unwrap_or(1);
                let form = Form::Question {
                    run,
                    nth: usize::try_from(nth).unwrap_or(1),
                    kind: text(step, "kind").unwrap_or_default(),
                    value: step.get("value"),
                    limits: step.get("limits"),
                    found: text(step, "answer"),
                };
                self.decide(by, form, step, n)
            }
            "repeat_decision" => self.repeat(step),
            other => failed(format!("no step {other}")),
        }
    }

    /// The approval that a case takes for granted.
    fn approve(&self, source: &crate::case::Source, mode: &str) -> Checked<Option<Reply>> {
        let approved = self.world.case.get("approved");
        let done = self.world.state.borrow().approved.contains(&source.name);
        if done || approved == Some(&Value::Null) {
            return Ok(None);
        }
        let mode = approved.and_then(Value::as_str).unwrap_or(mode);
        let people = self.world.people();
        let owner = people.iter().find(|member| {
            let roles = member.roles.as_ref();
            roles.is_none_or(|roles| roles.iter().any(|role| role == "owner"))
        });
        let Some(owner) = owner else {
            return failed("the case has nobody who could approve");
        };
        let form = Form::Package { source, mode };
        match self.decide(&owner.id, form, &Value::Null, None)? {
            Reply::Done(_) => {
                let mut state = self.world.state.borrow_mut();
                state.approved.push(source.name.clone());
                Ok(None)
            }
            other => Ok(Some(other)),
        }
    }

    fn decide(&self, by: &str, form: Form<'_>, step: &Value, n: Option<usize>) -> Checked<Reply> {
        let answer = match self.act(&Act::Prepare { by, form })? {
            Reply::Done(answer) => answer,
            other => return Ok(other),
        };
        self.card(step.get("card"), &answer.text)?;
        if let Some(n) = n {
            let mut state = self.world.state.borrow_mut();
            state.cards.insert(n, answer.text.clone());
        }
        let Some(mut record) = answer.value else {
            return failed("there is no record to sign");
        };
        if let Some(steps) = step.get("meanwhile") {
            meanwhile(self.world, steps);
        }
        self.nonce(&record)?;
        if matches!(form, Form::Package { .. }) {
            self.binding(&answer.bytes, &record)?;
        }
        let key = self.world.key(by);
        let forged = text(step, "forge");
        if let Some(member) = forged.filter(|member| *member != "signature") {
            record = with_another(record, member);
        }
        let mut envelope = key.envelope(&record, 1);
        if forged == Some("signature") {
            let other = Key::of("somebody else", &key.alg, 0);
            envelope = other.envelope(&record, 1);
        }
        let payload = match form {
            Form::Question {
                kind: "answer",
                value,
                ..
            } => value,
            _ => None,
        };
        let sent = (envelope.clone(), payload.cloned(), by.to_owned());
        self.world.state.borrow_mut().sent.push(sent);
        let envelope = &envelope;
        self.act(&Act::Decide { envelope, payload })
    }

    /// Checks that the nonce of a record is a draw that no other record used.
    fn nonce(&self, record: &Value) -> Checked {
        let nonce = text(record, "nonce").unwrap_or_default();
        let mut state = self.world.state.borrow_mut();
        if !state.drawn.contains(nonce) {
            return failed("the nonce does not come from the random source");
        }
        if !state.nonces.insert(nonce.to_owned()) {
            return failed("the nonce was used before");
        }
        Ok(())
    }

    /// Checks the binding that a package is approved with, when the case says
    /// what may not stand in it.
    fn binding(&self, bytes: &[u8], record: &Value) -> Checked {
        let absent = self.world.case.get("expect").and_then(|e| e.get("absent"));
        let Some(absent) = absent.and_then(|a| a.get("binding")) else {
            return Ok(());
        };
        let binding = parse_json(bytes).map_err(Stop::Failed)?;
        if text(record, "binding") != Some(&digest(&binding)) {
            return failed("the binding shown is not the one that is signed");
        }
        let shown = canonicalize(&binding);
        for never in texts(Some(absent)) {
            if shown.contains(never) {
                return failed(format!("the binding holds {never}"));
            }
        }
        for (_, secrets) in members(self.world.case.get("secrets")) {
            for (name, secret) in members(Some(secrets)) {
                let entry = text(secret, "entry").unwrap_or_default();
                if !shown.contains(entry) {
                    return failed(format!("the binding does not name the entry of {name}"));
                }
            }
        }
        Ok(())
    }

    fn repeat(&self, step: &Value) -> Checked<Reply> {
        let last = self.world.state.borrow().sent.last().cloned();
        let Some((mut envelope, payload, by)) = last else {
            return failed("no decision was sent yet");
        };
        if text(step, "signature") == Some("another") {
            let record = envelope.get("record").cloned().unwrap_or(Value::Null);
            envelope = self.world.key(&by).envelope(&record, 2);
        }
        self.act(&Act::Decide {
            envelope: &envelope,
            payload: payload.as_ref(),
        })
    }

    fn card(&self, expected: Option<&Value>, card: &str) -> Checked {
        let Some(expected) = expected else {
            return Ok(());
        };
        says(expected, card, "the card")?;
        let same = expected.get("same_as").and_then(Value::as_i64);
        let Some(same) = same.and_then(|n| usize::try_from(n).ok()) else {
            return Ok(());
        };
        if self
            .world
            .state
            .borrow()
            .cards
            .get(&same)
            .map(String::as_str)
            != Some(card)
        {
            return failed(format!("the card is not that of step {same}"));
        }
        Ok(())
    }

    fn print(&self, step: &Value) -> Checked<Reply> {
        let name = text(step, "program").unwrap_or("main");
        let Some(source) = self.world.case.source(name) else {
            return failed(format!("the case has no program {name}"));
        };
        let reply = self.act(&Act::Print(source))?;
        if let Reply::Done(answer) = &reply {
            let mut printed = source.clone();
            printed.text.clone_from(&answer.text);
            printed.is_ir = false;
            let digest = |reply| match reply {
                Reply::Done(Answer { value, .. }) => value.as_ref().map(canonicalize),
                _ => None,
            };
            let first = digest(self.act(&Act::Check(source))?);
            if first.is_none() || first != digest(self.act(&Act::Check(&printed))?) {
                return failed("the printed text is another program");
            }
        }
        Ok(reply)
    }

    fn expect(&self, expected: Option<&Value>, reply: &Reply) -> Checked {
        let refused = expected.and_then(|e| text(e, "refused"));
        let dies = expected.is_some_and(|e| e.get("died").is_some());
        let answer = match reply {
            Reply::Refused(name) if refused == Some(name) => return Ok(()),
            Reply::Refused(name) => return failed(format!("refused as {name}")),
            Reply::Died if dies => return Ok(()),
            Reply::Died => return failed("the process died here"),
            Reply::NotImplemented => return Err(Stop::Pending),
            Reply::Done(answer) => answer,
        };
        if let Some(name) = refused {
            return failed(format!("not refused as {name}"));
        }
        if dies {
            return failed("the process never came to where it dies");
        }
        let Some(expected) = expected else {
            return Ok(());
        };
        if let Some(state) = text(expected, "state")
            && answer.state.as_deref() != Some(state)
        {
            return failed(format!("the run is {:?} and not {state}", answer.state));
        }
        if let Some(complete) = expected.get("complete")
            && answer.value.as_ref().and_then(|v| v.get("complete")) != Some(complete)
        {
            return failed("the replay made another part of the run again");
        }
        if let Some(page) = expected.get("page") {
            for (name, value) in members(Some(page)) {
                let there = answer.value.as_ref().and_then(|v| v.get(name));
                if there.map(canonicalize) != Some(canonicalize(value)) {
                    return failed(format!("the page has another {name}"));
                }
            }
        }
        says(expected, &answer.text, "the text")
    }

    fn export(&self, run: &str) -> Checked<Answer> {
        match self.act(&Act::Export(run))? {
            Reply::Done(answer) => Ok(answer),
            Reply::Refused(name) => failed(format!("the export of {run} is refused as {name}")),
            _ => failed(format!("the export of {run} did not come")),
        }
    }

    fn report(&self, answer: &Answer, trust: &Value) -> Checked<Value> {
        match self.world.verifier {
            Some(verifier) => Ok(verifier(&answer.bytes, trust)),
            None => Err(Stop::Pending),
        }
    }

    fn verify(&self, step: &Value) -> Checked {
        let mut answer = self.export(text(step, "run").unwrap_or_default())?;
        let mut trust = answer.value.clone().unwrap_or(Value::Null);
        if let Some(change) = text(step, "change") {
            answer.bytes = changed(&answer.bytes, change)?;
        }
        if text(step, "trust").is_some() {
            trust = with_another_ledger_key(trust);
        }
        if self.world.verifier.is_none() && self.down.is_none() {
            Export::read(&answer.bytes).map_err(Stop::Failed)?;
        }
        let report = self.report(&answer, &trust)?;
        let Some(expected) = step.get("expect") else {
            return Ok(());
        };
        judged(expected, &report)
    }

    fn end(&self) -> Checked {
        let expect = self.world.case.get("expect");
        let part = |member| expect.and_then(|e| e.get(member));
        let mut rests = false;
        for (run, expected) in members(part("runs")) {
            rests |= self
                .outcome(run, expected, part("absent"))
                .map_err(|stop| match stop {
                    Stop::Failed(why) => Stop::Failed(format!("run {run}: {why}")),
                    Stop::Pending => Stop::Pending,
                })?;
        }
        let state = self.world.state.borrow();
        if let Some(problem) = state.problems.first() {
            return failed(problem.clone());
        }
        for (operation, counts) in members(part("world")) {
            let count = |map: &BTreeMap<String, u32>| {
                i64::from(map.get(operation).copied().unwrap_or_default())
            };
            let applied = count(&state.applied);
            let calls = count(&state.calls);
            let wanted = |member| counts.get(member).and_then(Value::as_i64);
            if wanted("applied").is_some_and(|n| applied != n && !(rests && applied < n)) {
                return failed(format!("{operation} took effect {applied} times"));
            }
            if self.down.is_none() && wanted("calls").is_some_and(|n| calls != n) {
                return failed(format!("{operation} was called {calls} times"));
            }
        }
        for (name, rows) in members(part("files")) {
            let file = state.files.get(name).map(canonicalize);
            if file != Some(canonicalize(rows)) && !(rests && file.is_none()) {
                return failed(format!("the file {name} is another one"));
            }
        }
        if let Some(files) = part("files").and_then(Value::as_object)
            && state.files.len() != files.len()
            && !(rests && state.files.len() < files.len())
        {
            return failed(format!("there are {} files", state.files.len()));
        }
        drop(state);
        if let Some(name) = self.world.not_taken() {
            return failed(format!("the runtime never asked for {name}"));
        }
        self.model(part("model"))
    }

    fn model(&self, expected: Option<&Value>) -> Checked {
        let Some(expected) = expected else {
            return Ok(());
        };
        let given = self.world.given();
        let calls = expected.get("calls").and_then(Value::as_i64);
        let made = i64::try_from(given.len()).unwrap_or(i64::MAX);
        if self.down.is_none() && calls.is_some_and(|n| n != made) {
            return failed(format!("the model was asked {made} times"));
        }
        if let Some(wanted) = expected.get("given").and_then(Value::as_array) {
            let wanted: Vec<String> = wanted.iter().map(canonicalize).collect();
            if wanted != given {
                return failed("the model was given something else");
            }
        }
        for never in texts(expected.get("never")) {
            if given.iter().any(|request| request.contains(never)) {
                return failed(format!("the model was given {never}"));
            }
        }
        Ok(())
    }

    /// Checks one run at the end. `true` when it rests for a person after a
    /// death, instead of the end that the case expects.
    fn outcome(&self, run: &str, expected: &Value, absent: Option<&Value>) -> Checked<bool> {
        let answer = self.export(run)?;
        let export = Export::read(&answer.bytes).map_err(Stop::Failed)?;
        let state = export.state();
        let rests = self.down.is_some()
            && self.world.state.borrow().died_sending
            && export.rests_for_a_person();
        if !rests {
            if text(expected, "state") != Some(&state) {
                return failed(format!("it is {state}"));
            }
            if let Some(result) = expected.get("result")
                && !export.has_result(result)
            {
                return failed("it has another result");
            }
        }
        if self.down.is_none() {
            let journal = expected.get("journal").and_then(Value::as_array);
            if let Some(why) = export.difference(journal.unwrap_or_default()) {
                return failed(why);
            }
        }
        let told = {
            let world = self.world.state.borrow();
            let mut keys = world.keys.values();
            keys.any(|key| export.events_text.contains(key))
        };
        if told {
            return failed("an event holds the key that the other system got");
        }
        let all = String::from_utf8_lossy(&answer.bytes);
        for (part, place) in [
            ("events", export.events_text.as_str()),
            ("package", export.package_text.as_str()),
            ("export", &*all),
        ] {
            for never in texts(absent.and_then(|a| a.get(part))) {
                if place.contains(never) {
                    return failed(format!("the {part} hold {never}"));
                }
            }
        }
        let report = self.report(&answer, answer.value.as_ref().unwrap_or(&Value::Null))?;
        if text(&report, "result") != Some("verified") || text(&report, "state") != Some(&state) {
            return failed(format!("its export is {}", canonicalize(&report)));
        }
        self.replay(run, &state)?;
        Ok(rests)
    }

    fn replay(&self, run: &str, state: &str) -> Checked {
        let calls = || {
            let world = self.world.state.borrow();
            (world.calls.clone(), world.requests.len())
        };
        let before = calls();
        let reply = self.act(&Act::Replay {
            run,
            changed: false,
        })?;
        match reply {
            Reply::Done(answer) if answer.state.as_deref() == Some(state) => {}
            other => return failed(format!("its replay gives {other:?}")),
        }
        if calls() != before {
            return failed("its replay called somebody");
        }
        Ok(())
    }
}

fn judged(expected: &Value, report: &Value) -> Checked {
    let shown = canonicalize(report);
    for (wanted, member) in [
        ("report", "result"),
        ("reason", "reason"),
        ("erased", "erased"),
        ("protection", "protection"),
    ] {
        if let Some(value) = expected.get(wanted)
            && report.get(member).map(canonicalize) != Some(canonicalize(value))
        {
            return failed(format!("the report has another {member}: {shown}"));
        }
    }
    says(expected, &shown, "the report")
}

fn says(expected: &Value, there: &str, what: &str) -> Checked {
    for wanted in texts(expected.get("shows")) {
        if !there.contains(wanted) {
            return failed(format!("{what} does not show {wanted}"));
        }
    }
    for never in texts(expected.get("never")) {
        if there.contains(never) {
            return failed(format!("{what} shows {never}"));
        }
    }
    let one_of: Vec<_> = texts(expected.get("one_of")).collect();
    let shown = one_of.iter().filter(|text| there.contains(**text)).count();
    if !one_of.is_empty() && shown != 1 {
        return failed(format!("{what} shows {shown} of {one_of:?}"));
    }
    Ok(())
}

/// The record with another member, which the person then signs.
fn with_another(mut record: Value, member: &str) -> Value {
    let digest = format!("sha256:{}", "0".repeat(64));
    let Value::Object(inner) = &mut record else {
        return record;
    };
    match member {
        "text" => {
            if let Some(Value::Object(shown)) = inner.get_mut("shown") {
                shown.insert("text", digest.as_str());
            }
        }
        "revision" => {
            inner.insert(member, parse_json(b"1").unwrap_or(Value::Null));
        }
        "command" => {
            inner.insert(member, "/another");
        }
        "role" => {
            inner.insert(member, "another");
        }
        _ => {
            inner.insert(member, digest.as_str());
        }
    }
    record
}

fn with_another_ledger_key(mut trust: Value) -> Value {
    let key = Key::of("another ledger", "ed25519", 0);
    let entry: Map = [("key", key.id()), ("public_key", key.public())]
        .into_iter()
        .collect();
    if let Value::Object(trust) = &mut trust {
        trust.insert("ledger_keys", vec![Value::from(entry)]);
    }
    trust
}

/// The export with one thing in it changed.
fn changed(bytes: &[u8], change: &str) -> Checked<Vec<u8>> {
    let (kind, drops) = match change {
        "event_byte" => ("event", false),
        "payload_byte" => ("payload", false),
        "decision_line" => ("decision", true),
        _ => ("evidence", true),
    };
    let mut lines: Vec<Vec<u8>> = bytes
        .split_inclusive(|b| *b == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    let at = lines.iter().position(|line| {
        parse_json(line.trim_ascii_end()).is_ok_and(|line| text(&line, "line") == Some(kind))
    });
    let Some(at) = at else {
        return failed(format!("the export has no {kind} line"));
    };
    if drops {
        lines.remove(at);
    } else if let Some(line) = lines.get_mut(at) {
        let name: &[u8] = if kind == "event" {
            b"\"at\":\""
        } else {
            b"\"salt\":\""
        };
        let start = line.windows(name.len()).position(|part| part == name);
        let digit = start
            .and_then(|start| start.checked_add(name.len()))
            .and_then(|at| line.get_mut(at));
        let Some(digit) = digit else {
            return failed(format!("the {kind} line has nothing to change"));
        };
        *digit = if *digit == b'1' { b'3' } else { b'1' };
    }
    Ok(lines.concat())
}

#[cfg(test)]
mod tests {
    use super::judged;
    use mandate_testkit::{Value, parse_json};

    #[test]
    fn the_protection_in_a_report_is_compared_by_value() {
        let read = |text: &str| parse_json(text.as_bytes()).unwrap_or(Value::Null);
        let expected =
            read(r#"{"report":"verified","protection":{"authenticator":0,"software":2}}"#);
        let report = |keys: &str| read(&format!(r#"{{"result":"verified","protection":{keys}}}"#));
        assert!(judged(&expected, &report(r#"{"authenticator":0,"software":2}"#)).is_ok());
        assert!(judged(&expected, &report(r#"{"authenticator":1,"software":1}"#)).is_err());
        assert!(judged(&expected, &report("null")).is_err());
    }
}
