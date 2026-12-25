use std::rc::Rc;

use mandate_card::Request;
use mandate_lang::adapter::{Effect, Operation, Retry};
use mandate_lang::check::file_problem;
use mandate_lang::lock::sample;
use mandate_ledger::{Class, Error as Refused, Purpose, State};
use mandate_runtime::{Int, Json, Receipt, Value};

use crate::drive::{
    Asks, CORE, Drive, Failed, Kit, Question, attention, class, deadline, event, installed_digest,
    json_of, named, refusal, told, waiting,
};
use crate::journal::{Look, Part, Plan, Step, halt, in_force};
use crate::json::{as_text, get, int, number, object, optional, text, word};
use crate::log::How;
use crate::params;
use crate::seam::{Ended, Fault, Returned, Stop, Why, Write};
use crate::{Call, Called, Error, Found};

/// How long the permission lasts that the runtime itself gives.
const PERMITTED: i64 = 15 * 60 * 1000;
const MOST_NOT_SENT: i64 = 3;

fn retry_name(retry: Retry) -> &'static str {
    match retry {
        Retry::ReadOnly => "read_only",
        Retry::Idempotent => "idempotent",
        Retry::Reconcilable => "reconcilable",
        Retry::NonRetryable => "non_retryable",
    }
}

/// The value of the member of the parameters that is the business key.
fn key_of<'w>(operation: &Operation, params: &'w Json) -> Option<&'w str> {
    let member = operation.key.as_deref()?;
    Some(as_text(get(params, member)).unwrap_or_default())
}

/// What is written before a run is left to a person because of writes
/// without an answer (JNL-89).
pub(crate) fn left(look: &Look<'_, '_>, kit: &Kit, open: &[String]) -> Result<Vec<Step>, Refused> {
    let log = look.log;
    let mut steps = Vec::new();
    for command in open {
        let Some(action) = log.run.actions().get(command) else {
            continue;
        };
        let known = log.unknown.get(command);
        let said = known.is_some_and(|known| !known.is_disjoint(&action.open));
        if !said && let Some(visit) = action.open.last() {
            steps.push(event(
                "action_unknown",
                [
                    ("command", Part::Json(word(command))),
                    ("visit", Part::Json(number(*visit))),
                    ("detail", Part::Json(Json::Null)),
                ],
            ));
        }
        let of_action = |name: &&String| {
            let wait = log.run.waits().get(*name);
            wait.is_some_and(|wait| {
                text(&wait.data, "kind") == "reconcile"
                    && as_text(get(&wait.data, "action")) == Some(command)
            })
        };
        let asked = log.asked.iter().filter(of_action).count();
        if text(&action.data, "retry") == "reconcilable" || log.open_waits().any(|w| of_action(&w))
        {
            continue;
        }
        let slot = get(&action.data, "params");
        let kept = look.tx.payload(text(slot, "commit"))?;
        let params_json = kept.as_ref().map_or(&Json::Null, |kept| &kept.value);
        let name = if asked == 0 {
            format!("{command}/reconcile")
        } else {
            format!("{command}/reconcile/{}", asked.saturating_add(1))
        };
        let label = kit.output_label(text(params_json, "output"));
        let question = Question {
            command: &name,
            kind: "reconcile",
            role: kit.owner(),
            action: Some(command),
            about: Part::Json(Json::Null),
            request: Request::Reconcile {
                output: label,
                file: text(params_json, "name").to_owned(),
                shown: params::shown(params_json),
            },
            class: kept.map_or(Class::Confidential, |kept| kept.slot.class),
            deadline: Json::Null,
        };
        steps.push(question.step());
    }
    steps.push(attention("open_actions", open));
    Ok(steps)
}

