use std::collections::BTreeMap;

use mandate_lang::ir::Class;
use mandate_ledger::Host;
use mandate_runtime::Json;

/// Everything outside the engine. The clock, the random source, the signing
/// key and the order to stop at a commit are the [`Host`] of the ledger.
#[derive(Clone, Copy)]
pub struct Outside<'a> {
    /// Clock, random source and ledger key.
    pub host: &'a dyn Host,
    /// The adapters.
    pub adapters: &'a dyn Adapters,
    /// The model.
    pub model: &'a dyn Model,
    /// Secrets, files and folders of this computer.
    pub places: &'a dyn Places,
}

/// One request to an adapter.
#[derive(Clone, Copy, Debug)]
pub struct Call<'a> {
    /// The adapter, such as `adapters.csv`.
    pub adapter: &'a str,
    /// The operation, such as `read_csv`.
    pub operation: &'a str,
    /// The parameters. A read has `input`, a write has `output` and `name`.
    pub params: &'a Json,
    /// The key of JNL-14, for an operation with a business key and for its
    /// reconciliation.
    pub key: Option<&'a str>,
    /// The secrets that the manifest names, by name.
    pub secrets: &'a BTreeMap<String, String>,
    /// The path of the input or output that the parameters name.
    pub path: Option<&'a str>,
    /// The columns that a read of a table wants, as
    /// [`seam::Read`](crate::seam::Read) has them.
    pub columns: Option<&'a Json>,
}

/// What came of a request to an adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Called {
    /// The answer, as the bytes of one JSON value.
    Done(Vec<u8>),
    /// The typed answer `not_applied`, with its fault: nothing was done.
    NotApplied(String),
    /// The same, with what a person needs to know about it, such as the file
    /// and the column. It is kept beside the event and never in it.
    Refused {
        /// The fault.
        fault: String,
        /// What was found.
        said: String,
    },
    /// The host knows that not one byte left.
    NotSent,
    /// Anything else: no answer, an error, a dead adapter. The text says
    /// which, and holds nothing personal.
    Unknown(String),
    /// The process has to stop now.
    Stopped,
}

/// What a reconciliation found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The write took effect. The bytes are its receipt, as one JSON value.
    Applied(Vec<u8>),
    /// The write did not take effect, and will not.
    NotApplied,
    /// The adapter cannot say, or did not answer.
    Unknown,
    /// The process has to stop now.
    Stopped,
}

/// The adapters of this computer.
pub trait Adapters {
    /// The manifest of an adapter, a document of `spec/v1/lock.md`. The
    /// engine compares it with the digest that the package pins.
    fn manifest(&self, adapter: &str) -> Option<Json>;

    /// Makes an adapter ready: compares its manifest with the pinned digest,
    /// the program file with the target of this computer, and its tools with
    /// the manifest (LOCK-42, LOCK-43).
    ///
    /// # Errors
    ///
    /// `adapter_mismatch`, `adapter_target`, `adapter_tools` or another name.
    fn ready(&self, adapter: &str, manifest: &str) -> Result<(), String>;

    /// Calls an operation.
    fn call(&self, call: &Call<'_>) -> Called;

    /// Asks what became of a write. `call` has the reconciling operation and
    /// the parameters and key of the write.
    fn find(&self, call: &Call<'_>) -> Found;
}

/// The tokens of one answer, by the four prices of a tariff. No token is
/// counted twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// Read, and neither from the cache nor into it.
    pub input: i64,
    /// Read from the cache.
    pub cache_read: i64,
    /// Read and written to the cache.
    pub cache_write: i64,
    /// Written.
    pub output: i64,
}

/// What came of a request to a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// An answer.
    Text {
        /// The bytes, as they came.
        raw: Vec<u8>,
        /// The tokens it is paid for, or `None` when the service does not say.
        tokens: Option<Tokens>,
        /// The revision that answered, when the service names one.
        revision: Option<String>,
        /// Why the text is no answer although it is paid for: `model_refused`,
        /// `model_cut_off`, `model_empty` or `model_schema`. Its row is put
        /// aside and not asked about again. After `model_changed` and
        /// `model_not_local` no other row is asked about before a person has
        /// looked, because each would be paid for in vain.
        fault: Option<String>,
    },
    /// The service asks to wait, for so many milliseconds when it says how
    /// long. Nothing was spent.
    Throttled(Option<i64>),
    /// The network was not reached, and not one byte of the request left, for
    /// the reason that the name says. A person sees it when trying again did not
    /// help.
    NotSent(String),
    /// It is refused, nothing was spent, and asking again brings nothing
    /// until somebody mends what the name says. `model_request` ends the run,
    /// because then the request itself is wrong.
    Refused(String),
    /// It left, it may have cost something, and it must not be sent again
    /// before a person has looked, for the reason that the name says:
    /// `model_redirected` or `model_failed`.
    Held(String),
    /// No answer came. It may have cost something.
    Lost,
    /// The process has to stop now.
    Stopped,
}

