use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mandate_engine::{Adapters, Asked, Call, Called, Found, Model, Permit, Places, Sent, Tokens};
use mandate_host::adapter::{self, Outcome, Pin, Reconciled, Server};
use mandate_host::files::{Frozen, Limits, OutputFolder, Store, Unwritten};
use mandate_host::guard::Guard;
use mandate_lang::adapter::Adapter;
use mandate_lang::canonical::{Digest, digest, raw_digest};
use mandate_models::{Models, Profile, Runs};
use mandate_net::errand::Listing;
use mandate_net::gate::Gate;
use mandate_runtime::Json;

use crate::core;
use crate::home::Home;
use crate::json::{as_text, get, int, list, members, number, object, text, word};
use crate::say::Fail;
use crate::target::goes_out;

/// The argument that makes this program the guard of an adapter.
pub const GUARD: &str = "guard-of-an-adapter";

/// This computer as the engine sees it.
pub(crate) struct Local {
    home: Home,
    host: adapter::Host,
    servers: RefCell<BTreeMap<String, Server>>,
    /// The files and folders of the next run, by the names of the program.
    paths: RefCell<BTreeMap<String, String>>,
    notes: RefCell<Vec<String>>,
    /// Why the last secret had no value, or the first run was not taken up.
    trouble: RefCell<Option<Fail>>,
    /// The way to a model, which is made when one is asked for.
    models: OnceCell<Models>,
    /// Whether nothing here may ask a model.
    is_closed: Cell<bool>,
    /// The records of the members that the engine judges with.
    members: RefCell<Vec<Json>>,
}

/// An adapter that a person has installed.
struct Installed {
    manifest: Json,
    program: PathBuf,
}

fn frozen(json: &Json) -> Option<Frozen> {
    Some(Frozen {
        name: text(json, "name").to_owned(),
        digest: Digest::parse(text(json, "digest"))?,
        bytes: u64::try_from(int(json, "bytes")?).ok()?,
    })
}

impl Local {
    pub(crate) fn new(home: &Home) -> Result<Local, Fail> {
        let program = std::env::current_exe().map_err(|e| Fail::storage("this program", &e))?;
        let guard = Guard {
            program,
            args: vec![GUARD.to_owned()],
        };
        Ok(Local {
            home: home.clone(),
            host: adapter::Host::open(&home.place("host"), guard)?,
            servers: RefCell::default(),
            paths: RefCell::default(),
            notes: RefCell::default(),
            trouble: RefCell::default(),
            models: OnceCell::new(),
            is_closed: Cell::default(),
            members: RefCell::default(),
        })
    }

    pub(crate) fn take_notes(&self) -> Vec<String> {
        self.notes.take()
    }

    fn note(&self, note: String) {
        let mut notes = self.notes.borrow_mut();
        if !notes.contains(&note) {
            notes.push(note);
        }
    }

    pub(crate) fn note_all(&self, notes: Vec<String>) {
        notes.into_iter().for_each(|note| self.note(note));
    }

    /// Keeps this process from ever asking a model.
    pub(crate) fn close(&self) {
        self.is_closed.set(true);
    }

    /// Remembers the members that the engine judges with from here on.
    pub(crate) fn judges_with(&self, members: &[Json]) {
        members.clone_into(&mut self.members.borrow_mut());
    }

    /// Whether every member still has the key and the roles that the engine
    /// judged the approval with.
    fn has_same_members(&self) -> bool {
        let Ok(now) = self.home.members() else {
            return false;
        };
        let known = self.members.borrow();
        known.iter().all(|one| {
            now.iter().any(|new| {
                members(one).all(|(name, was)| match name {
                    "roles" => list(one, name)
                        .iter()
                        .all(|role| list(new, name).contains(role)),
                    _ => get(new, name) == was,
                })
            })
        })
    }

    /// Whether the program was bound to something else since the run started.
    fn is_bound_anew(&self, permit: &Permit) -> bool {
        match self.home.bound(permit.package()) {
            Ok(Some(bound)) => mandate_ledger::digest(&bound.binding) != permit.binding(),
            Ok(None) => false,
            Err(_) => true,
        }
    }

    /// The way to the models of this computer and outside.
    pub(crate) fn models(&self) -> Result<&Models, Fail> {
        if self.is_closed.get() {
            return Err(Fail::named("model_outside"));
        }
        if self.models.get().is_none() {
            let gate = Gate::new(self.home.network()?).map_err(|_| Fail::named("settings"))?;
            let _ = self.models.set(Models::new(gate));
        }
        self.models.get().ok_or_else(|| Fail::named("settings"))
    }

