//! The runtime of the cases: the engine over a ledger file. Every act opens
//! the engine anew, so nothing that a process knows outlives what it stored.

mod outside;
mod setup;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use mandate_card::{page, printed};
use mandate_conformance::{Act, Answer, Form, Reply, Runtime, Source, World};
use mandate_engine::{Deed, Engine, Error, Outside, Report};
use mandate_ledger::Ledger;
use mandate_runtime::Json;
use mandate_testkit::Value;

use outside::Around;
use setup::{Setup, given, mine, program, settings};

static FOLDERS: AtomicU32 = AtomicU32::new(0);

#[derive(Default)]
struct Runs {
    /// The names whose runs are known, with their ids.
    known: Vec<(String, String)>,
    /// The workers that died.
    dead: Vec<u32>,
    /// The names that were started and gave no answer yet, in order.
    begun: Vec<String>,
}

/// One ledger with nothing in it.
pub(crate) struct OnEngine {
    folder: PathBuf,
    runs: RefCell<Runs>,
}

impl OnEngine {
    pub(crate) fn new() -> OnEngine {
        let n = FOLDERS.fetch_add(1, Ordering::Relaxed);
        let name = format!("mandate-conformance-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        OnEngine {
            folder,
            runs: RefCell::default(),
        }
    }
}

impl Drop for OnEngine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn done(state: Option<String>) -> Answer {
    Answer {
        state,
        ..Answer::default()
    }
}

fn text(json: &Json) -> Value {
    given(json)
}

/// The verifier of `crates/verify-journal`, which shares nothing with the
/// engine: both sides meet as text.
pub(crate) fn verifier(export: &[u8], trust: &Value) -> Value {
    let trust = mandate_testkit::canonicalize(trust);
    let trust = verify_journal::read(trust.as_bytes()).unwrap();
    let report = verify_journal::verify(export, &trust).to_string();
    mandate_testkit::parse_json(report.as_bytes()).unwrap()
}

struct Turn<'a> {
    store: &'a OnEngine,
    world: &'a World<'a>,
    setup: &'a Setup,
    engine: Engine<'a>,
}

