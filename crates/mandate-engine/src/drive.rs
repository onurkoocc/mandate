use std::collections::BTreeMap;
use std::rc::Rc;

use mandate_card::Request;
use mandate_lang::adapter::{Adapter, Operation};
use mandate_lang::check::Checked;
use mandate_lang::ir::{self, DefinitionKind, Program};
use mandate_lang::tariff::{Band, Tariff};
use mandate_ledger::{Amounts, Class, Error as Refused, Purpose, State, Tx, raw_digest, time_text};
use mandate_runtime::{Dec, Int, Json, Value};

use crate::eval;
use crate::journal::{Journal, Look, Part, Plan, Planned, Step, halt};
use crate::json::{NULL, as_int, as_text, get, int, number, object, optional, text, word};
use crate::log::Did;
use crate::seam::{Approval, Ask, Core, Fault, Halted, Infer, Proof, Read, Stop, Verdict, Why};
use crate::{Asked, Call, Called, Error, Outside, Settings};

/// What the commands of the core itself start with.
pub(crate) const CORE: &str = "/.core/";
const MOST_LOST: i64 = 3;
const MOST_THROTTLED: i64 = 5;
const MILLIONTHS: u32 = 6;

pub(crate) struct Installed {
    pub(crate) manifest: Json,
    pub(crate) digest: String,
    pub(crate) adapter: Adapter,
}

/// What a run is made of.
pub(crate) struct Kit {
    pub(crate) program: Program,
    pub(crate) checked: Checked,
    pub(crate) binding: Json,
    pub(crate) accepted: Json,
    pub(crate) adapters: BTreeMap<String, Installed>,
}

impl Kit {
    /// Reads a run and what it needs. An adapter whose manifest is not the
    /// pinned one is left out.
    pub(crate) fn of(tx: &mut Tx<'_>, run: &str, outside: &Outside<'_>) -> Result<Kit, Error> {
        let accepted = tx.run(run)?.accepted().clone();
        let (package, program) = tx.package(text(&accepted, "package"))?;
        let compiled = mandate_lang::compile_ir(program.to_canonical().as_bytes());
        let (program, checked) = compiled.map_err(|problems| {
            let reason = problems.first().map_or("package_mismatch", |p| p.reason);
            Error::Refused(reason.to_owned())
        })?;
        let binding = tx.binding(text(&accepted, "binding"))?;
        let binding = binding.ok_or_else(|| Error::Refused("wrong_binding".to_owned()))?;
        let pins = get(&package, "adapters");
        let adapters = crate::json::members(pins)
            .filter_map(|(name, pin)| {
                let one = installed(outside, name, text(pin, "manifest")).ok()?;
                Some((name.to_owned(), one))
            })
            .collect();
        Ok(Kit {
            program,
            checked,
            binding,
            accepted,
            adapters,
        })
    }

    pub(crate) fn operation(&self, adapter: &str, operation: &str) -> Option<&Operation> {
        self.adapters
            .get(adapter)?
            .adapter
            .operations
            .get(operation)
    }

    pub(crate) fn owner(&self) -> &str {
        text(&self.accepted, "owner")
    }

    /// `false` in the modes in which nothing is written.
    pub(crate) fn sends(&self) -> bool {
        matches!(text(&self.accepted, "mode"), "supervised" | "live")
    }

    /// The label of an output, or its name.
    pub(crate) fn output_label(&self, output: &str) -> String {
        match self.program.defs.get(output).map(|d| &d.kind) {
            Some(DefinitionKind::Output { label }) => label.clone(),
            _ => output.to_owned(),
        }
    }

    fn contract_digest(&self, contract: &str) -> Option<String> {
        let definition = self.program.defs.get(contract)?;
        let digest = mandate_lang::definition_digest(contract, definition);
        Some(digest.as_str().to_owned())
    }

    /// The values of the secrets of an adapter, by their names.
    pub(crate) fn secrets(
        &self,
        adapter: &str,
        outside: &Outside<'_>,
    ) -> Option<BTreeMap<String, String>> {
        let entries = get(get(&self.binding, "secrets"), adapter);
        crate::json::members(entries)
            .map(|(name, entry)| {
                let value = outside.places.secret(as_text(entry)?)?;
                Some((name.to_owned(), value))
            })
            .collect()
    }
}

pub(crate) fn installed_digest(kit: &Kit, adapter: &str) -> String {
    let known = kit.adapters.get(adapter);
    known.map_or_else(String::new, |one| one.digest.clone())
}

/// The manifest of an adapter, when it is the pinned one.
pub(crate) fn installed(outside: &Outside<'_>, name: &str, pin: &str) -> Result<Installed, String> {
    let manifest = outside.adapters.manifest(name);
    let manifest = manifest.filter(|manifest| mandate_ledger::digest(manifest) == pin);
    let manifest = manifest.ok_or_else(|| "adapter_mismatch".to_owned())?;
    let adapter = Adapter::read(&manifest).map_err(|refusal| refusal.reason.to_owned())?;
    let known = adapter.operations.keys().all(|operation| {
        let operation = get(get(&manifest, "operations"), operation);
        crate::schema::is_known(get(operation, "input_schema"))
            && crate::schema::is_known(get(operation, "output_schema"))
    });
    if !known {
        return Err("adapter_schema".to_owned());
    }
    Ok(Installed {
        manifest,
        digest: pin.to_owned(),
        adapter,
    })
}

pub(crate) fn class(class: ir::Class) -> Class {
    match class {
        ir::Class::Public => Class::Public,
        ir::Class::Internal => Class::Internal,
        ir::Class::Confidential => Class::Confidential,
        ir::Class::Restricted => Class::Restricted,
    }
}

