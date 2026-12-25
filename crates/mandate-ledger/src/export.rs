use mandate_runtime::Json;

use crate::bytes::{count, get, number, object, raw_digest, text, time_text, word};
use crate::tx::{LINE, Tx, anchor, coded, first_uses, has_anchor};
use crate::{Class, Error, Ledger, Purpose};

/// What goes into an export.
#[derive(Clone, Copy, Default)]
pub struct Export<'a> {
    /// Put the bytes of files in, not only their digests.
    pub files: bool,
    /// The payloads to leave out. The export says which they are.
    pub withhold: Option<&'a dyn Fn(Purpose, Class) -> bool>,
}

impl std::fmt::Debug for Export<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Export")
            .field("files", &self.files)
            .field("withhold", &self.withhold.is_some())
            .finish()
    }
}

struct Lines {
    bytes: Vec<u8>,
    lines: i64,
}

impl Lines {
    fn put(&mut self, line: &Json) -> Result<(), Error> {
        let text = line.to_canonical();
        if text.len() > LINE {
            return Err(Error::refused("too_large"));
        }
        self.bytes.extend_from_slice(text.as_bytes());
        self.bytes.push(b'\n');
        self.lines = self.lines.saturating_add(1);
        Ok(())
    }
}

impl Ledger<'_> {
    /// The signed export of a run, from one snapshot. Its chain is read whole
    /// before a line is written.
    ///
    /// # Errors
    ///
    /// `unknown_run`, or [`Error::Broken`] when the run or a payload of it
    /// was changed. [`Error::KeyLost`] when the key is lost and a payload is
    /// neither erased nor withheld.
    pub fn export(&mut self, run: &str, how: &Export<'_>) -> Result<Vec<u8>, Error> {
        self.read(|tx| {
            tx.fresh(run)?;
            tx.export(run, how).map_err(|error| match error {
                Error::Refused(reason) => Error::broken(run, 0, &reason),
                other => other,
            })
        })
    }
}

impl Tx<'_> {
    fn export(&mut self, id: &str, how: &Export<'_>) -> Result<Vec<u8>, Error> {
        let events = self.events(id, 0)?;
        let run = self.run(id)?.clone();
        let (document, program) = self.package(text(run.accepted(), "package"))?;
        let decisions = first_uses(&events, "decision");
        let evidence = first_uses(&events, "evidence");
        let anchors = events.iter().filter(|(e, _)| has_anchor(text(e, "type")));
        let counts = object([
            ("anchors", number(count(anchors.clone().count()))),
            ("decisions", number(count(decisions.len()))),
            ("events", number(count(events.len()))),
            ("evidence", number(count(evidence.len()))),
            ("payloads", number(count(run.cited.len()))),
        ]);
        let at = time_text(self.host.now())?;
        let mut out = Lines {
            bytes: vec![],
            lines: 0,
        };
        out.put(&object([
            ("binding", get(run.accepted(), "binding").clone()),
            ("counts", counts),
            ("exported_at", word(&at)),
            ("features", Json::List(vec![])),
            ("format", word("mandate/export/1.0")),
            ("ledger", word(&self.identity.id)),
            ("line", word("header")),
            ("package", get(run.accepted(), "package").clone()),
            ("run", word(id)),
        ]))?;
        out.put(&object([
            ("document", document),
            ("line", word("package")),
            ("program", program),
        ]))?;
        for (event, hash) in &events {
            out.put(&object([
                ("event", event.clone()),
                ("hash", word(hash)),
                ("line", word("event")),
            ]))?;
        }
        for (event, hash) in anchors {
            let statement = anchor(event, hash, &self.identity.key);
            let sig = self.sign(&statement)?;
            out.put(&object([
                ("line", word("anchor")),
                ("sig", coded(&sig)),
                ("statement", statement),
            ]))?;
        }
        for id in &decisions {
            out.put(&object([
                ("envelope", self.envelope(id)?),
                ("id", word(id)),
                ("line", word("decision")),
            ]))?;
        }
        for id in &evidence {
            let (record, sig) = self.record_of(id)?;
            out.put(&object([
                ("id", word(id)),
                ("line", word("evidence")),
                ("record", record),
                ("sig", coded(&sig)),
            ]))?;
        }
        for (commit, (of, _, _)) in &run.cited {
            out.put(&self.payload_line(commit, of, run.erased.contains(commit), how)?)?;
        }
        let statement = object([
            ("at", word(&at)),
            ("digest", word(&raw_digest(&out.bytes))),
            ("format", word("mandate/seal/1.0")),
            ("key", word(&self.identity.key)),
            ("ledger", word(&self.identity.id)),
            ("lines", number(out.lines)),
            ("run", word(id)),
        ]);
        let sig = self.sign(&statement)?;
        out.put(&object([
            ("line", word("seal")),
            ("sig", coded(&sig)),
            ("statement", statement),
        ]))?;
        Ok(out.bytes)
    }

    fn payload_line(
        &self,
        commit: &str,
        of: &str,
        erased: bool,
        how: &Export<'_>,
    ) -> Result<Json, Error> {
        let (slot, body) = self.row_of(commit)?;
        let line = |state: &str, salt: Json, value: Json, data: Json| {
            object([
                ("commit", word(commit)),
                ("data", data),
                ("enc", Json::Null),
                ("line", word("payload")),
                ("of", word(of)),
                ("salt", salt),
                ("state", word(state)),
                ("value", value),
            ])
        };
        let nothing = |state: &str| Ok(line(state, Json::Null, Json::Null, Json::Null));
        let Some(body) = body else {
            return if erased {
                nothing("erased")
            } else {
                Err(Error::refused("erasure_unrecorded"))
            };
        };
        if erased {
            return Err(Error::refused("payload_after_erase"));
        }
        if slot.of.name() != of {
            return Err(Error::refused("payload_mismatch"));
        }
        let hidden = how.withhold.is_some_and(|w| w(slot.of, slot.class));
        if hidden && self.seal.is_lost() {
            return nothing("withheld");
        }
        let kept = self.opened(slot, body)?;
        if hidden {
            return nothing("withheld");
        }
        let data = kept.data.filter(|_| how.files);
        let data = data.map_or(Json::Null, |data| coded(&data));
        Ok(line("present", word(&kept.salt), kept.value, data))
    }
}
