use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use ed25519_compact::{KeyPair, Seed};
use mandate_engine::Settings;
use mandate_lang::canonical::raw_digest;
use mandate_lang::ir::Class;
use mandate_lang::lock::Assurance;
use mandate_ledger::{Access, BUSY_WAIT, Error, Host, Key as PayloadKey, Ledger};
use mandate_models::{Profile, Runs};
use mandate_net::settings::Settings as Network;
use mandate_runtime::Json;
use mandate_vault::Fault;

use crate::json::{as_text, get, int, list, members, number, object, text, word};
use crate::keys::{Keys, Opened, of_ledger, of_secret};
use crate::network;
use crate::rights::{Readers, close, how, readers, refuse_shared};
use crate::say::{Fail, harmless_name};

const SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub(crate) fn random<const N: usize>() -> Result<[u8; N], Fail> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Fail::named("no_random"))?;
    Ok(bytes)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn base64url(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let all = chunk.iter().chain([0, 0].iter()).take(3);
        let word = all.fold(0_u32, |word, byte| (word << 8) | u32::from(*byte));
        for shift in [18, 12, 6, 0]
            .into_iter()
            .take(chunk.len().saturating_add(1))
        {
            let at = usize::try_from((word >> shift) & 63).unwrap_or_default();
            out.push(char::from(ALPHABET.get(at).copied().unwrap_or(b'A')));
        }
    }
    out
}

/// Whether a text can be the name of a member or of an adapter's file here.
pub(crate) fn is_plain_name(name: &str) -> bool {
    let is_in = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    (1..=40).contains(&name.len()) && name.bytes().all(is_in) && !name.starts_with('-')
}

pub(crate) fn make_folder(folder: &Path) -> Result<(), Fail> {
    if folder.is_dir() {
        return refuse_shared(folder);
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    let made = builder.create(folder);
    made.map_err(|e| Fail::storage(folder.display(), &e))?;
    close(folder)
}

/// Puts a file in its place whole, readable for its owner alone.
pub(crate) fn put(path: &Path, bytes: &[u8]) -> Result<(), Fail> {
    let failed = |e: std::io::Error| Fail::storage(path.display(), &e);
    let part = path.with_extension(format!("part-{}", hex(&random::<8>()?)));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part).map_err(failed)?;
    let done = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let done = done.and_then(|()| fs::rename(&part, path));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done.map_err(failed)
}

pub(crate) fn load(path: &Path) -> Result<Option<Json>, Fail> {
    match fs::read(path) {
        Ok(bytes) => {
            let json = Json::read(&bytes);
            let told = format!("{} is damaged.", path.display());
            json.map(Some).map_err(|_| Fail::new("damaged", told))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Fail::storage(path.display(), &error)),
    }
}

/// A private key that is a file.
pub(crate) struct Key(KeyPair);

impl Key {
    fn of(seed: [u8; 32]) -> Key {
        Key(KeyPair::from_seed(Seed::new(seed)))
    }

    fn read(path: &Path) -> Result<Option<Key>, Fail> {
        match fs::read(path) {
            Ok(bytes) => {
                refuse_shared(path)?;
                let text = String::from_utf8(bytes).unwrap_or_default();
                let seed = mandate_lang::canonical::from_base64url(text.trim());
                let seed = seed.and_then(|seed| <[u8; 32]>::try_from(seed).ok());
                let told = format!("{} is no key.", path.display());
                let seed = seed.ok_or_else(|| Fail::new("damaged", told))?;
                Ok(Some(Key::of(seed)))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Fail::storage(path.display(), &error)),
        }
    }

    fn make(path: &Path) -> Result<Key, Fail> {
        let seed = random::<32>()?;
        put(path, base64url(&seed).as_bytes())?;
        Ok(Key::of(seed))
    }

    pub(crate) fn public(&self) -> [u8; 32] {
        *self.0.pk
    }

    pub(crate) fn sign(&self, message: &[u8]) -> [u8; 64] {
        *self.0.sk.sign(message, None)
    }

    fn spki(&self) -> Vec<u8> {
        [&SPKI[..], &self.public()[..]].concat()
    }
}