pub(crate) fn json_of(value: &Value) -> Json {
    Json::read(value.to_canonical().as_bytes()).unwrap_or(Json::Null)
}

/// A name that an event takes; what came from outside may be none.
pub(crate) fn name_or(name: &str, other: &str) -> String {
    let good = name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if good { name } else { other }.to_owned()
}

/// What an adapter may refuse with under its own name: what a file or a place
/// can be like. Any other text could be a value of the run (JNL-8).
const REFUSALS: [&str; 40] = [
    "cell_too_long",
    "closed",
    "column_missing",
    "column_name",
    "column_twice",
    "column_type",
    "file_damaged",
    "file_exists",
    "file_missing",
    "file_name",
    "input_changed",
    "input_size",
    "invalid_parameters",
    "link",
    "no_permission",
    "no_space",
    "no_text",
    "not_allowed",
    "not_utf8",
    "other_kind",
    "output_changed",
    "output_exists",
    "output_folder",
    "pdf_form",
    "pdf_hidden_text",
    "pdf_letters",
    "pdf_locked",
    "pdf_unread_page",
    "pdf_unsupported",
    "separator_unclear",
    "sheet_missing",
    "sheet_name",
    "sheet_unclear",
    "storage",
    "stored_changed",
    "text_nul",
    "too_large",
    "workbook_kind",
    "written_differs",
    "xml_doctype",
];
const MOST_SAID: usize = 1000;

/// The name of a failure, and what was said when that is no name an event
/// may hold.
pub(crate) type Failed = (String, Option<String>);

/// The fault of an adapter's refusal.
pub(crate) fn refusal(said: &str, other: &str) -> Failed {
    if said == other || REFUSALS.contains(&said) {
        return (said.to_owned(), None);
    }
    (other.to_owned(), Some(cut(said)))
}

/// The fault of a refusal that comes with what was found.
pub(crate) fn told(fault: &str, said: &str, other: &str) -> Failed {
    match refusal(fault, other) {
        (fault, None) => (fault, Some(cut(said))),
        (other, Some(fault)) => (other, Some(cut(&format!("{fault}: {said}")))),
    }
}

fn cut(said: &str) -> String {
    said.chars().take(MOST_SAID).collect()
}

pub(crate) fn named<T>(fault: &str, command: Option<&str>) -> Result<T, Stop> {
    Err(Stop::Fault(Fault {
        name: fault.to_owned(),
        command: command.map(str::to_owned),
        detail: None,
    }))
}

/// How a drive came to be, which says whether adapters are asked about writes
/// without an answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    /// A person asked for just that.
    Always,
    /// Unless the run is stopping.
    WhileRunning,
    Never,
}

pub(crate) struct Drive<'d, 'j, 'h> {
    pub(crate) outside: &'d Outside<'d>,
    pub(crate) settings: &'d Settings,
    pub(crate) journal: Journal<'j, 'h>,
    pub(crate) kit: Rc<Kit>,
    pub(crate) asks: Asks,
}

/// The steps that end a run by a fault, or leave it to a person when a write
/// has no answer.
pub(crate) fn failing(look: &Look<'_, '_>, kit: &Kit, fault: &Fault) -> Planned {
    let log = look.log;
    let mut steps = Vec::new();
    let open = log.open_actions();
    for (command, action) in log.run.actions() {
        if !action.done && action.open.is_empty() {
            steps.push(event(
                "action_cancelled",
                [("command", Part::Json(word(command)))],
            ));
        }
    }
    if !open.is_empty() {
        steps.extend(crate::act::left(look, kit, &open)?);
        return Ok(Plan::last(steps));
    }
    for command in log.open_waits() {
        steps.push(close(command, "run_ended"));
    }
    steps.extend(charges(look));
    let detail = fault.detail.as_ref().map(|detail| {
        let (value, of) = &**detail;
        Part::Put(Purpose::Detail, class(*of), json_of(value))
    });
    steps.push(event(
        "run_failed",
        [
            ("fault", Part::Json(word(&name_or(&fault.name, "fault")))),
            ("command", Part::Json(optional(fault.command.as_deref()))),
            ("detail", detail.unwrap_or(Part::Json(Json::Null))),
        ],
    ));
    Ok(Plan::last(steps))
}

pub(crate) fn event<const N: usize>(kind: &'static str, parts: [(&'static str, Part); N]) -> Step {
    Step::Event(kind, parts.into())
}

pub(crate) fn attention(reason: &str, open: &[String]) -> Step {
    let open = open.iter().map(|command| word(command)).collect();
    event(
        "run_attention_required",
        [
            ("reason", Part::Json(word(reason))),
            ("actions", Part::Json(Json::List(open))),
            ("detail", Part::Json(Json::Null)),
        ],
    )
}

fn close(command: &str, reason: &str) -> Step {
    event(
        "wait_closed",
        [
            ("command", Part::Json(word(command))),
            ("reason", Part::Json(word(reason))),
        ],
    )
}

/// The attempts that were paid for, perhaps, and have no answer.
fn charges(look: &Look<'_, '_>) -> Vec<Step> {
    let commands = look.log.commands.iter();
    commands
        .filter(|(_, one)| one.state == Did::Dispatched && one.reserved != object([]))
        .map(|(command, one)| {
            event(
                "charge_possible",
                [
                    ("command", Part::Json(word(command))),
                    ("attempt", Part::Json(number(one.attempt))),
                    ("reserved", Part::Json(one.reserved.clone())),
                ],
            )
        })
        .collect()
}

