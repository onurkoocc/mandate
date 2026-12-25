use mandate_card::Kept;
use mandate_ledger::{Class, Error as Refused, Evidence, Ledger, Payload, Purpose, Tx, time_ms};
use mandate_runtime::Json;

use crate::engine::stored;
use crate::json::{NULL, as_text, get, list, object, text, word};
use crate::log::Log;
use crate::seam::{Halted, Stop, Why};
use crate::{Alter, Error, Settings};

/// A part of the data of an event. What stands under a commitment is given
/// as its value.
pub(crate) enum Part {
    Json(Json),
    /// What the settings of this computer say. A replay takes what they said.
    Said(Json),
    Put(Purpose, Class, Json),
    List(Vec<Part>),
    Object(Vec<(&'static str, Part)>),
}

/// One event of a commit.
pub(crate) enum Step {
    Event(&'static str, Vec<(&'static str, Part)>),
    /// The result of a static criterion.
    Proof {
        command: String,
        contract: String,
        criterion: String,
        passed: bool,
        subject: (Class, Json),
    },
}

/// What one commit writes.
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) steps: Vec<Step>,
    /// The run rests or ends with it, so the lease is let go.
    pub(crate) rests: bool,
}

impl Plan {
    pub(crate) fn of(steps: Vec<Step>) -> Plan {
        Plan {
            steps,
            rests: false,
        }
    }

    pub(crate) fn last(steps: Vec<Step>) -> Plan {
        Plan { steps, rests: true }
    }
}

/// What a plan is made from: the journal as this commit finds it.
pub(crate) struct Look<'l, 't> {
    pub(crate) tx: &'l Tx<'t>,
    pub(crate) log: &'l Log,
    pub(crate) now: i64,
}

pub(crate) type Planned = Result<Plan, Refused>;

/// The stored journal that a replay compares with.
pub(crate) struct Tape<'j> {
    events: Vec<(Json, String)>,
    at: usize,
    alter: Option<Alter<'j>>,
}

/// The one way in which a drive writes. In a replay nothing is written: each
/// event that the engine would write is made again and compared with the one
/// that is stored, and what came from outside is taken from there.
pub(crate) struct Journal<'j, 'h> {
    ledger: &'j mut Ledger<'h>,
    run: String,
    pub(crate) log: Log,
    fence: i64,
    tape: Option<Tape<'j>>,
    driving: bool,
    pub(crate) released: bool,
    /// Whether the replay made every event again.
    pub(crate) complete: bool,
}

fn error<T>(error: Error) -> Result<T, Stop> {
    Err(Stop::Core(Halted(Why::Error(Box::new(error)))))
}

pub(crate) fn halt<T>(why: Why) -> Result<T, Stop> {
    Err(Stop::Core(Halted(why)))
}

fn catch_up(tx: &mut Tx<'_>, run: &str, log: &mut Log) -> Result<(), Refused> {
    for (event, hash) in tx.events(run, log.run.seq())? {
        log.take(tx, &event, &hash)?;
    }
    Ok(())
}

/// Whether one of the permissions of an action still holds (JNL-84).
pub(crate) fn in_force(permissions: &[Json], now: i64) -> bool {
    permissions.iter().any(|one| {
        let end = as_text(get(one, "expires"));
        end.is_none_or(|end| time_ms(end).is_some_and(|end| now <= end))
    })
}

/// Whether an event tells what came from outside this worker: a person, an
/// adapter, a model, another worker or another run.
fn is_given(event: &Json) -> bool {
    let data = get(event, "data");
    match text(event, "type") {
        "wait_opened" | "wait_closed" | "command_dispatched" | "map_started" | "map_ended"
        | "budget_exceeded" | "asks_exhausted" | "action_prepared" | "action_committed"
        | "action_cancelled" | "action_would_apply" => false,
        "action_authorized" | "evidence_recorded" => get(data, "decision") != &NULL,
        kind => kind == "run_accepted" || !kind.starts_with("run_"),
    }
}