/// The leave to send one request to the model of one step. Only the engine
/// makes one, for each request anew. For a model that is not on this computer
/// it stands on an approval of the same package with the same binding, which
/// still counted when the leave was made.
///
/// ```compile_fail
/// let permit = mandate_engine::Permit { mode: "live".to_owned() };
/// ```
///
/// It is good for one request, so there is no second one like it:
///
/// ```compile_fail,E0308
/// fn again(permit: &mandate_engine::Permit) -> mandate_engine::Permit {
///     permit.clone()
/// }
/// ```
#[derive(Debug)]
pub struct Permit {
    pub(crate) package: String,
    pub(crate) binding: String,
    pub(crate) endpoint: String,
    pub(crate) max_class: Class,
    pub(crate) mode: String,
    pub(crate) decision: Option<String>,
}

impl Permit {
    /// K.
    #[must_use]
    pub fn package(&self) -> &str {
        &self.package
    }

    /// B.
    #[must_use]
    pub fn binding(&self) -> &str {
        &self.binding
    }

    /// The only address that anything may go to.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The highest class of what may go there.
    #[must_use]
    pub fn max_class(&self) -> Class {
        self.max_class
    }

    /// The mode of the run.
    #[must_use]
    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// The decision it stands on. A model on this computer needs none in
    /// `test` and `dry_run`.
    #[must_use]
    pub fn decision(&self) -> Option<&str> {
        self.decision.as_deref()
    }
}

/// What left this computer for one request, as the gate of the network says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The raw digest of the body.
    pub body: String,
    /// The address it went to.
    pub address: String,
    /// The bytes that left.
    pub bytes_out: i64,
    /// The bytes that came back.
    pub bytes_in: i64,
    /// Whether a proxy carried it.
    pub proxy: bool,
    /// Whether the certificate of the service rests on a root that a person
    /// added.
    pub private_root: bool,
}

/// The tokens of a request that no text of the program accounts for, when a
/// model does not say how many there are.
const SHARE: i64 = 500;

/// The models that the binding names.
pub trait Model {
    /// Asks about one row. `request` is `{"give","prompt","schema"}`, and
    /// `binding` the model that the binding names for the step. It asks once
    /// and never again by itself.
    fn infer(&self, request: &Json, binding: &Json, secret: Option<&str>, permit: &Permit)
    -> Asked;

    /// Lets so many milliseconds pass. `false` when the process has to stop.
    fn wait(&self, ms: i64) -> bool;

    /// The most tokens that a request to this model has beside its prompt,
    /// its schema and its row.
    fn share(&self, binding: &Json) -> i64 {
        let _ = binding;
        SHARE
    }

    /// Whether a model without a destination surely stays on this computer.
    /// One that may hand the question to another computer needs the approval
    /// that a model elsewhere needs.
    fn stays(&self, binding: &Json) -> bool {
        let _ = binding;
        true
    }

    /// Whether a run with this binding may be taken up. It is asked before a run
    /// is resumed, reconciled, answered or driven on by `tick`, and not before
    /// it is cancelled.
    ///
    /// # Errors
    ///
    /// The name of why not. The run stays as it is.
    fn takes_up(&self, binding: &Json) -> Result<(), String> {
        let _ = binding;
        Ok(())
    }

    /// What left this computer for the last request, once.
    fn sent(&self) -> Option<Sent> {
        None
    }
}

/// What this computer binds names to.
pub trait Places {
    /// The value in an entry of the safe.
    fn secret(&self, entry: &str) -> Option<String>;

    /// Why an entry has no value, for a person who can mend it.
    fn no_secret(&self, entry: &str) -> String {
        let _ = entry;
        "missing_secret".to_owned()
    }

    /// The path of an input or an output of the program for a new run.
    fn path(&self, name: &str) -> Option<String>;

    /// Whether the process of a worker is known to be gone, so that its runs
    /// need not wait until their lease is stale.
    fn is_gone(&self, worker: &str) -> bool {
        let _ = worker;
        false
    }
}
