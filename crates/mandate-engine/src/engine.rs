use std::collections::BTreeMap;
use std::path::Path;

use mandate_lang::ir::Class;
use mandate_lang::lock::{Assurance, Package};
use mandate_ledger::Export;
use mandate_runtime::Json;

use crate::Outside;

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
    /// The name of this worker, new for each process.
    pub worker: String,
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// It is refused, by this name.
    Refused(String),
    /// The process was ordered to stop, by the host at a commit or by
    /// something outside during a call.
    Stopped,
    /// The ledger could not do it.
    Ledger(mandate_ledger::Error),
}

/// A run and its state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The id.
    pub run: String,
    /// The name of the state.
    pub state: String,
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
    outside: Outside<'a>,
    settings: Settings,
}

fn not_yet<T>() -> Result<T, Error> {
    Err(Error::Refused("not_implemented".to_owned()))
}

impl<'a> Engine<'a> {
    /// Opens the ledger at a path, or makes it, and checks all of it.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn open(
        path: &Path,
        outside: Outside<'a>,
        settings: Settings,
    ) -> Result<Engine<'a>, Error> {
        let _ = path;
        Ok(Engine { outside, settings })
    }

    /// Makes the record and the card that a person signs. For a question the
    /// card is recorded as shown.
    ///
    /// # Errors
    ///
    /// The reason why nothing can be signed.
    pub fn prepare(&mut self, member: &str, form: &Form<'_>) -> Result<Prepared, Error> {
        let _ = (member, form, &self.settings, self.outside.host.now());
        not_yet()
    }

    /// Takes a signed decision, with the value of an answer, and drives the
    /// run on. `None` when it is about no run.
    ///
    /// # Errors
    ///
    /// The reason of `spec/v1/decision.md`.
    pub fn decide(
        &mut self,
        envelope: &Json,
        payload: Option<&Json>,
    ) -> Result<Option<Report>, Error> {
        let _ = (envelope, payload);
        not_yet()
    }

    /// Starts a run and drives it until it ends or rests.
    ///
    /// # Errors
    ///
    /// The reason why it does not start; nothing is stored then.
    pub fn start(
        &mut self,
        package: &Package,
        binding: &Json,
        tariff: Option<&Json>,
        mode: &str,
        input: &Json,
    ) -> Result<Report, Error> {
        let _ = (package, binding, tariff, mode, input);
        not_yet()
    }

    /// Drives a run on.
    ///
    /// # Errors
    ///
    /// `unknown_run`, `run_ended`, `run_is_driven` or `stale_lease`.
    pub fn resume(&mut self, run: &str) -> Result<Report, Error> {
        let _ = run;
        not_yet()
    }

    /// Asks the adapters about the open actions of a run and drives it on.
    ///
    /// # Errors
    ///
    /// `not_reconcilable` when there is nothing to ask about.
    pub fn reconcile(&mut self, run: &str) -> Result<Report, Error> {
        let _ = run;
        not_yet()
    }

    /// Cancels a run.
    ///
    /// # Errors
    ///
    /// `unknown_run` or `run_ended`.
    pub fn cancel(&mut self, run: &str) -> Result<Report, Error> {
        let _ = run;
        not_yet()
    }

    /// Does what is due: runs that nobody drives, deadlines and retention.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn tick(&mut self) -> Result<(), Error> {
        not_yet()
    }

    /// Stops everything, in every process over this ledger.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn halt(&mut self) -> Result<(), Error> {
        not_yet()
    }

    /// Ends the halt.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn lift(&mut self) -> Result<(), Error> {
        not_yet()
    }

    /// Exports a run.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn export(&mut self, run: &str) -> Result<Vec<u8>, Error> {
        let _ = (run, Export::default());
        not_yet()
    }

    /// The trust document of `spec/v1/journal.md` for the exports of this
    /// ledger. It has to reach a reader by another way than an export.
    #[must_use]
    pub fn trust(&self) -> Json {
        Json::Null
    }

    /// Computes a run again from its journal, with no call and no write, and
    /// compares the hash of each event. `alter` may change a stored payload,
    /// by its commitment, before it is read.
    ///
    /// # Errors
    ///
    /// `replay_diverged:` and the number of the first event that differs, or
    /// `incomplete_replay` when a payload that is needed is erased.
    pub fn replay(&mut self, run: &str, alter: Option<Alter<'_>>) -> Result<Report, Error> {
        let _ = (run, alter);
        not_yet()
    }

    /// The runs of the ledger, the oldest first.
    ///
    /// # Errors
    ///
    /// Those of the ledger.
    pub fn runs(&mut self) -> Result<Vec<Report>, Error> {
        not_yet()
    }
}