impl<'j, 'h> Journal<'j, 'h> {
    pub(crate) fn live(
        ledger: &'j mut Ledger<'h>,
        run: &str,
        fence: i64,
    ) -> Result<Journal<'j, 'h>, Refused> {
        let log = ledger.read(|tx| {
            let mut log = Log::new(tx.unwritten(run));
            catch_up(tx, run, &mut log)?;
            Ok(log)
        })?;
        Ok(Journal {
            ledger,
            run: run.to_owned(),
            log,
            fence,
            tape: None,
            driving: true,
            released: false,
            complete: true,
        })
    }

    pub(crate) fn replay(
        ledger: &'j mut Ledger<'h>,
        run: &str,
        alter: Option<Alter<'j>>,
    ) -> Result<Journal<'j, 'h>, Refused> {
        let (events, log) =
            ledger.read(|tx| Ok((tx.events(run, 0)?, Log::new(tx.unwritten(run)))))?;
        Ok(Journal {
            ledger,
            run: run.to_owned(),
            log,
            fence: 0,
            tape: Some(Tape {
                events,
                at: 0,
                alter,
            }),
            driving: false,
            released: false,
            complete: true,
        })
    }

    pub(crate) fn is_replay(&self) -> bool {
        self.tape.is_some()
    }

    pub(crate) fn run(&self) -> &str {
        &self.run
    }

    pub(crate) fn fence(&self) -> i64 {
        if self.is_replay() {
            self.log.run.fence()
        } else {
            self.fence
        }
    }

