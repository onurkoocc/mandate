use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mandate_lang::ir::Class;
use mandate_lang::lock::{Assurance, Package};
use mandate_ledger::{Export, Grant, Ledger, State, Tx};
use mandate_runtime::Json;

use crate::decide::{self, By, Candidate};
use crate::drive::{Asks, Drive, Kit};
use crate::journal::Journal;
use crate::start::Order;
use crate::{Outside, json, keys};

/// How this computer runs programs.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The language of the cards.
    pub locale: String,
    /// The key records of `spec/v1/decision.md` that are trusted here.
    pub keys: Vec<Json>,
    /// The origin of the page on which people sign, port included.
    pub origin: Option<String>,
    /// How long a question may wait, in milliseconds.
    pub answer_within: Option<i64>,
    /// The highest class a role may see; confidential when it is not named.
    pub sees: BTreeMap<String, Class>,
    /// The protection that this computer asks for (LOCK-14).
    pub assurance: Option<Assurance>,
    /// How many days the payloads of a run are kept.
    pub retention_days: Option<i64>,
    /// The decisions that let no run write any more, though they were signed
    /// rightly. A run that stands on one neither starts nor is taken up again,
    /// refused as `sign_again` when it had started. For the data that a `test` or
    /// a `dry_run` gives to a model they still count.
    pub uncounted: BTreeSet<String>,
    /// The name of this worker, new for each process.
    pub worker: String,
}

/// What came of a run that was due.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing was done for it.
    NotTaken(Error),
    /// It was taken up, and an error came on the way.
    Broken(Error),
    /// It has ended or rests.
    Done(Report),
}

/// What a tick did besides the runs that it hands over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ticked {
    /// Everything was halted, and then no run was looked at.
    pub is_halted: bool,
    /// The runs of which stored values were erased, because their time is over.
    pub erased: BTreeSet<String>,
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// It is refused, by this name.
    Refused(String),
    /// The process was ordered to stop, by the host at a commit or by
    /// something outside during a call.
    Stopped,
    /// A replay came to another event than the one with this number.
    Diverged(i64),
    /// The ledger could not do it.
    Ledger(mandate_ledger::Error),
}

impl Error {
    /// The name of the error.
    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Error::Refused(reason) => reason,
            Error::Stopped => "stopped",
            Error::Diverged(_) => "replay_diverged",
            Error::Ledger(error) => error.reason(),
        }
    }
}

impl From<mandate_ledger::Error> for Error {
    fn from(error: mandate_ledger::Error) -> Error {
        match error {
            mandate_ledger::Error::Refused(reason) => Error::Refused(reason),
            mandate_ledger::Error::Stopped => Error::Stopped,
            other => Error::Ledger(other),
        }
    }
}

/// A run and its state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The id.
    pub run: String,
    /// The name of the state.
    pub state: String,
    /// Whether a replay made every event again. It is `false` when a value
    /// that it needed is erased: then only the rules, the hashes and the
    /// signatures of the rest are checked.
    pub complete: bool,
}

/// What is about to be signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// The record of `spec/v1/decision.md`.
    pub record: Json,
    /// The full text of the card.
    pub card: String,
}

/// What a person decides.
#[derive(Clone, Copy, Debug)]
pub enum Form<'a> {
    /// That a package may run with a binding.
    Package {
        /// The package.
        package: &'a Package,
        /// The binding, a document of `spec/v1/lock.md`.
        binding: &'a Json,
        /// `supervised` or `live`.
        mode: &'a str,
    },
    /// An open question of a run.
    Question {
        /// The run.
        run: &'a str,
        /// Which open question, from 1, in the order they were opened.
        nth: usize,
        /// What is said.
        deed: Deed<'a>,
    },
    /// That the payloads of one purpose of a run are erased.
    Erasure {
        /// The run.
        run: &'a str,
        /// The purpose.
        purpose: &'a str,
    },
}