/// The first limit that a step with this reservation would pass (IR-55).
fn over(look: &Look<'_, '_>, reserved: &Json) -> Option<(&'static str, Option<String>)> {
    let run = &look.log.run;
    let limits = Amounts::read(run.limits()).ok()?;
    let seconds = limits.count("seconds").unwrap_or(i64::MAX);
    if run.worked(look.now) >= seconds.saturating_mul(1000) {
        return Some(("seconds", None));
    }
    let sum = Amounts::read(reserved)
        .ok()
        .and_then(|reserved| run.used()?.plus(&reserved));
    let Some(sum) = sum else {
        return Some(("tokens", None));
    };
    let passes = |limit: Option<i64>, n: Option<i64>| limit.zip(n).is_some_and(|(l, n)| n > l);
    if passes(limits.count("tokens"), sum.count("tokens")) {
        return Some(("tokens", None));
    }
    crate::json::members(get(reserved, "spend"))
        .find(|(currency, _)| {
            let limit = limits.spend(currency);
            limit
                .zip(sum.spend(currency))
                .is_some_and(|(limit, n)| n > limit)
        })
        .map(|(currency, _)| ("spend", Some(currency.to_owned())))
}

/// What a question of the core or the program is opened with.
pub(crate) struct Question<'q> {
    pub(crate) command: &'q str,
    pub(crate) kind: &'q str,
    pub(crate) role: &'q str,
    pub(crate) action: Option<&'q str>,
    pub(crate) about: Part,
    pub(crate) request: Request,
    pub(crate) class: Class,
    pub(crate) deadline: Json,
}

impl Question<'_> {
    pub(crate) fn step(self) -> Step {
        let request = Part::Put(Purpose::Request, self.class, self.request.to_json());
        event(
            "wait_opened",
            [
                ("command", Part::Json(word(self.command))),
                ("kind", Part::Json(word(self.kind))),
                ("role", Part::Json(word(self.role))),
                ("action", Part::Json(optional(self.action))),
                ("about", self.about),
                ("request", request),
                ("deadline", Part::Said(self.deadline)),
            ],
        )
    }
}

pub(crate) fn waiting(look: &Look<'_, '_>, new: &[&str]) -> Step {
    let open = look.log.open_waits().map(String::as_str);
    let names: std::collections::BTreeSet<&str> = open.chain(new.iter().copied()).collect();
    let names = names.into_iter().map(word).collect();
    event("run_waiting", [("waits", Part::Json(Json::List(names)))])
}

/// The end of a time from now, or no end.
pub(crate) fn deadline(now: i64, within: Option<i64>) -> Json {
    let end = within.and_then(|within| time_text(now.saturating_add(within)).ok());
    end.map_or(Json::Null, Json::Text)
}