impl Drive<'_, '_, '_> {
    /// Asks the adapters what became of the writes without an answer, before
    /// anything else is done.
    pub(crate) fn settle(&mut self) -> Result<(), Stop> {
        let log = &self.journal.log;
        let asks = match self.asks {
            Asks::Always => true,
            Asks::WhileRunning => !log.run.is_stopping() && !self.is_halted()?,
            Asks::Never => false,
        };
        if self.journal.is_replay() || !asks {
            return Ok(());
        }
        for command in self.journal.log.open_actions() {
            let Some(action) = self.journal.log.run.actions().get(&command).cloned() else {
                continue;
            };
            if text(&action.data, "retry") != "reconcilable" {
                continue;
            }
            self.find(&command, &action.data)?;
        }
        Ok(())
    }

    fn is_halted(&mut self) -> Result<bool, Stop> {
        self.journal.read(|tx| tx.is_halted())
    }

    fn find(&mut self, command: &str, data: &Json) -> Result<(), Stop> {
        let kit = Rc::clone(&self.kit);
        let effect = text(data, "effect");
        let known = kit.adapters.iter().find_map(|(name, one)| {
            let operation = effect.strip_prefix(name.as_str())?.strip_prefix('.')?;
            Some((name, operation, one.adapter.operations.get(operation)?))
        });
        let Some((adapter, name, operation)) = known else {
            return Ok(());
        };
        let slot = get(data, "params");
        let params = self.journal.value(text(slot, "commit"))?;
        let params = params::unpack(&params);
        let (Some(asked), Some(secrets)) = (
            operation.reconcile.as_deref(),
            kit.secrets(adapter, self.outside),
        ) else {
            return Ok(());
        };
        let key = self.idempotency(adapter, name, operation, &params)?;
        let path = self.path(text(&params, "output"))?;
        let found = self.outside.adapters.find(&Call {
            adapter,
            operation: asked,
            params: &params,
            key: key.as_deref(),
            secrets: &secrets,
            path: path.as_deref(),
            columns: None,
        });
        let (answer, receipt) = match found {
            Found::Applied(bytes) => match receipt_of(&kit, adapter, name, &bytes, &params) {
                Some(receipt) => ("applied", Some(receipt)),
                None => ("unknown", None),
            },
            Found::NotApplied => ("not_applied", None),
            Found::Unknown => ("unknown", None),
            Found::Stopped => return halt(Why::Error(Box::new(Error::Stopped))),
        };
        let of = Class::of(text(slot, "class")).unwrap_or(Class::Confidential);
        self.journal.commit(false, &mut |_| {
            let receipt = receipt
                .as_ref()
                .map(|receipt| Part::Put(Purpose::Receipt, of, json_of(receipt)));
            Ok(Plan::of(vec![event(
                "action_reconciled",
                [
                    ("command", Part::Json(word(command))),
                    ("answer", Part::Json(word(answer))),
                    ("source", Part::Json(word("adapter"))),
                    ("decision", Part::Json(Json::Null)),
                    ("receipt", receipt.unwrap_or(Part::Json(Json::Null))),
                ],
            )]))
        })
    }

    fn idempotency(
        &mut self,
        adapter: &str,
        name: &str,
        operation: &Operation,
        params: &Json,
    ) -> Result<Option<String>, Stop> {
        let Some(key) = key_of(operation, params) else {
            return Ok(None);
        };
        let effect = effect_of(adapter, name);
        let place = self.destination(params)?;
        self.journal
            .read(|tx| Ok(Some(tx.idempotency(&place, &effect, key))))
    }

    /// Where a write goes: the folder that its output is bound to.
    fn destination(&mut self, params: &Json) -> Result<String, Stop> {
        let output = text(params, "output");
        Ok(self.path(output)?.unwrap_or_else(|| output.to_owned()))
    }

    /// What follows the body: the question about a sample, the files and the
    /// result (IR-65).
    pub(crate) fn finish(&mut self, ended: &Ended) -> Result<(), Stop> {
        let kit = Rc::clone(&self.kit);
        self.sample(&kit, ended)?;
        for write in &ended.writes {
            let operation = operation_of(&kit, write)?;
            let blank = key_of(operation, &write.params).is_some_and(|key| key.trim().is_empty());
            if blank {
                return named("empty_key", Some(&write.command));
            }
        }
        for write in &ended.writes {
            let ending = if write.operation == "write_new_workbook" {
                ".xlsx"
            } else {
                ".csv"
            };
            if file_problem(&write.file, ending).is_some() {
                return named("file_name", Some(&write.command));
            }
        }
        let mut receipts = Vec::new();
        for write in &ended.writes {
            receipts.push(self.act(&kit, write)?);
        }
        let mut outputs = Vec::new();
        for (receipt, write) in receipts.iter().zip(&ended.writes) {
            if let Some(Value::Receipt(receipt)) = receipt {
                let digest = word(receipt.digest());
                outputs.push(Part::Put(Purpose::File, class(write.class), digest));
            }
        }
        let (result, of) = match &ended.result {
            Returned::Value(value, of) => (json_of(value), class(*of)),
            Returned::Receipt(i) => {
                let receipt = receipts.get(*i).cloned().flatten();
                let of = ended
                    .writes
                    .get(*i)
                    .map_or(Class::Confidential, |write| class(write.class));
                (receipt.as_ref().map_or(Json::Null, json_of), of)
            }
        };
        let mut outputs = Some(outputs);
        self.journal.commit(true, &mut |_| {
            Ok(Plan::last(vec![event(
                "run_succeeded",
                [
                    ("result", Part::Put(Purpose::Result, of, result.clone())),
                    ("outputs", Part::List(outputs.take().unwrap_or_default())),
                ],
            )]))
        })
    }

    /// LOCK-16 to LOCK-18.
    fn sample(&mut self, kit: &Kit, ended: &Ended) -> Result<(), Stop> {
        let rows = int(get(&kit.accepted, "assurance"), "sample_rows");
        let rows = usize::try_from(rows).unwrap_or(usize::MAX);
        if ended.writes.is_empty() || rows == 0 || ended.undecided.is_empty() {
            return Ok(());
        }
        let command = format!("{CORE}sample");
        self.journal.sync()?;
        let places = sample(self.journal.run(), ended.undecided.len(), rows);
        let shown = places.iter().filter_map(|at| ended.undecided.get(*at));
        let of = shown.clone().map(|(_, of)| class(*of)).max();
        let of = of.unwrap_or(Class::Confidential);
        let shown: Vec<_> = shown.map(|(row, _)| row.clone()).collect();
        let all = i64::try_from(ended.undecided.len()).unwrap_or(i64::MAX);
        let question = |deadline: Json| Question {
            command: &command,
            kind: "answer",
            role: kit.owner(),
            action: None,
            about: Part::Json(Json::Null),
            request: Request::Sample {
                rows: shown.clone(),
                of: all,
            },
            class: of,
            deadline,
        };
        if self.journal.log.run.waits().contains_key(&command) {
            self.same_question(question(Json::Null))?;
            return match self.answer(&command)? {
                Value::Bool(true) => Ok(()),
                _ => named("sample_refused", Some(&command)),
            };
        }
        self.visible(kit.owner(), of, &command)?;
        let within = self.settings.answer_within;
        self.open(false, &mut |now| {
            let question = question(deadline(now, within));
            vec![(command.clone(), question.step())]
        })
    }

    /// Writes one file, or takes the receipt of the write that did. The
    /// receipt is missing when nothing is written in this mode or when a
    /// person said that the write took effect.
    fn act(&mut self, kit: &Kit, write: &Write) -> Result<Option<Value>, Stop> {
        let command = write.command.as_str();
        let operation = operation_of(kit, write)?;
        let mut params = None;
        if let Some(key) = key_of(operation, &write.params) {
            match self.claim(kit, write, key)? {
                How::Claimed(slot) => params = Some(slot),
                How::Reused(Some(receipt)) => {
                    let receipt = self.journal.value(&receipt)?;
                    return Ok(Some(Value::from_json(&receipt)?));
                }
                How::Reused(None) => return Ok(None),
                How::Conflict => return named("operation_conflict", Some(command)),
                How::Held => {
                    self.journal.commit(true, &mut |look| {
                        let open = look.log.open_actions();
                        Ok(Plan::last(vec![attention("operation_held", &open)]))
                    })?;
                    return halt(Why::Rest);
                }
            }
        }
        self.same_write(write)?;
        loop {
            self.journal.sync()?;
            let log = &self.journal.log;
            let Some(action) = log.run.actions().get(command) else {
                self.prepare(kit, write, operation, params.as_ref())?;
                continue;
            };
            if action.done {
                let receipt = action.receipt.clone();
                return match action.outcome {
                    "applied" => match receipt {
                        Some(receipt) => {
                            let receipt = self.journal.value(&receipt)?;
                            Ok(Some(Value::from_json(&receipt)?))
                        }
                        None => Ok(None),
                    },
                    "would_apply" => Ok(None),
                    "rejected" => {
                        let fault = log.rejected.get(command);
                        named(fault.map_or("rejected", String::as_str), Some(command))
                    }
                    "unknown" => named("unknown_outcome", Some(command)),
                    _ if log.is_declined(command) => named("declined", Some(command)),
                    _ => named("invalid_parameters", Some(command)),
                };
            }
            if !action.open.is_empty() {
                let sent = log.sent.get(command).copied().unwrap_or_default();
                let said = log
                    .unknown
                    .get(command)
                    .is_some_and(|known| !known.is_disjoint(&action.open));
                if operation.retry != Retry::Idempotent || sent > 0 || said {
                    self.leave(kit)?;
                    return halt(Why::Rest);
                }
            }
            if log.failures(command, "action_not_sent") >= MOST_NOT_SENT {
                self.journal.commit(true, &mut |look| {
                    let open = look.log.open_actions();
                    Ok(Plan::last(vec![attention("not_sent", &open)]))
                })?;
                return halt(Why::Rest);
            }
            self.step(kit, write, operation)?;
        }
    }

    /// Goes on only when a write that stands in the journal is this one: what
    /// a person approved, or what may have been sent, is sent and no other.
    fn same_write(&mut self, write: &Write) -> Result<(), Stop> {
        self.journal.sync()?;
        let action = self.journal.log.run.actions().get(&write.command);
        let Some(data) = action.map(|action| action.data.clone()) else {
            return Ok(());
        };
        let (of, params) = (class(write.class), params::pack(&write.params));
        let effect = effect_of(&write.adapter, &write.operation);
        let slot = get(&data, "params");
        let same = text(&data, "effect") == effect
            && self.journal.is_slot(slot, Purpose::Params, of, &params)?;
        if same {
            Ok(())
        } else {
            self.journal.diverged()
        }
    }

    fn leave(&mut self, kit: &Kit) -> Result<(), Stop> {
        self.journal.commit(true, &mut |look| {
            let open = look.log.open_actions();
            Ok(Plan::last(left(look, kit, &open)?))
        })
    }

    fn fits(&self, kit: &Kit, write: &Write) -> bool {
        kit.adapters.get(&write.adapter).is_some_and(|one| {
            let operation = get(get(&one.manifest, "operations"), &write.operation);
            crate::schema::fits(get(operation, "input_schema"), &write.params)
        })
    }

    /// Whose the operation is that a business key names (JNL-13 to JNL-16).
    fn claim(&mut self, kit: &Kit, write: &Write, key: &str) -> Result<How, Stop> {
        let command = write.command.as_str();
        let place = self.destination(&write.params)?;
        let effect = effect_of(&write.adapter, &write.operation);
        let of = class(write.class);
        let run = self.journal.run().to_owned();
        loop {
            self.journal.sync()?;
            let ours = self
                .journal
                .read(|tx| Ok(tx.operation(&place, &effect, key)))?;
            if let Some(known) = self.journal.log.operations.get(command) {
                let (same, how) = (known.operation == ours, known.how.clone());
                if !same {
                    return self.journal.diverged();
                }
                if let How::Claimed(slot) = &how
                    && !self.journal.is_slot(
                        slot,
                        Purpose::Params,
                        of,
                        &params::pack(&write.params),
                    )?
                {
                    return self.journal.diverged();
                }
                return Ok(how);
            }
            let within = self.settings.answer_within;
            self.journal.commit(true, &mut |look| {
                let empty = object([]);
                if let Some(plan) = Self::budget(kit, within, look, command, &empty)? {
                    return Ok(plan);
                }
                let step = owned(look, &run, write, &ours)?;
                Ok(Plan::of(vec![step]))
            })?;
            if self.journal.released {
                return halt(Why::Rest);
            }
        }
    }

    fn prepare(
        &mut self,
        kit: &Kit,
        write: &Write,
        operation: &Operation,
        params: Option<&Json>,
    ) -> Result<(), Stop> {
        let command = write.command.as_str();
        let owned = self.journal.log.operations.get(command);
        let owned = owned.map(|one| one.operation.clone());
        let adapter = installed_digest(kit, &write.adapter);
        let within = self.settings.answer_within;
        let mut rests = false;
        self.journal.commit(true, &mut |look| {
            let empty = object([]);
            if let Some(plan) = Self::budget(kit, within, look, command, &empty)? {
                rests = true;
                return Ok(plan);
            }
            let params = match params {
                Some(slot) => Part::Json(slot.clone()),
                None => {
                    let params = params::pack(&write.params);
                    Part::Put(Purpose::Params, class(write.class), params)
                }
            };
            let mut seen = std::collections::BTreeSet::new();
            let evidence = write.evidence.iter().filter(|id| seen.insert(id.as_str()));
            let evidence = evidence.map(|id| word(id)).collect();
            let effect = effect_of(&write.adapter, &write.operation);
            Ok(Plan::of(vec![event(
                "action_prepared",
                [
                    ("command", Part::Json(word(command))),
                    ("operation", Part::Json(optional(owned.as_deref()))),
                    ("effect", Part::Json(word(&effect))),
                    ("adapter", Part::Json(word(&adapter))),
                    (
                        "irreversible",
                        Part::Json(Json::Bool(operation.effect == Effect::Irreversible)),
                    ),
                    ("retry", Part::Json(word(retry_name(operation.retry)))),
                    ("params", params),
                    ("files", Part::Json(Json::List(Vec::new()))),
                    ("evidence", Part::Json(Json::List(evidence))),
                ],
            )]))
        })?;
        if rests { halt(Why::Rest) } else { Ok(()) }
    }

    /// The next step of a prepared action: a permission, a question, or the
    /// send.
    fn step(&mut self, kit: &Kit, write: &Write, operation: &Operation) -> Result<(), Stop> {
        let command = write.command.as_str();
        let of = class(write.class);
        let fits = self.fits(kit, write);
        let by_person =
            text(&kit.accepted, "mode") == "supervised" || operation.effect == Effect::Irreversible;
        let within = self.settings.answer_within;
        let fence = self.journal.fence();
        if by_person && kit.sends() && self.asks_person(command) {
            self.visible(kit.owner(), of, command)?;
        }
        let mut visit = None;
        let mut rests = false;
        self.journal.commit(true, &mut |look| {
            let run = &look.log.run;
            let Some(action) = run.actions().get(command) else {
                return Err(Refused::Refused("action_order".to_owned()));
            };
            let plain = |kind| event(kind, [("command", Part::Json(word(command)))]);
            if !kit.sends() {
                let kind = if fits {
                    "action_would_apply"
                } else {
                    "action_cancelled"
                };
                return Ok(Plan::of(vec![plain(kind)]));
            }
            let at = look.now;
            let in_force = in_force(&action.authorizations, at);
            let is_open = !action.open.is_empty();
            if !in_force && !by_person {
                return Ok(Plan::of(vec![event(
                    "action_authorized",
                    [
                        ("command", Part::Json(word(command))),
                        ("by", Part::Json(word("policy"))),
                        ("decision", Part::Json(Json::Null)),
                        ("expires", Part::Json(deadline(at, Some(PERMITTED)))),
                    ],
                )]));
            }
            if !in_force {
                let declined = look.log.is_declined(command);
                if declined && is_open {
                    rests = true;
                    return Ok(Plan::last(left(look, kit, &look.log.open_actions())?));
                }
                if declined {
                    return Ok(Plan::of(vec![plain("action_cancelled")]));
                }
                let asked = look.log.asked_about(command).count();
                let name = if asked == 0 {
                    format!("{command}/approve")
                } else {
                    format!("{command}/approve/{}", asked.saturating_add(1))
                };
                let question = Question {
                    command: &name,
                    kind: "approve",
                    role: kit.owner(),
                    action: Some(command),
                    about: Part::Json(Json::Null),
                    request: Request::Write {
                        output: write.label.clone(),
                        file: write.file.clone(),
                        shown: write.shown.clone(),
                        irreversible: operation.effect == Effect::Irreversible,
                    },
                    class: of,
                    deadline: deadline(at, within),
                };
                let steps = vec![question.step(), waiting(look, &[&name])];
                rests = true;
                return Ok(Plan::last(steps));
            }
            if !fits && is_open {
                rests = true;
                return Ok(Plan::last(left(look, kit, &look.log.open_actions())?));
            }
            if !fits {
                return Ok(Plan::of(vec![plain("action_cancelled")]));
            }
            let next = action.visits.saturating_add(1);
            visit = Some(next);
            Ok(Plan::of(vec![event(
                "action_committed",
                [
                    ("command", Part::Json(word(command))),
                    ("visit", Part::Json(number(next))),
                    ("fence", Part::Json(number(fence))),
                ],
            )]))
        })?;
        if rests {
            return halt(Why::Rest);
        }
        let Some(visit) = visit else {
            return Ok(());
        };
        if self.journal.is_replay() {
            return self.after_send(command, visit);
        }
        self.send(kit, write, operation, visit)
    }

    /// In a replay the answer to a send stands in the journal, or the drive
    /// ended there.
    fn after_send(&mut self, command: &str, visit: i64) -> Result<(), Stop> {
        self.journal.sync()?;
        let log = &self.journal.log;
        let action = log.run.actions().get(command);
        let open = action.is_some_and(|action| action.open.contains(&visit));
        let known = log.unknown.get(command);
        if open && !known.is_some_and(|known| known.contains(&visit)) {
            self.journal.stuck()?;
        }
        Ok(())
    }

    /// Whether the next step would ask a person for a permission.
    fn asks_person(&self, command: &str) -> bool {
        let action = self.journal.log.run.actions().get(command);
        action.is_some_and(|action| action.authorizations.is_empty())
    }

    fn send(
        &mut self,
        kit: &Kit,
        write: &Write,
        operation: &Operation,
        visit: i64,
    ) -> Result<(), Stop> {
        let command = write.command.as_str();
        let key = self.idempotency(&write.adapter, &write.operation, operation, &write.params)?;
        let path = self.path(&write.output)?;
        let action = self.journal.log.run.actions().get(command);
        let permissions = action.map(|action| action.authorizations.clone());
        let permissions = permissions.unwrap_or_default();
        let called = match kit.secrets(&write.adapter, self.outside) {
            None => Called::NotSent,
            Some(_) if !self.journal.may_send(&permissions)? => Called::NotSent,
            Some(secrets) => self.outside.adapters.call(&Call {
                adapter: &write.adapter,
                operation: &write.operation,
                params: &write.params,
                key: key.as_deref(),
                secrets: &secrets,
                path: path.as_deref(),
                columns: None,
            }),
        };
        let of = class(write.class);
        let unknown = |why: &str| {
            let why = why.to_owned();
            (
                "action_unknown",
                vec![("detail", Part::Put(Purpose::Detail, of, Json::Text(why)))],
            )
        };
        let mut answer = Some(match called {
            Called::Done(bytes) => {
                match receipt_of(kit, &write.adapter, &write.operation, &bytes, &write.params) {
                    Some(receipt) => {
                        let receipt = Part::Put(Purpose::Receipt, of, json_of(&receipt));
                        ("action_confirmed", vec![("receipt", receipt)])
                    }
                    None => unknown("the receipt does not fit"),
                }
            }
            Called::NotApplied(said) => rejected(refusal(&said, "not_applied"), of),
            Called::Refused { fault, said } => rejected(told(&fault, &said, "not_applied"), of),
            Called::NotSent => ("action_not_sent", Vec::new()),
            Called::Unknown(why) => unknown(&why),
            Called::Stopped => return halt(Why::Error(Box::new(Error::Stopped))),
        });
        self.journal.commit(false, &mut |look| {
            let action = look.log.run.actions().get(command);
            let alone = action.is_some_and(|action| action.open.len() == 1);
            let Some((mut kind, mut parts)) = answer.take() else {
                return Ok(Plan::default());
            };
            if kind == "action_rejected" && !alone {
                kind = "action_unknown";
                parts = vec![("detail", Part::Json(Json::Null))];
            }
            parts.push(("command", Part::Json(word(command))));
            parts.push(("visit", Part::Json(number(visit))));
            Ok(Plan::of(vec![Step::Event(kind, parts)]))
        })
    }
}

