use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mandate_lang::canonical::Digest;

use super::{Source, resolved};
use crate::Refused;

/// How much a run may take in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The bytes of one file.
    pub file_bytes: u64,
    /// The bytes of one folder.
    pub folder_bytes: u64,
    /// The files and folders in one folder.
    pub entries: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            file_bytes: 256 << 20,
            folder_bytes: 1 << 30,
            entries: 10_000,
        }
    }
}

/// An input as it was when the run took it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frozen {
    /// The name of the file, without its folder.
    pub name: String,
    /// The raw digest of its bytes.
    pub digest: Digest,
    /// Its size.
    pub bytes: u64,
}

/// A folder as it was when the run took it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// Its files, by the bytes of their names.
    pub files: Vec<Frozen>,
    /// The names of the folders in it. They are not read, and are named here
    /// so that the run can say so.
    pub folders: Vec<String>,
}

/// What a stored file is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Data,
    Program,
}

/// The private folder with the copies.
#[derive(Clone, Debug)]
pub struct Store {
    folder: PathBuf,
}

pub(crate) fn storage(error: &std::io::Error) -> Refused {
    use std::io::ErrorKind;
    let reason = match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "no_space",
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "no_permission",
        _ => "storage",
    };
    Refused::new(reason, error.to_string())
}

const PART: &str = ".part";
const RUN: &str = ".run";
const LOCK: &str = "lock";
/// How long something without an owner is left alone. It is far longer than
/// the moments in which a new file has no lock yet, or no longer.
const LEFT_AFTER: Duration = Duration::from_secs(3600);

/// Makes something under a name that is not taken. An earlier process with the
/// number of this one may have left some.
fn make_new<T>(
    folder: &Path,
    kind: &str,
    make: impl Fn(&Path) -> std::io::Result<T>,
) -> Result<(PathBuf, T), Refused> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("{kind}-{}-{n}", std::process::id()));
        match make(&path) {
            Ok(made) => return Ok((path, made)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(storage(&error)),
        }
    }
}