impl Turn<'_> {
    /// Gives the runs that have no name yet those of the starts that gave no
    /// answer, in order.
    fn name_new_runs(&mut self) -> Result<(), Error> {
        let all = self.engine.runs()?;
        let mut runs = self.store.runs.borrow_mut();
        let mut new = all
            .into_iter()
            .map(|report| report.run)
            .filter(|id| !runs.known.iter().any(|(_, known)| known == id))
            .collect::<Vec<_>>()
            .into_iter();
        for begun in std::mem::take(&mut runs.begun) {
            match new.next() {
                Some(id) => runs.known.push((begun, id)),
                None => runs.begun.push(begun),
            }
        }
        Ok(())
    }

    /// The id of the run that the case calls `name`.
    fn id(&mut self, name: &str) -> Result<String, Error> {
        let unknown = || Error::Refused("unknown_run".to_owned());
        let is_known = |(known, _): &(String, String)| known == name;
        if !self.store.runs.borrow().known.iter().any(is_known) {
            self.name_new_runs()?;
        }
        let runs = self.store.runs.borrow();
        let known = runs.known.iter().find(|(n, _)| n == name);
        known.map(|(_, id)| id.clone()).ok_or_else(unknown)
    }

    fn start(
        &mut self,
        name: &str,
        source: &Source,
        mode: &str,
        input: &Value,
    ) -> Result<Report, Error> {
        let ready = self.setup.ready(self.world, source);
        let ready = ready.map_err(Error::Refused)?;
        // Two runs of one moment have no order, so a run gets its name before
        // the next one starts.
        self.name_new_runs()?;
        self.store.runs.borrow_mut().begun.retain(|n| n != name);
        self.store.runs.borrow_mut().begun.push(name.to_owned());
        let tariffs = ready.tariff.as_slice();
        let input = mine(input);
        let started = self
            .engine
            .start(&ready.package, &ready.binding, tariffs, mode, &input);
        if matches!(started, Err(Error::Refused(_) | Error::Ledger(_))) {
            self.store.runs.borrow_mut().begun.retain(|n| n != name);
        } else if started.is_ok() {
            self.id(name)?;
        }
        started
    }

    fn prepare(&mut self, by: &str, form: &Form<'_>) -> Result<Answer, Error> {
        let mut bytes = Vec::new();
        let prepared = match *form {
            Form::Package { source, mode } => {
                let ready = self.setup.ready(self.world, source);
                let ready = ready.map_err(Error::Refused)?;
                bytes = ready.binding.to_canonical().into_bytes();
                let form = mandate_engine::Form::Package {
                    package: &ready.package,
                    binding: &ready.binding,
                    mode,
                };
                self.engine.prepare(by, &form)?
            }
            Form::Question {
                run,
                nth,
                kind,
                value,
                limits,
                found,
            } => {
                let run = self.id(run)?;
                let (value, limits) = (value.map(mine), limits.map(mine));
                let deed = match kind {
                    "approve" => Deed::Approve,
                    "decline" => Deed::Decline,
                    "answer" => Deed::Answer(value.as_ref().unwrap()),
                    "raise_limits" => Deed::RaiseLimits(limits.as_ref().unwrap()),
                    _ => Deed::Reconcile(found.unwrap()),
                };
                let form = mandate_engine::Form::Question {
                    run: &run,
                    nth,
                    deed,
                };
                self.engine.prepare(by, &form)?
            }
            Form::Erasure { run, what } => {
                let run = self.id(run)?;
                let form = mandate_engine::Form::Erasure {
                    run: &run,
                    purpose: what,
                };
                self.engine.prepare(by, &form)?
            }
        };
        Ok(Answer {
            text: prepared.card,
            value: Some(text(&prepared.record)),
            bytes,
            ..Answer::default()
        })
    }

    fn act(&mut self, act: &Act<'_>) -> Result<Answer, Error> {
        let report = match *act {
            Act::Prepare { by, form } => return self.prepare(by, &form),
            Act::Decide { envelope, payload } => {
                let payload = payload.map(mine);
                let report = self.engine.decide(&mine(envelope), payload.as_ref())?;
                return Ok(done(report.map(|r| r.state)));
            }
            Act::Start {
                run,
                source,
                mode,
                input,
            } => self.start(run, source, mode, input)?,
            Act::Resume(run) => {
                let run = self.id(run)?;
                self.engine.resume(&run)?
            }
            Act::Reconcile(run) => {
                let run = self.id(run)?;
                self.engine.reconcile(&run)?
            }
            Act::Cancel(run) => {
                let run = self.id(run)?;
                self.engine.cancel(&run)?
            }
            Act::Replay { run, changed } => {
                let run = self.id(run)?;
                let other = |_: &str, json: &Json| match json {
                    Json::Bool(value) => Json::Bool(!value),
                    Json::Number(value) => Json::Number(format!("{value}1")),
                    other => other.clone(),
                };
                let alter = changed.then_some(&other as mandate_engine::Alter<'_>);
                let report = self.engine.replay(&run, alter)?;
                let complete = format!(r#"{{"complete":{}}}"#, report.complete);
                return Ok(Answer {
                    value: mandate_testkit::parse_json(complete.as_bytes()).ok(),
                    ..done(Some(report.state))
                });
            }
            Act::Export(run) => {
                let run = self.id(run)?;
                let bytes = self.engine.export(&run)?;
                return Ok(Answer {
                    value: Some(text(&self.engine.trust())),
                    bytes,
                    ..Answer::default()
                });
            }
            Act::Tick => return self.engine.tick().map(|()| Answer::default()),
            Act::Halt => return self.engine.halt().map(|()| Answer::default()),
            Act::Lift => return self.engine.lift().map(|()| Answer::default()),
            Act::Check(_) | Act::Print(_) | Act::Page(_) => return Ok(Answer::default()),
        };
        Ok(done(Some(report.state)))
    }
}

/// What needs no ledger.
fn alone(act: &Act<'_>) -> Option<Result<Answer, String>> {
    let with = |json: &str| {
        let value = mandate_testkit::parse_json(json.as_bytes()).unwrap();
        Ok(Answer {
            value: Some(value),
            ..Answer::default()
        })
    };
    Some(match *act {
        Act::Check(source) => match program(source) {
            Ok(program) => {
                let digest = mandate_lang::program_digest(&program);
                with(&format!(r#"{{"program":"{}"}}"#, digest.as_str()))
            }
            Err(name) => Err(name),
        },
        Act::Print(source) => Ok(Answer {
            text: printed(&source.text).unwrap(),
            ..Answer::default()
        }),
        Act::Page("registration") => with(&format!(
            r#"{{"algorithms":{:?},"user_verification":"{}"}}"#,
            page::ALGORITHMS,
            page::USER_VERIFICATION
        )),
        Act::Page(_) => {
            let (scheme, host) = page::ADDRESS;
            with(&format!(r#"{{"scheme":"{scheme}","host":"{host}"}}"#))
        }
        _ => return None,
    })
}

impl Runtime for OnEngine {
    fn act(&self, worker: u32, act: &Act<'_>, world: &World<'_>) -> Reply {
        if let Some(answer) = alone(act) {
            return answer.map_or_else(Reply::Refused, Reply::Done);
        }
        let setup = Setup::of(world);
        let around = Around {
            world,
            setup: &setup,
            dead: self.runs.borrow().dead.clone(),
        };
        let outside = Outside {
            host: &around,
            adapters: &around,
            model: &around,
            places: &around,
        };
        let path = self.folder.join("ledger.db");
        let ledger = Ledger::create(&path, &around).map_err(Error::from);
        let engine =
            ledger.and_then(|ledger| Engine::open(ledger, outside, settings(world, worker)));
        let answer = engine.and_then(|engine| {
            let mut turn = Turn {
                store: self,
                world,
                setup: &setup,
                engine,
            };
            turn.act(act)
        });
        match answer {
            Ok(answer) => Reply::Done(answer),
            Err(Error::Stopped) => {
                self.runs.borrow_mut().dead.push(worker);
                Reply::Died
            }
            Err(Error::Refused(name)) if name == "not_implemented" => Reply::NotImplemented,
            Err(Error::Refused(name)) => Reply::Refused(name),
            Err(Error::Diverged(_)) => Reply::Refused("replay_diverged".to_owned()),
            Err(Error::Ledger(error)) => Reply::Refused(format!("the ledger: {error:?}")),
        }
    }
}