/// The clock, the random source and the key of the ledger.
pub(crate) struct System(Key);

/// The milliseconds since 1970.
pub(crate) fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |time| {
        i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
    })
}

impl Host for System {
    fn now(&self) -> i64 {
        now()
    }

    fn random(&self) -> Option<[u8; 32]> {
        random().ok()
    }

    fn public_key(&self) -> [u8; 32] {
        self.0.public()
    }

    fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        Some(self.0.sign(message))
    }
}

/// The name of this process as a worker. It is alive as long as it holds the
/// lock of its file.
pub(crate) struct Worker {
    pub(crate) name: String,
    home: Home,
    _held: File,
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !self.home.place("inputs").join(&self.name).exists() {
            self.home.forget(&self.name);
        }
    }
}

/// What is bound to one version of a program.
#[derive(Clone, Debug)]
pub(crate) struct Bound {
    pub(crate) binding: Json,
    pub(crate) tariff: Option<Json>,
    pub(crate) paths: BTreeMap<String, String>,
}

fn ledger_shared(ledger: &Path) -> Fail {
    let told = Fail::named("ledger_not_private").message;
    Fail {
        code: crate::say::code::STORAGE,
        ..Fail::new(
            "ledger_not_private",
            format!("{told} Run: {}", harmless_name(&how(ledger))),
        )
    }
}

/// Holds the id of a ledger that is being made, while its key may be of no
/// ledger.
const ORPHAN: &str = "ledger.id.new";

const SEALED: &str = "The content of the new ledger is encrypted. Its key is in the key store of this computer, and there is no copy of it: without that key nobody can read the content again.";

/// Adds what a person can do where there is no key store at all.
fn without_store(fail: Fail) -> Fail {
    if fail.reason != Fault::Unavailable.name() {
        return fail;
    }
    let told = format!(
        "{} Where there is none, `ledger new --plain` makes a ledger that is not encrypted.",
        fail.message
    );
    Fail {
        message: told,
        ..fail
    }
}

fn no_value(entry: &str, why: &str) -> Fail {
    let (adapter, name) = entry.rsplit_once('.').unwrap_or(("the program", entry));
    let told = format!("The secret {name} of {adapter} cannot be used: {why}");
    Fail::new("missing_secret", harmless_name(&told))
}

fn wrong(what: &str) -> Fail {
    Fail::new(
        "settings",
        format!("In settings.json, {what}. See docs/cli-1.0.md."),
    )
}

/// The highest class that may go to each provider. One that is not named gets
/// nothing.
fn classes(json: &Json) -> Result<BTreeMap<String, Class>, String> {
    if !matches!(json, Json::Object(_) | Json::Null) {
        return Err("model_classes is no object".to_owned());
    }
    let one = |(provider, class): (&str, &Json)| {
        let profile = Profile::named(provider);
        if profile.is_none_or(|profile| profile.runs == Runs::Ollama) {
            return Err(format!(
                "model_classes names {provider:?}, which is no provider that needs it"
            ));
        }
        let class = match as_text(class) {
            Some("public") => Class::Public,
            Some("internal") => Class::Internal,
            Some("confidential") => Class::Confidential,
            _ => {
                return Err(format!(
                    "the class of {provider} is none of public, internal and confidential"
                ));
            }
        };
        Ok((provider.to_owned(), class))
    };
    members(json).map(one).collect()
}

/// The private folder of this account.
#[derive(Clone, Debug)]
pub(crate) struct Home {
    pub(crate) folder: PathBuf,
    keys: Keys,
}

fn place() -> Result<PathBuf, Fail> {
    let var = |name: &str| {
        let value = std::env::var_os(name).filter(|value| !value.is_empty());
        value.map(PathBuf::from)
    };
    if let Some(folder) = var("MANDATE_HOME") {
        return Ok(folder);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library").join("Application Support"))
    } else {
        let own = var("HOME").map(|home| home.join(".local").join("share"));
        var("XDG_DATA_HOME")
            .filter(|path| path.is_absolute())
            .or(own)
    };
    let base = base.ok_or_else(|| {
        Fail::new(
            "no_home",
            "There is no folder for the data of this account. Name one in MANDATE_HOME.",
        )
    })?;
    Ok(base.join("mandate").join("1.0"))
}