    /// The digest that the Ollama of this computer has for a model.
    pub(crate) fn revision(&self, endpoint: &str, model: &str) -> Result<String, Asked> {
        let none = || Asked::Refused("model_unavailable".to_owned());
        let listing = Listing::of(endpoint).ok_or_else(none)?;
        self.models().map_err(|_| none())?.digest(&listing, model)
    }

    /// Notes the root of a service that is on no list, once.
    pub(crate) fn note_root(&self, models: &Models) {
        if let Some(root) = models.offered_root() {
            self.note(format!(
                "The certificate of the service rests on the root {root}, which is on no public list. Whoever holds its key can read what is sent. If your company opens its connections, ask who runs its network whether this is its root. When it is, add {{\"digest\": \"{root}\"}} to roots of network in settings.json."
            ));
        }
    }

    fn value(&self, entry: &str) -> Option<String> {
        self.home
            .secret(entry)
            .map_err(|fail| *self.trouble.borrow_mut() = Some(fail))
            .ok()
    }

    /// A refusal with the cause that this computer knows and the engine does
    /// not.
    pub(crate) fn explained(&self, fail: Fail) -> Fail {
        let trouble = self.trouble.take();
        match trouble {
            Some(trouble) if fail.reason == "missing_secret" || fail.reason == trouble.reason => {
                trouble
            }
            _ => fail,
        }
    }

    pub(crate) fn set_paths(&self, paths: BTreeMap<String, String>) {
        *self.paths.borrow_mut() = paths;
    }

    /// Copies an input into the private folder of this worker. A run reads
    /// the copy, so that what it read is what it was given.
    pub(crate) fn freeze(&self, worker: &str, path: &Path, folder: bool) -> Result<String, Fail> {
        let store = self.home.place("inputs").join(worker);
        let copies = Store::open(&store)?;
        let limits = Limits::default();
        let one = |file: &Frozen| {
            object([
                ("name", word(&file.name)),
                ("digest", word(file.digest.as_str())),
                ("bytes", number(file.bytes)),
            ])
        };
        let (files, folders) = if folder {
            let taken = copies.take_folder(path, &limits)?;
            (taken.files, taken.folders)
        } else {
            (vec![copies.take_file(path, &limits)?], Vec::new())
        };
        let taken = object([
            ("kind", word(if folder { "folder" } else { "file" })),
            ("path", word(path.to_string_lossy())),
            ("store", word(worker)),
            ("files", Json::List(files.iter().map(one).collect())),
            ("folders", Json::List(folders.iter().map(word).collect())),
        ]);
        Ok(taken.to_canonical())
    }

    fn installed(&self, adapter: &str) -> Option<Installed> {
        let folder = self.home.place("adapters").join(adapter);
        let bytes = std::fs::read(folder.join("manifest.json")).ok()?;
        Some(Installed {
            manifest: Json::read(&bytes).ok()?,
            program: folder.join("program"),
        })
    }

    /// Installs an adapter: its manifest and its program for this system.
    pub(crate) fn install(&self, manifest: &Json, program: &Path) -> Result<Adapter, Fail> {
        let adapter = Adapter::read(manifest)
            .map_err(|refusal| Fail::new(refusal.reason, refusal.message))?;
        let bytes = std::fs::read(program).map_err(|e| Fail::storage(program.display(), &e))?;
        let target = adapter.targets.get(&adapter::target());
        if !target.is_some_and(|target| target.digest == raw_digest(&bytes)) {
            return Err(Fail::named("adapter_target"));
        }
        let folder = self.home.place("adapters").join(&adapter.name);
        crate::home::make_folder(&folder)?;
        crate::home::put(&folder.join("program"), &bytes)?;
        let manifest = manifest.to_canonical();
        crate::home::put(&folder.join("manifest.json"), manifest.as_bytes())?;
        Ok(adapter)
    }

