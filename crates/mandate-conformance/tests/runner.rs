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
    Act, Answer, Called, Case, Form, Moment, Outcome, Reply, Runtime, World, run_case,
};
use mandate_ir::{Map, Value, canonicalize};

const WRITE: &str = "adapters.csv.write_new_csv";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wrong {
    Nothing,
    SendsAgain,
    ForgetsTheAuthorization,
    CallsLostNotDone,
    SaysAnotherResult,
    IgnoresDeath,
    CallsInReplay,
}

#[derive(Default)]
struct Run {
    name: String,
    worker: u32,
    no: String,
    events: Vec<(String, Value)>,
}

struct Fake {
    wrong: Wrong,
    runs: RefCell<Vec<Run>>,
    halted: RefCell<bool>,
}

fn object(members: &[(&str, Value)]) -> Value {
    Value::from(members.iter().cloned().collect::<Map>())
}

fn done(state: &str) -> Reply {
    Reply::Done(Answer {
        state: Some(state.to_owned()),
        ..Answer::default()
    })
}

struct Dead;

impl Fake {
    fn store(&self, at: usize, world: &World<'_>, kind: &str, data: Value) -> Result<(), Dead> {
        let lives = |moment| world.commit(moment, &[kind]) || self.wrong == Wrong::IgnoresDeath;
        if !lives(Moment::BeforeCommit) {
            return Err(Dead);
        }
        let skip = self.wrong == Wrong::ForgetsTheAuthorization && kind == "action_authorized";
        if !skip {
            self.runs.borrow_mut()[at]
                .events
                .push((kind.to_owned(), data));
        }
        if lives(Moment::AfterCommit) {
            Ok(())
        } else {
            Err(Dead)
        }
    }

    fn has(&self, at: usize, kind: &str) -> usize {
        let runs = self.runs.borrow();
        runs[at]
            .events
            .iter()
            .filter(|(name, _)| name == kind)
            .count()
    }

    fn state(&self, at: usize) -> String {
        let runs = self.runs.borrow();
        let mut events = runs[at].events.iter().rev();
        let last = events.find_map(|(kind, _)| kind.strip_prefix("run_"));
        last.unwrap_or("none").to_owned()
    }

    fn drive(&self, at: usize, world: &World<'_>) -> Result<String, Dead> {
        let command = ("command", Value::from("/made/up"));
        let with =
            |more: &[(&str, Value)]| object(&[std::slice::from_ref(&command), more].concat());
        let one = |kind: &str, data: Value| {
            if self.has(at, kind) == 0 {
                self.store(at, world, kind, data)
            } else {
                Ok(())
            }
        };
        let nothing = || object(&[]);
        one("package_approved", nothing())?;
        one("run_running", nothing())?;
        let retry = ("retry", Value::from("non_retryable"));
        one("action_prepared", with(&[retry]))?;
        if self.wrong != Wrong::ForgetsTheAuthorization {
            one("action_authorized", with(&[("by", Value::from("policy"))]))?;
        }
        let visit = |n: usize| {
            (
                "visit",
                Value::from(mandate_ir::Int::from_usize_saturating(n)),
            )
        };
        let sent = self.has(at, "action_committed");
        let open = sent > self.has(at, "action_not_sent");
        if open && self.wrong != Wrong::SendsAgain {
            if *self.halted.borrow() {
                one("cancel_requested", object(&[("by", Value::from("halt"))]))?;
            }
            return self.unknown(at, world, sent);
        }
        for n in sent + 1.. {
            self.store(at, world, "action_committed", with(&[visit(n)]))?;
            let name = {
                let runs = self.runs.borrow();
                format!("{}.csv", runs[at].no)
            };
            let params = object(&[("name", Value::from(name)), ("rows", Value::Null)]);
            match world.call(WRITE, &params) {
                Called::Done(_) => {
                    self.store(at, world, "action_confirmed", with(&[visit(n)]))?;
                    break;
                }
                Called::NotSent => {
                    self.store(at, world, "action_not_sent", with(&[visit(n)]))?;
                }
                Called::Refused(fault) => {
                    let fault = ("fault", Value::from(fault));
                    self.store(
                        at,
                        world,
                        "action_rejected",
                        with(&[visit(n), fault.clone()]),
                    )?;
                    self.store(at, world, "run_failed", object(&[fault]))?;
                    return Ok(self.state(at));
                }
                Called::Die if self.wrong != Wrong::IgnoresDeath => return Err(Dead),
                _ if self.wrong == Wrong::CallsLostNotDone => {
                    let fault = ("fault", Value::from("lost"));
                    self.store(at, world, "run_failed", object(&[fault]))?;
                    return Ok(self.state(at));
                }
                _ => return self.unknown(at, world, n),
            }
        }
        let result = Value::Bool(self.wrong != Wrong::SaysAnotherResult);
        self.store(at, world, "run_succeeded", object(&[("result", result)]))?;
        Ok(self.state(at))
    }

