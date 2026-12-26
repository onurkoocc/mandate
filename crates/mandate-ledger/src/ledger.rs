use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;

use crate::bytes::{base64url, object, spki, time_text, word};
use crate::seal::{Access, Key, Seal};
use crate::store::{self, Identity};
use crate::tx::Tx;
use crate::{Error, Host, Moment, Run};

/// How long a connection waits while no other writer stores anything. The time a dead process
/// keeps its lock has no bound that is known, so the wait is generous.
pub const BUSY_WAIT: Duration = Duration::from_secs(20);

/// The first SQLite without the fault that can damage a write-ahead log that
/// several processes share, 3.51.3.
pub const OLDEST_SQLITE: i32 = 3_051_003;

/// What a file says of itself before it is opened. Opening it proves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// The id of the ledger, under which the caller finds its key.
    pub id: String,
    /// Whether its payloads are sealed.
    pub sealed: bool,
}

/// A ledger in one file, open in this process. Other processes may have it
/// open at the same time.
pub struct Ledger<'h> {
    pub(crate) conn: Connection,
    pub(crate) host: &'h dyn Host,
    pub(crate) identity: Identity,
    seal: Seal,
    runs: BTreeMap<String, Run>,
    lost: bool,
}

impl std::fmt::Debug for Ledger<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ledger")
            .field("id", &self.identity.id)
            .finish_non_exhaustive()
    }
}

impl<'h> Ledger<'h> {
    /// Which ledger is at a path, and whether it needs a key.
    ///
    /// # Errors
    ///
    /// [`Error::NoLedger`] when there is none, and [`Error::OldLedger`].
    pub fn standing(path: &Path) -> Result<Standing, Error> {
        let conn = store::connect(path, BUSY_WAIT)?;
        if !store::is_made(&conn)? {
            return Err(Error::NoLedger);
        }
        let (id, sealed) = store::standing(&conn)?;
        Ok(Standing { id, sealed })
    }

    /// Opens a ledger that is not sealed. The rows of the operations, leases and
    /// reservations are not compared with the events here: a runtime calls
    /// [`Ledger::check`] when it starts.
    ///
    /// # Errors
    ///
    /// [`Error::NoLedger`] when there is none: a wrong path must not make a
    /// second ledger, which would not know what the first one sent.
    /// [`Error::NotPrivate`] when other accounts may use the file.
    /// [`Error::KeyNeeded`] when the ledger is sealed.
    pub fn open(path: &Path, host: &'h dyn Host) -> Result<Ledger<'h>, Error> {
        Ledger::open_waiting(path, host, BUSY_WAIT)
    }

    /// Opens the ledger with another wait for busy writers.
    ///
    /// # Errors
    ///
    /// Those of [`Ledger::open`].
    pub fn open_waiting(
        path: &Path,
        host: &'h dyn Host,
        wait: Duration,
    ) -> Result<Ledger<'h>, Error> {
        Ledger::open_as(path, host, Access::Plain, wait)
    }