    /// The names of all adapters, with whether a person installed them.
    pub(crate) fn names(&self) -> BTreeMap<String, bool> {
        let mut all: BTreeMap<String, bool> =
            core::names().map(|name| (name.to_owned(), false)).collect();
        let entries = std::fs::read_dir(self.home.place("adapters"));
        for entry in entries.into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if self.installed(&name).is_some() {
                all.insert(name, true);
            }
        }
        all
    }

    fn start(
        &self,
        name: &str,
        one: &Installed,
        safe: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Server, String> {
        let known = Adapter::read(&one.manifest).map_err(|refusal| refusal.reason.to_owned())?;
        let pin = Pin {
            name: name.to_owned(),
            version: known.version.clone(),
            manifest: known.digest.clone(),
        };
        let entries = known.secrets.iter().map(|one| (one.clone(), one.clone()));
        let manifest = one.manifest.to_canonical();
        let started = self.host.start(
            &pin,
            manifest.as_bytes(),
            &one.program,
            &entries.collect(),
            safe,
        );
        started.map_err(|refused| refused.reason.to_owned())
    }

    /// An installed adapter with a `path` in the schema of the operation is
    /// told where the file or folder is.
    fn told(&self, one: &Installed, call: &Call<'_>) -> Json {
        let operation = get(get(&one.manifest, "operations"), call.operation);
        let schema = get(get(operation, "input_schema"), "properties");
        let mut params = call.params.clone();
        if let (Json::Object(all), Some(path)) = (&mut params, call.path)
            && members(schema).any(|(name, _)| name == "path")
        {
            let path = match self.taken(path) {
                Some((store, files, kind)) => match files.as_slice() {
                    [file] if kind == "file" => store.path(file).to_string_lossy().into_owned(),
                    _ => self.source(path),
                },
                None => path.to_owned(),
            };
            all.insert("path".to_owned(), word(path));
        }
        params
    }

    fn source(&self, path: &str) -> String {
        let taken = Json::read(path.as_bytes()).unwrap_or(Json::Null);
        text(&taken, "path").to_owned()
    }

    /// The copies that a run took of an input.
    fn taken(&self, path: &str) -> Option<(Store, Vec<Frozen>, String)> {
        let taken = Json::read(path.as_bytes()).ok()?;
        let store = as_text(get(&taken, "store"))?;
        let store = Store::open(&self.home.place("inputs").join(store)).ok()?;
        let files = list(&taken, "files").iter().map(frozen);
        Some((
            store,
            files.collect::<Option<_>>()?,
            text(&taken, "kind").to_owned(),
        ))
    }

    fn with_server<T>(
        &self,
        call: &Call<'_>,
        one: &Installed,
        ask: impl FnOnce(&mut Server) -> T,
    ) -> Option<T> {
        let mut servers = self.servers.borrow_mut();
        if !servers.contains_key(call.adapter) {
            let safe = |name: &str| call.secrets.get(name).cloned();
            let server = self.start(call.adapter, one, &safe).ok()?;
            servers.insert(call.adapter.to_owned(), server);
        }
        servers.get_mut(call.adapter).map(ask)
    }

    fn read(&self, call: &Call<'_>) -> Called {
        let Some((store, files, _)) = call.path.and_then(|path| self.taken(path)) else {
            return Called::NotApplied("stored_changed".to_owned());
        };
        let read = core::read(
            call.operation,
            call.params,
            call.columns,
            &store,
            &files,
            self.home.language(),
        );
        match read {
            Ok(answer) => Called::Done(answer.to_canonical().into_bytes()),
            Err(refusal) => refusal.called(),
        }
    }

    fn write(&self, call: &Call<'_>) -> Called {
        let name = text(call.params, "name");
        let bytes = match core::file(call.operation, call.params, self.home.language()) {
            Ok(bytes) => bytes,
            Err(refusal) => return refusal.within(name).called(),
        };
        let Some(path) = call.path else {
            return Called::NotApplied("output_folder".to_owned());
        };
        let refused = |why: &mandate_host::Refused| {
            let said = if why.name == name {
                format!("{name} in {path}")
            } else {
                format!("{name} in {path}: {}", why.name)
            };
            Called::Refused {
                fault: why.reason.to_owned(),
                said,
            }
        };
        let folder = match OutputFolder::open(Path::new(path)) {
            Ok(folder) => folder,
            Err(why) => return refused(&why),
        };
        let plan = match folder.plan(name, &bytes, &BTreeSet::new()) {
            Ok(plan) if plan.name == name => plan,
            Ok(_) => {
                return Called::Refused {
                    fault: "output_exists".to_owned(),
                    said: format!("{name} in {path}"),
                };
            }
            Err(why) => return refused(&why),
        };
        if self.home.note_write(path, &plan).is_err() {
            return Called::NotSent;
        }
        match folder.write(&plan, &bytes) {
            Ok(written) => {
                let receipt = object([
                    ("bytes", number(written.bytes)),
                    ("digest", word(written.digest.as_str())),
                ]);
                Called::Done(receipt.to_canonical().into_bytes())
            }
            Err(Unwritten::Not(why)) => refused(&why),
            Err(Unwritten::Unknown(why)) => Called::Unknown(why.reason.to_owned()),
        }
    }

    /// The digest of the manifest that is installed.
    pub(crate) fn digest(&self, adapter: &str) -> Option<Digest> {
        let manifest = self.manifest(adapter)?;
        Some(digest("mandate/adapter/1.0", &manifest))
    }
}

