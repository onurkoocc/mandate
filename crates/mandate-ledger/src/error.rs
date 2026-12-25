use std::fmt;

use rusqlite::ErrorCode;

/// Why the ledger did not do what it was asked. Nothing was written, except
/// with [`Error::Stopped`] and [`Error::Unanswered`], which say so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A rule forbids it. The name is the reason that `spec/v1/` gives.
    Refused(String),
    /// Another process held the ledger for longer than the wait, and none
    /// stored anything in that time.
    Busy,
    /// The disk is full.
    DiskFull,
    /// The file or its folder cannot be written.
    ReadOnly,
    /// There is no ledger at the path.
    NoLedger,
    /// The file is not a ledger, or one of a version this build does not know.
    NotALedger,
    /// Other accounts may read or write the file, which holds the secret of
    /// the ledger and the payloads.
    NotPrivate,
    /// The key of the host is not the key of this ledger.
    ForeignKey,
    /// The file is a ledger of a trial version, which is not carried over.
    OldLedger,
    /// There is a ledger at the path already, so no new key is made.
    LedgerExists,
    /// The payloads are sealed, and there is no key or not the one of this
    /// ledger. They are not erased.
    KeyLost,
    /// The payloads are sealed, and the ledger was opened without a word about
    /// a key.
    KeyNeeded,
    /// The payloads are not sealed, and the ledger was opened as if they were.
    NotSealed,
    /// The SQLite in this build is older than [`crate::OLDEST_SQLITE`].
    OldSqlite,
    /// The path is on a network drive, or it cannot be told that it is not.
    NetworkDrive(String),
    /// The random source, the signing key or the store of the payload key gave
    /// no answer or a wrong one.
    Host(&'static str),
    /// What is stored is damaged or was changed: in which run, at which event
    /// and by which reason.
    Broken {
        /// The run, or nothing when the damage is not in one run.
        run: String,
        /// The event, or 0.
        seq: i64,
        /// The reason.
        reason: String,
    },
    /// The host ordered the process to stop at a commit. After
    /// [`crate::Moment::AfterCommit`] the transaction is stored.
    Stopped,
    /// The commit failed in a way that does not tell whether it is stored.
    /// Open the ledger again and read.
    Unanswered,
    /// Another error of SQLite or of the file system.
    Storage(String),
}

impl Error {
    /// A name for the error, in the form of the reasons of `spec/v1/`.
    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Error::Refused(reason) | Error::Broken { reason, .. } => reason,
            Error::Busy => "ledger_busy",
            Error::DiskFull => "disk_full",
            Error::ReadOnly => "ledger_read_only",
            Error::NoLedger => "no_ledger",
            Error::NotALedger => "not_a_ledger",
            Error::NotPrivate => "ledger_not_private",
            Error::ForeignKey => "foreign_ledger_key",
            Error::OldLedger => "old_ledger",
            Error::LedgerExists => "ledger_exists",
            Error::KeyLost => "payload_key_lost",
            Error::KeyNeeded => "payload_key_needed",
            Error::NotSealed => "ledger_not_sealed",
            Error::OldSqlite => "old_sqlite",
            Error::NetworkDrive(_) => "network_drive",
            Error::Host(what) => what,
            Error::Stopped => "stopped_at_commit",
            Error::Unanswered => "commit_unanswered",
            Error::Storage(_) => "storage_error",
        }
    }

    pub(crate) fn refused(reason: &str) -> Error {
        Error::Refused(reason.to_owned())
    }

    pub(crate) fn broken(run: &str, seq: i64, reason: &str) -> Error {
        Error::Broken {
            run: run.to_owned(),
            seq,
            reason: reason.to_owned(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())?;
        match self {
            Error::NetworkDrive(what) | Error::Storage(what) => write!(f, ": {what}"),
            Error::Broken { run, seq, .. } if !run.is_empty() => {
                write!(f, ": event {seq} of {run}")
            }
            _ => Ok(()),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Error {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Error::Busy,
            Some(ErrorCode::DiskFull) => Error::DiskFull,
            Some(ErrorCode::ReadOnly) => Error::ReadOnly,
            Some(ErrorCode::NotADatabase) => Error::NotALedger,
            Some(ErrorCode::DatabaseCorrupt) => Error::broken("", 0, "damaged_file"),
            Some(_) => Error::Storage(error.to_string()),
            None => match error {
                rusqlite::Error::SqliteFailure(..) => Error::Storage(error.to_string()),
                _ => Error::broken("", 0, "damaged_row"),
            },
        }
    }
}
