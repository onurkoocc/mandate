use std::collections::BTreeMap;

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

/// What came of a request to a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// An answer.
    Text {
        /// The bytes, as they came.
        raw: Vec<u8>,
        /// The tokens it read, or `None` when the service does not say.
        tokens_in: Option<i64>,
        /// The tokens it wrote.
        tokens_out: Option<i64>,
        /// The revision that answered, when the service names one.
        revision: Option<String>,
    },
    /// The service asks to wait. Nothing was spent.
    Throttled,
    /// No answer came. It may have cost something.
    Lost,
    /// The process has to stop now.
    Stopped,
}

/// The model that the binding names.
pub trait Model {
    /// Asks about one row. `request` is `{"give","prompt","schema"}`, and
    /// `binding` the `model` of the binding.
    fn infer(&self, request: &Json, binding: &Json, secret: Option<&str>) -> Asked;
}

/// What this computer binds names to.
pub trait Places {
    /// The value in an entry of the safe.
    fn secret(&self, entry: &str) -> Option<String>;

    /// The path of an input or an output of the program for a new run.
    fn path(&self, name: &str) -> Option<String>;

    /// Whether the process of a worker is known to be gone, so that its runs
    /// need not wait until their lease is stale.
    fn is_gone(&self, worker: &str) -> bool {
        let _ = worker;
        false
    }
}