impl Adapters for Local {
    fn manifest(&self, adapter: &str) -> Option<Json> {
        match self.installed(adapter) {
            Some(one) => Some(one.manifest),
            None => core::manifest(adapter),
        }
    }

    fn ready(&self, adapter: &str, _: &str) -> Result<(), String> {
        let Some(one) = self.installed(adapter) else {
            return Ok(());
        };
        if self.servers.borrow().contains_key(adapter) {
            return Ok(());
        }
        let safe = |name: &str| self.value(&format!("{adapter}.{name}"));
        let server = self.start(adapter, &one, &safe)?;
        self.servers.borrow_mut().insert(adapter.to_owned(), server);
        Ok(())
    }

    fn call(&self, call: &Call<'_>) -> Called {
        let Some(one) = self.installed(call.adapter) else {
            return if mandate_lang::library::writes(call.operation) {
                self.write(call)
            } else {
                self.read(call)
            };
        };
        let params = self.told(&one, call);
        let ask = |server: &mut Server| server.call(call.operation, &params, call.key);
        let called = match self.with_server(call, &one, ask) {
            None => return Called::NotSent,
            Some(Outcome::Done(json)) => {
                return Called::Done(json.to_canonical().into_bytes());
            }
            Some(Outcome::NotApplied(fault)) => return Called::NotApplied(fault),
            Some(Outcome::NotSent(_)) => Called::NotSent,
            Some(Outcome::Unknown(why)) => Called::Unknown(why.to_owned()),
        };
        self.servers.borrow_mut().remove(call.adapter);
        called
    }

    fn find(&self, call: &Call<'_>) -> Found {
        let (Some(one), Some(key)) = (self.installed(call.adapter), call.key) else {
            return Found::Unknown;
        };
        let operations = get(&one.manifest, "operations");
        let write = members(operations)
            .find(|(_, one)| text(one, "reconcile") == call.operation)
            .map(|(name, _)| name.to_owned());
        let Some(write) = write else {
            return Found::Unknown;
        };
        let params = self.told(&one, call);
        let ask = |server: &mut Server| server.reconcile(&write, &params, key);
        match self.with_server(call, &one, ask) {
            Some(Reconciled::Applied(receipt)) => {
                Found::Applied(receipt.to_canonical().into_bytes())
            }
            Some(Reconciled::NotApplied) => Found::NotApplied,
            Some(Reconciled::Unknown) | None => {
                self.servers.borrow_mut().remove(call.adapter);
                Found::Unknown
            }
        }
    }
}

/// The provider of a model whose answers were recorded.
pub(crate) const RECORDED: &str = "recorded";

fn is_ollama(provider: &str) -> bool {
    Profile::named(provider).is_some_and(|profile| profile.runs == Runs::Ollama)
}

/// A shorter key cannot be told from the words of an answer.
const SHORTEST_KEY: usize = 8;

/// Whether a secret stands in a text or in a name of a value.
fn holds(json: &Json, secret: &str) -> bool {
    match json {
        Json::Text(text) => text.contains(secret),
        Json::List(all) => all.iter().any(|one| holds(one, secret)),
        Json::Object(all) => all
            .iter()
            .any(|(name, one)| name.contains(secret) || holds(one, secret)),
        _ => false,
    }
}

/// Empties an answer that holds the key which was sent for it.
fn hold_back(asked: &mut Asked, secret: &str) -> bool {
    let Asked::Text {
        raw,
        revision,
        fault,
        ..
    } = asked
    else {
        return false;
    };
    let text = String::from_utf8_lossy(raw);
    let is_in = text.contains(secret)
        || Json::read_outside(raw).is_ok_and(|json| holds(&json, secret))
        || revision.as_ref().is_some_and(|one| one.contains(secret));
    if secret.len() < SHORTEST_KEY || !is_in {
        return false;
    }
    raw.clear();
    if revision.as_ref().is_some_and(|one| one.contains(secret)) {
        *revision = None;
    }
    fault.get_or_insert_with(|| "model_schema".to_owned());
    true
}