/// Says that the disk of the data folder is full where that is why the ledger
/// failed. The database reports it in many ways.
pub(crate) fn explained(fail: Fail) -> Fail {
    const TRIED: usize = 256 << 10;
    if !matches!(
        fail.reason.as_str(),
        "storage_error" | "ledger_read_only" | "disk_full"
    ) {
        return fail;
    }
    let Ok(folder) = place() else {
        return fail;
    };
    let path = folder.join("space");
    let tried = put(&path, &[0; TRIED]);
    let _ = fs::remove_file(&path);
    match tried {
        Err(tried) if tried.reason == "no_space" => {
            Fail::about("disk_full", &folder.to_string_lossy())
        }
        _ => fail,
    }
}

impl Home {
    pub(crate) fn open() -> Result<Home, Fail> {
        Home::at(place()?, Keys::of_system())
    }

    pub(crate) fn at(folder: PathBuf, keys: Keys) -> Result<Home, Fail> {
        let folder = std::path::absolute(folder).map_err(|e| Fail::storage("MANDATE_HOME", &e))?;
        make_folder(&folder)?;
        for name in [
            "adapters", "answers", "bindings", "exams", "inputs", "members", "samples", "workers",
            "writes",
        ] {
            let inner = folder.join(name);
            if !cfg!(windows) || !inner.is_dir() {
                make_folder(&inner)?;
            }
        }
        Ok(Home { folder, keys })
    }

    pub(crate) fn place(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    pub(crate) fn hold(&self) -> Result<File, Fail> {
        let path = self.place("lock");
        let failed = |e: std::io::Error| Fail::storage(path.display(), &e);
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path).map_err(failed)?;
        file.lock().map_err(failed)?;
        Ok(file)
    }

    /// Asks one run to stop, or all of them, whatever the key store does. It
    /// waits neither for the key store nor for a command that waits for it.
    /// `false` when there is no ledger yet.
    pub(crate) fn stop(&self, run: Option<&str>) -> Result<bool, Fail> {
        let Some(key) = Key::read(&self.place("ledger.key"))? else {
            return Ok(false);
        };
        let ledger = self.place("ledger.db");
        if !ledger.exists() {
            return Err(self.lost());
        }
        let access = if Ledger::standing(&ledger)?.sealed {
            Access::KeyLost
        } else {
            Access::Plain
        };
        let system = System(key);
        Ledger::open_as(&ledger, &system, access, BUSY_WAIT)?.stop(run)?;
        Ok(true)
    }

    /// The ledger is gone and its key is there: what happened and the way on.
    fn lost(&self) -> Fail {
        Fail::about("lost_ledger", &self.folder.to_string_lossy())
    }

    /// The host of the ledger, and how the ledger is opened. A ledger is made
    /// once: where one was made before and is gone, a new one would forget what
    /// was written.
    pub(crate) fn system(&self) -> Result<(System, Opened), Fail> {
        let _held = self.hold()?;
        let ledger = self.place("ledger.db");
        let Some(found) = Key::read(&self.place("ledger.key"))? else {
            return self.make_ledger(false);
        };
        if !ledger.exists() {
            return Err(self.lost());
        }
        match readers(&ledger) {
            Readers::Others => return Err(ledger_shared(&ledger)),
            Readers::Unknown => refuse_shared(&ledger)?,
            Readers::Own => {}
        }
        let _ = self.forget_orphan();
        let system = System(found);
        let opened = self.opened(&system)?;
        if matches!(opened, Opened::Lost) {
            let lost = Fail::named("payload_key_lost");
            eprintln!("{} [{}]", lost.message, lost.reason);
        }
        Ok((system, opened))
    }