/// What a person says to a question.
#[derive(Clone, Copy, Debug)]
pub enum Deed<'a> {
    /// Yes.
    Approve,
    /// No.
    Decline,
    /// An answer, a canonical value.
    Answer(&'a Json),
    /// The complete new limits.
    RaiseLimits(&'a Json),
    /// `applied`, `not_applied` or `unknown`.
    Reconcile(&'a str),
}

/// Changes a stored payload, by its commitment, before a replay reads it.
pub type Alter<'a> = &'a dyn Fn(&str, &Json) -> Json;

/// One worker over one ledger.
pub struct Engine<'a> {
    ledger: Ledger<'a>,
    outside: Outside<'a>,
    settings: Settings,
}

/// How long a worker may be silent before its run is taken from it.
const STALE: i64 = 10 * 60 * 1000;
/// How long after the time of a call its answer may be on its way.
const LATE: i64 = 60 * 1000;

/// How long the worker of a run may be silent: longer while a write is under
/// way that may take longer.
fn silence(tx: &mut Tx<'_>, run: &str, outside: &Outside<'_>) -> Result<i64, Error> {
    let actions = tx.run(run)?.actions().values();
    let open = actions.filter(|action| !action.open.is_empty());
    let times = open.filter_map(|action| {
        let (adapter, operation) = json::text(&action.data, "effect").rsplit_once('.')?;
        let manifest = outside.adapters.manifest(adapter)?;
        let operation = json::get(json::get(&manifest, "operations"), operation);
        Some(json::int(operation, "time_ms").saturating_add(LATE))
    });
    Ok(times.fold(STALE, i64::max))
}

pub(crate) fn stored(error: Error) -> mandate_ledger::Error {
    match error {
        Error::Ledger(error) => error,
        Error::Stopped => mandate_ledger::Error::Stopped,
        other => mandate_ledger::Error::Refused(other.reason().to_owned()),
    }
}

impl<'a> Engine<'a> {
    /// Takes a ledger and checks all of it. Its host is that of `outside`.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn open(
        mut ledger: Ledger<'a>,
        outside: Outside<'a>,
        settings: Settings,
    ) -> Result<Engine<'a>, Error> {
        ledger.check()?;
        Ok(Engine {
            ledger,
            outside,
            settings,
        })
    }

    fn read<T>(&mut self, look: impl FnOnce(&mut Tx<'_>) -> Result<T, Error>) -> Result<T, Error> {
        Ok(self.ledger.read(|tx| look(tx).map_err(stored))?)
    }

    fn write<T>(
        &mut self,
        change: impl FnOnce(&mut Tx<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        Ok(self.ledger.write(|tx| change(tx).map_err(stored))?)
    }

    fn state(&mut self, run: &str) -> Result<State, Error> {
        self.read(|tx| Ok(tx.run(run)?.state()))
    }

    fn report(&mut self, run: &str) -> Result<Report, Error> {
        let state = self.state(run)?;
        Ok(Report {
            run: run.to_owned(),
            state: state.name().to_owned(),
            complete: true,
        })
    }

    /// Reads what a run needs and holds its libraries and adapters to their
    /// pins.
    fn kit(&mut self, run: &str) -> Result<Kit, Error> {
        let outside = self.outside;
        self.goes_on(run)?;
        let (kit, pins) = self.read(|tx| {
            let package = json::text(tx.run(run)?.accepted(), "package").to_owned();
            let (package, _) = tx.package(&package)?;
            crate::start::libraries(json::get(&package, "libraries"))?;
            let kit = Kit::of(tx, run, &outside)?;
            Ok((kit, json::get(&package, "adapters").clone()))
        })?;
        for (name, pin) in json::members(&pins) {
            let pin = json::text(pin, "manifest");
            crate::drive::installed(&outside, name, pin).map_err(Error::Refused)?;
            let ready = outside.adapters.ready(name, pin);
            ready.map_err(Error::Refused)?;
        }
        Ok(kit)
    }

    /// Whether a run may be taken up now. The answer to a question is refused
    /// for the same reasons, so a person need not read it before. A run with a
    /// question whose time is over may be: it only fails.
    ///
    /// # Errors
    ///
    /// `sign_again`, or what [`Model::takes_up`](crate::Model::takes_up) names.
    pub fn goes_on(&mut self, run: &str) -> Result<(), Error> {
        let settings = self.settings.clone();
        let model = self.outside.model;
        self.read(|tx| crate::start::goes_on(tx, run, &settings, model))
    }

    /// Takes the lease of a run and drives it until it ends or rests.
    fn drive(&mut self, run: &str, asks: Asks, kit: Kit) -> Result<Report, Error> {
        let fence = self.take(run)?;
        self.go_on(run, asks, kit, fence)
    }

    fn take(&mut self, run: &str) -> Result<i64, Error> {
        let outside = self.outside;
        let worker = self.settings.worker.clone();
        self.write(|tx| {
            let state = tx.run(run)?.state();
            if state.is_end() {
                return crate::start::refuse("run_ended");
            }
            let lease = tx.lease(run)?;
            let holder = lease.as_ref().and_then(|lease| lease.holder.as_deref());
            let other = holder.filter(|holder| *holder != worker);
            let stale = match other {
                Some(other) if outside.places.is_gone(other) => 0,
                _ => silence(tx, run, &outside)?,
            };
            let reason = match (&lease, other) {
                (None, _) => "start",
                (_, Some(_)) if stale == 0 => "worker_gone",
                (_, Some(_)) => "takeover",
                _ => "resume",
            };
            Ok(tx.acquire(run, &worker, reason, stale)?)
        })
    }

    fn go_on(&mut self, run: &str, asks: Asks, kit: Kit, fence: i64) -> Result<Report, Error> {
        let outside = self.outside;
        let journal = Journal::live(&mut self.ledger, run, fence)?;
        let mut drive = Drive {
            outside: &outside,
            settings: &self.settings,
            journal,
            kit: Rc::new(kit),
            asks,
        };
        drive.go()?;
        self.report(run)
    }

    fn by<'b>(ledger: &'b str, member: &'b str, nonce: [u8; 32], settings: &'b Settings) -> By<'b> {
        By {
            ledger,
            member,
            nonce,
            settings,
        }
    }

    /// Makes the record and the card that a person signs. For a question the
    /// card is recorded as shown.
    ///
    /// # Errors
    ///
    /// The reason why nothing can be signed.
    pub fn prepare(&mut self, member: &str, form: &Form<'_>) -> Result<Prepared, Error> {
        let nonce = self.outside.host.random();
        let nonce = nonce.ok_or(Error::Ledger(mandate_ledger::Error::Host("no_random")))?;
        let ledger = self.ledger.id().to_owned();
        let settings = self.settings.clone();
        let by = Self::by(&ledger, member, nonce, &settings);
        match *form {
            Form::Package {
                package,
                binding,
                mode,
            } => {
                if !matches!(mode, "supervised" | "live") {
                    return crate::start::refuse("unknown_mode");
                }
                let (document, program) = crate::start::documents(package);
                crate::start::libraries(json::get(&document, "libraries"))?;
                let adapters = crate::start::adapters(package, &self.outside)?;
                crate::start::bound(package, binding, &adapters)?;
                let owner = crate::start::workflow(package).map(|(_, flow)| &flow.owner.name);
                let one = Candidate {
                    package: package.package_digest.as_str(),
                    document,
                    program,
                    binding,
                    manifests: adapters.into_values().map(|one| one.manifest).collect(),
                    owner: owner.map_or("", String::as_str),
                    mode,
                };
                self.write(|tx| decide::prepare_package(tx, &by, &one))
            }
            Form::Question { run, nth, deed } => {
                self.goes_on(run)?;
                self.write(|tx| decide::prepare_question(tx, &by, run, nth, &deed))
            }
            Form::Erasure { run, purpose } => {
                self.write(|tx| decide::prepare_erasure(tx, &by, run, purpose))
            }
        }
    }

    /// Takes a signed decision, with the value of an answer, and drives the
    /// run on. `None` when it is about no run.
    ///
    /// # Errors
    ///
    /// The reason of `spec/v1/decision.md`, and then nothing is decided. When
    /// the drive that follows cannot go on, its error comes back and the
    /// decision stays.
    pub fn decide(
        &mut self,
        envelope: &Json,
        payload: Option<&Json>,
    ) -> Result<Option<Report>, Error> {
        let record = json::get(envelope, "record");
        let id = keys::id_of(record);
        let run = json::text(record, "run");
        let known = self.read(|tx| Ok(tx.envelope(&id).is_ok()))?;
        if known {
            return if run.is_empty() {
                Ok(None)
            } else {
                self.report(run).map(Some)
            };
        }
        let ledger = self.ledger.id().to_owned();
        let settings = self.settings.clone();
        match json::text(record, "kind") {
            "approve_package" => {
                self.write(|tx| decide::approve_package(tx, &ledger, envelope, &settings))?;
                return Ok(None);
            }
            "erase" => {
                self.write(|tx| decide::erase(tx, &ledger, envelope, &settings))?;
                return Ok(None);
            }
            _ => {}
        }
        if self.state(run)?.is_end() {
            return crate::start::refuse("run_ended");
        }
        self.goes_on(run)?;
        let decided = self.write(|tx| decide::answer(tx, envelope, payload, &settings));
        match decided {
            Ok(()) => {}
            Err(Error::Refused(reason)) => {
                self.write(|tx| decide::refused(tx, record, &reason))?;
                return Err(Error::Refused(reason));
            }
            Err(error) => return Err(error),
        }
        if self.is_open(run)? {
            return self.report(run).map(Some);
        }
        let kit = self.kit(run)?;
        self.drive(run, Asks::WhileRunning, kit).map(Some)
    }

    /// Whether a run waits for an answer whose time is not over.
    fn is_open(&mut self, run: &str) -> Result<bool, Error> {
        self.read(|tx| {
            let at = tx.at().to_owned();
            let run = tx.run(run)?;
            let mut waits = run.waits().values().filter(|wait| wait.open);
            let is_over = |end: &Json| !keys::until(end, &at);
            Ok(run.state() == State::Waiting
                && waits.clone().next().is_some()
                && !waits.any(|wait| is_over(json::get(&wait.data, "deadline"))))
        })
    }

    /// Starts a run and drives it until it ends or rests. `tariffs` has one for
    /// each model of the binding, and others are left out.
    ///
    /// # Errors
    ///
    /// The reason why it does not start; nothing is stored then.
    pub fn start(
        &mut self,
        package: &Package,
        binding: &Json,
        tariffs: &[Json],
        mode: &str,
        input: &Json,
    ) -> Result<Report, Error> {
        let order = Order {
            package,
            binding,
            tariffs,
            mode,
            input,
        };
        let ready = crate::start::ready(&order, &self.outside, &self.settings)?;
        let settings = self.settings.clone();
        self.read(|tx| crate::start::allowed(tx, &ready, &settings))?;
        crate::start::opens(&ready, &self.outside)?;
        for (name, digest) in &ready.adapters {
            let started = self.outside.adapters.ready(name, digest);
            started.map_err(Error::Refused)?;
        }
        let run = self.write(|tx| crate::start::accept(tx, &ready, binding, &settings))?;
        let outside = self.outside;
        let kit = self.read(|tx| Kit::of(tx, &run, &outside))?;
        self.drive(&run, Asks::WhileRunning, kit)
    }

    /// Drives a run on.
    ///
    /// # Errors
    ///
    /// `unknown_run`, `run_ended`, `run_is_driven`, `stale_lease` or those of
    /// [`goes_on`](Engine::goes_on).
    pub fn resume(&mut self, run: &str) -> Result<Report, Error> {
        if self.state(run)?.is_end() {
            return crate::start::refuse("run_ended");
        }
        self.goes_on(run)?;
        if self.is_open(run)? {
            return self.report(run);
        }
        let kit = self.kit(run)?;
        self.drive(run, Asks::WhileRunning, kit)
    }

    /// Asks the adapters about the open actions of a run and drives it on.
    ///
    /// # Errors
    ///
    /// `not_reconcilable` when there is nothing to ask about, or those of
    /// [`goes_on`](Engine::goes_on).
    pub fn reconcile(&mut self, run: &str) -> Result<Report, Error> {
        let can = self.read(|tx| {
            let mut actions = tx.run(run)?.actions().values();
            Ok(actions.any(|action| {
                !action.open.is_empty() && json::text(&action.data, "retry") == "reconcilable"
            }))
        })?;
        if !can {
            return crate::start::refuse("not_reconcilable");
        }
        let kit = self.kit(run)?;
        self.drive(run, Asks::Always, kit)
    }

    /// Cancels a run. A run that another worker drives is stopped by that
    /// worker before its next send.
    ///
    /// # Errors
    ///
    /// `unknown_run` or `run_ended`.
    pub fn cancel(&mut self, run: &str) -> Result<Report, Error> {
        let outside = self.outside;
        let worker = self.settings.worker.clone();
        let is_driven = self.write(|tx| {
            let known = tx.run(run)?;
            if known.state().is_end() {
                return crate::start::refuse("run_ended");
            }
            if !known.is_stopping() {
                let data = json::object([("by", json::word("person"))]);
                tx.append(run, "cancel_requested", data)?;
            }
            let now = tx.now();
            let stale = silence(tx, run, &outside)?;
            let lease = tx.lease(run)?;
            Ok(lease.is_some_and(|lease| {
                let silent = now.saturating_sub(lease.beat);
                let other = lease.holder.filter(|holder| *holder != worker);
                other.is_some_and(|holder| silent < stale && !outside.places.is_gone(&holder))
            }))
        })?;
        if is_driven {
            return self.report(run);
        }
        let kit = self.read(|tx| Kit::of(tx, run, &outside))?;
        self.drive(run, Asks::Never, kit)
    }

    /// Does what is due: runs that nobody drives, deadlines and retention.
    ///
    /// # Errors
    ///
    /// The first error of a run. The others are still seen to, unless the
    /// process has to stop.
    pub fn tick(&mut self) -> Result<(), Error> {
        let mut first = Ok(());
        self.tick_each(&mut |_, due| match due {
            Due::NotTaken(error) | Due::Broken(error) if first.is_ok() => first = Err(error),
            _ => {}
        })?;
        first
    }

    /// The same, and hands over what came of each run that was due, as soon as
    /// it is known. A run of another worker, or one that has ended, is left out.
    ///
    /// # Errors
    ///
    /// Those that are of no run, and [`Error::Stopped`].
    pub fn tick_each(&mut self, each: &mut dyn FnMut(&str, Due)) -> Result<Ticked, Error> {
        let outside = self.outside;
        let worker = self.settings.worker.clone();
        let (due, is_halted) = self.read(|tx| {
            let mut due = Vec::new();
            if tx.is_halted()? {
                return Ok((due, true));
            }
            for info in tx.runs(None)? {
                let (now, at) = (tx.now(), tx.at().to_owned());
                let stale = silence(tx, &info.run, &outside)?;
                let is_driven = info.lease.as_ref().is_some_and(|lease| {
                    let other = lease.holder.as_ref().filter(|holder| **holder != worker);
                    other.is_some_and(|holder| {
                        now.saturating_sub(lease.beat) < stale && !outside.places.is_gone(holder)
                    })
                });
                let run = tx.run(&info.run)?;
                let mut waits = run.waits().values().filter(|wait| wait.open);
                let rests = match run.state() {
                    State::Accepted | State::Running => false,
                    State::Waiting => {
                        let is_over = |end: &Json| !keys::until(end, &at);
                        waits.clone().next().is_some()
                            && !waits.any(|wait| is_over(json::get(&wait.data, "deadline")))
                    }
                    State::AttentionRequired => {
                        let log = decide::log_of(tx, &info.run)?;
                        log.attention != "open_actions" || !log.open_actions().is_empty()
                    }
                    _ => true,
                };
                if !is_driven && !rests {
                    due.push(info.run);
                }
            }
            Ok((due, false))
        })?;
        for run in due {
            let taken = self.kit(&run).and_then(|kit| Ok((kit, self.take(&run)?)));
            let due = match taken {
                Err(error) => Due::NotTaken(error),
                Ok((kit, fence)) => self
                    .go_on(&run, Asks::WhileRunning, kit, fence)
                    .map_or_else(Due::Broken, Due::Done),
            };
            match due {
                Due::NotTaken(Error::Stopped) => return Err(Error::Stopped),
                Due::Broken(Error::Stopped) => {
                    each(&run, due);
                    return Err(Error::Stopped);
                }
                Due::NotTaken(Error::Refused(reason)) | Due::Broken(Error::Refused(reason))
                    if matches!(
                        reason.as_str(),
                        "run_is_driven" | "stale_lease" | "run_ended"
                    ) => {}
                due => each(&run, due),
            }
        }
        let erased = self.write(erase_what_is_due)?;
        Ok(Ticked { is_halted, erased })
    }

    /// Stops everything, in every process over this ledger.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn halt(&mut self) -> Result<(), Error> {
        self.write(|tx| Ok(tx.halt(true)?))
    }

    /// Ends the halt.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn lift(&mut self) -> Result<(), Error> {
        self.write(|tx| Ok(tx.halt(false)?))
    }

    /// Exports a run.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn export(&mut self, run: &str) -> Result<Vec<u8>, Error> {
        Ok(self.ledger.export(run, &Export::default())?)
    }

    /// The trust document of `spec/v1/journal.md` for the exports of this
    /// ledger. It has to reach a reader by another way than an export.
    #[must_use]
    pub fn trust(&self) -> Json {
        let key = json::object([
            ("key", json::word(self.ledger.key())),
            ("public_key", Json::Text(self.ledger.public_key())),
        ]);
        let holds =
            |key: &&Json| matches!(json::get(key, "roles"), Json::List(roles) if !roles.is_empty());
        let member_keys = self.settings.keys.iter().filter(holds).cloned();
        json::object([
            ("format", json::word("mandate/trust/1.0")),
            ("ledger", json::word(self.ledger.id())),
            ("ledger_keys", Json::List(vec![key])),
            ("member_keys", Json::List(member_keys.collect())),
        ])
    }

    /// Computes a run again from its journal, with no call and no write, and
    /// compares the hash of each event. `alter` may change a stored payload,
    /// by its commitment, before it is read.
    ///
    /// # Errors
    ///
    /// [`Error::Diverged`] with the number of the first event that differs, or
    /// `library_mismatch`.
    pub fn replay(&mut self, run: &str, alter: Option<Alter<'_>>) -> Result<Report, Error> {
        let outside = self.outside;
        let kit = self.read(|tx| {
            let package = json::text(tx.run(run)?.accepted(), "package").to_owned();
            let (package, _) = tx.package(&package)?;
            crate::start::libraries(json::get(&package, "libraries"))?;
            Kit::of(tx, run, &outside)
        })?;
        let mut drive = Drive {
            outside: &outside,
            settings: &self.settings,
            journal: Journal::replay(&mut self.ledger, run, alter)?,
            kit: Rc::new(kit),
            asks: Asks::Never,
        };
        drive.go()?;
        Ok(Report {
            run: run.to_owned(),
            state: drive.journal.log.state().name().to_owned(),
            complete: drive.journal.complete,
        })
    }

    /// Looks at one snapshot of the ledger, for a page or a list.
    ///
    /// # Errors
    ///
    /// That of the closure, or those of the ledger.
    pub fn look<T>(
        &mut self,
        look: impl FnOnce(&mut Tx<'_>) -> Result<T, mandate_ledger::Error>,
    ) -> Result<T, Error> {
        Ok(self.ledger.read(look)?)
    }

    /// The runs of the ledger, the oldest first.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn runs(&mut self) -> Result<Vec<Report>, Error> {
        let runs = self.read(|tx| Ok(tx.runs(None)?))?;
        let report = |info: mandate_ledger::RunInfo| Report {
            run: info.run,
            state: info.state,
            complete: true,
        };
        Ok(runs.into_iter().map(report).collect())
    }
}