/// The tokens that a request with recorded answers counts beside its texts.
const RECORDED_SHARE: i64 = 500;

impl Local {
    fn recorded(&self, request: &Json, binding: &Json) -> Asked {
        let revision = text(binding, "revision");
        let answers = self.home.answers(revision).unwrap_or(Json::Null);
        let fits = |one: &&Json| {
            let prompt = get(one, "prompt");
            get(one, "give") == get(request, "give")
                && (prompt == &Json::Null || prompt == get(request, "prompt"))
        };
        let Some(one) = list(&answers, "answers").iter().find(fits) else {
            self.note("The recorded answers have none for one of the rows.".to_owned());
            return Asked::Refused("model_unavailable".to_owned());
        };
        let raw = match get(one, "answer") {
            Json::Text(text) => text.clone(),
            json => json.to_canonical(),
        };
        Asked::Text {
            raw: raw.into_bytes(),
            tokens: Some(Tokens::default()),
            revision: Some(revision.to_owned()),
            fault: None,
        }
    }
}

impl Model for Local {
    fn infer(
        &self,
        request: &Json,
        binding: &Json,
        secret: Option<&str>,
        permit: &Permit,
    ) -> Asked {
        let provider = text(binding, "provider");
        if provider == RECORDED {
            return self.recorded(request, binding);
        }
        let is_let = || self.home.lets(provider, permit.max_class());
        if !is_ollama(provider) && !is_let().unwrap_or(false) {
            return Asked::Refused("egress_class".to_owned());
        }
        if goes_out(binding) && self.is_bound_anew(permit) {
            self.note(
                "The program was bound anew since this run started, so nothing more goes to its old model. End this run with cancel and start a new one.".to_owned(),
            );
            return Asked::Refused("egress_not_approved".to_owned());
        }
        if goes_out(binding) && !self.has_same_members() {
            return Asked::Refused("egress_not_approved".to_owned());
        }
        let Ok(models) = self.models() else {
            return Asked::Refused("model_unavailable".to_owned());
        };
        let mut asked = models.infer(request, binding, secret, permit);
        if secret.is_some_and(|secret| hold_back(&mut asked, secret)) {
            self.note(
                "The service gave the key back in an answer. That answer was not used and not stored. Ask the service why, and use a new key.".to_owned(),
            );
        }
        self.note_root(models);
        asked
    }

    fn share(&self, binding: &Json) -> i64 {
        let profile = Profile::named(text(binding, "provider"));
        profile.map_or(RECORDED_SHARE, |profile| profile.share)
    }

    fn stays(&self, binding: &Json) -> bool {
        let provider = text(binding, "provider");
        provider == RECORDED || is_ollama(provider)
    }

    fn takes_up(&self, binding: &Json) -> Result<(), String> {
        let held = self.home.exams();
        let held = held.and_then(|exams| exams.hold(binding, crate::home::now()));
        held.map(drop).map_err(|mut fail| {
            let reason = fail.reason.clone();
            fail.message.push_str(
                "\nThe run stays as it is. `resume` goes on with it after a passed exam, and `cancel` ends it.",
            );
            let mut trouble = self.trouble.borrow_mut();
            if trouble.as_ref().is_none_or(|first| first.reason != reason) {
                *trouble = Some(fail);
            }
            reason
        })
    }

    fn sent(&self) -> Option<Sent> {
        let sent = self.models.get()?.sent()?;
        if sent.private_root {
            self.note(
                "The connection rests on a root of settings.json. Whoever holds its key can read what is sent and what comes back.".to_owned(),
            );
        }
        Some(sent)
    }

    fn wait(&self, ms: i64) -> bool {
        let ms = u64::try_from(ms).unwrap_or_default();
        std::thread::sleep(std::time::Duration::from_millis(ms));
        true
    }
}

impl Places for Local {
    fn secret(&self, entry: &str) -> Option<String> {
        self.value(entry)
    }

    fn no_secret(&self, _: &str) -> String {
        let trouble = self.trouble.borrow();
        let reason = trouble.as_ref().map(|fail| fail.reason.clone());
        reason.unwrap_or_else(|| "missing_secret".to_owned())
    }

    fn path(&self, name: &str) -> Option<String> {
        self.paths.borrow().get(name).cloned()
    }

    fn is_gone(&self, worker: &str) -> bool {
        self.home.is_gone(worker)
    }
}