    /// Makes the ledger, which is not encrypted when `plain`. Gives whether it
    /// is encrypted.
    pub(crate) fn new_ledger(&self, plain: bool) -> Result<bool, Fail> {
        let _held = self.hold()?;
        if self.place("ledger.key").exists() {
            if !self.place("ledger.db").exists() {
                return Err(self.lost());
            }
            return Err(Fail::named("ledger_exists"));
        }
        let (_, opened) = self.make_ledger(plain)?;
        Ok(!matches!(opened, Opened::Plain))
    }

    fn make_ledger(&self, plain: bool) -> Result<(System, Opened), Fail> {
        let (key, new) = (self.place("ledger.key"), self.place("ledger.key.new"));
        let ledger = self.place("ledger.db");
        let made = match Key::read(&new)? {
            Some(made) => made,
            None if ledger.exists() => return Err(Fail::named("no_ledger_key")),
            None => Key::make(&new)?,
        };
        let system = System(made);
        let forgotten = self.forget_orphan();
        if plain {
            match Ledger::create(&ledger, &system) {
                Err(Error::KeyNeeded) => return Err(Fail::named("ledger_exists")),
                made => drop(made?),
            }
        } else {
            forgotten.map_err(without_store)?;
            let keep = |id: &str, key: &PayloadKey| self.keep_key(id, key);
            match Ledger::create_sealed(&ledger, &system, keep) {
                Ok(_) => eprintln!("{SEALED}"),
                Err(Error::LedgerExists) => {}
                Err(error) => {
                    if error.reason() != Fault::Unavailable.name() {
                        let _ = self.forget_orphan();
                    }
                    return Err(without_store(error.into()));
                }
            }
            let _ = self.forget_orphan();
        }
        let opened = self.opened(&system)?;
        if let Opened::Shut(fault) = opened {
            return Err(fault.into());
        }
        fs::rename(&new, &key).map_err(|e| Fail::storage(key.display(), &e))?;
        Ok((system, opened))
    }