/// Erases the payloads whose retention time is over in every run that cites
/// them.
fn erase_what_is_due(tx: &mut Tx<'_>) -> Result<BTreeSet<String>, Error> {
    let now = tx.now();
    let mut erased = BTreeSet::new();
    let mut due = BTreeSet::new();
    for info in tx.runs(None)? {
        let run = tx.run(&info.run)?;
        if !run.state().is_end() || json::int(run.accepted(), "retention_days") == 0 {
            continue;
        }
        let accepted = run.accepted().clone();
        let log = decide::log_of(tx, &info.run)?;
        if crate::start::is_due(&accepted, log.ended, now) {
            due.insert((info.run, log.cited.into_keys().collect::<Vec<_>>()));
        }
    }
    let runs: BTreeSet<String> = due.iter().map(|(run, _)| run.clone()).collect();
    for (_, commits) in due {
        for commit in commits {
            if tx.payload(&commit)?.is_none() {
                continue;
            }
            let citing = tx.cited_by(&commit)?;
            if !citing.iter().all(|run| runs.contains(run)) {
                continue;
            }
            let grants: Vec<Grant<'_>> = citing
                .iter()
                .map(|run| Grant {
                    run,
                    decision: None,
                    card: None,
                    origin: None,
                })
                .collect();
            tx.erase(&[&commit], &grants)?;
            erased.extend(citing);
        }
    }
    Ok(erased)
}

#[cfg(test)]
mod tests;