impl Drive<'_, '_, '_> {
    /// Drives until the run rests or has ended.
    pub(crate) fn go(&mut self) -> Result<(), Error> {
        if let Err(Stop::Core(Halted(Why::Error(error)))) = self.journal.sync() {
            return Err(*error);
        }
        self.journal.drives();
        loop {
            let at = (self.journal.at(), self.journal.log.run.seq());
            let stop = match self.turn() {
                Ok(()) => Stop::Core(Halted(Why::Rest)),
                Err(stop) => stop,
            };
            let done = match self.after(stop) {
                Ok(done) => done,
                Err(Stop::Core(Halted(Why::Error(error)))) => {
                    if matches!(*error, Error::Diverged(_)) {
                        self.journal.release()?;
                    }
                    return Err(*error);
                }
                Err(Stop::Core(Halted(Why::Rest))) => true,
                Err(_) => false,
            };
            if !self.journal.is_replay() {
                if done {
                    return self.journal.release();
                }
                continue;
            }
            if done {
                self.journal.rests();
                if let Err(Stop::Core(Halted(Why::Error(error)))) = self.journal.sync() {
                    return Err(*error);
                }
                if self.journal.is_over() {
                    return Ok(());
                }
            }
            self.journal.drives();
            if at == (self.journal.at(), self.journal.log.run.seq()) {
                return Err(Error::Diverged(at.1.saturating_add(1)));
            }
        }
    }

    /// What is left to do after a stop, and whether the drive is over.
    fn after(&mut self, stop: Stop) -> Result<bool, Stop> {
        match stop {
            Stop::Core(Halted(Why::Rest)) => Ok(true),
            Stop::Core(Halted(Why::Again)) => Ok(false),
            Stop::Core(Halted(Why::Stopping)) => self.wind_down().map(|()| true),
            Stop::Core(Halted(Why::Erased)) if self.journal.is_replay() => {
                self.journal.complete = false;
                self.journal.skip()?;
                Ok(true)
            }
            Stop::Core(Halted(Why::Erased)) => Err(Stop::Core(Halted(Why::Error(Box::new(
                Error::Refused("payload_erased".to_owned()),
            ))))),
            Stop::Core(error) => Err(Stop::Core(error)),
            Stop::Fault(fault) => {
                let kit = Rc::clone(&self.kit);
                let ended = self
                    .journal
                    .commit(true, &mut |look| failing(look, &kit, &fault));
                match ended {
                    Err(Stop::Core(Halted(Why::Stopping))) => self.wind_down().map(|()| true),
                    other => other.map(|()| true),
                }
            }
        }
    }

    fn turn(&mut self) -> Result<(), Stop> {
        self.journal.sync()?;
        if self.journal.log.state().is_end() {
            return Ok(());
        }
        self.settle()?;
        self.expire()?;
        self.journal.sync()?;
        let log = &self.journal.log;
        let (state, open) = (log.state(), !log.open_actions().is_empty());
        if log.run.is_stopping() {
            return halt(Why::Stopping);
        }
        let rests = match state {
            State::Waiting => log.open_waits().next().is_some(),
            State::AttentionRequired => open,
            _ => false,
        };
        if rests {
            return Ok(());
        }
        if state != State::Running {
            let run = vec![event("run_running", [])];
            let mut run = Some(run);
            self.journal
                .commit(true, &mut |_| Ok(Plan::of(run.take().unwrap_or_default())))?;
        }
        let log = &self.journal.log;
        if let Some(wait) = log.expired.first().cloned() {
            return named("answer_expired", Some(&wait));
        }
        let kit = Rc::clone(&self.kit);
        let input = text(get(&kit.accepted, "input"), "commit");
        let input = self.journal.value(input)?;
        let ended = eval::run(&kit.program, &kit.checked, &input, self)?;
        self.finish(&ended)
    }

    /// Ends the questions whose time is over.
    fn expire(&mut self) -> Result<(), Stop> {
        let log = &self.journal.log;
        let ends = log.open_waits().any(|name| {
            let wait = log.run.waits().get(name);
            wait.is_some_and(|wait| get(&wait.data, "deadline") != &NULL)
        });
        if self.journal.is_replay() || !ends {
            return Ok(());
        }
        self.journal.commit(false, &mut |look| {
            let over = look.log.open_waits().filter(|name| {
                let wait = look.log.run.waits().get(*name);
                let end = wait.and_then(|wait| as_text(get(&wait.data, "deadline")));
                end.is_some_and(|end| look.tx.at() > end)
            });
            let steps =
                over.map(|name| event("wait_expired", [("command", Part::Json(word(name)))]));
            Ok(Plan::of(steps.collect()))
        })
    }

    /// Ends a run that was cancelled or halted, or leaves it to a person
    /// when a write has no answer (JNL-36, JNL-90).
    fn wind_down(&mut self) -> Result<(), Stop> {
        let kit = Rc::clone(&self.kit);
        self.journal.sync()?;
        if self.journal.log.state().is_end() {
            return Ok(());
        }
        self.journal.commit(false, &mut |look| {
            let log = look.log;
            let mut steps = Vec::new();
            for (command, action) in log.run.actions() {
                if action.open.is_empty() && !action.done {
                    let command = Part::Json(word(command));
                    steps.push(event("action_cancelled", [("command", command)]));
                }
            }
            for command in log.open_waits() {
                let wait = log.run.waits().get(command);
                let action = wait.and_then(|wait| as_text(get(&wait.data, "action")));
                let action = action.and_then(|action| log.run.actions().get(action));
                let stays = wait.is_some_and(|wait| text(&wait.data, "kind") == "reconcile")
                    && action.is_some_and(|action| !action.open.is_empty());
                if !stays {
                    steps.push(close(command, "cancelled"));
                }
            }
            steps.extend(charges(look));
            let open = log.open_actions();
            if open.is_empty() {
                steps.push(event("run_cancelled", []));
                return Ok(Plan::last(steps));
            }
            if log.state() != State::AttentionRequired {
                let left = crate::act::left(look, &kit, &open)?;
                steps.splice(0..0, left);
            }
            Ok(Plan::last(steps))
        })
    }

    /// The highest class that a role may see.
    fn may_see(&self, role: &str) -> Class {
        let sees = self.settings.sees.get(role).copied();
        sees.map_or(Class::Confidential, class)
    }

    pub(crate) fn visible(&mut self, role: &str, of: Class, command: &str) -> Result<(), Stop> {
        let hidden = self.may_see(role) < of;
        if self.journal.refuses("not_visible_to_role", hidden)? {
            return named("not_visible_to_role", Some(command));
        }
        Ok(())
    }

    /// Opens questions, and rests until they are answered.
    pub(crate) fn open<T>(
        &mut self,
        counts: bool,
        questions: &mut dyn FnMut(i64) -> Vec<(String, Step)>,
    ) -> Result<T, Stop> {
        let kit = Rc::clone(&self.kit);
        self.journal.commit(true, &mut |look| {
            let questions = questions(look.now);
            let limit = as_int(get(look.log.run.limits(), "asks"));
            let new = i64::try_from(questions.len()).unwrap_or(i64::MAX);
            let first = questions.first().map(|(name, _)| name.clone());
            if counts
                && let Some(limit) = limit
                && look.log.asks().saturating_add(new) > limit
            {
                let first = first.unwrap_or_default();
                let mut plan = failing(look, &kit, &exhausted(&first))?;
                plan.steps.insert(0, asks_exhausted(&first, limit));
                return Ok(plan);
            }
            let names: Vec<&str> = questions.iter().map(|(name, _)| name.as_str()).collect();
            let rests = waiting(look, &names);
            let mut steps: Vec<Step> = Vec::new();
            for (_, step) in questions {
                steps.push(step);
            }
            steps.push(rests);
            Ok(Plan::last(steps))
        })?;
        halt(Why::Rest)
    }

    /// The value of the answer to a question.
    pub(crate) fn answer(&mut self, wait: &str) -> Result<Value, Stop> {
        let commit = self.journal.log.answers.get(wait).cloned();
        let Some(commit) = commit else {
            return halt(Why::Rest);
        };
        let value = self.journal.value(&commit)?;
        Ok(Value::from_json(&value)?)
    }

    /// The plan for a step that would pass a limit, or `None`.
    pub(crate) fn budget(
        kit: &Kit,
        within: Option<i64>,
        look: &Look<'_, '_>,
        command: &str,
        reserved: &Json,
    ) -> Result<Option<Plan>, Refused> {
        let Some((dimension, currency)) = over(look, reserved) else {
            return Ok(None);
        };
        let log = look.log;
        let fault = |name: &str| Fault {
            name: name.to_owned(),
            command: Some(command.to_owned()),
            detail: None,
        };
        let mut asked = log.asked.iter().rev();
        let last = asked.find(|name| {
            let wait = log.run.waits().get(*name);
            wait.is_some_and(|wait| text(&wait.data, "kind") == "budget")
        });
        let declined = last
            .and_then(|last| log.decided(last))
            .is_some_and(|record| text(record, "kind") == "decline");
        if declined {
            return failing(look, kit, &fault(dimension)).map(Some);
        }
        let episode = log.episodes.saturating_add(1);
        let exceeded = event(
            "budget_exceeded",
            [
                ("episode", Part::Json(number(episode))),
                ("dimension", Part::Json(word(dimension))),
                ("currency", Part::Json(optional(currency.as_deref()))),
            ],
        );
        let limits = log.run.limits();
        let limit = as_int(get(limits, "asks")).unwrap_or_default();
        if limit == 0 {
            let mut plan = failing(look, kit, &fault(dimension))?;
            plan.steps.insert(0, exceeded);
            return Ok(Some(plan));
        }
        if log.asks() >= limit {
            let mut plan = failing(look, kit, &fault("asks"))?;
            plan.steps
                .splice(0..0, [exceeded, asks_exhausted(command, limit)]);
            return Ok(Some(plan));
        }
        let name = format!("{CORE}budget/{episode}");
        let question = Question {
            command: &name,
            kind: "budget",
            role: kit.owner(),
            action: None,
            about: Part::Json(Json::Null),
            request: Request::Budget {
                dimension: dimension.to_owned(),
                limits: limits.clone(),
                used: used(look),
            },
            class: Class::Internal,
            deadline: deadline(look.now, within),
        };
        let steps = vec![exceeded, question.step(), waiting(look, &[&name])];
        Ok(Some(Plan::last(steps)))
    }

    /// Goes on only when a command that stands in the journal asked for the
    /// same: its answer is no answer to another request.
    fn same_request(&mut self, command: &str, of: Class, request: &Json) -> Result<(), Stop> {
        self.journal.sync()?;
        let known = self.journal.log.commands.get(command);
        let Some(slot) = known.map(|known| known.request.clone()) else {
            return Ok(());
        };
        if self.journal.is_slot(&slot, Purpose::Request, of, request)? {
            Ok(())
        } else {
            self.journal.diverged()
        }
    }

    /// Goes on only when the question that was opened under this command is
    /// this one. Its deadline is not compared.
    pub(crate) fn same_question(&mut self, question: Question<'_>) -> Result<(), Stop> {
        let wait = self.journal.log.run.waits().get(question.command);
        let stored = wait.map_or(Json::Null, |wait| wait.data.clone());
        if self.journal.is_data(&question.step(), &stored)? {
            Ok(())
        } else {
            self.journal.diverged()
        }
    }

    /// Writes the next attempt of a command, or stops at a limit.
    fn dispatch(
        &mut self,
        command: &str,
        kind: &'static str,
        of: Class,
        request: &Json,
        reserved: &Json,
    ) -> Result<(), Stop> {
        let kit = Rc::clone(&self.kit);
        let within = self.settings.answer_within;
        let mut attempt = 0;
        self.journal.commit(true, &mut |look| {
            if let Some(plan) = Self::budget(&kit, within, look, command, reserved)? {
                return Ok(plan);
            }
            let last = look.log.commands.get(command);
            attempt = last.map_or(0, |last| last.attempt).saturating_add(1);
            Ok(Plan::of(vec![event(
                "command_dispatched",
                [
                    ("command", Part::Json(word(command))),
                    ("attempt", Part::Json(number(attempt))),
                    ("kind", Part::Json(word(kind))),
                    ("request", Part::Put(Purpose::Request, of, request.clone())),
                    ("reserved", Part::Json(reserved.clone())),
                ],
            )]))
        })?;
        let sent = self.journal.log.commands.get(command);
        if sent.is_some_and(|sent| sent.attempt == attempt && sent.state == Did::Dispatched) {
            Ok(())
        } else {
            halt(Why::Rest)
        }
    }

    /// Writes the answer to a command. What the ledger cannot keep is a
    /// failure that it can (JNL-12).
    fn complete(
        &mut self,
        command: &str,
        of: Class,
        answer: Result<Json, String>,
        raw: Option<&str>,
        cost: &Json,
    ) -> Result<(), Stop> {
        let mut answer = answer;
        loop {
            let written = self.journal.commit(false, &mut |look| {
                let attempt = look.log.commands.get(command);
                let attempt = attempt.map_or(0, |one| one.attempt);
                let (outcome, fault, result) = match &answer {
                    Ok(value) => ("succeeded", Json::Null, Some(value.clone())),
                    Err(fault) => ("failed", word(fault), raw.map(word)),
                };
                let result = result.map_or(Part::Json(Json::Null), |value| {
                    Part::Put(Purpose::Result, of, value)
                });
                Ok(Plan::of(vec![event(
                    "command_completed",
                    [
                        ("command", Part::Json(word(command))),
                        ("attempt", Part::Json(number(attempt))),
                        ("outcome", Part::Json(word(outcome))),
                        ("fault", Part::Json(fault)),
                        ("result", result),
                        ("cost", Part::Json(cost.clone())),
                    ],
                )]))
            });
            match written {
                Err(Stop::Core(Halted(Why::Error(error))))
                    if answer.is_ok()
                        && matches!(error.reason(), "unstorable_result" | "too_large") =>
                {
                    answer = Err(error.reason().to_owned());
                }
                other => return other,
            }
        }
    }

    /// The path that a run was started with.
    pub(crate) fn path(&mut self, name: &str) -> Result<Option<String>, Stop> {
        let manifest = text(get(&self.kit.accepted, "manifest"), "commit").to_owned();
        let manifest = self.journal.value(&manifest)?;
        Ok(as_text(get(get(&manifest, "paths"), name)).map(str::to_owned))
    }

    /// Calls a read. A failure has its name, and what the adapter said when
    /// that is another one.
    fn call_read(&mut self, read: &Read<'_>) -> Result<Result<Json, Failed>, Stop> {
        let failed = |fault: &str| Ok(Err((fault.to_owned(), None)));
        let kit = Rc::clone(&self.kit);
        let path = self.path(text(&read.params, "input"))?;
        let Some(secrets) = kit.secrets(read.adapter, self.outside) else {
            return failed("missing_secret");
        };
        let called = self.outside.adapters.call(&Call {
            adapter: read.adapter,
            operation: read.operation,
            params: &read.params,
            key: None,
            secrets: &secrets,
            path: path.as_deref(),
            columns: read.columns,
        });
        let bytes = match called {
            Called::Done(bytes) => bytes,
            Called::NotApplied(said) => return Ok(Err(refusal(&said, "adapter_failed"))),
            Called::Refused { fault, said } => {
                return Ok(Err(told(&fault, &said, "adapter_failed")));
            }
            Called::NotSent | Called::Unknown(_) => return failed("adapter_failed"),
            Called::Stopped => return halt(Why::Error(Box::new(Error::Stopped))),
        };
        let most = kit.operation(read.adapter, read.operation);
        let most = most.map_or(0, |operation| operation.output_bytes);
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > most {
            return failed("too_large");
        }
        Ok((read.fit)(&bytes)
            .map(|value| json_of(&value))
            .map_err(|fault| (name_or(&fault, "wrong_result"), None)))
    }

    fn infer_row(
        &mut self,
        infer: &Infer<'_>,
        command: &str,
        asked: &Json,
        prices: Option<&Tariff>,
    ) -> Result<Result<Value, String>, Stop> {
        let of = class(infer.class);
        let model = get(&self.kit.binding, "model").clone();
        let request = &sent(asked, &model, infer.step);
        self.same_request(command, of, request)?;
        loop {
            self.journal.sync()?;
            let log = &self.journal.log;
            let known = log.commands.get(command);
            match known.map(|one| one.state) {
                Some(Did::Done) => {
                    let known = known.map(|one| (one.fault.clone(), one.result.clone()));
                    let (fault, result) = known.unwrap_or_default();
                    if fault == "model_changed" {
                        return named(&fault, Some(command));
                    }
                    if !fault.is_empty() {
                        return Ok(Err(fault));
                    }
                    let value = self.journal.value(&result.unwrap_or_default())?;
                    return Ok(Ok(Value::from_json(&value)?));
                }
                Some(Did::Dispatched) => {
                    self.journal.stuck()?;
                    self.lose()?;
                    continue;
                }
                Some(Did::Again) | None => {}
            }
            let given_up = log.failures(command, "charge_possible") >= MOST_LOST
                || log.failures(command, "command_throttled") >= MOST_THROTTLED;
            if given_up {
                self.journal.commit(true, &mut |look| {
                    let open = look.log.open_actions();
                    Ok(Plan::last(vec![attention("model_unavailable", &open)]))
                })?;
                return halt(Why::Rest);
            }
            let reserved = reserve(asked, int(&model, "max_output_tokens"), prices)?;
            self.dispatch(command, "infer", of, request, &reserved)?;
            if !self.journal.is_replay() {
                self.ask_model(infer, command, asked, &model, prices)?;
            }
        }
    }

    /// Says of the attempts of a dead drive that they may have cost.
    fn lose(&mut self) -> Result<(), Stop> {
        self.journal
            .commit(false, &mut |look| Ok(Plan::of(charges(look))))
    }

    fn ask_model(
        &mut self,
        infer: &Infer<'_>,
        command: &str,
        request: &Json,
        model: &Json,
        prices: Option<&Tariff>,
    ) -> Result<(), Stop> {
        let of = class(infer.class);
        let entry = as_text(get(model, "secret"));
        let secret = entry.and_then(|entry| self.outside.places.secret(entry));
        if entry.is_some() && secret.is_none() {
            let missing = Err("missing_secret".to_owned());
            return self.complete(command, of, missing, None, &object([]));
        }
        let answer = self.outside.model.infer(request, model, secret.as_deref());
        let (raw, tokens, revision) = match answer {
            Asked::Text {
                raw,
                tokens_in,
                tokens_out,
                revision,
            } => (raw, tokens_in.zip(tokens_out), revision),
            Asked::Throttled => {
                return self.journal.commit(false, &mut |look| {
                    let attempt = look.log.commands.get(command);
                    let attempt = attempt.map_or(0, |one| one.attempt);
                    Ok(Plan::of(vec![event(
                        "command_throttled",
                        [
                            ("command", Part::Json(word(command))),
                            ("attempt", Part::Json(number(attempt))),
                        ],
                    )]))
                });
            }
            Asked::Lost => return self.lose(),
            Asked::Stopped => return halt(Why::Error(Box::new(Error::Stopped))),
        };
        let cost = tokens.and_then(|(given, made)| {
            let now = self.outside.host.now();
            cost(given, made, prices, now)
        });
        let approved = as_text(get(model, "revision"));
        let changed = approved.is_some() && revision.as_deref() != approved;
        let answer = if changed {
            Err("model_changed".to_owned())
        } else {
            (infer.fit)(&raw)
                .map(|value| json_of(&value))
                .map_err(|fault| name_or(&fault, "wrong_answer"))
        };
        let digest = raw_digest(&raw);
        let cost = cost.unwrap_or(Json::Null);
        self.complete(command, of, answer, Some(&digest), &cost)
    }
}