    /// Stores the key of a new ledger and gives what the key store returns for
    /// it. The id is noted first, so that a key whose ledger was never made is
    /// found again.
    fn keep_key(&self, id: &str, key: &PayloadKey) -> Result<PayloadKey, &'static str> {
        let entry = of_ledger(id);
        self.keys.get(&entry).map_err(Fault::name)?;
        let noted = put(&self.place(ORPHAN), id.as_bytes());
        noted.map_err(|_| "storage_error")?;
        let kept = self.keys.keep(&entry, key.expose()).map_err(Fault::name)?;
        let kept = kept.and_then(|kept| PayloadKey::new(kept.expose()));
        kept.ok_or("payload_key_not_kept")
    }

    /// Removes a noted key that is not the one of the ledger here.
    fn forget_orphan(&self) -> Result<(), Fail> {
        let note = self.place(ORPHAN);
        let id = match fs::read_to_string(&note) {
            Ok(id) => id,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(Fail::storage(note.display(), &error)),
        };
        let is_own = match Ledger::standing(&self.place("ledger.db")) {
            Ok(standing) => standing.id == id,
            Err(Error::NoLedger) => false,
            Err(error) => return Err(error.into()),
        };
        if !is_own {
            self.keys.delete(&of_ledger(&id))?;
        }
        fs::remove_file(&note).map_err(|e| Fail::storage(note.display(), &e))
    }

    /// How the ledger here is opened, after it was opened that way once.
    fn opened(&self, system: &System) -> Result<Opened, Fail> {
        let ledger = self.place("ledger.db");
        let standing = Ledger::standing(&ledger)?;
        let opened = if standing.sealed {
            match self.keys.get(&of_ledger(&standing.id)) {
                Ok(kept) => {
                    let kept = kept.and_then(|kept| PayloadKey::new(kept.expose()));
                    kept.map_or(Opened::Lost, Opened::Key)
                }
                Err(fault) => Opened::Shut(fault),
            }
        } else {
            Opened::Plain
        };
        match Ledger::open_as(&ledger, system, opened.access(), BUSY_WAIT) {
            Err(Error::KeyLost) => Ok(Opened::Lost),
            open => open.map(|_| opened).map_err(Fail::from),
        }
    }

    pub(crate) fn worker(&self) -> Result<Worker, Fail> {
        let _held = self.hold()?;
        let name = format!("worker-{}", hex(&random::<12>()?));
        let path = self.place("workers").join(&name);
        put(&path, b"")?;
        let failed = |e: std::io::Error| Fail::storage(path.display(), &e);
        let file = File::open(&path).map_err(failed)?;
        file.lock().map_err(failed)?;
        Ok(Worker {
            name,
            home: self.clone(),
            _held: file,
        })
    }

    /// Whether the process of a worker has ended.
    pub(crate) fn is_gone(&self, worker: &str) -> bool {
        match File::open(self.place("workers").join(worker)) {
            Ok(file) => file.try_lock().is_ok(),
            Err(error) => error.kind() == ErrorKind::NotFound,
        }
    }

    /// The workers that are gone and have left something.
    pub(crate) fn gone(&self) -> Result<Vec<String>, Fail> {
        let _held = self.hold()?;
        let entries = fs::read_dir(self.place("workers")).into_iter().flatten();
        let names = entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned());
        Ok(names.filter(|name| self.is_gone(name)).collect())
    }

    /// Removes what a worker that is gone has left: its copies of inputs.
    pub(crate) fn forget(&self, worker: &str) {
        let _ = fs::remove_dir_all(self.place("inputs").join(worker));
        let _ = fs::remove_file(self.place("workers").join(worker));
    }

    /// The key records of the members, by name.
    pub(crate) fn members(&self) -> Result<Vec<Json>, Fail> {
        let mut all = BTreeMap::new();
        let folder = self.place("members");
        let entries = fs::read_dir(&folder).map_err(|e| Fail::storage(folder.display(), &e))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|kind| kind == "json")
                && let Some(record) = load(&path)?
            {
                all.insert(text(&record, "member").to_owned(), record);
            }
        }
        Ok(all.into_values().collect())
    }

    fn save_member(&self, record: &Json) -> Result<(), Fail> {
        let name = format!("{}.json", text(record, "member"));
        let path = self.place("members").join(name);
        put(&path, record.to_canonical().as_bytes())
    }

    /// Makes the key of a new member.
    pub(crate) fn new_member(&self, name: &str) -> Result<Json, Fail> {
        if !is_plain_name(name) {
            return Err(Fail::usage(
                "Name the member with small letters, digits, - and _, such as ayse.",
            ));
        }
        let _held = self.hold()?;
        let path = self.place("members").join(format!("{name}.key"));
        if path.exists() {
            return Err(Fail::new(
                "member_exists",
                format!("{name} has a key already. Choose another name for a new key."),
            ));
        }
        let key = Key::make(&path)?;
        let spki = key.spki();
        let record = object([
            ("key", word(raw_digest(&spki).as_str())),
            ("member", word(name)),
            ("roles", Json::List(Vec::new())),
            ("alg", word("ed25519")),
            ("public_key", word(base64url(&spki))),
            ("protection", word("software")),
            ("rp_id", Json::Null),
            ("until", Json::Null),
        ]);
        self.save_member(&record)?;
        Ok(record)
    }

    /// Gives a member a role, so that their key counts for it.
    pub(crate) fn give_role(&self, member: &str, role: &str) -> Result<(), Fail> {
        let _held = self.hold()?;
        for mut record in self.members()? {
            if text(&record, "member") != member {
                continue;
            }
            let mut roles: Vec<String> = list(&record, "roles")
                .iter()
                .filter_map(|one| as_text(one).map(str::to_owned))
                .collect();
            roles.push(role.to_owned());
            roles.sort();
            roles.dedup();
            if let Json::Object(all) = &mut record {
                all.insert(
                    "roles".to_owned(),
                    Json::List(roles.into_iter().map(word).collect()),
                );
            }
            return self.save_member(&record);
        }
        Err(Fail::new(
            "unknown_member",
            format!("There is no member {member} here. Make their key with: key new {member}"),
        ))
    }

    pub(crate) fn member_key(&self, member: &str) -> Result<Key, Fail> {
        let known = if is_plain_name(member) {
            Key::read(&self.place("members").join(format!("{member}.key")))?
        } else {
            None
        };
        known.ok_or_else(|| Fail::named("unknown_key"))
    }

    fn bound_at(&self, package: &str) -> PathBuf {
        let name = package.trim_start_matches("sha256:");
        self.place("bindings").join(format!("{name}.json"))
    }

    /// The packages of a module that were ever bound here.
    pub(crate) fn packages(&self, module: &str) -> Result<Vec<String>, Fail> {
        let folder = self.place("bindings");
        let failed = |e: std::io::Error| Fail::storage(folder.display(), &e);
        let mut all = Vec::new();
        for entry in fs::read_dir(&folder).map_err(failed)? {
            let path = entry.map_err(failed)?.path();
            if path.extension().is_some_and(|kind| kind == "json")
                && let Some(name) = path.file_stem().and_then(|name| name.to_str())
                && let Some(saved) = load(&path)?
                && as_text(get(&saved, "module")).is_none_or(|of| of == module)
            {
                all.push(format!("sha256:{name}"));
            }
        }
        Ok(all)
    }

    pub(crate) fn bound(&self, package: &str) -> Result<Option<Bound>, Fail> {
        Ok(load(&self.bound_at(package))?.map(|saved| Bound {
            binding: get(&saved, "binding").clone(),
            tariff: match get(&saved, "tariff") {
                Json::Null => None,
                tariff => Some(tariff.clone()),
            },
            paths: members(get(&saved, "paths"))
                .filter_map(|(name, path)| Some((name.to_owned(), as_text(path)?.to_owned())))
                .collect(),
        }))
    }

    pub(crate) fn save_bound(
        &self,
        package: &str,
        module: &str,
        bound: &Bound,
    ) -> Result<(), Fail> {
        let paths = bound.paths.iter();
        let paths = paths.map(|(name, path)| (name.clone(), word(path)));
        let saved = object([
            ("binding", bound.binding.clone()),
            ("module", word(module)),
            ("tariff", bound.tariff.clone().unwrap_or(Json::Null)),
            ("paths", Json::Object(paths.collect())),
        ]);
        put(&self.bound_at(package), saved.to_canonical().as_bytes())
    }

    /// Puts a value into the key store under a name that `vault:NAME` gives.
    pub(crate) fn keep_secret(&self, name: &str, value: &str) -> Result<(), Fail> {
        let kept = self.keys.keep(&of_secret(name)?, value.as_bytes())?;
        if kept.is_some_and(|kept| kept.expose() == value.as_bytes()) {
            Ok(())
        } else {
            Err(Fail::named("secret_not_kept"))
        }
    }

    /// Says where the value of an entry of the safe is found: `env:NAME`,
    /// `file:PATH` or `vault:NAME`.
    pub(crate) fn save_secret(&self, entry: &str, from: &str) -> Result<(), Fail> {
        let _held = self.hold()?;
        let path = self.place("secrets.json");
        let mut all: BTreeMap<String, Json> = match load(&path)? {
            Some(Json::Object(all)) => all,
            _ => BTreeMap::new(),
        };
        all.insert(entry.to_owned(), word(from));
        put(&path, Json::Object(all).to_canonical().as_bytes())
    }

    /// Where the value of an entry is found, and never the value.
    pub(crate) fn secret_place(&self, entry: &str) -> Result<String, Fail> {
        let all = load(&self.place("secrets.json"))?.unwrap_or(Json::Null);
        Ok(text(&all, entry).to_owned())
    }

    /// The value in an entry of the safe. It is given to nobody but the
    /// engine and the adapter that the binding names. A refusal says what is
    /// wrong with the place, and never the value.
    pub(crate) fn secret(&self, entry: &str) -> Result<String, Fail> {
        self.secret_from(entry, &self.secret_place(entry)?)
    }

    /// The same from a place that is not kept yet.
    pub(crate) fn secret_from(&self, entry: &str, from: &str) -> Result<String, Fail> {
        let value = self.value(entry, from)?;
        let is_key = value.bytes().all(|byte| byte.is_ascii_graphic());
        if entry.starts_with("model.") && !is_key {
            return Err(no_value(
                entry,
                "it holds a space or another character that no key of a service has. The service was not asked. Store the key again without it.",
            ));
        }
        Ok(value)
    }

    fn value(&self, entry: &str, from: &str) -> Result<String, Fail> {
        let refuse = |why: &str| Err(no_value(entry, why));
        if let Some(name) = from.strip_prefix("env:") {
            return match std::env::var(name) {
                Ok(value) if !value.is_empty() => Ok(value),
                _ => refuse(&format!(
                    "the variable {name} is not set here, or is empty. Set it and try again."
                )),
            };
        }
        if let Some(name) = from.strip_prefix("vault:") {
            let kept = self.keys.get(&of_secret(name)?)?;
            let kept = kept.map(|kept| String::from_utf8(kept.expose().to_vec()));
            return match kept {
                Some(Ok(value)) => Ok(value),
                Some(Err(_)) => refuse(&format!(
                    "the entry {name} of the key store is no text. Set it again with: secret set {name}"
                )),
                None => refuse(&format!(
                    "the key store has no entry {name}. Set it with: secret set {name}"
                )),
            };
        }
        let Some(path) = from.strip_prefix("file:") else {
            return refuse("no place is known for it. Bind the program again with --secret.");
        };
        let value = match fs::read_to_string(path) {
            Ok(value) => value,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return refuse(&format!("there is no file {path}."));
            }
            Err(error) => return refuse(&format!("the file {path} cannot be read: {error}.")),
        };
        match readers(Path::new(path)) {
            Readers::Own => {}
            Readers::Others => {
                return refuse(&format!(
                    "other accounts can read the file {path}. Leave it to your account alone: {}",
                    how(Path::new(path))
                ));
            }
            Readers::Unknown => {
                return refuse(&format!(
                    "it cannot be told which accounts can read the file {path}."
                ));
            }
        }
        match value.trim_end_matches(['\r', '\n']) {
            "" => refuse(&format!("the file {path} is empty.")),
            value => Ok(value.to_owned()),
        }
    }

    /// Keeps the recorded answers of a model and gives their digest, which is
    /// the revision of that model.
    pub(crate) fn keep_answers(&self, answers: &Json) -> Result<String, Fail> {
        let bytes = answers.to_canonical().into_bytes();
        let digest = raw_digest(&bytes).as_str().to_owned();
        put(&self.answers_at(&digest), &bytes)?;
        Ok(digest)
    }

    fn answers_at(&self, digest: &str) -> PathBuf {
        let name = digest.trim_start_matches("sha256:");
        self.place("answers").join(format!("{name}.json"))
    }

    pub(crate) fn answers(&self, digest: &str) -> Option<Json> {
        let answers = load(&self.answers_at(digest)).ok()??;
        let found = raw_digest(answers.to_canonical().as_bytes());
        (found.as_str() == digest).then_some(answers)
    }

    /// What a person wrote into `settings.json`. Some editors begin a file with
    /// a byte order mark.
    fn own_settings(&self) -> Result<Json, Fail> {
        let path = self.place("settings.json");
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Json::Null),
            Err(error) => return Err(Fail::storage(path.display(), &error)),
        };
        let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        Json::read_located(text).map_err(|(_, at)| {
            let before = text.get(..at).unwrap_or(text);
            let line = before.split(|byte| *byte == b'\n').count();
            let told = format!(
                "{} is no valid JSON: look at line {line}. The whole file stands in one pair of braces, with a comma between two members and none after the last. docs/cli-1.0.md shows one.",
                path.display()
            );
            Fail::new("settings", told)
        })
    }

    /// The place of `settings.json`, and its whole text once data up to a class
    /// may go to a provider.
    pub(crate) fn letting(&self, provider: &str, class: &str) -> Result<(PathBuf, String), Fail> {
        let mut own = match self.own_settings()? {
            Json::Object(own) => own,
            _ => BTreeMap::new(),
        };
        let mut classes = match own.remove("model_classes") {
            Some(Json::Object(classes)) => classes,
            _ => BTreeMap::new(),
        };
        classes.insert(provider.to_owned(), word(class));
        own.insert("model_classes".to_owned(), Json::Object(classes));
        let text = Json::Object(own).to_canonical();
        Ok((self.place("settings.json"), text))
    }

    /// How the network is reached.
    pub(crate) fn network(&self) -> Result<Network, Fail> {
        let own = self.own_settings()?;
        network::read(get(&own, "network")).map_err(|what| wrong(&what))
    }

    /// Whether data up to a class may go to a provider.
    pub(crate) fn lets(&self, provider: &str, class: Class) -> Result<bool, Fail> {
        let own = self.own_settings()?;
        let classes = classes(get(&own, "model_classes")).map_err(|what| wrong(&what))?;
        Ok(classes.get(provider).is_some_and(|most| class <= *most))
    }

    /// The lira for a dollar that a person gave last.
    pub(crate) fn rate(&self) -> Result<Option<Json>, Fail> {
        load(&self.place("rate.json"))
    }

    pub(crate) fn save_rate(&self, rate: &Json) -> Result<(), Fail> {
        let _held = self.hold()?;
        put(&self.place("rate.json"), rate.to_canonical().as_bytes())
    }

    /// The settings of this computer, from `settings.json`.
    pub(crate) fn settings(&self, worker: &str) -> Result<Settings, Fail> {
        let own = self.own_settings()?;
        let known = [
            "answer_within_hours",
            "assurance",
            "language",
            "model_classes",
            "network",
            "retention_days",
        ];
        if let Some((name, _)) = members(&own).find(|(name, _)| !known.contains(name)) {
            return Err(wrong(&format!("{name:?} is not a setting")));
        }
        let count = |name: &str| match get(&own, name) {
            Json::Null => Ok(None),
            _ => int(&own, name)
                .filter(|n| (1..=36_500).contains(n))
                .map(Some)
                .ok_or_else(|| wrong(&format!("{name} is no whole number from 1 to 36500"))),
        };
        network::read(get(&own, "network")).map_err(|what| wrong(&what))?;
        classes(get(&own, "model_classes")).map_err(|what| wrong(&what))?;
        let assurance = match get(&own, "assurance") {
            Json::Null => None,
            json => Some(Assurance::read(json).map_err(|_| wrong("assurance has another shape"))?),
        };
        Ok(Settings {
            locale: mandate_card::LOCALE.to_owned(),
            keys: self.members()?,
            origin: None,
            answer_within: count("answer_within_hours")?.map(|n| n.saturating_mul(3_600_000)),
            sees: BTreeMap::new(),
            assurance,
            retention_days: count("retention_days")?,
            uncounted: self.uncounted()?,
            worker: worker.to_owned(),
        })
    }

    /// The language of the words that readers and writers add to files.
    pub(crate) fn language(&self) -> mandate_files::Language {
        let own = self.own_settings().ok();
        match own.as_ref().map(|own| text(own, "language")) {
            Some("tr") => mandate_files::Language::Tr,
            _ => mandate_files::Language::En,
        }
    }

    fn write_at(&self, key: &str) -> PathBuf {
        let name = raw_digest(key.as_bytes()).as_str().replace("sha256:", "");
        self.place("writes").join(format!("{name}.json"))
    }

    /// Notes which file is about to be written, so that a person can be told
    /// after a crash whether it is there.
    pub(crate) fn note_write(
        &self,
        folder: &str,
        plan: &mandate_host::files::Plan,
    ) -> Result<(), Fail> {
        let note = object([
            ("bytes", number(plan.bytes)),
            ("digest", word(plan.digest.as_str())),
        ]);
        let key = format!("{folder}\n{}", plan.name);
        put(&self.write_at(&key), note.to_canonical().as_bytes())
    }

    pub(crate) fn noted_write(
        &self,
        folder: &str,
        name: &str,
    ) -> Option<mandate_host::files::Plan> {
        let note = load(&self.write_at(&format!("{folder}\n{name}"))).ok()??;
        Some(mandate_host::files::Plan {
            name: name.to_owned(),
            digest: mandate_lang::canonical::Digest::parse(text(&note, "digest"))?,
            bytes: u64::try_from(int(&note, "bytes")?).ok()?,
        })
    }
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;
