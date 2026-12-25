//! The host of adapters: programs of their own that speak MCP 2026-07-28 over
//! standard input and output, one JSON-RPC message on a line.
//!
//! Before each start the manifest is compared with the pin of the package and
//! the program with the manifest (LOCK-42); after it, the tools that the
//! adapter lists with the operations of the manifest (LOCK-43). The program is
//! copied into a private folder while it is hashed, and the copy is started:
//! no shell, no model, an empty folder to work in, and an environment that
//! holds its secrets and nothing else.
//!
//! What a call did is told by [`Outcome`]. The host never sends a request
//! twice and never starts an adapter again by itself. After any failure of the
//! connection the [`Server`] is closed, its processes are ended, and a later
//! call on it answers [`Outcome::NotSent`].
//!
//! Three things are the contract between the host and an adapter, beside MCP:
//!
//! - A refusal that proves that nothing was done is a result with `isError`
//!   `true` whose `structuredContent` is exactly
//!   `{"status":"not_applied","fault":"a_name"}`. Every other error, one with a
//!   JSON-RPC code included, proves nothing.
//! - The key of JNL-14 travels in `_meta` as `dev.mandate/key`, to operations
//!   with a business key and to those that look one up.
//! - The operation that `reconcile` names answers
//!   `{"answer":"applied","receipt":…}`, `{"answer":"not_applied"}` or
//!   `{"answer":"unknown"}`. The receipt fits the `output_schema` of the write.
//!
//! | Reason to refuse a start | Meaning |
//! |---|---|
//! | `adapter_mismatch` | the manifest is not the pinned one, or is none |
//! | `adapter_schema` | a schema that LOCK-46 or [`Schema`] does not take |
//! | `adapter_target` | no program for this system, or not that program |
//! | `adapter_secret` | not exactly the secrets of the manifest, or a name that steers how a program is loaded |
//! | `missing_secret` | this computer's safe has no such entry |
//! | `adapter_start` | the program does not start or does not answer |
//! | `adapter_tools` | other tools than the operations of the manifest |

mod schema;
mod tree;
mod wire;

pub use schema::Schema;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use mandate_lang::adapter::{Adapter, Operation, Retry};
use mandate_lang::canonical::Digest;
use mandate_runtime::Json;

use crate::files::{Kind, Source, Store, WorkFolder, private_folder};
use crate::guard::Guard;
use crate::{Refused, adapter::wire::Wire};

const PROTOCOL: &str = "2026-07-28";
const KEY: &str = "dev.mandate/key";
const MOST_LIST_BYTES: u64 = 4 << 20;
const MOST_PAGES: usize = 32;
const MOST_REQUEST_BYTES: usize = 4 << 20;
const LIST_TIME: Duration = Duration::from_secs(20);
const MOST_TIME_MS: u64 = 86_400_000;

/// The host. It needs a private folder and, on Linux and macOS, the program
/// that ends an adapter when the host dies.
#[derive(Clone, Debug)]
pub struct Host {
    programs: Store,
    work: PathBuf,
    guard: Guard,
}

/// What a package pins of an adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// The digest of its manifest.
    pub manifest: Digest,
}

/// An adapter that is started and has the pinned tools.
pub struct Server {
    manifest: Adapter,
    schemas: BTreeMap<String, (Schema, Schema)>,
    wire: Wire,
    next_id: u32,
    _work: WorkFolder,
}

/// What became of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was done, and the answer fits the `output_schema`.
    Done(Json),
    /// The adapter proved that nothing was done, and gives a name for why.
    NotApplied(String),
    /// The host knows that no byte left, and why.
    NotSent(&'static str),
    /// Something may have left, and nothing proves what became of it.
    Unknown(&'static str),
}

/// What an adapter found out about an earlier write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reconciled {
    /// It happened, with this receipt.
    Applied(Json),
    /// It did not happen.
    NotApplied,
    /// The adapter cannot say, or did not answer.
    Unknown,
}

enum Reply {
    Result(BTreeMap<String, Json>),
    Error,
}

/// The name of this system in `targets` (LOCK-41).
#[must_use]
pub fn target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Whether a secret of this name would change how the system starts a program.
fn steers_a_start(name: &str) -> bool {
    ["LD_", "DYLD_", "_"].iter().any(|p| name.starts_with(p))
        || matches!(
            name,
            "PATH"
                | "PATHEXT"
                | "COMSPEC"
                | "SYSTEMROOT"
                | "WINDIR"
                | "IFS"
                | "ENV"
                | "MALLOC_CONF"
        )
}

