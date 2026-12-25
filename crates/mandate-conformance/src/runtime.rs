use mandate_testkit::Value;

use crate::case::Source;
use crate::world::World;

/// A runtime under test, over one store.
///
/// `worker` is the process that acts. Processes share the store and nothing
/// else. When the world orders a process to die, `act` returns
/// [`Reply::Died`], and all that the process had not stored must be gone: its
/// number is never used again.
///
/// During a call, and during the [`World::commit`] that follows a commit, the
/// world may ask the runtime to act through another worker before it returns.
/// So a runtime holds no lock and no transaction there.
pub trait Runtime {
    /// Does one thing and answers.
    fn act(&self, worker: u32, act: &Act<'_>, world: &World<'_>) -> Reply;
}

/// One thing that a runtime is asked to do.
#[derive(Clone, Copy, Debug)]
pub enum Act<'a> {
    /// Check a program. The answer's `value` is `{"program": digest}`.
    Check(&'a Source),
    /// Print a program. The answer's `text` is the program, with a mark on
    /// what a signature does not cover.
    Print(&'a Source),
    /// Make the decision that a person would sign. The answer's `value` is
    /// the record without a signature, and its `text` is the card. For a
    /// package its `bytes` are the binding, whose digest the record holds.
    Prepare {
        /// The person, by the name the case gives.
        by: &'a str,
        /// What is decided.
        form: Form<'a>,
    },
    /// Take a signed decision.
    Decide {
        /// The envelope of `spec/v1/decision.md`.
        envelope: &'a Value,
        /// The value of an answer.
        payload: Option<&'a Value>,
    },
    /// Start a run and drive it until it ends or rests.
    Start {
        /// The name the case gives the run.
        run: &'a str,
        /// Its program.
        source: &'a Source,
        /// `test`, `dry_run`, `supervised` or `live`.
        mode: &'a str,
        /// The parameters of the workflow, by name.
        input: &'a Value,
    },
    /// Drive a run on. An unknown run is refused as `unknown_run`.
    Resume(&'a str),
    /// Ask the adapter about the open actions of a run, and drive it on.
    Reconcile(&'a str),
    /// Cancel a run.
    Cancel(&'a str),
    /// Do what is due: runs that nobody drives, and deadlines.
    Tick,
    /// Stop everything.
    Halt,
    /// End the halt.
    Lift,
    /// Export a run. The answer's `bytes` are the export, and its `value` is
    /// the trust file of `spec/v1/journal.md`.
    Export(&'a str),
    /// Compute a run again from its journal, with no call.
    Replay {
        /// The run.
        run: &'a str,
        /// Whether a stored result is changed first.
        changed: bool,
    },
    /// Describe a page of the local app: `registration` or `address`.
    Page(&'a str),
}

/// What a person decides.
#[derive(Clone, Copy, Debug)]
pub enum Form<'a> {
    /// That a package may run.
    Package {
        /// Its program.
        source: &'a Source,
        /// `supervised` or `live`.
        mode: &'a str,
    },
    /// An open question of a run.
    Question {
        /// The run.
        run: &'a str,
        /// Which open question, from 1, in the order they were opened.
        nth: usize,
        /// The kind of the decision.
        kind: &'a str,
        /// The value of an answer.
        value: Option<&'a Value>,
        /// The new limits.
        limits: Option<&'a Value>,
        /// What a person found out about an action.
        found: Option<&'a str>,
    },
    /// That a kind of value of a run is erased.
    Erasure {
        /// The run.
        run: &'a str,
        /// The purpose of the slots.
        what: &'a str,
    },
}

/// What a runtime answers.
#[derive(Clone, Debug)]
pub enum Reply {
    /// It is done.
    Done(Answer),
    /// It is refused, by this name, and nothing was done.
    Refused(String),
    /// The process died, as the world ordered.
    Died,
    /// The runtime cannot do this yet. The case is pending.
    NotImplemented,
}

/// The parts of an answer. Each act says which it has.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// The state of the run that the act is about.
    pub state: Option<String>,
    /// A text for a person.
    pub text: String,
    /// A document.
    pub value: Option<Value>,
    /// An export.
    pub bytes: Vec<u8>,
}

/// The runtime that does not exist yet.
#[derive(Clone, Copy, Debug)]
pub struct NotImplemented;

impl Runtime for NotImplemented {
    fn act(&self, _: u32, _: &Act<'_>, _: &World<'_>) -> Reply {
        Reply::NotImplemented
    }
}
