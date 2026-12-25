use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use mandate_runtime::{Json, Value};
use rusqlite::{Connection, OptionalExtension};

use crate::bytes::{
    as_text, base64url, commitment, count, deeper, digest, framed, get, hex, int, list, number,
    object, operation_key, raw_digest, text, word,
};
use crate::ledger::Parts;
use crate::rules::{self, Named, State, event_fault, fits_kind, is_anchored, slots};
use crate::seal::{self, Seal};
use crate::store::Identity;
use crate::{Error, Host, Run, shape};

const CARRIED: usize = 60;
const DOCUMENT: usize = 64;
pub(crate) const LINE: usize = 16 * 1024 * 1024;
const FRAME: usize = 1024;

macro_rules! names {
    ($(#[$doc:meta])* $kind:ident { $($(#[$one:meta])* $variant:ident = $name:literal,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum $kind {
            $($(#[$one])* $variant,)*
        }

        impl $kind {
            /// The name in the journal.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self {
                    $($kind::$variant => $name,)*
                }
            }

            /// The one with this name.
            #[must_use]
            pub fn of(name: &str) -> Option<$kind> {
                match name {
                    $($name => Some($kind::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

names! {
    /// How far a value may go.
    Class {
        /// Anyone may see it.
        Public = "public",
        /// For the organization.
        Internal = "internal",
        /// For those who need it.
        Confidential = "confidential",
        /// For almost nobody.
        Restricted = "restricted",
    }
}

names! {
    /// What a payload is (JNL-10).
    Purpose {
        /// The input of a run.
        Input = "input",
        /// The files and folders of a run.
        Manifest = "manifest",
        /// The prices in use.
        Tariff = "tariff",
        /// The text a person saw.
        Card = "card",
        /// The answer of a person.
        DecisionPayload = "decision_payload",
        /// What was asked of an adapter, a model or a person.
        Request = "request",
        /// What came back.
        Result = "result",
        /// More about a fault.
        Detail = "detail",
        /// The parameters of an action.
        Params = "params",
        /// The receipt of an action.
        Receipt = "receipt",
        /// The raw digest of a file, with or without its bytes.
        File = "file",
        /// What a criterion judges.
        Subject = "subject",
    }
}

/// A commitment to a payload, as an event holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The commitment.
    pub commit: String,
    /// The purpose.
    pub of: Purpose,
    /// The class.
    pub class: Class,
}

impl Slot {
    /// The member of an event.
    #[must_use]
    pub fn json(&self) -> Json {
        object([
            ("class", word(self.class.name())),
            ("commit", word(&self.commit)),
            ("of", word(self.of.name())),
        ])
    }
}

/// A payload that is still there.
#[derive(Clone, PartialEq, Eq)]
pub struct Payload {
    /// The slot.
    pub slot: Slot,
    /// The salt, in hex.
    pub salt: String,
    /// The value.
    pub value: Json,
    /// The bytes of a file.
    pub data: Option<Vec<u8>>,
}

impl std::fmt::Debug for Payload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Payload")
            .field("slot", &self.slot)
            .finish_non_exhaustive()
    }
}

/// A run in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunInfo {
    /// The id.
    pub run: String,
    /// The name of the state.
    pub state: String,
    /// When something was last written to it, in milliseconds since 1970.
    pub written: i64,
    /// Its lease.
    pub lease: Option<Lease>,
}

/// Who works on a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    /// The epoch of the lease.
    pub fence: i64,
    /// The worker, or `None` when nobody holds it.
    pub holder: Option<String>,
    /// The last sign of life, in milliseconds since 1970.
    pub beat: i64,
}

/// Who owns an operation across runs, and how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    /// The run.
    pub run: String,
    /// The action in that run.
    pub command: String,
    /// The hash of the event that last changed how it stands: the
    /// `owner_event` of the events of another run.
    pub event: String,
    /// The commitment to its parameters.
    pub params: String,
    /// `claimed`, `sent`, `applied`, `rejected`, `cancelled` or `unknown`.
    pub state: String,
    /// The commitment to its receipt, when there is one that is not erased.
    pub receipt: Option<String>,
    /// Whether that run has ended.
    pub ended: bool,
}

/// A criterion that was checked.
#[derive(Clone, Debug)]
pub struct Evidence<'a> {
    /// The command that checks it.
    pub command: &'a str,
    /// The contract.
    pub contract: &'a str,
    /// The criterion.
    pub criterion: &'a str,
    /// Whether a person judged it.
    pub by_person: bool,
    /// Whether it held.
    pub passed: bool,
    /// What was judged.
    pub subject: &'a Slot,
    /// Why it failed.
    pub detail: Option<&'a Slot>,
    /// The decision of the person.
    pub decision: Option<&'a str>,
}

/// One run's part in an erasure: the decision of the owner of its program and
/// the card of it, or neither when the retention time is over.
#[derive(Clone, Debug)]
pub struct Grant<'a> {
    /// The run.
    pub run: &'a str,
    /// The id of the decision.
    pub decision: Option<&'a str>,
    /// The card, as an event holds it.
    pub card: Option<&'a Json>,
    /// The origin of the page.
    pub origin: Option<&'a str>,
}

/// What a transaction stores.
#[derive(Default)]
pub(crate) struct Stored {
    pub(crate) events: Vec<(String, String)>,
    pub(crate) erased: bool,
}

/// One transaction, or one snapshot of a read.
pub struct Tx<'a> {
    pub(crate) conn: &'a Connection,
    pub(crate) host: &'a dyn Host,
    pub(crate) identity: &'a Identity,
    pub(crate) seal: &'a Seal,
    without_secret: Cell<bool>,
    runs: &'a mut BTreeMap<String, Run>,
    at: String,
    now: i64,
    writes: bool,
    holder: Option<String>,
    kept: BTreeSet<String>,
    checked: BTreeSet<String>,
    stored: Stored,
    fault: Option<Error>,
}

struct Row {
    seq: i64,
    kind: String,
    hash: String,
    body: String,
    sig: Option<Vec<u8>>,
}

fn optional(text: Option<&str>) -> Json {
    text.map_or(Json::Null, word)
}

fn refuse<T>(reason: &str) -> Result<T, Error> {
    Err(Error::refused(reason))
}