/// The question that a program asks.
fn question_of(ask: &Ask, deadline: Json) -> Question<'_> {
    Question {
        command: &ask.command,
        kind: "answer",
        role: &ask.role,
        action: None,
        about: Part::Json(Json::Null),
        request: Request::Ask {
            question: ask.question.clone(),
            shown: ask.shown.clone(),
            answer: ask.answer.clone(),
        },
        class: class(ask.class),
        deadline,
    }
}

fn exhausted(command: &str) -> Fault {
    Fault {
        name: "asks".to_owned(),
        command: Some(command.to_owned()),
        detail: None,
    }
}

fn asks_exhausted(command: &str, limit: i64) -> Step {
    event(
        "asks_exhausted",
        [
            ("command", Part::Json(word(command))),
            ("limit", Part::Json(number(limit))),
        ],
    )
}

/// What the limits name of what is used, for the person who may raise them.
fn used(look: &Look<'_, '_>) -> Json {
    let run = &look.log.run;
    let sum = run.used().unwrap_or_default();
    let mut out = BTreeMap::new();
    for (name, limit) in crate::json::members(run.limits()) {
        let n = match name {
            "seconds" => number(run.worked(look.now).div_euclid(1000)),
            "asks" => number(look.log.asks()),
            "spend" => {
                let spend = crate::json::members(limit).map(|(currency, _)| {
                    let n = sum.spend(currency).unwrap_or(Dec::ZERO);
                    (currency.to_owned(), Json::Text(n.to_string()))
                });
                Json::Object(spend.collect())
            }
            name => number(sum.count(name).unwrap_or_default()),
        };
        out.insert(name.to_owned(), n);
    }
    Json::Object(out)
}

