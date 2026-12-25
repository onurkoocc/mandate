use std::collections::{BTreeMap, BTreeSet};

use mandate_ledger::{Error, Run, State, Tx, time_ms};
use mandate_runtime::Json;

use crate::json::{NULL, as_text, get, int, list, text};

/// What the journal says so far, as far as the engine needs it beside the
/// [`Run`] of the ledger. It is made from the events alone, live and in a
/// replay.
pub(crate) struct Log {
    pub(crate) run: Run,
    pub(crate) commands: BTreeMap<String, Command>,
    /// Whether a map has ended.
    pub(crate) maps: BTreeMap<String, bool>,
    pub(crate) evidence: BTreeMap<String, Vec<Proved>>,
    pub(crate) operations: BTreeMap<String, Operation>,
    pub(crate) rejected: BTreeMap<String, String>,
    /// The visits that `action_unknown` names.
    pub(crate) unknown: BTreeMap<String, BTreeSet<i64>>,
    /// The questions in the order they were opened.
    pub(crate) asked: Vec<String>,
    pub(crate) answers: BTreeMap<String, String>,
    pub(crate) expired: BTreeSet<String>,
    pub(crate) episodes: i64,
    pub(crate) by_halt: bool,
    /// When the run ended, in milliseconds since 1970.
    pub(crate) ended: i64,
    pub(crate) attention: String,
    /// The purpose of each payload that the run cites.
    pub(crate) cited: BTreeMap<String, String>,
    pub(crate) tariff: Option<String>,
    /// How often this drive sent a command, by command.
    pub(crate) sent: BTreeMap<String, i64>,
    /// How often this drive got no use of a send, by command and event.
    pub(crate) failed: BTreeMap<(String, String), i64>,
}

pub(crate) struct Command {
    pub(crate) attempt: i64,
    pub(crate) state: Did,
    /// The slot of the request.
    pub(crate) request: Json,
    pub(crate) reserved: Json,
    pub(crate) fault: String,
    pub(crate) result: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Did {
    Dispatched,
    Again,
    Done,
}

pub(crate) struct Proved {
    pub(crate) id: String,
    pub(crate) passed: bool,
}

pub(crate) struct Operation {
    pub(crate) operation: String,
    pub(crate) how: How,
}

#[derive(Clone)]
pub(crate) enum How {
    /// This command owns it, with these parameters.
    Claimed(Json),
    /// It was done before, and this is the receipt.
    Reused(Option<String>),
    Conflict,
    Held,
}

impl Log {
    pub(crate) fn new(run: Run) -> Log {
        Log {
            run,
            commands: BTreeMap::new(),
            maps: BTreeMap::new(),
            evidence: BTreeMap::new(),
            operations: BTreeMap::new(),
            rejected: BTreeMap::new(),
            unknown: BTreeMap::new(),
            asked: Vec::new(),
            answers: BTreeMap::new(),
            expired: BTreeSet::new(),
            episodes: 0,
            by_halt: false,
            ended: 0,
            attention: String::new(),
            cited: BTreeMap::new(),
            tariff: None,
            sent: BTreeMap::new(),
            failed: BTreeMap::new(),
        }
    }

    pub(crate) fn state(&self) -> State {
        self.run.state()
    }

    /// Takes the next event, which the ledger holds to every rule first.
    pub(crate) fn take(&mut self, tx: &Tx<'_>, event: &Json, hash: &str) -> Result<(), Error> {
        tx.follow_event(&mut self.run, event, hash)?;
        let data = get(event, "data");
        let kind = text(event, "type");
        self.cite(data);
        let command = || text(data, "command").to_owned();
        if self.run.state().is_end() && kind.starts_with("run_") {
            self.ended = time_ms(text(event, "at")).unwrap_or_default();
        }
        let commit = |name: &str| as_text(get(get(data, name), "commit")).map(str::to_owned);
        if matches!(kind, "action_committed") {
            let sent = self.sent.entry(command()).or_default();
            *sent = sent.saturating_add(1);
        }
        if matches!(
            kind,
            "action_not_sent" | "charge_possible" | "command_throttled"
        ) {
            let failed = self.failed.entry((command(), kind.to_owned()));
            let failed = failed.or_default();
            *failed = failed.saturating_add(1);
        }
        match kind {
            "lease_acquired" => {
                self.sent.clear();
                self.failed.clear();
            }
            "run_running" => {
                self.operations
                    .retain(|_, one| !matches!(one.how, How::Held));
            }
            "tariff_recorded" => self.tariff = commit("tariff"),
            "cancel_requested" => self.by_halt = text(data, "by") == "halt",
            "run_attention_required" => text(data, "reason").clone_into(&mut self.attention),
            "budget_exceeded" => self.episodes = int(data, "episode"),
            "command_dispatched" => {
                let one = Command {
                    attempt: int(data, "attempt"),
                    state: Did::Dispatched,
                    request: get(data, "request").clone(),
                    reserved: get(data, "reserved").clone(),
                    fault: String::new(),
                    result: None,
                };
                self.commands.insert(command(), one);
            }
            "command_completed" | "command_throttled" | "charge_possible" => {
                if let Some(one) = self.commands.get_mut(text(data, "command")) {
                    one.state = if kind == "command_completed" {
                        Did::Done
                    } else {
                        Did::Again
                    };
                    text(data, "fault").clone_into(&mut one.fault);
                    one.result = commit("result");
                }
            }
            "map_started" | "map_ended" => {
                self.maps.insert(command(), kind == "map_ended");
            }
            "evidence_recorded" => {
                let id = text(data, "evidence");
                self.cite(&tx.evidence(id)?);
                let one = Proved {
                    id: id.to_owned(),
                    passed: get(data, "passed") == &Json::Bool(true),
                };
                self.evidence.entry(command()).or_default().push(one);
            }
            "wait_opened" => self.asked.push(command()),
            "decision_received" => {
                if let Some(commit) = commit("payload") {
                    self.answers.insert(command(), commit);
                }
            }
            "wait_expired" => {
                self.expired.insert(command());
            }
            "action_rejected" => {
                self.rejected
                    .insert(command(), text(data, "fault").to_owned());
            }
            "action_unknown" => {
                let visits = self.unknown.entry(command()).or_default();
                visits.insert(int(data, "visit"));
            }
            _ if kind.starts_with("operation_") => self.operation(kind, data),
            _ => {}
        }
        Ok(())
    }