impl<'a> Tx<'a> {
    pub(crate) fn new(parts: Parts<'a>, at: String, now: i64, writes: bool) -> Tx<'a> {
        Tx {
            conn: parts.conn,
            host: parts.host,
            identity: parts.identity,
            seal: parts.seal,
            without_secret: Cell::new(false),
            runs: parts.runs,
            at,
            now,
            writes,
            holder: None,
            kept: BTreeSet::new(),
            checked: BTreeSet::new(),
            stored: Stored::default(),
            fault: None,
        }
    }

    pub(crate) fn finish(&mut self) -> Result<Stored, Error> {
        if let Some(fault) = self.fault.take() {
            return Err(fault);
        }
        if self.without_secret.get() {
            return Err(Error::KeyLost);
        }
        match self.kept.first() {
            Some(id) if self.is_decision(id)? => refuse("decision_unreferenced"),
            Some(_) => refuse("payload_unreferenced"),
            None => Ok(std::mem::take(&mut self.stored)),
        }
    }

    fn is_decision(&self, id: &str) -> Result<bool, Error> {
        let find = "SELECT EXISTS (SELECT 1 FROM decision WHERE id = ?1)";
        Ok(self.conn.query_row(find, [id], |row| row.get(0))?)
    }

    fn change<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if !self.writes {
            return refuse("read_only_transaction");
        }
        if let Some(fault) = &self.fault {
            return Err(fault.clone());
        }
        let done = change(self);
        if let Err(error) = &done {
            self.fault = Some(error.clone());
        }
        done
    }

    /// The time of this transaction, which every event in it carries.
    #[must_use]
    pub fn at(&self) -> &str {
        &self.at
    }

    /// The same time in milliseconds since 1970.
    #[must_use]
    pub fn now(&self) -> i64 {
        self.now
    }

