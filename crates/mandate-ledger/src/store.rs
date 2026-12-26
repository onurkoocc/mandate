use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};

use crate::bytes::{hex, raw_digest, spki, time_text};
use crate::place::refuse_network;
use crate::seal::{self, Access, SEALED_SECRET, Seal};
use crate::{Error, Host};

pub(crate) const APPLICATION: i64 = 0x4d44_5431;
pub(crate) const VERSION: i64 = 2;
const PAUSE: Duration = Duration::from_millis(20);

const TABLES: &str = "
CREATE TABLE ledger (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    id TEXT NOT NULL,
    key TEXT NOT NULL,
    secret BLOB NOT NULL CHECK (length(secret) IN (32, 72)),
    sig BLOB NOT NULL,
    created_at TEXT NOT NULL,
    erasures INTEGER NOT NULL DEFAULT 0,
    vacuumed INTEGER NOT NULL DEFAULT 0,
    cleared INTEGER NOT NULL DEFAULT 0,
    halted INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE package (
    digest TEXT PRIMARY KEY,
    document TEXT NOT NULL,
    program TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE binding (
    digest TEXT PRIMARY KEY,
    document TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE run (
    run TEXT PRIMARY KEY,
    package TEXT NOT NULL REFERENCES package (digest),
    state TEXT NOT NULL,
    revision INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    head TEXT NOT NULL,
    written INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX run_state ON run (state);
CREATE TABLE event (
    run TEXT NOT NULL REFERENCES run (run),
    seq INTEGER NOT NULL,
    type TEXT NOT NULL,
    hash TEXT NOT NULL UNIQUE,
    body TEXT NOT NULL,
    sig BLOB,
    PRIMARY KEY (run, seq)
) STRICT, WITHOUT ROWID;
CREATE INDEX event_claim ON event (json_extract(body, '$.data.operation'))
    WHERE type IN ('operation_claimed', 'operation_taken_over');
CREATE TABLE payload (
    id INTEGER PRIMARY KEY,
    digest TEXT NOT NULL UNIQUE,
    purpose TEXT NOT NULL,
    class TEXT NOT NULL,
    body BLOB,
    erased INTEGER NOT NULL DEFAULT 0,
    CHECK (erased = (body IS NULL))
) STRICT;
CREATE TABLE citation (
    digest TEXT NOT NULL REFERENCES payload (digest),
    run TEXT NOT NULL REFERENCES run (run),
    PRIMARY KEY (digest, run)
) STRICT, WITHOUT ROWID;
CREATE TABLE decision (
    id TEXT PRIMARY KEY,
    envelope TEXT NOT NULL,
    sig BLOB NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE evidence (
    id TEXT PRIMARY KEY,
    record TEXT NOT NULL,
    sig BLOB NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE approval (
    id INTEGER PRIMARY KEY,
    package TEXT NOT NULL,
    binding TEXT NOT NULL,
    decision TEXT NOT NULL UNIQUE REFERENCES decision (id)
) STRICT;
CREATE INDEX approval_package ON approval (package);
CREATE TABLE offer (
    digest TEXT PRIMARY KEY REFERENCES payload (digest),
    run TEXT REFERENCES run (run),
    about TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE operation (
    operation TEXT PRIMARY KEY,
    run TEXT NOT NULL REFERENCES run (run),
    command TEXT NOT NULL,
    event TEXT NOT NULL REFERENCES event (hash),
    params TEXT NOT NULL REFERENCES payload (digest),
    state TEXT NOT NULL,
    receipt TEXT REFERENCES payload (digest)
) STRICT, WITHOUT ROWID;
CREATE TABLE lease (
    run TEXT PRIMARY KEY REFERENCES run (run),
    fence INTEGER NOT NULL,
    holder TEXT,
    beat INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE reservation (
    run TEXT NOT NULL REFERENCES run (run),
    command TEXT NOT NULL,
    attempt INTEGER NOT NULL,
    state TEXT NOT NULL,
    reserved TEXT NOT NULL,
    cost TEXT,
    PRIMARY KEY (run, command, attempt)
) STRICT, WITHOUT ROWID;
";

pub(crate) struct Identity {
    pub(crate) id: String,
    pub(crate) key: String,
    /// Nothing when the key is lost.
    pub(crate) secret: Option<[u8; 32]>,
}

/// A connection with every setting that belongs to the connection and not to
/// the file.
pub(crate) fn connect(path: &Path, wait: Duration) -> Result<Connection, Error> {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    refuse_network(folder)?;
    let found = std::fs::symlink_metadata(path).map_err(|_| Error::NoLedger)?;
    if found.file_type().is_symlink() {
        let real = path.canonicalize().map_err(|_| Error::NoLedger)?;
        refuse_network(real.parent().unwrap_or(folder))?;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(wait)?;
    if conn.is_readonly("main")? {
        return Err(Error::ReadOnly);
    }
    conn.execute_batch(
        "PRAGMA synchronous = FULL; PRAGMA secure_delete = ON; PRAGMA temp_store = MEMORY;
         PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON;
         PRAGMA mmap_size = 0; PRAGMA journal_size_limit = 4194304;",
    )?;
    Ok(conn)
}

/// The folder and the empty file, which only the account may read.
pub(crate) fn make_file(path: &Path) -> Result<(), Error> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(path) {
        Ok(_) => Ok(()),
        Err(error) => match error.kind() {
            std::io::ErrorKind::AlreadyExists => Ok(()),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
                Err(Error::ReadOnly)
            }
            std::io::ErrorKind::StorageFull => Err(Error::DiskFull),
            _ => Err(Error::Storage(error.to_string())),
        },
    }
}

fn setting<T: rusqlite::types::FromSql>(conn: &Connection, name: &str) -> Result<T, Error> {
    Ok(conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?)
}

/// Refuses a file that other accounts may read or write. On Windows
/// that is left to the caller.
pub(crate) fn refuse_shared(path: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    {
        let found = std::fs::metadata(path).map_err(|_| Error::NoLedger)?;
        if std::os::unix::fs::MetadataExt::mode(&found) & 0o077 != 0 {
            return Err(Error::NotPrivate);
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Whether the file is a ledger. `false` when it is empty. It is one look:
/// another process may be making the tables.
pub(crate) fn is_made(conn: &Connection) -> Result<bool, Error> {
    if !conn.is_autocommit() {
        return look(conn);
    }
    conn.execute_batch("BEGIN")?;
    let found = look(conn);
    let ended = conn.execute_batch("ROLLBACK");
    let found = found?;
    ended?;
    Ok(found)
}

fn look(conn: &Connection) -> Result<bool, Error> {
    let application: i64 = setting(conn, "application_id")?;
    let version: i64 = setting(conn, "user_version")?;
    if (application, version) == (APPLICATION, VERSION) {
        return Ok(true);
    }
    if (application, version) == (APPLICATION, 1) {
        return Err(Error::OldLedger);
    }
    let tables: i64 = conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
    if (application, version, tables) == (0, 0, 0) {
        Ok(false)
    } else {
        Err(Error::NotALedger)
    }
}

/// The write-ahead log. Changing to it does not always wait for others, so
/// the wait is here.
pub(crate) fn write_ahead(conn: &Connection, wait: Duration) -> Result<(), Error> {
    let start = Instant::now();
    loop {
        let mode = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0));
        match mode.map_err(Error::from) {
            Ok(mode) if mode == "wal" => break,
            Ok(mode) => return Err(Error::Storage(format!("journal mode {mode}"))),
            Err(Error::Busy) if start.elapsed() < wait => std::thread::sleep(PAUSE),
            Err(error) => return Err(error),
        }
    }
    if setting::<i64>(conn, "synchronous")? != 2 || setting::<i64>(conn, "secure_delete")? != 1 {
        return Err(Error::Storage("a setting was not taken".to_owned()));
    }
    Ok(())
}

pub(crate) fn draw_id(host: &dyn Host) -> Result<String, Error> {
    let id = host.random().ok_or(Error::Host("no_random"))?;
    Ok(format!("ldg_{}", hex(&id).get(..32).unwrap_or_default()))
}

/// Takes the lock of the only writer. SQLite gives it to whoever asks at the
/// right moment and not to who waits the longest, so on a slow disk a wait can
/// end though the lock was free many times. It starts again when another
/// process has stored something since.
pub(crate) fn begin_write(conn: &Connection) -> Result<(), Error> {
    loop {
        let before: i64 = setting(conn, "data_version")?;
        match conn.execute_batch("BEGIN IMMEDIATE").map_err(Error::from) {
            Err(Error::Busy) if setting::<i64>(conn, "data_version")? != before => {}
            begun => return begun,
        }
    }
}

/// Makes the tables and the identity. `false` when another process just did.
pub(crate) fn make_tables(
    conn: &Connection,
    host: &dyn Host,
    id: &str,
    seal: &Seal,
) -> Result<bool, Error> {
    let secret = host.random().ok_or(Error::Host("no_random"))?;
    let secret = seal.close(&seal::of_secret(id), secret.to_vec())?;
    let sig = sign_identity(host, id, &secret)?;
    let key = raw_digest(&spki(&host.public_key()));
    let at = time_text(host.now())?;
    begin_write(conn)?;
    let make = || {
        if is_made(conn)? {
            return Ok(false);
        }
        conn.execute_batch(TABLES)?;
        conn.execute(
            "INSERT INTO ledger (one, id, key, secret, sig, created_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            (id, key, &secret, &sig[..], at),
        )?;
        let marks =
            format!("PRAGMA application_id = {APPLICATION}; PRAGMA user_version = {VERSION}");
        conn.execute_batch(&marks)?;
        Ok(true)
    };
    let made = make().and_then(|made| {
        conn.execute_batch("COMMIT")?;
        Ok(made)
    });
    if made.is_err() && !conn.is_autocommit() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    made
}

/// The ledger key also signs the id and the secret as it is stored: with a
/// damaged secret the operations of earlier runs would not be found again, and
/// a damaged one must not look like a lost key.
fn sign_identity(host: &dyn Host, id: &str, secret: &[u8]) -> Result<[u8; 64], Error> {
    let message = format!("ledger identity\n{id}\n{}", raw_digest(secret));
    let sig = host.sign(message.as_bytes());
    sig.ok_or(Error::Host("no_signature"))
}

/// The id of the ledger and whether it is sealed, both unproven.
pub(crate) fn standing(conn: &Connection) -> Result<(String, bool), Error> {
    let find = "SELECT id, length(secret) = 72 FROM ledger";
    let (id, sealed) = conn.query_row(find, [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok((id, sealed))
}

pub(crate) fn identity(
    conn: &Connection,
    host: &dyn Host,
    access: Access<'_>,
) -> Result<(Identity, Seal), Error> {
    type Row = (String, String, Vec<u8>, Vec<u8>);
    let find = "SELECT id, key, secret, sig FROM ledger";
    let (id, key, secret, sig): Row = conn.query_row(find, [], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    if key != raw_digest(&spki(&host.public_key())) {
        return Err(Error::ForeignKey);
    }
    let broken = || Error::broken("", 0, "ledger_identity");
    if sign_identity(host, &id, &secret)?[..] != sig[..] {
        return Err(broken());
    }
    match (access, secret.len() == SEALED_SECRET) {
        (Access::Plain, true) => return Err(Error::KeyNeeded),
        (Access::Key(_) | Access::KeyLost, false) => return Err(Error::NotSealed),
        _ => {}
    }
    let seal = Seal::of(access);
    let secret = if seal.is_lost() {
        None
    } else {
        let opened = seal.open(&seal::of_secret(&id), secret)?;
        let opened = opened.ok_or(Error::KeyLost)?;
        Some(opened.try_into().map_err(|_| broken())?)
    };
    Ok((Identity { id, key, secret }, seal))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    thread_local! {
        static OTHER: RefCell<Option<Connection>> = const { RefCell::new(None) };
        static COMMITS: Cell<u32> = const { Cell::new(0) };
        static ASKED: Cell<u32> = const { Cell::new(0) };
    }

    /// Stands for a wait that ends each time while the other has the lock. As
    /// long as it has commits left it wrote once and took the lock again.
    fn wait(_: i32) -> bool {
        ASKED.set(ASKED.get().saturating_add(1));
        let Some(left) = COMMITS.get().checked_sub(1) else {
            return false;
        };
        COMMITS.set(left);
        OTHER.with_borrow(|other| {
            let again = if left == 0 { "" } else { "BEGIN IMMEDIATE" };
            let write = format!("INSERT INTO t VALUES (1); COMMIT; {again}");
            other.as_ref().unwrap().execute_batch(&write).unwrap();
        });
        false
    }

    fn begun(name: &str, commits: u32) -> (Result<(), Error>, u32) {
        let name = format!("mandate-ledger-wait-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.db");
        let other = Connection::open(&path).unwrap();
        let start = "PRAGMA journal_mode = WAL; CREATE TABLE t (n INTEGER); BEGIN IMMEDIATE";
        other.execute_batch(start).unwrap();
        OTHER.set(Some(other));
        COMMITS.set(commits);
        ASKED.set(0);
        let mut conn = Connection::open(&path).unwrap();
        conn.busy_handler(Some(wait)).unwrap();
        let begun = begin_write(&conn);
        drop(conn);
        OTHER.set(None);
        let _ = std::fs::remove_dir_all(&folder);
        (begun, ASKED.get())
    }

    #[test]
    fn a_writer_waits_on_as_long_as_others_write() {
        assert_eq!(begun("on", 3), (Ok(()), 3));
    }

    #[test]
    fn a_writer_gives_up_when_nobody_wrote_during_its_wait() {
        assert_eq!(begun("up", 0), (Err(Error::Busy), 1));
    }
}