    fn unknown(&self, at: usize, world: &World<'_>, visit: usize) -> Result<String, Dead> {
        let command = Value::from("/made/up");
        let visit = Value::from(mandate_ir::Int::from_usize_saturating(visit));
        let data = object(&[("command", command.clone()), ("visit", visit)]);
        for (kind, data) in [
            ("action_unknown", data),
            (
                "wait_opened",
                object(&[
                    ("command", Value::from("/made/up/reconcile")),
                    ("kind", Value::from("reconcile")),
                    ("role", Value::from("owner")),
                    ("action", command),
                ]),
            ),
            (
                "run_attention_required",
                object(&[("reason", Value::from("open_actions"))]),
            ),
        ] {
            if self.has(at, kind) == 0 {
                self.store(at, world, kind, data)?;
            }
        }
        Ok(self.state(at))
    }

    fn position(&self, run: &str) -> Option<usize> {
        self.runs.borrow().iter().position(|one| one.name == run)
    }

    fn driven(&self, at: usize, worker: u32, world: &World<'_>) -> Reply {
        self.runs.borrow_mut()[at].worker = worker;
        match self.drive(at, world) {
            Ok(state) => {
                self.runs.borrow_mut()[at].worker = 0;
                done(&state)
            }
            Err(Dead) => {
                self.runs.borrow_mut()[at].worker = 0;
                Reply::Died
            }
        }
    }
}

impl Runtime for Fake {
    fn act(&self, worker: u32, act: &Act<'_>, world: &World<'_>) -> Reply {
        match *act {
            Act::Prepare {
                form: Form::Package { .. },
                ..
            } => Reply::Done(Answer {
                value: Some(object(&[("format", Value::from("mandate/decision/1.0"))])),
                ..Answer::default()
            }),
            Act::Decide { envelope, .. } => {
                assert!(envelope.get("signature").is_some());
                Reply::Done(Answer::default())
            }
            Act::Start { run, input, .. } => {
                self.runs.borrow_mut().push(Run {
                    name: run.to_owned(),
                    no: input
                        .get("no")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    ..Run::default()
                });
                let at = self.runs.borrow().len() - 1;
                if self.store(at, world, "run_accepted", object(&[])).is_err() {
                    if self.has(at, "run_accepted") == 0 {
                        self.runs.borrow_mut().pop();
                    }
                    return Reply::Died;
                }
                self.driven(at, worker, world)
            }
            Act::Resume(run) => match self.position(run) {
                None => Reply::Refused("unknown_run".to_owned()),
                Some(at) if self.runs.borrow()[at].worker != 0 => {
                    Reply::Refused("run_is_driven".to_owned())
                }
                Some(at) if self.state(at) == "succeeded" => Reply::Refused("run_ended".to_owned()),
                Some(at) => self.driven(at, worker, world),
            },
            Act::Halt => {
                *self.halted.borrow_mut() = true;
                Reply::Done(Answer::default())
            }
            Act::Replay { run, .. } => {
                if self.wrong == Wrong::CallsInReplay {
                    let _ = world.call(WRITE, &object(&[("name", Value::from("again"))]));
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

fn run(id: &str, wrong: Wrong) -> Outcome {
    let case = Case::read(id).expect("a case");
    let make = || -> Box<dyn Runtime> {
        Box::new(Fake {
            wrong,
            runs: RefCell::default(),
            halted: RefCell::default(),
        })
    };
    run_case(&case, &make, Some(says_verified))
}

#[test]
fn a_right_runtime_passes() {
    let failures: Vec<_> = ["D14", "D15b", "D25", "D25b", "D25c", "JNL-35", "JNL-7b"]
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
    let case = Case::read("D25").expect("a case");
    let make = || -> Box<dyn Runtime> {
        Box::new(Fake {
            wrong: Wrong::Nothing,
            runs: RefCell::default(),
            halted: RefCell::default(),
        })
    };
    assert_eq!(run_case(&case, &make, None), Outcome::Pending);
}