    /// Opens a ledger of either kind.
    ///
    /// # Errors
    ///
    /// Those of [`Ledger::open`]. [`Error::KeyLost`] when the key is not the
    /// one of this ledger, and [`Error::NotSealed`] when it has none: a plain
    /// file never passes for a sealed one.
    pub fn open_as(
        path: &Path,
        host: &'h dyn Host,
        access: Access<'_>,
        wait: Duration,
    ) -> Result<Ledger<'h>, Error> {
        if rusqlite::version_number() < OLDEST_SQLITE {
            return Err(Error::OldSqlite);
        }
        let conn = store::connect(path, wait)?;
        if !store::is_made(&conn)? {
            return Err(Error::NoLedger);
        }
        store::refuse_shared(path)?;
        store::write_ahead(&conn, wait)?;
        let (identity, seal) = store::identity(&conn, host, access)?;
        let mut ledger = Ledger {
            conn,
            host,
            identity,
            seal,
            runs: BTreeMap::new(),
            lost: false,
        };
        match ledger.scrub() {
            Ok(_) | Err(Error::Busy | Error::DiskFull) => Ok(ledger),
            Err(error) => Err(error),
        }
    }

    /// Makes a ledger that is not sealed, or opens the one that is there. Only the
    /// account may read the new file; on Windows it has the permissions of
    /// its folder, so the folder has to be private.
    ///
    /// # Errors
    ///
    /// [`Error::NotALedger`] when another file is there, and
    /// [`Error::NotPrivate`] when other accounts may use the one that is.
    pub fn create(path: &Path, host: &'h dyn Host) -> Result<Ledger<'h>, Error> {
        if let Some(conn) = Ledger::prepare(path)? {
            let id = store::draw_id(host)?;
            store::make_tables(&conn, host, &id, &Seal::Plain)?;
        }
        Ledger::open(path, host)
    }

    /// Makes a sealed ledger with a new key. `keep` gets the id of the ledger
    /// and the key, stores the key under that id, reads it from the store
    /// again and gives back what it read. Nothing is written until that is the
    /// same key: some stores take a key and do not return it. When `keep`
    /// fails, the name it gives is the reason.
    ///
    /// A key that was kept and is of no ledger afterwards, because another
    /// process was first or this one died, is left to the caller.
    ///
    /// # Errors
    ///
    /// [`Error::LedgerExists`] when there is a ledger at the path, of either
    /// kind: its payloads never get another key. `payload_key_not_kept` when
    /// `keep` gives back another key. Otherwise those of [`Ledger::create`].
    pub fn create_sealed(
        path: &Path,
        host: &'h dyn Host,
        keep: impl FnOnce(&str, &Key) -> Result<Key, &'static str>,
    ) -> Result<Ledger<'h>, Error> {
        let Some(conn) = Ledger::prepare(path)? else {
            return Err(Error::LedgerExists);
        };
        let id = store::draw_id(host)?;
        let drawn = Key::draw()?;
        let kept = keep(&id, &drawn).map_err(Error::Host)?;
        if kept.expose() != drawn.expose() {
            return Err(Error::Host("payload_key_not_kept"));
        }
        let access = Access::Key(&kept);
        if !store::make_tables(&conn, host, &id, &Seal::of(access))? {
            return Err(Error::LedgerExists);
        }
        drop(conn);
        Ledger::open_as(path, host, access, BUSY_WAIT)
    }

    /// A connection to a file that is to become a ledger, or `None` when it is
    /// one.
    fn prepare(path: &Path) -> Result<Option<Connection>, Error> {
        if rusqlite::version_number() < OLDEST_SQLITE {
            return Err(Error::OldSqlite);
        }
        store::make_file(path)?;
        let conn = store::connect(path, BUSY_WAIT)?;
        if store::is_made(&conn)? {
            return Ok(None);
        }
        store::refuse_shared(path)?;
        store::write_ahead(&conn, BUSY_WAIT)?;
        Ok(Some(conn))
    }

    /// The id of the ledger.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.identity.id
    }

    /// The id of the ledger's key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.identity.key
    }

    /// Whether the payloads are sealed.
    #[must_use]
    pub fn is_sealed(&self) -> bool {
        !matches!(self.seal, Seal::Plain)
    }

    /// The public key as a trust document has it, SPKI in base64url.
    #[must_use]
    pub fn public_key(&self) -> String {
        base64url(&spki(&self.host.public_key()))
    }

    fn begin(&mut self, writes: bool) -> Result<(String, i64), Error> {
        if self.lost {
            return Err(Error::Unanswered);
        }
        if writes {
            store::begin_write(&self.conn)?;
        } else {
            self.conn.execute_batch("BEGIN")?;
        }
        let now = self.host.now();
        match time_text(now) {
            Ok(at) => Ok((at, now)),
            Err(error) => {
                self.undo();
                Err(error)
            }
        }
    }

    fn undo(&mut self) {
        self.runs.clear();
        if !self.conn.is_autocommit() && self.conn.execute_batch("ROLLBACK").is_err() {
            self.lost = true;
        }
    }

    /// Reads from one snapshot of the ledger.
    ///
    /// # Errors
    ///
    /// The error of the closure, or that of the ledger.
    pub fn read<T>(
        &mut self,
        look: impl FnOnce(&mut Tx<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let (at, now) = self.begin(false)?;
        let mut tx = Tx::new(self.parts(), at, now, false);
        let found = look(&mut tx).and_then(|found| tx.finish().map(|_| found));
        if found.is_err() {
            self.undo();
            return found;
        }
        self.conn.execute_batch("COMMIT")?;
        found
    }

    /// Writes in one transaction, which starts with the lock of the only
    /// writer; its time is read after the lock is there. When the closure or any call in it fails, nothing is stored.
    /// Nothing outside the ledger may be called in the closure.
    ///
    /// # Errors
    ///
    /// The first error of a call in the closure, that of the closure, or
    /// that of the commit. After [`Error::Unanswered`] open the ledger again
    /// and read what is stored. [`Error::KeyLost`] without the key.
    pub fn write<T>(
        &mut self,
        change: impl FnOnce(&mut Tx<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.seal.is_lost() {
            return Err(Error::KeyLost);
        }
        self.commit(change)
    }

    /// Asks one run to stop, or every run when none is named. A person has to be
    /// able to do this at any time, so it works without the key: it writes no
    /// payload. Whoever works on a run ends it before the next thing it sends.
    ///
    /// # Errors
    ///
    /// `unknown_run` and `run_ended`, or those of [`Ledger::write`] but for
    /// [`Error::KeyLost`].
    pub fn stop(&mut self, run: Option<&str>) -> Result<(), Error> {
        self.commit(|tx| {
            let Some(run) = run else {
                return tx.halt(true);
            };
            let known = tx.run(run)?;
            if known.state().is_end() {
                return Err(Error::refused("run_ended"));
            }
            if !known.is_stopping() {
                let data = object([("by", word("person"))]);
                tx.append(run, "cancel_requested", data)?;
            }
            Ok(())
        })
    }

    fn commit<T>(
        &mut self,
        change: impl FnOnce(&mut Tx<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let (at, now) = self.begin(true)?;
        let mut tx = Tx::new(self.parts(), at, now, true);
        let done = change(&mut tx).and_then(|done| tx.finish().map(|stored| (done, stored)));
        let (done, stored) = match done {
            Ok(done) => done,
            Err(error) => {
                self.undo();
                return Err(error);
            }
        };
        let types: Vec<&str> = stored
            .events
            .iter()
            .map(|(kind, _)| kind.as_str())
            .collect();
        if !self.host.commit(Moment::BeforeCommit, &types) {
            self.undo();
            return Err(Error::Stopped);
        }
        if let Err(error) = self.conn.execute_batch("COMMIT") {
            let hash = stored.events.last().map(|(_, hash)| hash.as_str());
            self.settle_commit(error.into(), hash)?;
        }
        if !self.host.commit(Moment::AfterCommit, &types) {
            return Err(Error::Stopped);
        }
        if stored.erased {
            match self.scrub() {
                Ok(_) | Err(Error::Busy | Error::DiskFull) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(done)
    }

    /// Like [`Ledger::write`], for a worker that holds the lease of a run:
    /// it is refused as `stale_lease` when the lease is another's, and the
    /// lease is fresh again after it.
    ///
    /// # Errors
    ///
    /// Those of [`Ledger::write`].
    pub fn write_held<T>(
        &mut self,
        run: &str,
        fence: i64,
        change: impl FnOnce(&mut Tx<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.write(|tx| {
            tx.hold(run, fence)?;
            change(tx)
        })
    }

    /// After a commit that failed: a transaction that was still open is not
    /// stored. Otherwise the last event is looked for. An error of the disk
    /// leaves open what a later start will find, so this connection ends.
    fn settle_commit(&mut self, error: Error, hash: Option<&str>) -> Result<(), Error> {
        self.runs.clear();
        if !self.conn.is_autocommit() {
            self.undo();
            return Err(error);
        }
        let known = hash.map(|hash| {
            let find = "SELECT EXISTS (SELECT 1 FROM event WHERE hash = ?1)";
            self.conn.query_row(find, [hash], |row| row.get(0))
        });
        match (known, &error) {
            (Some(Ok(true)), _) => Ok(()),
            (_, Error::DiskFull | Error::Busy | Error::ReadOnly) => Err(error),
            _ => {
                self.lost = true;
                Err(Error::Unanswered)
            }
        }
    }

    pub(crate) fn parts(&mut self) -> Parts<'_> {
        Parts {
            conn: &self.conn,
            host: self.host,
            identity: &self.identity,
            seal: &self.seal,
            runs: &mut self.runs,
        }
    }

    /// Clears what an erasure left in free pages and in the write-ahead log.
    /// It runs after every erasure and at every opening. `false` when a
    /// reader is in the way: the content is erased, but old bytes may still
    /// be in the files, and it has to be called again.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn scrub(&mut self) -> Result<bool, Error> {
        if self.lost {
            return Err(Error::Unanswered);
        }
        let count = |conn: &Connection, name: &str| {
            let find = format!("SELECT {name} FROM ledger");
            conn.query_row(&find, [], |row| row.get::<_, i64>(0))
        };
        let mark = |conn: &Connection, name: &str, to: i64| {
            conn.execute(&format!("UPDATE ledger SET {name} = max({name}, ?1)"), [to])
        };
        let erasures = count(&self.conn, "erasures")?;
        if count(&self.conn, "vacuumed")? < erasures {
            self.conn.execute_batch("VACUUM")?;
            mark(&self.conn, "vacuumed", erasures)?;
        }
        let vacuumed = count(&self.conn, "vacuumed")?;
        if count(&self.conn, "cleared")? < vacuumed {
            let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
            let busy: i64 = self.conn.query_row(checkpoint, [], |row| row.get(0))?;
            if busy != 0 {
                return Ok(false);
            }
            mark(&self.conn, "cleared", vacuumed)?;
        }
        Ok(count(&self.conn, "cleared")? >= erasures)
    }

    /// Reads the whole ledger: the file, every chain, every payload, and
    /// that the operations, leases and reservations are those of the events.
    ///
    /// # Errors
    ///
    /// [`Error::Broken`] with the first fault. [`Error::KeyLost`] when the
    /// ledger was opened without its key and everything but the content of the
    /// payloads was read and is whole.
    pub fn check(&mut self) -> Result<(), Error> {
        self.runs.clear();
        let found: String = self
            .conn
            .query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
        if found != "ok" {
            return Err(Error::broken("", 0, "damaged_file"));
        }
        self.read(|tx| tx.check())
    }
}

pub(crate) struct Parts<'a> {
    pub(crate) conn: &'a Connection,
    pub(crate) host: &'a dyn Host,
    pub(crate) identity: &'a Identity,
    pub(crate) seal: &'a Seal,
    pub(crate) runs: &'a mut BTreeMap<String, Run>,
}