    fn operation(&mut self, kind: &str, data: &Json) {
        let how = match kind {
            "operation_claimed" | "operation_taken_over" => {
                How::Claimed(get(data, "params").clone())
            }
            "operation_reused" => {
                let receipt = as_text(get(get(data, "receipt"), "commit"));
                How::Reused(receipt.map(str::to_owned))
            }
            "operation_conflict" => How::Conflict,
            "operation_held" => How::Held,
            _ => return,
        };
        let one = Operation {
            operation: text(data, "operation").to_owned(),
            how,
        };
        self.operations
            .insert(text(data, "command").to_owned(), one);
    }

    fn cite(&mut self, value: &Json) {
        let (commit, of) = (get(value, "commit"), get(value, "of"));
        if let (Json::Text(commit), Json::Text(of)) = (commit, of)
            && get(value, "class") != &NULL
        {
            self.cited.insert(commit.clone(), of.clone());
            return;
        }
        match value {
            Json::Object(inner) => inner.values().for_each(|one| self.cite(one)),
            _ => list(value).iter().for_each(|one| self.cite(one)),
        }
    }

    /// The questions that are still open, in the order they were opened.
    pub(crate) fn open_waits(&self) -> impl Iterator<Item = &String> {
        self.asked
            .iter()
            .filter(|name| self.run.waits().get(*name).is_some_and(|wait| wait.open))
    }

    /// The actions with a visit that nothing has settled.
    pub(crate) fn open_actions(&self) -> Vec<String> {
        let actions = self.run.actions().iter();
        let open = actions.filter(|(_, action)| !action.open.is_empty());
        open.map(|(name, _)| name.clone()).collect()
    }

    /// The record of the decision that answered a question.
    pub(crate) fn decided(&self, wait: &str) -> Option<&Json> {
        let id = self.run.waits().get(wait)?.decision.as_deref()?;
        self.run.decision(id)
    }

    /// The questions about the permission for an action, in order.
    pub(crate) fn asked_about<'l>(&'l self, action: &'l str) -> impl Iterator<Item = &'l String> {
        self.asked.iter().filter(move |name| {
            let wait = self.run.waits().get(*name);
            wait.is_some_and(|wait| {
                text(&wait.data, "kind") == "approve"
                    && as_text(get(&wait.data, "action")) == Some(action)
            })
        })
    }

    /// Whether a person refused the permission for an action.
    pub(crate) fn is_declined(&self, action: &str) -> bool {
        let last = self.asked_about(action).last();
        last.and_then(|last| self.decided(last))
            .is_some_and(|record| text(record, "kind") == "decline")
    }

    pub(crate) fn failures(&self, command: &str, event: &str) -> i64 {
        let key = (command.to_owned(), event.to_owned());
        self.failed.get(&key).copied().unwrap_or_default()
    }

    /// How many questions count against `asks`: those of the program and of
    /// its criteria, and those about its budget (IR-55).
    pub(crate) fn asks(&self) -> i64 {
        let waits = self.run.waits().iter();
        let counted = waits.filter(|(name, wait)| match text(&wait.data, "kind") {
            "budget" => true,
            "answer" => !name.starts_with(crate::drive::CORE),
            "approve" => get(&wait.data, "about") != &NULL,
            _ => false,
        });
        i64::try_from(counted.count()).unwrap_or(i64::MAX)
    }
}