/// The most that a question to a model can cost (LOCK-62). No text has more
/// tokens than bytes, but nearly all have at most one for three.
fn reserve(request: &Json, most: i64, prices: Option<&Tariff>) -> Result<Json, Stop> {
    let bytes = i64::try_from(request.to_canonical().len()).unwrap_or(i64::MAX);
    let given = bytes.div_euclid(3).saturating_add(100);
    amounts(given, most, prices)
}

/// The request of a call as the journal keeps it: what the model is asked, and
/// which step asks which model (LOCK-64).
fn sent(asked: &Json, model: &Json, step: &str) -> Json {
    let mut request = match asked {
        Json::Object(asked) => asked.clone(),
        _ => BTreeMap::new(),
    };
    for name in ["model", "provider"] {
        request.insert(name.to_owned(), get(model, name).clone());
    }
    request.insert("step".to_owned(), word(step));
    Json::Object(request)
}

fn cost(given: i64, made: i64, prices: Option<&Tariff>, now: i64) -> Option<Json> {
    let minute = now.div_euclid(60_000).rem_euclid(1440);
    let minute = u64::try_from(minute).ok()?;
    let prices = match prices {
        None => None,
        Some(prices) => {
            let mut bands = prices.bands.iter();
            let band = bands.find(|band| band.from <= minute && minute < band.to)?;
            let mut one = prices.clone();
            one.bands = vec![Band {
                cache_read: band.input,
                cache_write: band.input,
                ..*band
            }];
            Some(one)
        }
    };
    amounts(given, made, prices.as_ref()).ok()
}

