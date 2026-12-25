//! The runner on a made-up runtime that knows one program, the one that
//! writes one file, and that can be told to be wrong. A right runtime passes,
//! and each wrong one fails for its own reason.

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::cell::RefCell;

use mandate_conformance::{
    Act, Answer, Called, Case, Form, Moment, Outcome, Reply, Runtime, Verifier, World, run_case,
};
use mandate_ir::{Map, Value, canonicalize};
use mandate_testkit::parse_json;
use sha2::{Digest, Sha256};

const WRITE: &str = "adapters.csv.write_new_csv";
const LEASE: i64 = 300_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wrong {
    Nothing,
    SendsAgain,
    ForgetsTheAuthorization,
    CallsLostNotDone,
    SaysAnotherResult,
    IgnoresDeath,
    CallsInReplay,
    IgnoresTheHalt,
    RestsAfterEveryDeath,
    CommitsAndRestsAfterDeath,
    RecordsEvidenceWithoutLease,
    AuthorizesWithoutLease,
    CannotResume,
    PutsTheSecretInTheBinding,
    NeverTakesTheSecret,
    KeepsItsNonce,
    MakesUpItsNonce,
    SendsTheBareKey,
    SendsTheKeyOfTheJournal,
}

#[derive(Default)]
struct Run {
    name: String,
    holder: u32,
    until: i64,
    died: bool,
    no: String,
    checks: bool,
    retry: String,
    events: Vec<(String, Value)>,
}

struct Fake {
    wrong: Wrong,
    runs: RefCell<Vec<Run>>,
    halted: RefCell<bool>,
    nonce: RefCell<Option<String>>,
}

fn object(members: &[(&str, Value)]) -> Value {
    Value::from(members.iter().cloned().collect::<Map>())
}