    pub(crate) fn read<T>(
        &mut self,
        look: impl FnOnce(&mut Tx<'_>) -> Result<T, Refused>,
    ) -> Result<T, Stop> {
        self.ledger
            .read(look)
            .or_else(|refused| error(refused.into()))
    }

    /// The payload under a commitment.
    pub(crate) fn payload(&mut self, commit: &str) -> Result<Payload, Stop> {
        let alter = self.tape.as_ref().and_then(|tape| tape.alter);
        let Some(mut payload) = self.read(|tx| tx.payload(commit))? else {
            return halt(Why::Erased);
        };
        if let Some(alter) = alter {
            payload.value = alter(commit, &payload.value);
        }
        Ok(payload)
    }

    pub(crate) fn value(&mut self, commit: &str) -> Result<Json, Stop> {
        Ok(self.payload(commit)?.value)
    }

    /// Writes the events of a plan in one transaction. A guarded commit does
    /// not happen in a run that was cancelled or in a ledger that is halted.
    pub(crate) fn commit(
        &mut self,
        guarded: bool,
        plan: &mut dyn FnMut(&Look<'_, '_>) -> Planned,
    ) -> Result<(), Stop> {
        if self.is_replay() {
            return self.compare(guarded, plan);
        }
        let Journal {
            ledger,
            run,
            log,
            fence,
            released,
            ..
        } = self;
        let written = ledger.write_held(run, *fence, |tx| {
            catch_up(tx, run, log)?;
            if guarded && !log.run.is_stopping() && tx.is_halted()? {
                tx.append(run, "cancel_requested", object([("by", word("halt"))]))?;
                catch_up(tx, run, log)?;
            }
            if guarded && log.run.is_stopping() {
                return Ok(false);
            }
            let now = tx.now();
            let plan = plan(&Look { tx, log, now })?;
            for step in plan.steps {
                write(tx, run, step)?;
            }
            catch_up(tx, run, log)?;
            if log.state().is_end() {
                tx.withdraw(run)?;
            }
            if plan.rests {
                tx.release(run, *fence)?;
                *released = true;
            }
            Ok(true)
        });
        match written {
            Ok(true) => Ok(()),
            Ok(false) => halt(Why::Stopping),
            Err(refused) => {
                if !matches!(refused, Refused::Stopped | Refused::Unanswered) {
                    self.again()?;
                }
                error(refused.into())
            }
        }
    }

    /// Whether data of the run may leave this computer for a model now. An
    /// approval that the journal does not name yet is found, judged and written
    /// down in one transaction.
    pub(crate) fn may_leave(&mut self, accepted: &Json, settings: &Settings) -> Result<bool, Stop> {
        use crate::start::{leave, name_approval};
        let known = self.log.leave.clone();
        let found = self.read(|tx| leave(tx, accepted, settings).map_err(stored))?;
        let Some(found) = found else {
            return Ok(false);
        };
        if known.as_ref() == Some(&found.0) {
            return Ok(true);
        }
        let Journal {
            ledger,
            run,
            log,
            fence,
            ..
        } = self;
        let written = ledger.write_held(run, *fence, |tx| {
            catch_up(tx, run, log)?;
            let Some(found) = leave(tx, accepted, settings).map_err(stored)? else {
                return Ok(false);
            };
            if log.leave.as_ref() != Some(&found.0) {
                name_approval(tx, run, "egress_approved", found)?;
                catch_up(tx, run, log)?;
            }
            Ok(true)
        });
        match written {
            Ok(may) => Ok(may),
            Err(refused) => {
                if !matches!(refused, Refused::Stopped | Refused::Unanswered) {
                    self.again()?;
                }
                error(refused.into())
            }
        }
    }

    /// Reads the halt, a cancel and the permissions of a write once more, right
    /// before it is sent. The lease is fresh again after it.
    pub(crate) fn may_send(&mut self, permissions: &[Json]) -> Result<bool, Stop> {
        let Journal {
            ledger, run, fence, ..
        } = self;
        let may = ledger.write_held(run, *fence, |tx| {
            let stops = tx.is_halted()? || tx.run(run)?.is_stopping();
            Ok(!stops && in_force(permissions, tx.now()))
        });
        may.or_else(|refused| error(refused.into()))
    }

    /// Reads the journal once more from its start: what a transaction that
    /// was undone had added is not there.
    fn again(&mut self) -> Result<(), Stop> {
        let run = &self.run;
        let log = self.ledger.read(|tx| {
            let mut log = Log::new(tx.unwritten(run));
            catch_up(tx, run, &mut log)?;
            Ok(log)
        });
        match log {
            Ok(log) => {
                self.log = log;
                Ok(())
            }
            Err(refused) => error(refused.into()),
        }
    }

    pub(crate) fn release(&mut self) -> Result<(), Error> {
        if self.is_replay() || self.released {
            return Ok(());
        }
        let (run, fence) = (&self.run, self.fence);
        self.ledger.write(|tx| tx.release(run, fence))?;
        self.released = true;
        Ok(())
    }

    /// In a replay, takes what came from outside up to the next event that
    /// the engine has to make itself.
    pub(crate) fn sync(&mut self) -> Result<(), Stop> {
        while let Some((event, hash)) = self.next() {
            if !is_given(&event) {
                break;
            }
            let is_lease = text(&event, "type") == "lease_acquired";
            self.accept(&event, &hash)?;
            if is_lease && self.driving {
                self.driving = false;
                return halt(Why::Again);
            }
        }
        Ok(())
    }

    fn next(&self) -> Option<(Json, String)> {
        let tape = self.tape.as_ref()?;
        tape.events.get(tape.at).cloned()
    }

    fn accept(&mut self, event: &Json, hash: &str) -> Result<(), Stop> {
        let Journal {
            ledger, log, tape, ..
        } = self;
        let seq = log.run.seq().saturating_add(1);
        let taken = ledger.read(|tx| {
            if text(event, "type") == "card_shown" && !is_same_card(tx, log, event)? {
                return Ok(false);
            }
            log.take(tx, event, hash)?;
            Ok(true)
        });
        match taken {
            Ok(true) => {}
            Ok(false) => return error(Error::Diverged(seq)),
            Err(refused) => return error(refused.into()),
        }
        if let Some(tape) = tape {
            tape.at = tape.at.saturating_add(1);
        }
        Ok(())
    }

    /// Whether the replay has come to the end of what is stored.
    pub(crate) fn is_over(&self) -> bool {
        self.tape
            .as_ref()
            .is_some_and(|tape| tape.at >= tape.events.len())
    }

    /// Called where a live drive turns to the outside: a replay has nothing
    /// to ask, so its journal ends here or is another one.
    pub(crate) fn stuck(&self) -> Result<(), Stop> {
        if !self.is_replay() {
            return Ok(());
        }
        if self.is_over() {
            return halt(Why::Rest);
        }
        self.diverged()
    }

    /// What a setting of this computer decided. A replay reads it from how
    /// the run went on: whether it failed by this name.
    pub(crate) fn refuses(&mut self, fault: &str, now: bool) -> Result<bool, Stop> {
        if !self.is_replay() {
            return Ok(now);
        }
        self.sync()?;
        let next = self.next();
        Ok(next.is_some_and(|(event, _)| text(get(&event, "data"), "fault") == fault))
    }

    pub(crate) fn at(&self) -> usize {
        self.tape.as_ref().map_or(0, |tape| tape.at)
    }

    pub(crate) fn drives(&mut self) {
        self.driving = true;
    }

    pub(crate) fn rests(&mut self) {
        self.driving = false;
    }

    pub(crate) fn diverged<T>(&self) -> Result<T, Stop> {
        error(Error::Diverged(self.log.run.seq().saturating_add(1)))
    }

    /// Takes the rest of the journal without making it again, when a value
    /// that is needed for that is erased.
    pub(crate) fn skip(&mut self) -> Result<(), Stop> {
        while let Some((event, hash)) = self.next() {
            self.accept(&event, &hash)?;
        }
        Ok(())
    }

    fn compare(
        &mut self,
        guarded: bool,
        plan: &mut dyn FnMut(&Look<'_, '_>) -> Planned,
    ) -> Result<(), Stop> {
        self.sync()?;
        let Some((next, _)) = self.next() else {
            return halt(Why::Rest);
        };
        if guarded && self.log.run.is_stopping() {
            return halt(Why::Stopping);
        }
        let now = time_ms(text(&next, "at")).unwrap_or_default();
        let log = &self.log;
        let planned = self.ledger.read(|tx| plan(&Look { tx, log, now }));
        let planned = planned.or_else(|refused| error(refused.into()))?;
        for step in planned.steps {
            let Some((stored, hash)) = self.next() else {
                return halt(Why::Rest);
            };
            if !self.is_same(&step, &stored, &hash)? {
                return self.diverged();
            }
            self.accept(&stored, &hash)?;
        }
        Ok(())
    }

    fn is_same(&mut self, step: &Step, stored: &Json, hash: &str) -> Result<bool, Stop> {
        let data = get(stored, "data");
        match step {
            Step::Event(kind, parts) => {
                let Some(made) = self.again_object(parts, data)? else {
                    return Ok(false);
                };
                let mut event = stored.clone();
                if let Json::Object(members) = &mut event {
                    members.insert("type".to_owned(), word(kind));
                    members.insert("data".to_owned(), made);
                }
                Ok(mandate_ledger::digest(&event) == hash)
            }
            Step::Proof { .. } => Ok(text(stored, "type") == "evidence_recorded"
                && self.is_proof(step, text(data, "evidence"))?),
        }
    }

    /// Whether the evidence with this id is what a step would record.
    pub(crate) fn is_proof(&mut self, step: &Step, id: &str) -> Result<bool, Stop> {
        let Step::Proof {
            command,
            contract,
            criterion,
            passed,
            subject: (class, value),
        } = step
        else {
            return Ok(false);
        };
        let record = self.read(|tx| tx.evidence(id))?;
        let same = [
            ("command", command),
            ("contract", contract),
            ("criterion", criterion),
        ]
        .iter()
        .all(|(name, wanted)| text(&record, name) == *wanted)
            && get(&record, "passed") == &Json::Bool(*passed)
            && get(&record, "decision") == &NULL;
        let slot = get(&record, "subject");
        Ok(same && self.is_slot(slot, Purpose::Subject, *class, value)?)
    }

    /// Whether stored data of an event is what a step would write.
    pub(crate) fn is_data(&mut self, step: &Step, data: &Json) -> Result<bool, Stop> {
        let Step::Event(_, parts) = step else {
            return Ok(false);
        };
        Ok(self.again_object(parts, data)?.as_ref() == Some(data))
    }

    pub(crate) fn is_slot(
        &mut self,
        slot: &Json,
        of: Purpose,
        class: Class,
        value: &Json,
    ) -> Result<bool, Stop> {
        if text(slot, "of") != of.name() || text(slot, "class") != class.name() {
            return Ok(false);
        }
        let commit = text(slot, "commit");
        let kept = match self.payload(commit) {
            Ok(kept) => kept.value,
            Err(Stop::Core(Halted(Why::Erased))) => return Ok(true),
            Err(other) => return Err(other),
        };
        let fits = self.read(|tx| tx.is_value(commit, value))?;
        Ok(kept == *value && fits == Some(true))
    }

    fn again_part(&mut self, part: &Part, stored: &Json) -> Result<Option<Json>, Stop> {
        Ok(match part {
            Part::Json(json) => Some(json.clone()),
            Part::Said(_) => Some(stored.clone()),
            Part::Put(of, class, value) => self
                .is_slot(stored, *of, *class, value)?
                .then(|| stored.clone()),
            Part::List(parts) => {
                let mut items = Vec::new();
                for (i, part) in parts.iter().enumerate() {
                    let stored = list(stored).get(i).unwrap_or(&NULL);
                    match self.again_part(part, stored)? {
                        Some(item) => items.push(item),
                        None => return Ok(None),
                    }
                }
                Some(Json::List(items))
            }
            Part::Object(parts) => self.again_object(parts, stored)?,
        })
    }

    fn again_object(
        &mut self,
        parts: &[(&'static str, Part)],
        stored: &Json,
    ) -> Result<Option<Json>, Stop> {
        let mut members = std::collections::BTreeMap::new();
        for (name, part) in parts {
            match self.again_part(part, get(stored, name))? {
                Some(made) => members.insert((*name).to_owned(), made),
                None => return Ok(None),
            };
        }
        Ok(Some(Json::Object(members)))
    }
}

/// The card of a question is made again from what is stored (DEC-62).
fn is_same_card(tx: &Tx<'_>, log: &Log, event: &Json) -> Result<bool, Refused> {
    let data = get(event, "data");
    let card = get(data, "card");
    let Some(wait) = log.run.waits().get(text(data, "command")) else {
        return Ok(false);
    };
    let request = tx.payload(text(get(&wait.data, "request"), "commit"))?;
    let shown = tx.payload(text(get(card, "text"), "commit"))?;
    let (Some(request), Some(shown)) = (request, shown) else {
        return Ok(true);
    };
    let program = tx.package(text(log.run.accepted(), "package"))?.1;
    let label = role_label(&program, text(&wait.data, "role"));
    let setting = mandate_card::Setting {
        role: &label,
        workflow: text(log.run.accepted(), "workflow"),
        deadline: as_text(get(&wait.data, "deadline")),
    };
    Ok([Kept::Software, Kept::Authenticator].iter().any(|kept| {
        let locale = text(card, "locale");
        let made = mandate_card::question(&request.value, &setting, *kept, locale);
        made.is_some_and(|made| {
            made.template == text(card, "template") && as_text(&shown.value) == Some(&made.text)
        })
    }))
}

/// The label of a role of a program.
pub(crate) fn role_label(program: &Json, role: &str) -> String {
    let label = text(get(get(program, "defs"), role), "label");
    let label = if label.is_empty() { role } else { label };
    label.to_owned()
}

fn put(tx: &mut Tx<'_>, part: Part) -> Result<Json, Refused> {
    Ok(match part {
        Part::Json(json) | Part::Said(json) => json,
        Part::Put(of, class, value) => tx.keep(of, class, &value)?.json(),
        Part::List(parts) => {
            let parts = parts.into_iter().map(|part| put(tx, part));
            Json::List(parts.collect::<Result<_, _>>()?)
        }
        Part::Object(parts) => put_object(tx, parts)?,
    })
}

fn put_object(tx: &mut Tx<'_>, parts: Vec<(&'static str, Part)>) -> Result<Json, Refused> {
    let parts = parts.into_iter();
    let parts = parts.map(|(name, part)| Ok((name.to_owned(), put(tx, part)?)));
    Ok(Json::Object(parts.collect::<Result<_, Refused>>()?))
}

fn write(tx: &mut Tx<'_>, run: &str, step: Step) -> Result<(), Refused> {
    match step {
        Step::Event(kind, parts) => {
            let data = put_object(tx, parts)?;
            tx.append(run, kind, data)?;
        }
        Step::Proof {
            command,
            contract,
            criterion,
            passed,
            subject: (class, value),
        } => {
            let subject = tx.keep(Purpose::Subject, class, &value)?;
            let one = Evidence {
                command: &command,
                contract: &contract,
                criterion: &criterion,
                by_person: false,
                passed,
                subject: &subject,
                detail: None,
                decision: None,
            };
            tx.prove(run, &one)?;
        }
    }
    Ok(())
}