fn amounts(given: i64, made: i64, prices: Option<&Tariff>) -> Result<Json, Stop> {
    let tokens = number(given.saturating_add(made));
    let Some(prices) = prices else {
        return Ok(object([("tokens", tokens)]));
    };
    let (given, made) = (Int::new(given), Int::new(made));
    let Some((given, made)) = given.zip(made) else {
        return Err(Stop::fault("overflow"));
    };
    let spend = prices.reserve(given, made)?;
    let spend = Dec::new(i128::from(spend), MILLIONTHS)?;
    let spend = object([(prices.currency.code(), Json::Text(spend.to_string()))]);
    Ok(object([("spend", spend), ("tokens", tokens)]))
}

impl Core for Drive<'_, '_, '_> {
    fn read(&mut self, read: &Read<'_>) -> Result<Value, Stop> {
        let of = class(read.class);
        self.same_request(read.command, of, &read.params)?;
        loop {
            self.journal.sync()?;
            let known = self.journal.log.commands.get(read.command);
            if let Some(known) = known.filter(|known| known.state == Did::Done) {
                let (fault, result) = (known.fault.clone(), known.result.clone());
                if !fault.is_empty() {
                    return named(&fault, Some(read.command));
                }
                let value = self.journal.value(&result.unwrap_or_default())?;
                return Ok(Value::from_json(&value)?);
            }
            self.dispatch(read.command, "adapter", of, &read.params, &object([]))?;
            if self.journal.is_replay() {
                self.journal.sync()?;
                let known = self.journal.log.commands.get(read.command);
                if known.is_some_and(|known| known.state == Did::Dispatched) {
                    self.journal.stuck()?;
                }
                continue;
            }
            let (answer, said) = match self.call_read(read)? {
                Ok(value) => (Ok(value), None),
                Err((fault, said)) => (Err(fault), said),
            };
            self.complete(read.command, of, answer, said.as_deref(), &object([]))?;
        }
    }

    fn infer(&mut self, infer: &Infer<'_>) -> Result<Vec<Result<Value, String>>, Stop> {
        let command = infer.command;
        let prices = match self.journal.log.tariff.clone() {
            Some(tariff) => Tariff::read(&self.journal.value(&tariff)?).ok(),
            None => None,
        };
        self.journal.sync()?;
        if !self.journal.log.maps.contains_key(command) {
            let items = i64::try_from(infer.give.len()).unwrap_or(i64::MAX);
            self.journal.commit(true, &mut |_| {
                Ok(Plan::of(vec![event(
                    "map_started",
                    [
                        ("command", Part::Json(word(command))),
                        ("items", Part::Json(number(items))),
                        ("parallel", Part::Json(number(1))),
                    ],
                )]))
            })?;
        }
        let mut answers = Vec::new();
        for (i, give) in infer.give.iter().enumerate() {
            let request = object([
                ("give", json_of(give)),
                ("prompt", word(infer.prompt)),
                ("schema", Json::Text(infer.schema.to_canonical())),
            ]);
            let row = format!("{command}/{}", i.saturating_add(1));
            answers.push(self.infer_row(infer, &row, &request, prices.as_ref())?);
        }
        if self.journal.log.maps.get(command) != Some(&true) {
            let count = |n: usize| number(i64::try_from(n).unwrap_or(i64::MAX));
            let done = answers.iter().filter(|answer| answer.is_ok()).count();
            let failed = answers.len().saturating_sub(done);
            self.journal.commit(true, &mut |_| {
                Ok(Plan::of(vec![event(
                    "map_ended",
                    [
                        ("command", Part::Json(word(command))),
                        ("succeeded", Part::Json(count(done))),
                        ("failed", Part::Json(count(failed))),
                    ],
                )]))
            })?;
        }
        Ok(answers)
    }

    fn ask(&mut self, asks: &[Ask]) -> Result<Vec<Value>, Stop> {
        self.journal.sync()?;
        let waits = self.journal.log.run.waits();
        if asks.iter().any(|ask| waits.contains_key(&ask.command)) {
            for ask in asks {
                self.same_question(question_of(ask, Json::Null))?;
            }
            return asks.iter().map(|ask| self.answer(&ask.command)).collect();
        }
        for ask in asks {
            self.visible(&ask.role, class(ask.class), &ask.command)?;
        }
        let within = self.settings.answer_within;
        self.open(true, &mut |now| {
            let one = |ask: &Ask| {
                let question = question_of(ask, deadline(now, within));
                (ask.command.clone(), question.step())
            };
            asks.iter().map(one).collect()
        })
    }

    fn prove(&mut self, command: &str, proofs: &[Proof]) -> Result<Vec<String>, Stop> {
        self.journal.sync()?;
        let ids = |drive: &Self| -> Vec<String> {
            let known = drive.journal.log.evidence.get(command);
            let known = known.into_iter().flatten();
            known.map(|one| one.id.clone()).collect()
        };
        let step = |proof: &Proof| Step::Proof {
            command: command.to_owned(),
            contract: proof.contract.clone(),
            criterion: proof.criterion.clone(),
            passed: proof.passed,
            subject: (class(proof.class), json_of(&proof.subject)),
        };
        let known = ids(self);
        if known.is_empty() {
            self.journal.commit(true, &mut |_| {
                Ok(Plan::of(proofs.iter().map(step).collect()))
            })?;
            return Ok(ids(self));
        }
        if known.len() != proofs.len() {
            return self.journal.diverged();
        }
        for (id, proof) in known.iter().zip(proofs) {
            if !self.journal.is_proof(&step(proof), id)? {
                return self.journal.diverged();
            }
        }
        Ok(known)
    }

    fn approve(&mut self, approval: &Approval) -> Result<Verdict, Stop> {
        self.journal.sync()?;
        let command = approval.command.as_str();
        let of = class(approval.class);
        let digest = self.kit.contract_digest(&approval.contract);
        let digest = digest.ok_or_else(|| Stop::fault("contract_mismatch"))?;
        let question = |deadline: Json| {
            let subject = Part::Put(Purpose::Subject, of, json_of(&approval.subject));
            let about = Part::Object(vec![
                ("command", Part::Json(word(command))),
                ("contract", Part::Json(word(&approval.contract))),
                ("contract_digest", Part::Json(word(&digest))),
                ("criterion", Part::Json(word(&approval.criterion))),
                ("subject", subject),
            ]);
            Question {
                command,
                kind: "approve",
                role: &approval.role,
                action: None,
                about,
                request: Request::Criterion {
                    label: approval.label.clone(),
                    shown: approval.shown.clone(),
                },
                class: of,
                deadline,
            }
        };
        if self.journal.log.run.waits().contains_key(command) {
            self.same_question(question(Json::Null))?;
            let log = &self.journal.log;
            let proved = log.evidence.get(command).and_then(|all| all.last());
            let Some(proved) = proved else {
                return halt(Why::Rest);
            };
            return Ok(Verdict {
                passed: proved.passed,
                evidence: proved.id.clone(),
            });
        }
        self.visible(&approval.role, of, command)?;
        let within = self.settings.answer_within;
        self.open(true, &mut |now| {
            let question = question(deadline(now, within));
            vec![(command.to_owned(), question.step())]
        })
    }
}