fn sha(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn done(state: &str) -> Reply {
    Reply::Done(Answer {
        state: Some(state.to_owned()),
        ..Answer::default()
    })
}

enum Stop {
    Dead,
    Stale,
}

/// One worker that drives one run.
#[derive(Clone, Copy)]
struct Drive<'d, 'w> {
    at: usize,
    worker: u32,
    world: &'d World<'w>,
}

impl Fake {
    fn store(&self, d: Drive<'_, '_>, kind: &str, data: Value) -> Result<(), Stop> {
        let unfenced = matches!(
            (self.wrong, kind),
            (Wrong::RecordsEvidenceWithoutLease, "evidence_recorded")
                | (Wrong::AuthorizesWithoutLease, "action_authorized")
        );
        if self.runs.borrow()[d.at].holder != d.worker && !unfenced {
            return Err(Stop::Stale);
        }
        let lives = |moment| d.world.commit(moment, &[kind]) || self.wrong == Wrong::IgnoresDeath;
        if !lives(Moment::BeforeCommit) {
            return Err(Stop::Dead);
        }
        let skip = self.wrong == Wrong::ForgetsTheAuthorization && kind == "action_authorized";
        if !skip {
            let run = &mut self.runs.borrow_mut()[d.at];
            run.until = d.world.now() + LEASE;
            run.events.push((kind.to_owned(), data));
        }
        if lives(Moment::AfterCommit) {
            Ok(())
        } else {
            Err(Stop::Dead)
        }
    }

    fn has(&self, at: usize, kind: &str) -> usize {
        let runs = self.runs.borrow();
        let events = runs[at].events.iter();
        events.filter(|(name, _)| name == kind).count()
    }

    fn state(&self, at: usize) -> String {
        let runs = self.runs.borrow();
        let mut events = runs[at].events.iter().rev();
        let last = events.find_map(|(kind, _)| kind.strip_prefix("run_"));
        last.unwrap_or("none").to_owned()
    }

    fn once(&self, d: Drive<'_, '_>, kind: &str, more: &[(&str, Value)]) -> Result<(), Stop> {
        if self.has(d.at, kind) == 0 {
            self.store(d, kind, object(more))
        } else {
            Ok(())
        }
    }

    fn drive(&self, d: Drive<'_, '_>) -> Result<String, Stop> {
        let command = ("command", Value::from("/made/up"));
        let with =
            |more: &[(&str, Value)]| object(&[std::slice::from_ref(&command), more].concat());
        let one = |kind: &str, more: &[(&str, Value)]| {
            self.once(d, kind, &[std::slice::from_ref(&command), more].concat())
        };
        let (no, checks, retry) = {
            let runs = self.runs.borrow();
            let run = &runs[d.at];
            (run.no.clone(), run.checks, run.retry.clone())
        };
        let file = format!("{no}.csv");
        let keyed = |use_: &str| format!("hmac-sha256:{}", sha(&format!("{use_} {file}")));
        let repeats = retry == "idempotent";
        one("package_approved", &[])?;
        one("run_running", &[])?;
        if checks {
            one("evidence_recorded", &[])?;
        }
        if repeats {
            one(
                "operation_claimed",
                &[("operation", Value::from(keyed("operation")))],
            )?;
        }
        one("action_prepared", &[("retry", Value::from(retry.as_str()))])?;
        if self.wrong != Wrong::ForgetsTheAuthorization {
            one("action_authorized", &[("by", Value::from("policy"))])?;
        }
        let visit = |n: usize| {
            (
                "visit",
                Value::from(mandate_ir::Int::from_usize_saturating(n)),
            )
        };
        let died = self.runs.borrow()[d.at].died;
        let mut n = self.has(d.at, "action_committed");
        while self.has(d.at, "action_confirmed") == 0 {
            let open = n > self.has(d.at, "action_not_sent");
            if *self.halted.borrow() && self.wrong != Wrong::IgnoresTheHalt {
                self.once(d, "cancel_requested", &[("by", Value::from("halt"))])?;
                if open {
                    return self.unknown(d, n);
                }
                one("action_cancelled", &[])?;
                self.once(d, "run_cancelled", &[])?;
                return Ok(self.state(d.at));
            }
            if open && !repeats && self.wrong != Wrong::SendsAgain {
                return self.unknown(d, n);
            }
            if died && self.wrong == Wrong::RestsAfterEveryDeath {
                return self.unknown(d, n);
            }
            n += 1;
            self.store(d, "action_committed", with(&[visit(n)]))?;
            if died && self.wrong == Wrong::CommitsAndRestsAfterDeath {
                return self.unknown(d, n);
            }
            self.set_up(d.world);
            let params = object(&[("name", Value::from(file.as_str())), ("rows", Value::Null)]);
            let key = match self.wrong {
                Wrong::SendsTheBareKey => file.clone(),
                Wrong::SendsTheKeyOfTheJournal => keyed("operation"),
                _ => keyed("idempotency"),
            };
            let key = repeats.then_some(key.as_str());
            match d.world.call(WRITE, &params, key) {
                Called::Done(_) => self.store(d, "action_confirmed", with(&[visit(n)]))?,
                Called::NotSent => self.store(d, "action_not_sent", with(&[visit(n)]))?,
                Called::Refused(fault) => {
                    let fault = ("fault", Value::from(fault));
                    self.store(d, "action_rejected", with(&[visit(n), fault.clone()]))?;
                    self.store(d, "run_failed", object(&[fault]))?;
                    return Ok(self.state(d.at));
                }
                Called::Die if self.wrong != Wrong::IgnoresDeath => return Err(Stop::Dead),
                _ if self.wrong == Wrong::CallsLostNotDone => {
                    let fault = ("fault", Value::from("lost"));
                    self.store(d, "run_failed", object(&[fault]))?;
                    return Ok(self.state(d.at));
                }
                _ => return self.unknown(d, n),
            }
        }
        let result = Value::Bool(self.wrong != Wrong::SaysAnotherResult);
        self.store(d, "run_succeeded", object(&[("result", result)]))?;
        Ok(self.state(d.at))
    }

    fn set_up(&self, world: &World<'_>) {
        if self.wrong == Wrong::NeverTakesTheSecret {
            return;
        }
        let _ = world.folder("out");
        for (_, entry, _) in secrets(world) {
            assert!(world.secret(&entry).is_some());
        }
    }

    fn unknown(&self, d: Drive<'_, '_>, visit: usize) -> Result<String, Stop> {
        let command = Value::from("/made/up");
        let visit = Value::from(mandate_ir::Int::from_usize_saturating(visit));
        self.once(
            d,
            "action_unknown",
            &[("command", command.clone()), ("visit", visit)],
        )?;
        self.once(
            d,
            "wait_opened",
            &[
                ("command", Value::from("/made/up/reconcile")),
                ("kind", Value::from("reconcile")),
                ("role", Value::from("owner")),
                ("action", command),
            ],
        )?;
        self.once(
            d,
            "run_attention_required",
            &[("reason", Value::from("open_actions"))],
        )?;
        Ok(self.state(d.at))
    }

    fn position(&self, run: &str) -> Option<usize> {
        self.runs.borrow().iter().position(|one| one.name == run)
    }

    fn driven(&self, d: Drive<'_, '_>) -> Reply {
        {
            let run = &mut self.runs.borrow_mut()[d.at];
            run.holder = d.worker;
            run.until = d.world.now() + LEASE;
        }
        let done = self
            .store(d, "lease_acquired", object(&[]))
            .and_then(|()| self.drive(d));
        match done {
            Ok(state) => {
                self.runs.borrow_mut()[d.at].holder = 0;
                self::done(&state)
            }
            Err(Stop::Dead) => {
                let run = &mut self.runs.borrow_mut()[d.at];
                run.holder = 0;
                run.died = true;
                Reply::Died
            }
            Err(Stop::Stale) => Reply::Refused("stale_lease".to_owned()),
        }
    }

    fn nonce(&self, world: &World<'_>) -> String {
        match self.wrong {
            Wrong::MakesUpItsNonce => sha("made-up nonce"),
            Wrong::KeepsItsNonce => {
                let mut kept = self.nonce.borrow_mut();
                kept.get_or_insert_with(|| world.draw()).clone()
            }
            _ => world.draw(),
        }
    }

    fn package(&self, world: &World<'_>) -> Answer {
        let names: Map = secrets(world)
            .into_iter()
            .map(|(name, entry, value)| match self.wrong {
                Wrong::PutsTheSecretInTheBinding => (name, Value::from(value)),
                _ => (name, Value::from(entry)),
            })
            .collect();
        let binding = object(&[
            ("format", Value::from("mandate/binding/1.0")),
            ("secrets", Value::from(names)),
        ]);
        let bytes = canonicalize(&binding);
        let digest = format!("sha256:{}", sha(&format!("mandate/binding/1.0\n{bytes}")));
        Answer {
            value: Some(object(&[
                ("format", Value::from("mandate/decision/1.0")),
                ("binding", Value::from(digest)),
                ("nonce", Value::from(self.nonce(world))),
            ])),
            bytes: bytes.into_bytes(),
            ..Answer::default()
        }
    }

    fn start(&self, worker: u32, act: &Act<'_>, world: &World<'_>) -> Reply {
        let Act::Start {
            run, source, input, ..
        } = act
        else {
            return Reply::NotImplemented;
        };
        let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
        let adapter = world.case().get("adapters").and_then(|a| a.get(WRITE));
        self.runs.borrow_mut().push(Run {
            name: (*run).to_owned(),
            holder: worker,
            no: text(input.get("no")).unwrap_or_default(),
            checks: source.text.contains("verify"),
            retry: text(adapter.and_then(|a| a.get("retry")))
                .unwrap_or_else(|| "non_retryable".to_owned()),
            ..Run::default()
        });
        let at = self.runs.borrow().len() - 1;
        let d = Drive { at, worker, world };
        if self.store(d, "run_accepted", object(&[])).is_err() {
            if self.has(at, "run_accepted") == 0 {
                self.runs.borrow_mut().pop();
            } else {
                let run = &mut self.runs.borrow_mut()[at];
                run.holder = 0;
                run.died = true;
            }
            return Reply::Died;
        }
        self.driven(d)
    }

    fn resume(&self, worker: u32, run: &str, world: &World<'_>) -> Reply {
        if self.wrong == Wrong::CannotResume {
            return Reply::NotImplemented;
        }
        let Some(at) = self.position(run) else {
            return Reply::Refused("unknown_run".to_owned());
        };
        let (holder, until) = {
            let run = &self.runs.borrow()[at];
            (run.holder, run.until)
        };
        if holder != 0 && world.now() < until {
            Reply::Refused("run_is_driven".to_owned())
        } else if ["succeeded", "failed", "cancelled"].contains(&self.state(at).as_str()) {
            Reply::Refused("run_ended".to_owned())
        } else {
            self.driven(Drive { at, worker, world })
        }
    }
}

/// The secrets of the case: name, entry and value.
fn secrets(world: &World<'_>) -> Vec<(String, String, String)> {
    let all = world
        .case()
        .get("secrets")
        .and_then(|s| s.get("adapters.csv"));
    let all = all.and_then(Value::as_object);
    let part = |one: &Value, member: &str| {
        let text = one.get(member).and_then(Value::as_str);
        text.unwrap_or_default().to_owned()
    };
    all.into_iter()
        .flat_map(Map::iter)
        .map(|(name, one)| (name.to_owned(), part(one, "entry"), part(one, "value")))
        .collect()
}

impl Runtime for Fake {
    fn act(&self, worker: u32, act: &Act<'_>, world: &World<'_>) -> Reply {
        match *act {
            Act::Prepare {
                form: Form::Package { .. },
                ..
            } => Reply::Done(self.package(world)),
            Act::Decide { envelope, .. } => {
                assert!(envelope.get("signature").is_some());
                Reply::Done(Answer::default())
            }
            Act::Start { .. } => self.start(worker, act, world),
            Act::Resume(run) => self.resume(worker, run, world),
            Act::Halt => {
                *self.halted.borrow_mut() = true;
                Reply::Done(Answer::default())
            }
            Act::Replay { run, .. } => {
                if self.wrong == Wrong::CallsInReplay {
                    let _ = world.call(WRITE, &object(&[("name", Value::from("again"))]), None);
                }
                self.position(run)
                    .map_or(Reply::NotImplemented, |at| done(&self.state(at)))
            }
            Act::Export(run) => {
                let Some(at) = self.position(run) else {
                    return Reply::Refused("unknown_run".to_owned());
                };
                let lines: Vec<String> = self.runs.borrow()[at]
                    .events
                    .iter()
                    .map(|(kind, data)| {
                        let event =
                            object(&[("type", Value::from(kind.as_str())), ("data", data.clone())]);
                        let line = object(&[("line", Value::from("event")), ("event", event)]);
                        format!("{}\n", canonicalize(&line))
                    })
                    .collect();
                Reply::Done(Answer {
                    bytes: lines.concat().into_bytes(),
                    value: Some(Value::from(self.state(at))),
                    ..Answer::default()
                })
            }
            _ => Reply::NotImplemented,
        }
    }
}

fn says_verified(_: &[u8], state: &Value) -> Value {
    object(&[
        ("result", Value::from("verified")),
        ("state", state.clone()),
    ])
}

/// Says that an export of a run that has not ended is broken.
fn breaks_before_the_end(bytes: &[u8], state: &Value) -> Value {
    if String::from_utf8_lossy(bytes).contains("run_succeeded") {
        return says_verified(bytes, state);
    }
    assert!(
        bytes
            .split(|b| *b == b'\n')
            .all(|l| l.is_empty() || parse_json(l).is_ok())
    );
    object(&[("result", Value::from("broken"))])
}

fn run_with(id: &str, wrong: Wrong, verifier: Option<Verifier>) -> Outcome {
    let case = Case::read(id).expect("a case");
    let make = || -> Box<dyn Runtime> {
        Box::new(Fake {
            wrong,
            runs: RefCell::default(),
            halted: RefCell::default(),
            nonce: RefCell::default(),
        })
    };
    run_case(&case, &make, verifier)
}

fn run(id: &str, wrong: Wrong) -> Outcome {
    run_with(id, wrong, Some(says_verified))
}

#[test]
fn a_right_runtime_passes() {
    let known = [
        "D14", "D14a", "D14c", "D15b", "D25", "D25b", "D25c", "JNL-14", "JNL-35", "JNL-36",
        "JNL-36a", "JNL-36b", "JNL-67", "JNL-7b", "LOCK-24",
    ];
    let failures: Vec<_> = known
        .into_iter()
        .map(|id| (id, run(id, Wrong::Nothing)))
        .filter(|(_, outcome)| *outcome != Outcome::Passed)
        .collect();
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn each_wrong_runtime_fails_for_its_own_reason() {
    let wants = [
        ("JNL-7b", Wrong::SendsAgain, "took effect 2 times"),
        (
            "D25",
            Wrong::ForgetsTheAuthorization,
            "and not action_authorized",
        ),
        (
            "D25b",
            Wrong::CallsLostNotDone,
            "the run is Some(\"failed\")",
        ),
        ("D25", Wrong::SaysAnotherResult, "it has another result"),
        ("D25c", Wrong::IgnoresDeath, "told to die and answered"),
        ("D25", Wrong::CallsInReplay, "its replay called somebody"),
        ("D14", Wrong::IgnoresTheHalt, "is Some(\"succeeded\")"),
        ("JNL-36a", Wrong::IgnoresTheHalt, "is Some(\"succeeded\")"),
        ("JNL-36b", Wrong::IgnoresTheHalt, "is Some(\"succeeded\")"),
        (
            "D14a",
            Wrong::RecordsEvidenceWithoutLease,
            "evidence_recorded came",
        ),
        (
            "D14c",
            Wrong::AuthorizesWithoutLease,
            "action_authorized came",
        ),
        (
            "JNL-7b",
            Wrong::RestsAfterEveryDeath,
            "it is attention_required",
        ),
        (
            "JNL-7b",
            Wrong::CommitsAndRestsAfterDeath,
            "it is attention_required",
        ),
        (
            "LOCK-24",
            Wrong::PutsTheSecretInTheBinding,
            "the binding holds made-up-secret",
        ),
        ("LOCK-24", Wrong::NeverTakesTheSecret, "never asked for"),
        ("JNL-7b", Wrong::MakesUpItsNonce, "the random source"),
        ("D23", Wrong::KeepsItsNonce, "the nonce was used before"),
        ("JNL-14", Wrong::SendsTheBareKey, "that is no keyed value"),
        (
            "JNL-14",
            Wrong::SendsTheKeyOfTheJournal,
            "the key that the other system got",
        ),
    ];
    let failures: Vec<_> = wants
        .into_iter()
        .map(|(id, wrong, why)| (id, wrong, why, run(id, wrong)))
        .filter(|(_, _, why, outcome)| {
            !matches!(outcome, Outcome::Failed(there) if there.contains(why))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_runtime_that_cannot_do_a_step_leaves_the_case_pending() {
    assert_eq!(
        run("LOCK-43", Wrong::Nothing),
        Outcome::Failed("step 1: not refused as adapter_tools".to_owned())
    );
    assert_eq!(run("IR-116", Wrong::Nothing), Outcome::Pending);
    assert_eq!(run_with("D25", Wrong::Nothing, None), Outcome::Pending);
}

#[test]
fn what_others_cannot_do_yet_leaves_the_case_pending() {
    for id in ["D15b", "D14a", "JNL-23"] {
        assert_eq!(run(id, Wrong::CannotResume), Outcome::Pending, "{id}");
    }
}

#[test]
fn an_export_during_the_run_is_verified_too() {
    let outcome = run_with("JNL-67", Wrong::Nothing, Some(breaks_before_the_end));
    assert!(
        matches!(&outcome, Outcome::Failed(why) if why.contains("meanwhile: the report has another result")),
        "{outcome:?}"
    );
}