fn text(value: &str) -> Json {
    Json::Text(value.to_owned())
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    let members = members.into_iter();
    Json::Object(members.map(|(name, v)| (name.to_owned(), v)).collect())
}

impl Host {
    /// Prepares a host that keeps its copies in `folder`.
    ///
    /// # Errors
    ///
    /// `link` or `storage`.
    pub fn open(folder: &Path, guard: Guard) -> Result<Host, Refused> {
        let folder = private_folder(folder)?;
        Ok(Host {
            programs: Store::open(&folder.join("programs"))?,
            work: private_folder(&folder.join("work"))?,
            guard,
        })
    }

    /// Starts an adapter. `manifest` are the bytes of its manifest, `program`
    /// its file, `entries` the member of the binding's `secrets` for it, and
    /// `safe` gives the value in an entry of this computer's safe.
    ///
    /// # Errors
    ///
    /// A reason of the module's table, or one of [`crate::files`] for the
    /// program's file. No operation was called.
    pub fn start(
        &self,
        pin: &Pin,
        manifest: &[u8],
        program: &Path,
        entries: &BTreeMap<String, String>,
        safe: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Server, Refused> {
        let refused = |reason| Refused::new(reason, &pin.name);
        let mismatch = |_| refused("adapter_mismatch");
        let manifest = Json::read(manifest).map_err(mismatch)?;
        let manifest = Adapter::read(&manifest).map_err(|refusal| {
            refused(if refusal.reason == "adapter_schema" {
                "adapter_schema"
            } else {
                "adapter_mismatch"
            })
        })?;
        let manifest = Some(manifest)
            .filter(|m| m.digest == pin.manifest && m.name == pin.name && m.version == pin.version)
            .ok_or_else(|| refused("adapter_mismatch"))?;
        let schemas = schemas(&manifest).ok_or_else(|| refused("adapter_schema"))?;
        let program = self.program(&manifest, program)?;
        let secrets = secrets(&manifest, entries, safe)?;

        let work = WorkFolder::new(&self.work)?;
        let mut command = Command::new(program);
        command.current_dir(work.inside()).env_clear().envs(secrets);
        if cfg!(windows)
            && let Some(root) = std::env::var_os("SystemRoot")
        {
            command.env("SystemRoot", root);
        }
        let wire = Wire::start(command, &self.guard).map_err(|_| refused("adapter_start"))?;
        let mut server = Server {
            manifest,
            schemas,
            wire,
            next_id: 0,
            _work: work,
        };
        server.compare_tools().map_err(refused)?;
        Ok(server)
    }

    fn program(&self, manifest: &Adapter, program: &Path) -> Result<PathBuf, Refused> {
        let refused = || Refused::new("adapter_target", &manifest.name);
        let target = manifest.targets.get(&target()).ok_or_else(refused)?;
        let source = Source::open(program)?;
        if source.size() != target.bytes {
            return Err(refused());
        }
        let kept = self.programs.keep(source, Kind::Program)?;
        if kept.digest != target.digest || kept.bytes != target.bytes {
            let _ = std::fs::remove_file(self.programs.place(&kept.digest, Kind::Program));
            return Err(refused());
        }
        Ok(self.programs.place(&kept.digest, Kind::Program))
    }
}

fn schemas(manifest: &Adapter) -> Option<BTreeMap<String, (Schema, Schema)>> {
    let operations = manifest.operations.iter();
    operations
        .map(|(name, o)| {
            let both = (
                Schema::read(&o.input_schema)?,
                Schema::read(&o.output_schema)?,
            );
            Some((name.clone(), both))
        })
        .collect()
}

fn secrets(
    manifest: &Adapter,
    entries: &BTreeMap<String, String>,
    safe: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<(String, String)>, Refused> {
    let steers = |name: &String| steers_a_start(name);
    if !entries.keys().eq(&manifest.secrets) || manifest.secrets.iter().any(steers) {
        return Err(Refused::new("adapter_secret", &manifest.name));
    }
    let entries = entries.iter();
    entries
        .map(|(name, entry)| {
            let value = safe(entry).filter(|value| !value.contains('\0'));
            let value = value.ok_or_else(|| Refused::new("missing_secret", name))?;
            Ok((name.clone(), value))
        })
        .collect()
}

impl Server {
    /// The manifest, with the outside parties that data goes to. The host
    /// cannot keep the program from others: `isolation` is `defined`.
    #[must_use]
    pub fn manifest(&self) -> &Adapter {
        &self.manifest
    }

    /// Whether `input` fits the `input_schema` of an operation (JNL-87).
    #[must_use]
    pub fn accepts(&self, operation: &str, input: &Json) -> bool {
        matches!(input, Json::Object(_))
            && self
                .schemas
                .get(operation)
                .is_some_and(|(schema, _)| schema.accepts(input))
    }

    /// Calls an operation, once. `key` is the value of JNL-14; it is given
    /// exactly to an operation with a business key, and may be given to one
    /// that looks up such a write.
    pub fn call(&mut self, operation: &str, input: &Json, key: Option<&str>) -> Outcome {
        let Some(o) = self.manifest.operations.get(operation).cloned() else {
            return Outcome::NotSent("unknown_operation");
        };
        if !self.accepts(operation, input) {
            return Outcome::NotSent("invalid_parameters");
        }
        if !self.key_fits(operation, &o, key) {
            return Outcome::NotSent("key");
        }
        let params = [("name", text(operation)), ("arguments", input.clone())];
        let time = Duration::from_millis(o.time_ms.min(MOST_TIME_MS));
        let result = match self.ask("tools/call", params, key, time, o.output_bytes) {
            Ok(Reply::Result(result)) => result,
            Ok(Reply::Error) => return Outcome::Unknown("adapter_error"),
            Err(broken) if broken.some_left => return Outcome::Unknown(broken.reason),
            Err(broken) => return Outcome::NotSent(broken.reason),
        };
        let content = result.get("structuredContent");
        let output = self.schemas.get(operation).map(|(_, output)| output);
        match (result.get("isError"), content, output) {
            (Some(Json::Bool(true)), Some(content), _) => match not_applied(content) {
                Some(fault) => Outcome::NotApplied(fault),
                None => Outcome::Unknown("adapter_error"),
            },
            (Some(Json::Bool(true)), None, _) => Outcome::Unknown("adapter_error"),
            (None | Some(Json::Bool(false)), Some(content), Some(output))
                if output.accepts(content) =>
            {
                Outcome::Done(content.clone())
            }
            _ => Outcome::Unknown("adapter_answer"),
        }
    }

    /// Asks what became of an earlier `write`, through the operation that its
    /// `reconcile` names.
    pub fn reconcile(&mut self, write: &str, input: &Json, key: &str) -> Reconciled {
        let Some(name) = self
            .manifest
            .operations
            .get(write)
            .and_then(|o| o.reconcile.clone())
        else {
            return Reconciled::Unknown;
        };
        let Outcome::Done(Json::Object(found)) = self.call(&name, input, Some(key)) else {
            return Reconciled::Unknown;
        };
        let receipt = found.get("receipt");
        let fits = |receipt: &&Json| {
            let schemas = self.schemas.get(write);
            schemas.is_some_and(|(_, output)| output.accepts(receipt))
        };
        match (found.get("answer"), receipt) {
            (Some(Json::Text(answer)), Some(receipt)) if answer == "applied" && fits(&receipt) => {
                Reconciled::Applied(receipt.clone())
            }
            (Some(Json::Text(answer)), None) if answer == "not_applied" => Reconciled::NotApplied,
            _ => Reconciled::Unknown,
        }
    }

    fn key_fits(&self, name: &str, operation: &Operation, key: Option<&str>) -> bool {
        let looks_up = || {
            let mut all = self.manifest.operations.values();
            all.any(|o| o.reconcile.as_deref() == Some(name))
        };
        match (operation.key.is_some(), key) {
            (keyed, None) => !keyed,
            (true, Some(_)) => true,
            (false, Some(_)) => operation.retry == Retry::ReadOnly && looks_up(),
        }
    }

    fn compare_tools(&mut self) -> Result<(), &'static str> {
        let mut listed = BTreeMap::new();
        let mut cursor: Option<Json> = None;
        for _ in 0..MOST_PAGES {
            let params = cursor.take().map(|cursor| ("cursor", cursor));
            let reply = self.ask("tools/list", params, None, LIST_TIME, MOST_LIST_BYTES);
            let Ok(Reply::Result(mut page)) = reply else {
                return Err("adapter_start");
            };
            let Some(Json::List(tools)) = page.remove("tools") else {
                return Err("adapter_tools");
            };
            for tool in tools {
                let Json::Object(mut tool) = tool else {
                    return Err("adapter_tools");
                };
                let schemas = (tool.remove("inputSchema"), tool.remove("outputSchema"));
                let (Some(Json::Text(name)), (Some(input), Some(output))) =
                    (tool.remove("name"), schemas)
                else {
                    return Err("adapter_tools");
                };
                if listed.insert(name, (input, output)).is_some() {
                    return Err("adapter_tools");
                }
            }
            match page.remove("nextCursor") {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        let operations = self.manifest.operations.iter();
        let same = operations.map(|(name, o)| (name, &o.input_schema, &o.output_schema));
        let listed = listed.iter().map(|(name, (i, o))| (name, i, o));
        if cursor.is_none() && listed.eq(same) {
            Ok(())
        } else {
            Err("adapter_tools")
        }
    }

    fn ask<'p>(
        &mut self,
        method: &str,
        params: impl IntoIterator<Item = (&'p str, Json)>,
        key: Option<&str>,
        time: Duration,
        most_bytes: u64,
    ) -> Result<Reply, wire::Broken> {
        self.next_id = self.next_id.saturating_add(1);
        let id = Json::Number(self.next_id.to_string());
        let mut meta = BTreeMap::from([
            (
                "io.modelcontextprotocol/protocolVersion".to_owned(),
                text(PROTOCOL),
            ),
            (
                "io.modelcontextprotocol/clientInfo".to_owned(),
                object([
                    ("name", text("mandate")),
                    ("version", text(env!("CARGO_PKG_VERSION"))),
                ]),
            ),
            (
                "io.modelcontextprotocol/clientCapabilities".to_owned(),
                object([]),
            ),
        ]);
        if let Some(key) = key {
            meta.insert(KEY.to_owned(), text(key));
        }
        let mut all: BTreeMap<String, Json> = params
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect();
        all.insert("_meta".to_owned(), Json::Object(meta));
        let request = object([
            ("jsonrpc", text("2.0")),
            ("id", id.clone()),
            ("method", text(method)),
            ("params", Json::Object(all)),
        ]);
        let mut line = request.to_canonical().into_bytes();
        if line.len() >= MOST_REQUEST_BYTES {
            return Err(wire::Broken {
                some_left: false,
                reason: "request_size",
            });
        }
        line.push(b'\n');
        self.wire
            .ask(line, time, most_bytes, |message| reply(message, &id))
    }
}

/// The answer to the request `id`. A notification is passed over; a request
/// of the adapter and an answer to something else are not allowed.
fn reply(message: Json, id: &Json) -> Result<Option<Reply>, &'static str> {
    const WRONG: &str = "adapter_protocol";
    let Json::Object(mut message) = message else {
        return Err(WRONG);
    };
    if message.get("jsonrpc") != Some(&text("2.0")) {
        return Err(WRONG);
    }
    if message.contains_key("method") {
        return if message.contains_key("id") {
            Err(WRONG)
        } else {
            Ok(None)
        };
    }
    if message.get("id") != Some(id) {
        return Err(WRONG);
    }
    match (message.remove("result"), message.remove("error")) {
        (Some(Json::Object(result)), None) => {
            let complete = text("complete");
            match result.get("resultType") {
                Some(kind) if *kind != complete => Err(WRONG),
                _ => Ok(Some(Reply::Result(result))),
            }
        }
        (None, Some(Json::Object(_))) => Ok(Some(Reply::Error)),
        _ => Err(WRONG),
    }
}

/// The result that answers the request `id` in the lines of an adapter, which
/// come in pieces, read as a [`Server`] reads them; `null` is an error of the
/// adapter. It is a door for the fuzz tests of `mandate-proof`.
///
/// # Errors
///
/// `adapter_protocol`.
#[doc(hidden)]
pub fn answer_in<'b>(
    pieces: impl IntoIterator<Item = &'b [u8]>,
    id: u32,
) -> Result<Option<Json>, &'static str> {
    let id = Json::Number(id.to_string());
    let (mut held, mut found) = (Vec::new(), None);
    for piece in pieces {
        wire::messages(&mut held, piece, |message| reply(message, &id), &mut found)?;
    }
    Ok(found.map(|reply| match reply {
        Reply::Result(result) => Json::Object(result),
        Reply::Error => Json::Null,
    }))
}

/// The fault of a typed refusal, and `None` for anything that is not exactly
/// one.
fn not_applied(content: &Json) -> Option<String> {
    let Json::Object(members) = content else {
        return None;
    };
    let is_name = |fault: &&String| {
        fault.len() <= 64
            && fault.starts_with(|c: char| c.is_ascii_lowercase())
            && fault
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    match (members.len(), members.get("status"), members.get("fault")) {
        (2, Some(Json::Text(status)), Some(Json::Text(fault))) if status == "not_applied" => {
            Some(fault).filter(is_name).cloned()
        }
        _ => None,
    }
}