fn rejected((fault, said): Failed, of: Class) -> (&'static str, Vec<(&'static str, Part)>) {
    let said = said.map(|said| Part::Put(Purpose::Detail, of, Json::Text(said)));
    let parts = vec![
        ("fault", Part::Json(word(&fault))),
        ("detail", said.unwrap_or(Part::Json(Json::Null))),
    ];
    ("action_rejected", parts)
}

/// The step that says whose an operation is.
fn owned(look: &Look<'_, '_>, run: &str, write: &Write, operation: &str) -> Result<Step, Refused> {
    let command = ("command", Part::Json(word(&write.command)));
    let name = ("operation", Part::Json(word(operation)));
    let params = || {
        let params = params::pack(&write.params);
        (
            "params",
            Part::Put(Purpose::Params, class(write.class), params),
        )
    };
    let Some(owner) = look.tx.owner(operation)? else {
        return Ok(event("operation_claimed", [command, name, params()]));
    };
    let owner_run = ("owner_run", Part::Json(word(&owner.run)));
    let owner_event = ("owner_event", Part::Json(word(&owner.event)));
    let from = match owner.state.as_str() {
        "rejected" => Some("owner_rejected"),
        "cancelled" => Some("owner_cancelled"),
        "claimed" if owner.ended => Some("never_committed"),
        _ => None,
    };
    let same = look
        .tx
        .is_value(&owner.params, &params::pack(&write.params))?;
    if owner.run == run {
        let kind = if same == Some(true) && owner.state == "applied" {
            "operation_reused"
        } else {
            "operation_conflict"
        };
        let mut parts = vec![command, name, owner_run, owner_event];
        if kind == "operation_reused" {
            parts.push(("receipt", receipt_slot(look, owner.receipt.as_deref())?));
        }
        return Ok(Step::Event(kind, parts));
    }
    if let Some(reason) = from {
        let reason = ("reason", Part::Json(word(reason)));
        let parts = [command, name, params(), owner_run, owner_event, reason];
        return Ok(event("operation_taken_over", parts));
    }
    let held = match (same, owner.state.as_str()) {
        (None, _) => Some("params_erased"),
        (_, "applied") => None,
        (_, "claimed") => Some("owner_active"),
        (_, "sent") if !owner.ended && is_running(look, &owner.run)? => Some("owner_active"),
        _ => Some("unknown_outcome"),
    };
    if let Some(reason) = held {
        let reason = ("reason", Part::Json(word(reason)));
        let parts = [command, name, owner_run, owner_event, reason];
        return Ok(event("operation_held", parts));
    }
    if same == Some(true) {
        let receipt = ("receipt", receipt_slot(look, owner.receipt.as_deref())?);
        let parts = [command, name, owner_run, owner_event, receipt];
        return Ok(event("operation_reused", parts));
    }
    Ok(event(
        "operation_conflict",
        [command, name, owner_run, owner_event],
    ))
}