    /// All runs, or those in one state.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn runs(&self, state: Option<State>) -> Result<Vec<RunInfo>, Error> {
        let mut find = self.conn.prepare(
            "SELECT r.run, r.state, r.written, l.fence, l.holder, l.beat
             FROM run r LEFT JOIN lease l ON l.run = r.run
             WHERE ?1 IS NULL OR r.state = ?1 ORDER BY r.written, r.run",
        )?;
        let rows = find.query_map([state.map(State::name)], |row| {
            let fence: Option<i64> = row.get(3)?;
            let lease = match fence {
                Some(fence) => Some(Lease {
                    fence,
                    holder: row.get(4)?,
                    beat: row.get(5)?,
                }),
                None => None,
            };
            Ok(RunInfo {
                run: row.get(0)?,
                state: row.get(1)?,
                written: row.get(2)?,
                lease,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The run as its stored events tell it. The chain is checked from where
    /// this process last read it.
    ///
    /// # Errors
    ///
    /// `unknown_run`, or [`Error::Broken`].
    pub fn run(&mut self, id: &str) -> Result<&Run, Error> {
        let run = self.load(id)?;
        Ok(self.runs.entry(id.to_owned()).or_insert(run))
    }

    pub(crate) fn fresh(&mut self, id: &str) -> Result<&Run, Error> {
        self.runs.remove(id);
        self.run(id)
    }

    fn load(&mut self, id: &str) -> Result<Run, Error> {
        let find = "SELECT seq, head, state, revision, package FROM run WHERE run = ?1";
        let row = self.conn.query_row(find, [id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        });
        let Some((seq, head, state, revision, package)) = row.optional()? else {
            return refuse("unknown_run");
        };
        let known = self.runs.remove(id);
        let mut run = known.unwrap_or_else(|| Run::new(&self.identity.id, id));
        for row in self.rows(id, run.seq)? {
            let at = run.seq.saturating_add(1);
            self.follow(&mut run, &row).map_err(|error| match error {
                Error::Refused(reason) => Error::broken(id, at, &reason),
                other => other,
            })?;
        }
        if run.seq != seq || run.head() != head {
            return Err(Error::broken(id, run.seq, "seq_gap"));
        }
        let same = run.state().name() == state
            && run.revision == revision
            && text(run.accepted(), "package") == package;
        if !same {
            return Err(Error::broken(id, seq, "revision_mismatch"));
        }
        Ok(run)
    }

    fn rows(&self, run: &str, after: i64) -> Result<Vec<Row>, Error> {
        let mut find = self.conn.prepare(
            "SELECT seq, type, hash, body, sig FROM event WHERE run = ?1 AND seq > ?2 ORDER BY seq",
        )?;
        let rows = find.query_map((run, after), |row| {
            Ok(Row {
                seq: row.get(0)?,
                kind: row.get(1)?,
                hash: row.get(2)?,
                body: row.get(3)?,
                sig: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn follow(&self, run: &mut Run, row: &Row) -> Result<(), Error> {
        let event = document(&row.body)?;
        let is_state = State::of(&row.kind).is_some();
        let revision = run.revision.saturating_add(i64::from(is_state));
        let next = run.seq.saturating_add(1);
        for (holds, reason) in [
            (row.seq == next && int(&event, "seq") == next, "seq_gap"),
            (digest(&event) == row.hash, "hash_mismatch"),
            (
                as_text(get(&event, "prev")) == run.head.as_deref(),
                "prev_mismatch",
            ),
            (text(&event, "ledger") == run.ledger, "ledger_mismatch"),
            (text(&event, "run") == run.id, "run_mismatch"),
            (int(&event, "revision") == revision, "revision_mismatch"),
            (text(&event, "type") == row.kind, "hash_mismatch"),
        ] {
            if !holds {
                return refuse(reason);
            }
        }
        let sig = if is_anchored(&row.kind) {
            let statement = anchor(&event, &row.hash, &self.identity.key);
            Some(self.sign(&statement)?.to_vec())
        } else {
            None
        };
        match (&sig, &row.sig) {
            (Some(_), None) => return refuse("anchor_missing"),
            (None, Some(_)) => return refuse("anchor_unreferenced"),
            (Some(good), Some(stored)) if good != stored => return refuse("signature_invalid"),
            _ => {}
        }
        self.judge(run, &event, &row.hash)
    }

    fn judge(&self, run: &mut Run, event: &Json, hash: &str) -> Result<(), Error> {
        let data = get(event, "data");
        if text(event, "type") == "run_accepted" {
            let (document, program) = self.package(text(data, "package"))?;
            run.follow_package(data, &document, &program)
                .map_err(Error::refused)?;
        }
        let is_named =
            |name: &str| !text(event, "type").starts_with("x_") && !text(data, name).is_empty();
        let envelope = if is_named("decision") {
            Some(self.envelope(text(data, "decision"))?)
        } else {
            None
        };
        let evidence = if is_named("evidence") {
            Some(self.record_of(text(data, "evidence"))?.0)
        } else {
            None
        };
        let named = Named {
            envelope: envelope.as_ref(),
            evidence: evidence.as_ref(),
        };
        run.apply(event, hash, named).map_err(Error::refused)
    }

    /// A run with no event yet, for [`Tx::follow_event`].
    #[must_use]
    pub fn unwritten(&self, id: &str) -> Run {
        Run::new(&self.identity.id, id)
    }

    /// Holds a run that was read as far as the event before to the next one,
    /// with every rule, and takes it. Nothing is written.
    ///
    /// # Errors
    ///
    /// The reason of the first rule that the event breaks.
    pub fn follow_event(&self, run: &mut Run, event: &Json, hash: &str) -> Result<(), Error> {
        let prev = as_text(get(event, "prev"));
        if digest(event) != hash || prev != run.head.as_deref() {
            return refuse("hash_mismatch");
        }
        self.judge(run, event, hash)
    }

    /// The document of a package that a run was made of, and its program.
    ///
    /// # Errors
    ///
    /// `package_mismatch`.
    pub fn package(&self, id: &str) -> Result<(Json, Json), Error> {
        let find = "SELECT document, program FROM package WHERE digest = ?1";
        let row = self.conn.query_row(find, [id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        });
        match row.optional()? {
            Some((package, program)) => Ok((document(&package)?, document(&program)?)),
            None => refuse("package_mismatch"),
        }
    }

    /// The envelope of a decision that is kept.
    ///
    /// # Errors
    ///
    /// `decision_missing`, or `decision_mismatch` when it was changed.
    pub fn envelope(&self, id: &str) -> Result<Json, Error> {
        let find = "SELECT envelope, sig FROM decision WHERE id = ?1";
        let row = self.conn.query_row(find, [id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        });
        let Some((body, sig)) = row.optional()? else {
            return refuse("decision_missing");
        };
        let envelope = document(&body)?;
        let is_kept = self.sign_envelope(&body)?[..] == sig[..];
        if is_kept && digest(get(&envelope, "record")) == id {
            Ok(envelope)
        } else {
            refuse("decision_mismatch")
        }
    }

    /// The id of a decision does not cover the signature in its envelope, so
    /// the ledger key signs the whole.
    fn sign_envelope(&self, body: &str) -> Result<[u8; 64], Error> {
        let message = format!("ledger envelope\n{}", raw_digest(body.as_bytes()));
        let sig = self.host.sign(message.as_bytes());
        sig.ok_or(Error::Host("no_signature"))
    }

    pub(crate) fn record_of(&self, id: &str) -> Result<(Json, Vec<u8>), Error> {
        let find = "SELECT record, sig FROM evidence WHERE id = ?1";
        let row = self.conn.query_row(find, [id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        });
        let Some((body, sig)) = row.optional()? else {
            return refuse("evidence_missing");
        };
        let record = document(&body)?;
        if digest(&record) == id && self.sign(&record)?[..] == sig[..] {
            Ok((record, sig))
        } else {
            refuse("evidence_mismatch")
        }
    }

    /// An evidence record.
    ///
    /// # Errors
    ///
    /// `evidence_missing`, or `evidence_mismatch` when it was changed.
    pub fn evidence(&self, id: &str) -> Result<Json, Error> {
        Ok(self.record_of(id)?.0)
    }

    /// Whether everything over this ledger is halted.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn is_halted(&self) -> Result<bool, Error> {
        let find = "SELECT halted FROM ledger";
        Ok(self.conn.query_row(find, [], |row| row.get(0))?)
    }

    /// Halts everything over this ledger, or ends the halt.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn halt(&mut self, halted: bool) -> Result<(), Error> {
        self.change(|tx| {
            tx.conn.execute("UPDATE ledger SET halted = ?1", [halted])?;
            Ok(())
        })
    }

    pub(crate) fn sign(&self, statement: &Json) -> Result<[u8; 64], Error> {
        let sig = self.host.sign(&framed(statement));
        sig.ok_or(Error::Host("no_signature"))
    }

    /// The events of a run after a number, each as its document, and its
    /// hash.
    ///
    /// # Errors
    ///
    /// Those of [`Tx::run`].
    pub fn events(&mut self, run: &str, after: i64) -> Result<Vec<(Json, String)>, Error> {
        self.run(run)?;
        let rows = self.rows(run, after)?.into_iter();
        rows.map(|row| Ok((document(&row.body)?, row.hash)))
            .collect()
    }

    /// A payload, or `None` when it is erased.
    ///
    /// # Errors
    ///
    /// `payload_missing`, or [`Error::Broken`] when it does not give its
    /// commitment, or [`Error::KeyLost`] when it is there and the key is not.
    pub fn payload(&self, commit: &str) -> Result<Option<Payload>, Error> {
        let (slot, body) = self.row_of(commit)?;
        body.map(|body| self.opened(slot, body)).transpose()
    }

    /// What is stored of a payload, and no body when it is erased.
    pub(crate) fn row_of(&self, commit: &str) -> Result<(Slot, Option<Vec<u8>>), Error> {
        let find = "SELECT purpose, class, body FROM payload WHERE digest = ?1";
        let row = self.conn.query_row(find, [commit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
            ))
        });
        let Some((of, class, body)) = row.optional()? else {
            return refuse("payload_missing");
        };
        let Some((of, class)) = Purpose::of(&of).zip(Class::of(&class)) else {
            return Err(Error::broken("", 0, "payload_mismatch"));
        };
        let commit = commit.to_owned();
        Ok((Slot { commit, of, class }, body))
    }

    pub(crate) fn opened(&self, slot: Slot, body: Vec<u8>) -> Result<Payload, Error> {
        let bad = || Error::broken("", 0, "payload_mismatch");
        let (of, class) = (slot.of.name(), slot.class.name());
        let bound = seal::of_payload(&self.identity.id, &slot.commit, of, class);
        let body = self.seal.open(&bound, body)?.ok_or_else(bad)?;
        let (salt, value, data) = seal::unpack(&body).ok_or_else(bad)?;
        let value = document(&value).map_err(|_| bad())?;
        let fits = commitment(of, &salt, &value) == slot.commit
            && data
                .as_ref()
                .is_none_or(|data| Some(raw_digest(data).as_str()) == as_text(&value));
        if !fits {
            return Err(bad());
        }
        Ok(Payload {
            slot,
            salt,
            value,
            data,
        })
    }

    /// The runs that cite a payload.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn cited_by(&self, commit: &str) -> Result<Vec<String>, Error> {
        let find = "SELECT run FROM citation WHERE digest = ?1 ORDER BY run";
        let mut find = self.conn.prepare(find)?;
        let rows = find.query_map([commit], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether a value is the one under a commitment: the test of the
    /// parameters of an operation (JNL-16). `None` when it is erased.
    ///
    /// # Errors
    ///
    /// Those of [`Tx::payload`].
    pub fn is_value(&self, commit: &str, value: &Json) -> Result<Option<bool>, Error> {
        let kept = self.payload(commit)?;
        Ok(kept.map(|kept| commitment(kept.slot.of.name(), &kept.salt, value) == commit))
    }

    fn secret(&self) -> Option<&[u8; 32]> {
        let secret = self.identity.secret.as_ref();
        if secret.is_none() {
            self.without_secret.set(true);
        }
        secret
    }

    /// The keyed value of an operation (JNL-13). Without the key of the ledger
    /// it is empty, and the whole transaction fails as [`Error::KeyLost`].
    #[must_use]
    pub fn operation(&self, destination: &str, effect: &str, key: &str) -> String {
        let Some(secret) = self.secret() else {
            return String::new();
        };
        operation_key(secret, "operation", destination, effect, key)
    }

    /// The key that the other system gets for the same operation (JNL-14).
    /// Without the key it is as [`Tx::operation`].
    #[must_use]
    pub fn idempotency(&self, destination: &str, effect: &str, key: &str) -> String {
        let Some(secret) = self.secret() else {
            return String::new();
        };
        operation_key(secret, "idempotency", destination, effect, key)
    }

    /// Who owns an operation, in any run.
    ///
    /// # Errors
    ///
    /// Those of the storage, or [`Error::Broken`] when an event claims the
    /// operation and its row is lost: it could be done twice.
    pub fn owner(&self, operation: &str) -> Result<Option<Owner>, Error> {
        let row = self.conn.query_row(
            "SELECT o.run, o.command, o.event, o.params, o.state,
                 (SELECT p.digest FROM payload p WHERE p.digest = o.receipt AND p.erased = 0),
                 r.state IN ('succeeded', 'failed', 'cancelled')
             FROM operation o JOIN run r ON r.run = o.run WHERE o.operation = ?1",
            [operation],
            |row| {
                Ok(Owner {
                    run: row.get(0)?,
                    command: row.get(1)?,
                    event: row.get(2)?,
                    params: row.get(3)?,
                    state: row.get(4)?,
                    receipt: row.get(5)?,
                    ended: row.get(6)?,
                })
            },
        );
        let owner = row.optional()?;
        if owner.is_none() {
            let find = "SELECT run FROM event
                 WHERE type IN ('operation_claimed', 'operation_taken_over')
                     AND json_extract(body, '$.data.operation') = ?1 LIMIT 1";
            let claimed = self.conn.query_row(find, [operation], |row| row.get(0));
            let claimed: Option<String> = claimed.optional()?;
            if let Some(run) = claimed {
                return Err(Error::broken(&run, 0, "owner_mismatch"));
            }
        }
        Ok(owner)
    }

    /// The lease of a run.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn lease(&self, run: &str) -> Result<Option<Lease>, Error> {
        let find = "SELECT fence, holder, beat FROM lease WHERE run = ?1";
        let row = self.conn.query_row(find, [run], |row| {
            Ok(Lease {
                fence: row.get(0)?,
                holder: row.get(1)?,
                beat: row.get(2)?,
            })
        });
        Ok(row.optional()?)
    }

    /// A binding that was kept.
    ///
    /// # Errors
    ///
    /// Those of the storage, or [`Error::Broken`].
    pub fn binding(&self, id: &str) -> Result<Option<Json>, Error> {
        let find = "SELECT document FROM binding WHERE digest = ?1";
        let row = self
            .conn
            .query_row(find, [id], |row| row.get::<_, String>(0));
        let Some(body) = row.optional()? else {
            return Ok(None);
        };
        let binding = document(&body)?;
        if digest(&binding) == id {
            Ok(Some(binding))
        } else {
            Err(Error::broken("", 0, "wrong_binding"))
        }
    }

    /// The digest of the binding that the latest approval of a package names
    /// (DEC-64).
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn approved_binding(&self, package: &str) -> Result<Option<String>, Error> {
        let find = "SELECT binding FROM approval WHERE package = ?1 ORDER BY id DESC LIMIT 1";
        let row = self.conn.query_row(find, [package], |row| row.get(0));
        Ok(row.optional()?)
    }

    /// Keeps a value and gives the slot that an event of this transaction
    /// has to cite.
    ///
    /// # Errors
    ///
    /// `unstorable_result` when it is not a value of the purpose in canonical
    /// form, `too_large` when no line of an export could hold it.
    pub fn keep(&mut self, of: Purpose, class: Class, value: &Json) -> Result<Slot, Error> {
        self.change(|tx| tx.keep_payload(of, class, value, None))
    }

    /// Keeps the digest of a file and, when asked, its bytes.
    ///
    /// # Errors
    ///
    /// `too_large` when no line of an export could hold the bytes.
    pub fn keep_file(&mut self, class: Class, bytes: &[u8], whole: bool) -> Result<Slot, Error> {
        let value = word(&raw_digest(bytes));
        let data = whole.then_some(bytes);
        self.change(|tx| tx.keep_payload(Purpose::File, class, &value, data))
    }

    /// Keeps a value before an event cites it: the card or the answer of a
    /// decision that is not signed yet. `about` says what the decision will
    /// do. [`Tx::withdraw`] takes away what nothing came of.
    ///
    /// # Errors
    ///
    /// Those of [`Tx::keep`].
    pub fn offer(
        &mut self,
        of: Purpose,
        class: Class,
        value: &Json,
        run: Option<&str>,
        about: &Json,
    ) -> Result<Slot, Error> {
        self.change(|tx| {
            let slot = tx.keep_payload(of, class, value, None)?;
            tx.conn.execute(
                "INSERT INTO offer (digest, run, about) VALUES (?1, ?2, ?3)",
                (&slot.commit, run, about.to_canonical()),
            )?;
            tx.kept.remove(&slot.commit);
            Ok(slot)
        })
    }

    /// What was said with an offer.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn offered(&self, commit: &str) -> Result<Option<Json>, Error> {
        let find = "SELECT about FROM offer WHERE digest = ?1";
        let row = self
            .conn
            .query_row(find, [commit], |row| row.get::<_, String>(0));
        row.optional()?.map(|about| document(&about)).transpose()
    }

    /// Takes away the offers of a run that no event cites, value and all.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn withdraw(&mut self, run: &str) -> Result<(), Error> {
        self.change(|tx| {
            let mut find = tx.conn.prepare("SELECT digest FROM offer WHERE run = ?1")?;
            let rows = find.query_map([run], |row| row.get(0))?;
            let offers: Vec<String> = rows.collect::<Result<_, _>>()?;
            let mut gone = 0_usize;
            for commit in offers {
                tx.conn
                    .execute("DELETE FROM offer WHERE digest = ?1", [&commit])?;
                let deleted = tx.conn.execute(
                    "DELETE FROM payload WHERE digest = ?1
                         AND NOT EXISTS (SELECT 1 FROM citation WHERE digest = ?1)",
                    [&commit],
                )?;
                gone = gone.saturating_add(deleted);
            }
            if gone > 0 {
                tx.conn
                    .execute("UPDATE ledger SET erasures = erasures + 1", [])?;
                tx.stored.erased = true;
            }
            Ok(())
        })
    }

    fn keep_payload(
        &mut self,
        of: Purpose,
        class: Class,
        value: &Json,
        data: Option<&[u8]>,
    ) -> Result<Slot, Error> {
        let body = value.to_canonical();
        let fits = !deeper(value, CARRIED)
            && Json::read_canonical(body.as_bytes()).as_ref() == Ok(value)
            && match of {
                Purpose::Card => as_text(value).is_some(),
                Purpose::File => shape::fault("decision", "digest", value).is_none(),
                Purpose::Manifest | Purpose::Tariff => matches!(value, Json::Object(_)),
                _ => Value::from_json(value).is_ok(),
            };
        if !fits {
            return refuse("unstorable_result");
        }
        let coded = data.map_or(0, |data| data.len().div_ceil(3).saturating_mul(4));
        if body.len().saturating_add(coded).saturating_add(FRAME) > LINE {
            return refuse("too_large");
        }
        let salt = hex(&self.host.random().ok_or(Error::Host("no_random"))?);
        let commit = commitment(of.name(), &salt, value);
        let bound = seal::of_payload(&self.identity.id, &commit, of.name(), class.name());
        let body = self.seal.close(&bound, seal::pack(&salt, &body, data))?;
        self.conn.execute(
            "INSERT INTO payload (digest, purpose, class, body) VALUES (?1, ?2, ?3, ?4)",
            (&commit, of.name(), class.name(), body),
        )?;
        self.kept.insert(commit.clone());
        Ok(Slot { commit, of, class })
    }

    /// Keeps a signed decision, which an event of this transaction has to
    /// name. `check` does the steps of `decision.md` that need the keys and
    /// the binding: DEC-31 to DEC-44, DEC-61 and DEC-64, with the time of
    /// [`Tx::at`]. The ledger does the others when the event is written, and
    /// compares the `origin` of the event with the signature. A decision that
    /// is already kept changes nothing.
    ///
    /// # Errors
    ///
    /// The reason of the shape, or that of `check`.
    pub fn keep_decision(
        &mut self,
        envelope: &Json,
        check: impl FnOnce(&Json) -> Result<(), String>,
    ) -> Result<String, Error> {
        self.change(|tx| {
            let record = get(envelope, "record");
            if !list(get(record, "features")).is_empty() {
                return refuse("unsupported_feature");
            }
            if let Some(fault) = shape::fault("decision", "envelope", envelope) {
                return refuse(fault);
            }
            if !fits_kind(record) {
                return refuse("shape");
            }
            check(envelope).map_err(Error::Refused)?;
            let id = digest(record);
            let body = envelope.to_canonical();
            let sig = tx.sign_envelope(&body)?;
            let new = tx.conn.execute(
                "INSERT INTO decision (id, envelope, sig) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO NOTHING",
                (&id, body, &sig[..]),
            )?;
            if new > 0 {
                tx.kept.insert(id.clone());
            }
            tx.checked.insert(id.clone());
            Ok(id)
        })
    }

    /// Checks a decision that an earlier transaction kept, so that an event
    /// of this one may use it, such as the approval of a package in a new
    /// run. `check` is that of [`Tx::keep_decision`]: the key may have ended
    /// since (DEC-61).
    ///
    /// # Errors
    ///
    /// `decision_missing`, or the reason of `check`.
    pub fn use_decision(
        &mut self,
        id: &str,
        check: impl FnOnce(&Json) -> Result<(), String>,
    ) -> Result<(), Error> {
        self.change(|tx| {
            check(&tx.envelope(id)?).map_err(Error::Refused)?;
            tx.checked.insert(id.to_owned());
            Ok(())
        })
    }

    /// Records that a package is approved, before any run of it is, by a
    /// decision that [`Tx::keep_decision`] kept in this transaction.
    ///
    /// # Errors
    ///
    /// `decision_unchecked`, or `wrong_kind`.
    pub fn approve(&mut self, decision: &str) -> Result<(), Error> {
        self.change(|tx| {
            if !tx.checked.contains(decision) {
                return refuse("decision_unchecked");
            }
            let envelope = tx.envelope(decision)?;
            let record = get(&envelope, "record");
            if text(record, "kind") != "approve_package" {
                return refuse("wrong_kind");
            }
            tx.conn.execute(
                "INSERT INTO approval (package, binding, decision) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO NOTHING",
                (text(record, "package"), text(record, "binding"), decision),
            )?;
            tx.kept.remove(decision);
            Ok(())
        })
    }

    /// The ids of the decisions that approve a package, the latest first.
    ///
    /// # Errors
    ///
    /// Those of the storage.
    pub fn approvals(&self, package: &str) -> Result<Vec<String>, Error> {
        let find = "SELECT decision FROM approval WHERE package = ?1 ORDER BY id DESC";
        let mut find = self.conn.prepare(find)?;
        let rows = find.query_map([package], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Keeps a binding and gives its digest.
    ///
    /// # Errors
    ///
    /// The reason of the shape.
    pub fn keep_binding(&mut self, binding: &Json) -> Result<String, Error> {
        self.change(|tx| {
            if let Some(fault) = shape::fault("lock", "Binding", binding) {
                return refuse(fault);
            }
            let id = digest(binding);
            tx.conn.execute(
                "INSERT INTO binding (digest, document) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                (&id, binding.to_canonical()),
            )?;
            Ok(id)
        })
    }

    /// Makes a run of a package: its first event, `run_accepted`, with
    /// `data`. Gives the id.
    ///
    /// # Errors
    ///
    /// The reason of the rule that the package or the data breaks.
    pub fn accept(&mut self, package: &Json, program: &Json, data: Json) -> Result<String, Error> {
        self.change(|tx| {
            if let Some(fault) = shape::fault("lock", "Package", package) {
                return refuse(fault);
            }
            if deeper(program, CARRIED) {
                return refuse("depth");
            }
            let (document, program) = (package.to_canonical(), program.to_canonical());
            if document
                .len()
                .saturating_add(program.len())
                .saturating_add(FRAME)
                > LINE
            {
                return refuse("too_large");
            }
            tx.conn.execute(
                "INSERT INTO package (digest, document, program) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO NOTHING",
                (digest(package), document, program),
            )?;
            let drawn = hex(&tx.host.random().ok_or(Error::Host("no_random"))?);
            let id = format!("run_{}", drawn.get(..32).unwrap_or_default());
            tx.record(&id, "run_accepted", data)?;
            Ok(id)
        })
    }

    /// Writes the next event of a run with the change of state that it
    /// tells, and gives its hash.
    ///
    /// # Errors
    ///
    /// The reason of the rule that forbids it. The types that need more than
    /// their data have a method of their own ([`Tx::accept`],
    /// [`Tx::acquire`], [`Tx::prove`], [`Tx::erase`]) and are refused here as
    /// `needs_its_own_call`. `package_approved`, `egress_approved` and
    /// `decision_received` need [`Tx::keep_decision`] or [`Tx::use_decision`]
    /// in the same transaction,
    /// and are refused as `decision_unchecked` without it.
    pub fn append(&mut self, run: &str, kind: &str, data: Json) -> Result<String, Error> {
        self.change(|tx| match kind {
            "run_accepted" | "lease_acquired" | "evidence_recorded" | "payload_erased" => {
                refuse("needs_its_own_call")
            }
            _ => tx.record(run, kind, data),
        })
    }

    fn record(&mut self, id: &str, kind: &str, data: Json) -> Result<String, Error> {
        let starts = kind == "run_accepted";
        let mut run = if starts {
            Run::new(&self.identity.id, id)
        } else {
            self.load(id)?
        };
        let is_state = State::of(kind).is_some();
        let revision = run.revision.saturating_add(i64::from(is_state));
        let event = object([
            ("at", word(&self.at)),
            ("data", data),
            ("format", word("mandate/event/1.0")),
            ("ledger", word(&self.identity.id)),
            ("prev", optional(run.head.as_deref())),
            ("revision", number(revision)),
            ("run", word(id)),
            ("seq", number(run.seq.saturating_add(1))),
            ("type", word(kind)),
        ]);
        if deeper(&event, DOCUMENT.saturating_sub(1)) {
            return refuse("depth");
        }
        let has_features = !list(get(get(&event, "data"), "features")).is_empty();
        if has_features && !kind.starts_with("x_") {
            return refuse("unsupported_feature");
        }
        let body = event.to_canonical();
        if Json::read_canonical(body.as_bytes()).as_ref() != Ok(&event) {
            return refuse("not_canonical");
        }
        if body.len().saturating_add(FRAME) > LINE {
            return refuse("too_large");
        }
        if let Some(fault) = event_fault(&event) {
            return refuse(fault);
        }
        let hash = digest(&event);
        let sig = if is_anchored(kind) {
            Some(self.sign(&anchor(&event, &hash, &self.identity.key))?)
        } else {
            None
        };
        self.across_runs(id, kind, get(&event, "data"))?;
        self.judge(&mut run, &event, &hash)?;
        let receives = matches!(
            kind,
            "package_approved" | "egress_approved" | "decision_received" | "payload_erased"
        );
        let decision = text(get(&event, "data"), "decision");
        if receives && !decision.is_empty() && !self.checked.contains(decision) {
            return refuse("decision_unchecked");
        }
        self.store(&run, starts)?;
        self.conn.execute(
            "INSERT INTO event (run, seq, type, hash, body, sig) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (
                id,
                run.seq,
                kind,
                &hash,
                body,
                sig.as_ref().map(|sig| &sig[..]),
            ),
        )?;
        self.cite(&run, &event)?;
        self.project(&run, kind, &event, &hash)?;
        self.stored.events.push((kind.to_owned(), hash.clone()));
        self.runs.insert(id.to_owned(), run);
        Ok(hash)
    }

    fn store(&self, run: &Run, starts: bool) -> Result<(), Error> {
        let sql = if starts {
            "INSERT INTO run (run, state, revision, seq, head, written, package)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
        } else {
            "UPDATE run SET state = ?2, revision = ?3, seq = ?4, head = ?5, written = ?6
             WHERE run = ?1 AND package = ?7"
        };
        let package = text(run.accepted(), "package");
        let values = (
            &run.id,
            run.state().name(),
            run.revision,
            run.seq,
            run.head(),
            self.now,
            package,
        );
        self.conn.execute(sql, values)?;
        Ok(())
    }

    fn cite(&mut self, run: &Run, event: &Json) -> Result<(), Error> {
        let data = get(event, "data");
        let is_note = text(event, "type").starts_with("x_");
        let record = match text(data, "evidence") {
            "" => Json::Null,
            _ if is_note => Json::Null,
            id => self.record_of(id)?.0,
        };
        let mut found = vec![];
        slots(data, &mut found);
        slots(&record, &mut found);
        for slot in found {
            let commit = text(slot, "commit");
            let find = "SELECT purpose, class, erased FROM payload WHERE digest = ?1";
            let row = self.conn.query_row(find, [commit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            });
            match row.optional()? {
                None => return refuse("payload_missing"),
                Some((_, _, true)) => return refuse("payload_erased"),
                Some((of, class, _)) if of == text(slot, "of") && class == text(slot, "class") => {}
                Some(_) => return refuse("payload_mismatch"),
            }
            self.conn.execute(
                "INSERT INTO citation (digest, run) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                (commit, &run.id),
            )?;
            self.kept.remove(commit);
        }
        if !is_note {
            self.kept.remove(text(data, "decision"));
        }
        Ok(())
    }

    fn across_runs(&self, run: &str, kind: &str, data: &Json) -> Result<(), Error> {
        if !kind.starts_with("operation_") {
            return Ok(());
        }
        let owner = self.owner(text(data, "operation"))?;
        if kind == "operation_claimed" {
            return match owner {
                None => Ok(()),
                Some(_) => refuse("operation_owned"),
            };
        }
        let Some(owner) = owner else {
            return refuse("owner_mismatch");
        };
        if owner.run != text(data, "owner_run") || owner.event != text(data, "owner_event") {
            return refuse("owner_mismatch");
        }
        let fits = match kind {
            "operation_taken_over" => {
                owner.run != run
                    && match text(data, "reason") {
                        "owner_rejected" => owner.state == "rejected",
                        "owner_cancelled" => owner.state == "cancelled",
                        _ => owner.state == "claimed" && owner.ended,
                    }
            }
            "operation_reused" => {
                let receipt = as_text(get(get(data, "receipt"), "commit"));
                if owner.state == "applied" && receipt != owner.receipt.as_deref() {
                    return refuse("owner_mismatch");
                }
                owner.state == "applied"
            }
            "operation_reconciled" => matches!(owner.state.as_str(), "sent" | "unknown"),
            _ => true,
        };
        if fits { Ok(()) } else { refuse("owner_state") }
    }

    fn project(&mut self, run: &Run, kind: &str, event: &Json, hash: &str) -> Result<(), Error> {
        let data = get(event, "data");
        let command = text(data, "command");
        match kind {
            "lease_acquired" => {
                self.conn.execute(
                    "INSERT INTO lease (run, fence, holder, beat) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (run) DO UPDATE
                     SET fence = excluded.fence, holder = excluded.holder, beat = excluded.beat",
                    (&run.id, run.fence(), self.holder.take(), self.now),
                )?;
            }
            "lease_revoked" => {
                self.conn
                    .execute("UPDATE lease SET holder = NULL WHERE run = ?1", [&run.id])?;
            }
            "package_approved" => {
                let accepted = run.accepted();
                self.conn.execute(
                    "INSERT INTO approval (package, binding, decision) VALUES (?1, ?2, ?3)
                     ON CONFLICT DO NOTHING",
                    (
                        text(accepted, "package"),
                        text(accepted, "binding"),
                        text(data, "decision"),
                    ),
                )?;
            }
            "operation_claimed" | "operation_taken_over" => {
                let operation = text(data, "operation");
                let (state, _) = run.operation_state(operation, command);
                self.conn.execute(
                    "INSERT INTO operation (operation, run, command, event, params, state)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT (operation) DO UPDATE SET run = excluded.run,
                         command = excluded.command, event = excluded.event,
                         params = excluded.params, state = excluded.state, receipt = NULL",
                    (
                        operation,
                        &run.id,
                        command,
                        hash,
                        text(get(data, "params"), "commit"),
                        state,
                    ),
                )?;
            }
            "operation_reconciled" if text(data, "answer") == "applied" => {
                self.conn.execute(
                    "UPDATE operation SET state = 'applied' WHERE operation = ?1",
                    [text(data, "operation")],
                )?;
            }
            _ if kind.starts_with("action_") => {
                let action = run.actions().get(command);
                if let Some(operation) = action.and_then(|a| as_text(get(&a.data, "operation"))) {
                    let (state, receipt) = run.operation_state(operation, command);
                    self.conn.execute(
                        "UPDATE operation SET state = ?1, receipt = ?2, event = ?3
                         WHERE operation = ?4 AND run = ?5 AND command = ?6
                             AND (?1 = 'applied' OR state NOT IN (?1, 'applied'))",
                        (state, receipt, hash, operation, &run.id, command),
                    )?;
                }
            }
            _ if kind.starts_with("command_") || kind.starts_with("charge_") => {
                let attempt = int(data, "attempt");
                let key = (command.to_owned(), attempt);
                if let Some(one) = run.reservations.get(&key) {
                    self.conn.execute(
                        "INSERT INTO reservation (run, command, attempt, state, reserved, cost)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                         ON CONFLICT (run, command, attempt)
                         DO UPDATE SET state = excluded.state, cost = excluded.cost",
                        (
                            &run.id,
                            command,
                            attempt,
                            one.state,
                            one.reserved.to_canonical(),
                            cost_text(&one.cost),
                        ),
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Takes the lease of a run for a worker, with the event, and gives its
    /// fence. `stale_after` is the time in milliseconds without a sign of
    /// life after which a holder counts as gone; 0 when it is known to be.
    ///
    /// # Errors
    ///
    /// `run_is_driven` when another worker holds it.
    pub fn acquire(
        &mut self,
        run: &str,
        holder: &str,
        reason: &str,
        stale_after: i64,
    ) -> Result<i64, Error> {
        self.change(|tx| {
            let old = tx.lease(run)?;
            let driven = old.is_some_and(|lease| {
                let silent = tx.now.saturating_sub(lease.beat).saturating_abs();
                lease.holder.is_some_and(|old| old != holder) && silent < stale_after
            });
            if driven {
                return refuse("run_is_driven");
            }
            let fence = tx.run(run)?.fence().saturating_add(1);
            tx.holder = Some(holder.to_owned());
            let data = object([("fence", number(fence)), ("reason", word(reason))]);
            tx.record(run, "lease_acquired", data)?;
            Ok(fence)
        })
    }

    /// Shows that the worker with this fence is alive and still holds the
    /// lease.
    ///
    /// # Errors
    ///
    /// `stale_lease`.
    pub fn hold(&mut self, run: &str, fence: i64) -> Result<(), Error> {
        self.change(|tx| {
            let held = tx.conn.execute(
                "UPDATE lease SET beat = ?1 WHERE run = ?2 AND fence = ?3 AND holder IS NOT NULL",
                (tx.now, run, fence),
            )?;
            if held == 1 {
                Ok(())
            } else {
                refuse("stale_lease")
            }
        })
    }

    /// Lets go of the lease, so that the next worker need not wait until it
    /// is stale. This is no event: the fence stays in force until the next
    /// lease.
    ///
    /// # Errors
    ///
    /// `stale_lease`.
    pub fn release(&mut self, run: &str, fence: i64) -> Result<(), Error> {
        self.hold(run, fence)?;
        self.change(|tx| {
            tx.conn
                .execute("UPDATE lease SET holder = NULL WHERE run = ?1", [run])?;
            Ok(())
        })
    }

    /// Records evidence with its event and gives its id.
    ///
    /// # Errors
    ///
    /// The reason of the rule that forbids it.
    pub fn prove(&mut self, run: &str, one: &Evidence<'_>) -> Result<String, Error> {
        self.change(|tx| {
            let accepted = tx.run(run)?.accepted().clone();
            let package = text(&accepted, "package");
            let (_, program) = tx.package(package)?;
            let definition = get(get(&program, "defs"), one.contract);
            let contract = digest(&object([
                ("definition", definition.clone()),
                ("format", word("mandate/definition/1.0")),
                ("name", word(one.contract)),
            ]));
            let method = if one.by_person {
                "human.approve"
            } else {
                "static"
            };
            let record = object([
                ("at", word(&tx.at)),
                ("command", word(one.command)),
                ("contract", word(one.contract)),
                ("contract_digest", word(&contract)),
                ("criterion", word(one.criterion)),
                ("decision", optional(one.decision)),
                ("detail", one.detail.map_or(Json::Null, Slot::json)),
                ("features", Json::List(vec![])),
                ("format", word("mandate/evidence/1.0")),
                ("key", word(&tx.identity.key)),
                ("ledger", word(&tx.identity.id)),
                ("method", word(method)),
                ("package", word(package)),
                ("passed", Json::Bool(one.passed)),
                ("run", word(run)),
                ("subject", one.subject.json()),
            ]);
            if let Some(fault) = shape::fault("journal", "evidence", &record) {
                return refuse(fault);
            }
            let id = digest(&record);
            let sig = tx.sign(&record)?;
            tx.conn.execute(
                "INSERT INTO evidence (id, record, sig) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
                (&id, record.to_canonical(), &sig[..]),
            )?;
            let data = object([
                ("command", word(one.command)),
                ("contract", word(one.contract)),
                ("criterion", word(one.criterion)),
                ("decision", optional(one.decision)),
                ("evidence", word(&id)),
                ("method", word(method)),
                ("passed", Json::Bool(one.passed)),
            ]);
            tx.record(run, "evidence_recorded", data)?;
            Ok(id)
        })
    }

    /// Erases payloads: value, salt and bytes, with a `payload_erased` in
    /// every run that cites one of them. After the commit the free pages and
    /// the write-ahead log are cleared; [`crate::Ledger::scrub`] says whether
    /// that is done.
    ///
    /// # Errors
    ///
    /// `erasure_incomplete` when the grants are not those of exactly the runs
    /// that cite the payloads, or the reason of the rule that forbids it.
    pub fn erase(&mut self, commits: &[&str], grants: &[Grant<'_>]) -> Result<(), Error> {
        self.change(|tx| {
            let commits: BTreeSet<&str> = commits.iter().copied().collect();
            let mut runs = BTreeSet::new();
            for commit in &commits {
                if tx.payload(commit)?.is_none() {
                    return refuse("payload_erased");
                }
                runs.extend(tx.cited_by(commit)?);
            }
            let granted: BTreeSet<String> = grants.iter().map(|g| g.run.to_owned()).collect();
            if runs != granted || granted.len() != grants.len() {
                return refuse("erasure_incomplete");
            }
            let names = Json::List(commits.iter().map(|c| word(c)).collect());
            for grant in grants {
                let by_request = grant.decision.is_some();
                let reason = if by_request { "request" } else { "retention" };
                let data = object([
                    ("card", grant.card.cloned().unwrap_or(Json::Null)),
                    ("commits", names.clone()),
                    ("decision", optional(grant.decision)),
                    ("origin", optional(grant.origin)),
                    ("reason", word(reason)),
                ]);
                tx.record(grant.run, "payload_erased", data)?;
            }
            for commit in &commits {
                tx.conn.execute(
                    "UPDATE payload SET body = NULL, erased = 1 WHERE digest = ?1",
                    [commit],
                )?;
            }
            tx.conn
                .execute("UPDATE ledger SET erasures = erasures + 1", [])?;
            tx.stored.erased = true;
            Ok(())
        })
    }

    pub(crate) fn check(&mut self) -> Result<(), Error> {
        let ids: Vec<String> = self.runs(None)?.into_iter().map(|run| run.run).collect();
        let mut claims: BTreeMap<(String, String), Claim> = BTreeMap::new();
        let mut taken = BTreeSet::new();
        let mut found_applied = BTreeSet::new();
        let mut cited = BTreeSet::new();
        for id in &ids {
            let run = self.fresh(id)?.clone();
            let bad = |reason: &str| Err(Error::broken(id, run.seq, reason));
            for (commit, (of, class, _)) in &run.cited {
                let (slot, body) = self.row_of(commit).map_err(|error| match error {
                    Error::Refused(reason) => Error::broken(id, run.seq, &reason),
                    other => other,
                })?;
                if body.is_none() != run.erased.contains(commit) {
                    return bad("erasure_unrecorded");
                }
                if slot.of.name() != of || slot.class.name() != class {
                    return bad("payload_mismatch");
                }
                if let Some(body) = body.filter(|_| !self.seal.is_lost()) {
                    self.opened(slot, body)?;
                }
                if !self.cited_by(commit)?.contains(id) {
                    return bad("citation_mismatch");
                }
            }
            if self.lease(id)?.map_or(0, |lease| lease.fence) != run.fence() {
                return bad("lease_order");
            }
            self.check_reservations(&run)?;
            for (operation, (command, params)) in &run.claims {
                let (state, receipt) = run.operation_state(operation, command);
                let receipt = receipt
                    .filter(|receipt| !run.erased.contains(*receipt))
                    .map(str::to_owned);
                claims.insert(
                    (operation.clone(), id.clone()),
                    (params.clone(), state, receipt),
                );
            }
            cited.extend(run.cited.into_keys());
            taken.extend(run.taken_from.iter().cloned());
            found_applied.extend(run.found_applied.iter().cloned());
        }
        self.check_uncited(&cited)?;
        self.check_kept()?;
        for ((operation, run), (params, state, receipt)) in &claims {
            if taken.contains(&(operation.clone(), run.clone())) {
                continue;
            }
            let owner = self.owner(operation)?;
            let known = "SELECT EXISTS (SELECT 1 FROM event e JOIN operation o
                 ON e.run = o.run AND e.hash = o.event WHERE o.operation = ?1)";
            let known: bool = self.conn.query_row(known, [operation], |row| row.get(0))?;
            let fits = known
                && owner.is_some_and(|owner| {
                    let applied = owner.state == "applied" && found_applied.contains(operation);
                    &owner.run == run
                        && &owner.params == params
                        && &owner.receipt == receipt
                        && (applied || owner.state == *state)
                });
            if !fits {
                return Err(Error::broken(run, 0, "owner_mismatch"));
            }
        }
        let owners: BTreeSet<&String> = claims.keys().map(|(operation, _)| operation).collect();
        let stored: i64 = self
            .conn
            .query_row("SELECT count(*) FROM operation", [], |row| row.get(0))?;
        if stored != count(owners.len()) {
            Err(Error::broken("", 0, "owner_mismatch"))
        } else if self.seal.is_lost() {
            Err(Error::KeyLost)
        } else {
            Ok(())
        }
    }

    /// The payloads that no run cites, such as an offer.
    fn check_uncited(&self, cited: &BTreeSet<String>) -> Result<(), Error> {
        let mut find = self.conn.prepare("SELECT digest FROM payload")?;
        for commit in find.query_map([], |row| row.get::<_, String>(0))? {
            let commit = commit?;
            if cited.contains(&commit) {
                continue;
            }
            let (slot, body) = self.row_of(&commit)?;
            if let Some(body) = body.filter(|_| !self.seal.is_lost()) {
                self.opened(slot, body)?;
            }
        }
        Ok(())
    }

    /// The approvals and the bindings, which no chain holds.
    fn check_kept(&self) -> Result<(), Error> {
        let mut find = self
            .conn
            .prepare("SELECT decision, package, binding FROM approval")?;
        let rows = find.query_map([], |row| {
            let (package, binding) = (row.get(1)?, row.get(2)?);
            Ok((row.get(0)?, package, binding))
        })?;
        for row in rows {
            let (id, package, binding): (String, String, String) = row?;
            let envelope = self.envelope(&id)?;
            let record = get(&envelope, "record");
            if text(record, "package") != package || text(record, "binding") != binding {
                return Err(Error::broken("", 0, "approval_mismatch"));
            }
        }
        let mut find = self.conn.prepare("SELECT digest FROM binding")?;
        for id in find.query_map([], |row| row.get::<_, String>(0))? {
            self.binding(&id?)?;
        }
        Ok(())
    }

    fn check_reservations(&self, run: &Run) -> Result<(), Error> {
        let mut find = self.conn.prepare(
            "SELECT command, attempt, state, reserved, cost FROM reservation WHERE run = ?1",
        )?;
        let rows = find.query_map([&run.id], |row| {
            Ok((
                (row.get::<_, String>(0)?, row.get::<_, i64>(1)?),
                (
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ),
            ))
        })?;
        let stored: BTreeMap<_, _> = rows.collect::<Result<_, _>>()?;
        let told = run.reservations.iter().map(|(key, one)| {
            let reserved = one.reserved.to_canonical();
            (
                key.clone(),
                (one.state.to_owned(), reserved, cost_text(&one.cost)),
            )
        });
        if stored == told.collect() {
            Ok(())
        } else {
            Err(Error::broken(&run.id, run.seq, "reservation_mismatch"))
        }
    }
}

type Claim = (String, &'static str, Option<String>);

fn cost_text(cost: &Json) -> Option<String> {
    (cost != &Json::Null).then(|| cost.to_canonical())
}

fn document(body: &str) -> Result<Json, Error> {
    Json::read_canonical(body.as_bytes()).map_err(|fault| Error::refused(fault.name()))
}

pub(crate) fn anchor(event: &Json, hash: &str, key: &str) -> Json {
    object([
        ("at", get(event, "at").clone()),
        ("format", word("mandate/anchor/1.0")),
        ("hash", word(hash)),
        ("key", word(key)),
        ("ledger", get(event, "ledger").clone()),
        ("run", get(event, "run").clone()),
        ("seq", get(event, "seq").clone()),
    ])
}

pub(crate) fn first_uses(events: &[(Json, String)], member: &str) -> Vec<String> {
    let mut seen = vec![];
    for (event, _) in events {
        let id = text(get(event, "data"), member);
        let is_note = text(event, "type").starts_with("x_");
        if !id.is_empty() && !is_note && !seen.iter().any(|old| old == id) {
            seen.push(id.to_owned());
        }
    }
    seen
}

pub(crate) fn coded(sig: &[u8]) -> Json {
    word(&base64url(sig))
}

pub(crate) use rules::is_anchored as has_anchor;