/// Removes what processes that are gone have left in a folder. A living one
/// holds a lock. Where the disk has no locks, nothing is removed.
fn remove_leftovers(folder: &Path) {
    let is_old = |metadata: std::io::Result<Metadata>| {
        let changed = metadata.and_then(|m| m.modified()).ok();
        let age = changed.and_then(|changed| changed.elapsed().ok());
        age.is_some_and(|age| age > LEFT_AFTER)
    };
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let is = |kind| name.to_str().is_some_and(|name| name.starts_with(kind));
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let lock = if kind.is_file() && is(PART) {
            path.clone()
        } else if kind.is_dir() && is(RUN) {
            path.join(LOCK)
        } else {
            continue;
        };
        let is_left = match File::open(&lock) {
            Ok(file) => is_old(file.metadata()) && file.try_lock().is_ok(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => is_old(entry.metadata()),
            Err(_) => false,
        };
        if is_left && kind.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else if is_left {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// A folder of its own for one adapter, which goes away with it.
pub(crate) struct WorkFolder {
    path: PathBuf,
    lock: Option<File>,
}

impl WorkFolder {
    pub(crate) fn new(work: &Path) -> Result<WorkFolder, Refused> {
        remove_leftovers(work);
        let (path, ()) = make_new(work, RUN, |path| private(false).create(path))?;
        let mut folder = WorkFolder { path, lock: None };
        let lock = File::create_new(folder.path.join(LOCK)).map_err(|e| storage(&e))?;
        let _ = lock.try_lock();
        folder.lock = Some(lock);
        let inside = private(false).create(folder.inside());
        inside.map_err(|e| storage(&e))?;
        Ok(folder)
    }

    /// The empty folder in which the adapter starts.
    pub(crate) fn inside(&self) -> PathBuf {
        self.path.join("work")
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        self.lock = None;
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn private(recursive: bool) -> DirBuilder {
    let mut builder = DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder
}

/// Makes a folder that only this account can open; on Windows it has the
/// permissions of the folder that it is in.
pub(crate) fn private_folder(path: &Path) -> Result<PathBuf, Refused> {
    private(true).create(path).map_err(|e| storage(&e))?;
    let (real, name) = resolved(path)?;
    let metadata = real.symlink_metadata().map_err(|e| storage(&e))?;
    if metadata.file_type().is_symlink() {
        return Err(Refused::new("link", name));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| storage(&e))?;
        }
    }
    Ok(real)
}

struct Part {
    path: PathBuf,
    file: Option<File>,
}

impl Part {
    fn new(folder: &Path) -> Result<Part, Refused> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let (path, file) = make_new(folder, PART, |path| options.open(path))?;
        let _ = file.try_lock();
        Ok(Part {
            path,
            file: Some(file),
        })
    }

    fn become_file(mut self, target: &Path, kind: Kind) -> std::io::Result<()> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = if kind == Kind::Program { 0o500 } else { 0o400 };
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(mode))?;
        }
        #[cfg(windows)]
        let _ = kind;
        std::fs::rename(&self.path, target)
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        self.file = None;
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Store {
    /// Opens the private folder, and makes it when it is not there.
    ///
    /// # Errors
    ///
    /// `link` or `storage`.
    pub fn open(folder: &Path) -> Result<Store, Refused> {
        let folder = private_folder(folder)?;
        remove_leftovers(&folder);
        Ok(Store { folder })
    }

    /// Takes one file.
    ///
    /// # Errors
    ///
    /// A reason of the module's table.
    pub fn take_file(&self, path: &Path, limits: &Limits) -> Result<Frozen, Refused> {
        let source = Source::open(path)?;
        if source.size() > limits.file_bytes {
            return Err(Refused::new("input_size", source.name()));
        }
        self.keep(source, Kind::Data)
    }

    /// Takes every file that lies directly in a folder.
    ///
    /// # Errors
    ///
    /// A reason of the module's table. One link or device in the folder
    /// refuses the whole folder: nothing is left out in silence.
    pub fn take_folder(&self, path: &Path, limits: &Limits) -> Result<Folder, Refused> {
        let (real, name) = resolved(path)?;
        let entries = list(&real, &name, limits)?;
        let mut folder = Folder::default();
        let mut total = 0u64;
        for (entry, is_folder) in &entries {
            if *is_folder {
                folder.folders.push(entry.clone());
                continue;
            }
            let frozen = self.take_file(&real.join(entry), limits)?;
            total = total.saturating_add(frozen.bytes);
            if total > limits.folder_bytes {
                return Err(Refused::new("input_size", name));
            }
            folder.files.push(frozen);
        }
        if list(&real, &name, limits)? != entries {
            return Err(Refused::new("input_changed", name));
        }
        Ok(folder)
    }

    /// Where the copy lies, for an adapter that has to open it.
    #[must_use]
    pub fn path(&self, frozen: &Frozen) -> PathBuf {
        self.place(&frozen.digest, Kind::Data)
    }

    /// The bytes that the run took.
    ///
    /// # Errors
    ///
    /// `stored_changed` when the copy is gone or is another one.
    pub fn read(&self, frozen: &Frozen) -> Result<Vec<u8>, Refused> {
        let changed = || Refused::new("stored_changed", &frozen.name);
        let mut source = Source::open(&self.path(frozen)).map_err(|_| changed())?;
        if source.size() != frozen.bytes {
            return Err(changed());
        }
        match source.read() {
            Ok((digest, bytes)) if digest == frozen.digest => Ok(bytes),
            _ => Err(changed()),
        }
    }

    pub(crate) fn place(&self, digest: &Digest, kind: Kind) -> PathBuf {
        let hex = digest.as_str().trim_start_matches("sha256:");
        self.folder.join(if kind == Kind::Program {
            format!("{hex}{}", std::env::consts::EXE_SUFFIX)
        } else {
            hex.to_owned()
        })
    }

    pub(crate) fn keep(&self, mut source: Source, kind: Kind) -> Result<Frozen, Refused> {
        let mut part = Part::new(&self.folder)?;
        let digest = match part.file.as_mut() {
            Some(file) => source.copy(file)?,
            None => return Err(Refused::new("storage", source.name())),
        };
        let frozen = Frozen {
            name: source.name().to_owned(),
            digest,
            bytes: source.size(),
        };
        let place = self.place(&frozen.digest, kind);
        if !self.holds(&place, &frozen) {
            part.become_file(&place, kind).map_err(|e| storage(&e))?;
            sync_folder(&self.folder).map_err(|e| storage(&e))?;
        }
        Ok(frozen)
    }

    fn holds(&self, place: &Path, frozen: &Frozen) -> bool {
        Source::open(place).is_ok_and(|mut kept| {
            kept.size() == frozen.bytes && kept.digest().is_ok_and(|d| d == frozen.digest)
        })
    }
}

fn list(folder: &Path, name: &str, limits: &Limits) -> Result<Vec<(String, bool)>, Refused> {
    let unreadable = |error: std::io::Error| {
        let missing = error.kind() == std::io::ErrorKind::NotFound;
        Refused::new(
            if missing {
                "missing_input"
            } else {
                "unreadable"
            },
            name,
        )
    };
    let kind = folder.symlink_metadata().map_err(unreadable)?.file_type();
    if kind.is_symlink() {
        return Err(Refused::new("link", name));
    }
    if !kind.is_dir() {
        return Err(Refused::new("wrong_input", name));
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let Ok(entry_name) = entry.file_name().into_string() else {
            let shown = entry.file_name().to_string_lossy().into_owned();
            return Err(Refused::new("input_name", shown));
        };
        let kind = entry.file_type().map_err(unreadable)?;
        if kind.is_symlink() {
            return Err(Refused::new("link", entry_name));
        }
        if entries.len() >= limits.entries {
            return Err(Refused::new("input_count", name));
        }
        entries.push((entry_name, kind.is_dir()));
    }
    entries.sort();
    Ok(entries)
}

/// Makes a new name in a folder last. Windows has no such call for a folder.
pub(crate) fn sync_folder(folder: &Path) -> std::io::Result<()> {
    if cfg!(unix) {
        File::open(folder)?.sync_all()
    } else {
        Ok(())
    }
}