fn is_running(look: &Look<'_, '_>, run: &str) -> Result<bool, Refused> {
    let running = look.tx.runs(Some(State::Running))?;
    Ok(running.iter().any(|one| one.run == run))
}

fn receipt_slot(look: &Look<'_, '_>, receipt: Option<&str>) -> Result<Part, Refused> {
    let kept = match receipt {
        Some(receipt) => look.tx.payload(receipt)?,
        None => None,
    };
    Ok(Part::Json(kept.map_or(Json::Null, |kept| kept.slot.json())))
}

fn operation_of<'k>(kit: &'k Kit, write: &Write) -> Result<&'k Operation, Stop> {
    let operation = kit.operation(&write.adapter, &write.operation);
    operation.ok_or_else(|| {
        Stop::Fault(Fault {
            name: "adapter_mismatch".to_owned(),
            command: Some(write.command.clone()),
            detail: None,
        })
    })
}

fn effect_of(adapter: &str, operation: &str) -> String {
    format!("{adapter}.{operation}")
}

/// The receipt that the answer of an adapter says: `bytes` and `digest` of
/// the file, within the output schema.
fn receipt_of(
    kit: &Kit,
    adapter: &str,
    operation: &str,
    answer: &[u8],
    params: &Json,
) -> Option<Value> {
    let most = kit.operation(adapter, operation)?.output_bytes;
    if u64::try_from(answer.len()).ok()? > most {
        return None;
    }
    let answer = Json::read_outside(answer).ok()?;
    let manifest = &kit.adapters.get(adapter)?.manifest;
    let schema = get(get(get(manifest, "operations"), operation), "output_schema");
    if !crate::schema::fits(schema, &answer) {
        return None;
    }
    let bytes = Int::new(crate::json::as_int(get(&answer, "bytes"))?)?;
    let digest = as_text(get(&answer, "digest"))?;
    let receipt = Receipt::new(bytes, digest, text(params, "name"), text(params, "output"));
    receipt.ok().map(Value::Receipt)
}
