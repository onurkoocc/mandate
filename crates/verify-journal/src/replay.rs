use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::crypto::digest;
use crate::decision::{self, until};
use crate::export::{At, Export, Step, Trust};
use crate::fault::{Check, fault, must};
use crate::price::{KINDS_OF_TOKENS, Used, is_price};
use crate::program::Program;
use crate::times::{DAY, decimals, millis};
use crate::value::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Sent,
    Throttled,
    Lost,
    Answered,
}

struct Attempt<'a> {
    call: Call,
    kind: &'a str,
    request: Option<&'a Value>,
    at: &'a str,
    /// How many tariffs stood in the journal before it.
    tariffs: usize,
    reserved: &'a Value,
    cost_open: bool,
}

struct Wait<'a> {
    asked: &'a Value,
    hash: &'a str,
    open: bool,
    late_visit: bool,
    cards: Vec<(&'a Value, i64)>,
}

struct Received<'a> {
    record: &'a Value,
    command: &'a str,
    used: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visit {
    Open,
    Unknown,
    Settled,
}

struct Action<'a> {
    prepared: &'a Value,
    visits: Vec<Visit>,
    allowed: Vec<&'a Value>,
    declined: bool,
    never_again: bool,
    done: bool,
}

impl Action<'_> {
    fn open_visits(&self) -> usize {
        self.visits.iter().filter(|v| **v != Visit::Settled).count()
    }

    fn settle(&mut self) {
        self.visits.fill(Visit::Settled);
    }
}

#[derive(Default)]
struct Operation<'a> {
    owner: Option<(&'a str, &'a Value)>,
    reused: bool,
    conflict: bool,
}

pub(crate) struct Replay<'a> {
    program: Program<'a>,
    keys: &'a [Value],
    decisions: BTreeMap<&'a str, &'a Value>,
    records: BTreeMap<&'a str, &'a Value>,
    named: Vec<&'a str>,
    values: BTreeMap<&'a str, &'a Value>,
    tariffs: Vec<Option<&'a Value>>,
    accepted: &'a Value,
    event: &'a Value,
    hash: &'a str,
    pub(crate) state: &'a str,
    ended_at: i64,
    approved: BTreeSet<&'a str>,
    spent: BTreeSet<&'a str>,
    fence: i64,
    leased: bool,
    stopped: bool,
    asks: usize,
    used: Used,
    sample: Option<bool>,
    limits: &'a Value,
    worked: i64,
    deaths: u32,
    last: i64,
    commands: BTreeMap<&'a str, Vec<Attempt<'a>>>,
    maps: BTreeMap<&'a str, (i64, bool)>,
    waits: BTreeMap<&'a str, Wait<'a>>,
    received: BTreeMap<&'a str, Received<'a>>,
    evidence: BTreeSet<&'a str>,
    actions: BTreeMap<&'a str, Action<'a>>,
    operations: BTreeMap<&'a str, Operation<'a>>,
    pub(crate) unknown_outcomes: usize,
    pub(crate) notes: usize,
    pub(crate) unchecked_costs: usize,
}

/// The most that one silence counts as work (IR-56).
const SILENCE: i64 = 600_000;
/// How many deaths of a worker in a row cost no time (IR-56).
const DEATHS: u32 = 3;
const ENDS: [&str; 3] = ["succeeded", "failed", "cancelled"];
const ASIDE: [&str; 15] = [
    "card_shown",
    "decision_received",
    "decision_refused",
    "wait_expired",
    "wait_closed",
    "limits_raised",
    "evidence_recorded",
    "action_authorized",
    "action_reconciled",
    "action_cancelled",
    "charge_possible",
    "charge_settled",
    "lease_acquired",
    "lease_revoked",
    "cancel_requested",
];

pub(crate) fn is_end(state: &str) -> bool {
    ENDS.contains(&state)
}

fn allowed(state: &str, kind: &str) -> bool {
    match state {
        "accepted" => matches!(
            kind,
            "package_approved"
                | "egress_approved"
                | "tariff_recorded"
                | "lease_acquired"
                | "lease_revoked"
                | "cancel_requested"
        ),
        "running" => !matches!(kind, "package_approved" | "payload_erased"),
        "waiting" => ASIDE.contains(&kind),
        "attention_required" => ASIDE.contains(&kind) || kind == "wait_opened",
        _ => matches!(kind, "charge_settled" | "payload_erased"),
    }
}

pub(crate) fn replay<'a>(export: &'a Export, trust: &'a Trust) -> Step<Replay<'a>> {
    let id = |line: &'a Value| line.get("id").str();
    let mut run = Replay {
        program: export.program(),
        keys: &trust.members,
        decisions: export
            .of("decision")
            .map(|line| (id(&line.value), line.value.get("envelope")))
            .collect(),
        records: export
            .of("evidence")
            .map(|line| (id(&line.value), line.value.get("record")))
            .collect(),
        named: Vec::new(),
        values: export
            .of("payload")
            .filter(|line| line.value.get("state").str() == "present")
            .map(|line| (line.value.get("commit").str(), line.value.get("value")))
            .collect(),
        tariffs: Vec::new(),
        accepted: export.accepted().at(1)?,
        event: &export.header,
        hash: "",
        state: "",
        ended_at: 0,
        approved: BTreeSet::new(),
        spent: BTreeSet::new(),
        fence: 0,
        leased: false,
        stopped: false,
        asks: 0,
        used: Used::default(),
        sample: None,
        limits: export.accepted().at(1)?.get("limits"),
        worked: 0,
        deaths: 0,
        last: 0,
        commands: BTreeMap::new(),
        maps: BTreeMap::new(),
        waits: BTreeMap::new(),
        received: BTreeMap::new(),
        evidence: BTreeSet::new(),
        actions: BTreeMap::new(),
        operations: BTreeMap::new(),
        unknown_outcomes: 0,
        notes: 0,
        unchecked_costs: 0,
    };
    for (event, hash) in export.events() {
        run.event = event;
        run.hash = hash;
        run.step().at(event.get("seq").num())?;
    }
    let listed: Vec<&str> = export.of("decision").map(|line| id(&line.value)).collect();
    for line in export.of("decision") {
        let cited = run.named.contains(&id(&line.value));
        must(cited, "decision_unreferenced").on(line)?;
    }
    must(listed == run.named, "line_order")?;
    Ok(run)
}

impl<'a> Replay<'a> {
    fn data(&self, name: &str) -> &'a Value {
        self.event.get("data").get(name)
    }

    fn at(&self) -> &'a str {
        self.event.get("at").str()
    }

    fn command(&self) -> &'a str {
        self.data("command").str()
    }

    fn step(&mut self) -> Check {
        let kind = self.event.get("type").str();
        self.count_time(kind);
        if kind.starts_with("x_") {
            self.notes = self.notes.saturating_add(1);
            return must(!self.state.is_empty(), "run_order");
        }
        if let Some(id) = self.data("decision").text() {
            must(self.decisions.contains_key(id), "decision_missing")?;
            if !self.named.contains(&id) {
                self.named.push(id);
            }
        }
        if let Some(state) = kind.strip_prefix("run_") {
            return self.enter(state);
        }
        if !allowed(self.state, kind) {
            let ended = is_end(self.state);
            return Err(fault(if ended {
                "event_after_end"
            } else {
                "run_order"
            }));
        }
        match kind {
            "package_approved" => {
                self.spend()?;
                let mode = self.approval()?;
                self.same_mode(mode)?;
                self.approved.insert(mode);
                Ok(())
            }
            "egress_approved" => self.egress_approved(),
            "tariff_recorded" => {
                let tariff = self.data("tariff").get("commit").str();
                self.tariffs.push(self.values.get(tariff).copied());
                Ok(())
            }
            "lease_acquired" => self.lease_acquired(),
            "lease_revoked" => self.lease_revoked(),
            "cancel_requested" => {
                self.stopped = true;
                Ok(())
            }
            "command_dispatched" => self.command_dispatched(),
            "command_completed" => self.command_completed(),
            "command_throttled" => self.answer(Call::Throttled, false).map(drop),
            "charge_possible" => self.charge_possible(),
            "charge_settled" => self.charge_settled(),
            "map_started" | "map_ended" => self.map(kind == "map_started"),
            "budget_exceeded" => {
                let reached = self.data("dimension").str() != "seconds" || self.time_is_up();
                must(reached, "limits_mismatch")
            }
            "limits_raised" => self.limits_raised(),
            "wait_opened" => self.wait_opened(),
            "card_shown" => {
                let (card, revision) = (self.data("card"), self.event.get("revision").num());
                self.open_wait()?.cards.push((card, revision));
                Ok(())
            }
            "decision_received" => self.decision_received(),
            "wait_expired" => {
                let at = self.at();
                let wait = self.open_wait()?;
                let deadline = wait.asked.get("deadline");
                must(!until(deadline, at), "wait_order")?;
                wait.open = false;
                Ok(())
            }
            "wait_closed" => {
                self.open_wait()?.open = false;
                Ok(())
            }
            "evidence_recorded" => self.evidence_recorded(),
            "payload_erased" => self.payload_erased(),
            _ if kind.starts_with("action_") => self.action(kind),
            _ if kind.starts_with("operation_") => self.operation(kind),
            _ => Ok(()),
        }
    }

    fn count_time(&mut self, kind: &str) {
        let now = millis(self.at()).unwrap_or(self.last);
        let died = kind == "lease_acquired" && self.data("reason").str() == "worker_gone";
        match (self.state, kind) {
            ("running", _) if died => self.deaths = self.deaths.saturating_add(1),
            (_, "run_running") => self.deaths = 0,
            _ => {}
        }
        if self.state == "running" && (!died || self.deaths > DEATHS) {
            let silent = now.saturating_sub(self.last).clamp(0, SILENCE);
            self.worked = self.worked.saturating_add(silent);
        }
        self.last = now;
    }

    fn time_is_up(&self) -> bool {
        self.worked >= self.limits.get("seconds").num().saturating_mul(1000)
    }

    /// What the `ask` of the request of a question says, when it is there.
    fn asked(&self, wait: &Value) -> &'a str {
        if wait.get("kind").str() != "answer" {
            return "";
        }
        let request = self.values.get(wait.get("request").get("commit").str());
        request.map_or("", |request| request.get("ask").str())
    }

    fn enter(&mut self, state: &'a str) -> Check {
        must(!is_end(self.state), "event_after_end")?;
        let from: &[&str] = match state {
            "accepted" => &[""],
            "running" => &["accepted", "waiting", "attention_required"],
            "waiting" | "succeeded" | "failed" => &["running"],
            "attention_required" => &["accepted", "running", "waiting"],
            _ => &["accepted", "running", "waiting", "attention_required"],
        };
        must(from.contains(&self.state), "run_order")?;
        match state {
            "running" => {
                let mode = self.accepted.get("mode").str();
                let covered = self.approved.contains(mode)
                    || self.approved.contains("live")
                    || !matches!(mode, "supervised" | "live");
                must(covered, "package_not_approved")?;
                must(self.leased, "lease_order")?;
            }
            "waiting" => {
                let open = self.waits.iter().filter(|(_, wait)| wait.open);
                let open = open.map(|(command, _)| *command).collect();
                must(set(self.data("waits")) == open, "wait_order")?;
            }
            "attention_required" => {
                let open = self.actions.iter().filter(|(_, a)| a.open_visits() > 0);
                let open = open.map(|(command, _)| *command).collect();
                must(set(self.data("actions")) == open, "action_order")?;
            }
            _ if is_end(state) => self.end(state == "succeeded")?,
            _ => {}
        }
        self.state = state;
        Ok(())
    }

    fn end(&mut self, succeeded: bool) -> Check {
        must(self.waits.values().all(|wait| !wait.open), "wait_left_open")?;
        must(!succeeded || !self.owes_evidence(), "evidence_missing")?;
        must(!succeeded || self.sample != Some(false), "sample_refused")?;
        let settled = self.actions.values().all(|action| action.done);
        let known = !succeeded || self.unknown_outcomes == 0;
        must(settled && known, "open_action_at_end")?;
        let mut last = self
            .commands
            .values()
            .filter_map(|attempts| attempts.last());
        let closed = last.all(|attempt| {
            attempt.call == Call::Answered
                || !succeeded && (attempt.call != Call::Sent || is_nothing(attempt.reserved))
        });
        let mapped = !succeeded || self.maps.values().all(|(_, open)| !open);
        must(closed && mapped, "open_command_at_end")?;
        self.ended_at = millis(self.at()).unwrap_or_default();
        Ok(())
    }

    fn check(&self, id: &str, context: &[(&str, Value)]) -> Check<&'a Value> {
        let envelope = self.decisions.get(id).copied();
        let envelope = envelope.ok_or(fault("decision_missing"))?;
        let own = [
            ("ledger", self.event.get("ledger").clone()),
            ("origin", self.data("origin").clone()),
            ("at", self.event.get("at").clone()),
        ];
        let context = Value::object(own.into_iter().chain(context.iter().cloned()));
        decision::check(envelope, self.keys, &context)?;
        Ok(envelope.get("record"))
    }

    fn unasked(&self, kind: &str, subject: Value, package: [&Value; 2]) -> Check<&'a Value> {
        let id = self.data("decision").str();
        let expires = self
            .decisions
            .get(id)
            .map(|e| e.get("record").get("expires"));
        let card = self.data("card");
        let [package, binding] = package;
        let context = [
            ("kinds", Value::List(vec![Value::from(kind)])),
            ("role", self.accepted.get("owner").clone()),
            ("subject", subject),
            ("package", package.clone()),
            ("binding", binding.clone()),
            ("expires", expires.cloned().unwrap_or(Value::Null)),
            ("shown", shown(card)),
            ("hidden", card.get("hidden").clone()),
        ];
        self.check(id, &context)
    }

    fn approval(&self) -> Check<&'a str> {
        let package = self.accepted.get("package");
        let binding = self.accepted.get("binding");
        let record = self.unasked("approve_package", package.clone(), [package, binding])?;
        Ok(record.get("terms").get("mode").str())
    }

    fn spend(&mut self) -> Check {
        let id = self.data("decision").str();
        must(self.spent.insert(id), "decision_reused")
    }

    fn same_mode(&self, signed: &str) -> Check {
        must(self.data("mode").str() == signed, "terms_mismatch")
    }

    fn egress_approved(&self) -> Check {
        let signed = self.approval()?;
        self.same_mode(signed)?;
        let mode = self.accepted.get("mode").str();
        let covers = !matches!(mode, "supervised" | "live") || signed == mode || signed == "live";
        must(covers, "egress_not_approved")
    }

    /// Whether the cost that the event names can be that of its attempt (JNL-94).
    fn costs(&mut self) -> Check {
        let cost = self.data("cost");
        let at = usize::try_from(self.data("attempt").num()).unwrap_or_default();
        let attempts = self.commands.get(self.command());
        let attempt = attempts.and_then(|all| all.get(at.checked_sub(1)?));
        let attempt = attempt.ok_or(fault("command_order"))?;
        let (by_kind, spend) = (cost.get("by_kind"), cost.get("spend"));
        if attempt.kind != "infer" {
            let bare = by_kind.is_null() && spend.is_null() && cost.get("tokens").is_null();
            return must(bare, "cost_mismatch");
        }
        if cost.is_null() {
            return Ok(());
        }
        let counts = KINDS_OF_TOKENS.map(|kind| by_kind.get(kind).num());
        let sum = counts.iter().try_fold(0_i64, |sum, n| sum.checked_add(*n));
        let whole = !by_kind.is_null() && cost.get("tokens").int() == sum;
        let limit = self.limits.get("spend");
        let mut currencies = spend.members().map(|(currency, _)| currency);
        let limited = currencies
            .next()
            .is_some_and(|one| !limit.get(one).is_null());
        let one = limited && currencies.next().is_none();
        must(whole && one && attempt.tariffs > 0, "cost_mismatch")?;
        let tariffs = self.tariffs.iter().take(attempt.tariffs).copied();
        let tariffs: Option<Vec<_>> = tariffs.collect();
        let (Some(request), Some(tariffs)) = (attempt.request, tariffs) else {
            self.unchecked_costs = self.unchecked_costs.saturating_add(1);
            return Ok(());
        };
        let own = |tariff: &&&Value| {
            let mut names = ["model", "provider"].iter();
            names.all(|name| tariff.get(name) == request.get(name))
        };
        let own: Vec<_> = tariffs.iter().filter(own).collect();
        let fits = match own.as_slice() {
            [tariff] => is_price(tariff, &counts, spend, attempt.at),
            _ => false,
        };
        must(fits, "cost_mismatch")
    }

    fn lease_acquired(&mut self) -> Check {
        let fence = self.data("fence").num();
        must(fence > self.fence, "lease_order")?;
        self.fence = fence;
        self.leased = true;
        Ok(())
    }

    fn lease_revoked(&mut self) -> Check {
        let current = self.leased && self.data("fence").num() == self.fence;
        must(current, "lease_order")?;
        self.leased = false;
        Ok(())
    }

    fn command_dispatched(&mut self) -> Check {
        must(!self.stopped, "send_after_stop")?;
        let reserved = self.data("reserved");
        let (kind, request) = (self.data("kind").str(), self.data("request"));
        let request = self.values.get(request.get("commit").str()).copied();
        let room = self.used.leaves(reserved, self.limits);
        must(room && !self.time_is_up(), "limits_mismatch")?;
        let (at, tariffs) = (self.at(), self.tariffs.len());
        let attempt = self.data("attempt").clone();
        let attempts = self.commands.entry(self.command()).or_default();
        let free = attempts.last().is_none_or(|last| match last.call {
            Call::Throttled | Call::Lost => true,
            Call::Sent => is_nothing(last.reserved),
            Call::Answered => false,
        });
        let next = Value::from(attempts.len().saturating_add(1));
        must(free && attempt == next, "command_order")?;
        attempts.push(Attempt {
            call: Call::Sent,
            kind,
            request,
            at,
            tariffs,
            reserved,
            cost_open: false,
        });
        self.used.add(reserved);
        Ok(())
    }

    fn answer(&mut self, call: Call, cost_open: bool) -> Check {
        let attempt = self.data("attempt");
        let attempts = self.commands.get_mut(self.command());
        let last = attempts.filter(|all| *attempt == Value::from(all.len()));
        let last = last.and_then(|all| all.last_mut());
        let sent = last.filter(|last| last.call == Call::Sent);
        let sent = sent.ok_or(fault("command_order"))?;
        sent.call = call;
        sent.cost_open = cost_open;
        if call == Call::Throttled {
            self.used.take(sent.reserved);
        }
        Ok(())
    }

    fn command_completed(&mut self) -> Check {
        let (fault, result) = (self.data("fault"), self.data("result"));
        let fits = if self.data("outcome").str() == "succeeded" {
            fault.is_null() && !result.is_null()
        } else {
            !fault.is_null()
        };
        must(fits, "command_order")?;
        self.answer(Call::Answered, self.data("cost").is_null())?;
        self.settle_cost()
    }

    fn charge_possible(&mut self) -> Check {
        self.answer(Call::Lost, true)?;
        let attempts = self.commands.get(self.command());
        let last = attempts.and_then(|all| all.last());
        let same = last.is_some_and(|last| last.reserved == self.data("reserved"));
        must(same, "command_order")
    }

    fn charge_settled(&mut self) -> Check {
        let at = usize::try_from(self.data("attempt").num()).unwrap_or_default();
        let attempts = self.commands.get_mut(self.command());
        let attempt = attempts.and_then(|all| all.get_mut(at.checked_sub(1)?));
        let open = attempt.filter(|attempt| attempt.cost_open);
        let open = open.ok_or(fault("command_order"))?;
        open.cost_open = false;
        self.settle_cost()
    }

    fn settle_cost(&mut self) -> Check {
        self.costs()?;
        let cost = self.data("cost");
        let at = usize::try_from(self.data("attempt").num()).unwrap_or_default();
        let attempts = self.commands.get(self.command());
        let attempt = attempts.and_then(|all| all.get(at.checked_sub(1)?));
        if let Some(attempt) = attempt.filter(|_| !cost.is_null()) {
            self.used.take(attempt.reserved);
            self.used.add(cost);
        }
        Ok(())
    }

    /// The calls that may have cost something that the journal does not say.
    pub(crate) fn unknown_costs(&self) -> usize {
        let unknown = self.commands.values().flatten().filter(|attempt| {
            attempt.cost_open || attempt.kind == "infer" && attempt.call == Call::Sent
        });
        unknown.count()
    }

    fn map(&mut self, starts: bool) -> Check {
        let command = self.command();
        if starts {
            let map = (self.data("items").num(), true);
            return must(self.maps.insert(command, map).is_none(), "command_order");
        }
        let results = self.data("succeeded").num();
        let results = results.saturating_add(self.data("failed").num());
        let map = self.maps.get_mut(command);
        let map = map.filter(|(items, open)| *open && results <= *items);
        map.ok_or(fault("command_order"))?.1 = false;
        Ok(())
    }

    fn wait_opened(&mut self) -> Check {
        let (command, role) = (self.command(), self.data("role").str());
        let (action, about) = (self.data("action"), self.data("about"));
        must(!self.waits.contains_key(command), "wait_order")?;
        let known = self.actions.get(action.str());
        let kind = self.data("kind").str();
        let fits = match kind {
            "approve" => {
                action.is_null() != about.is_null() && (action.is_null() || known.is_some())
            }
            "reconcile" => about.is_null() && known.is_some_and(|a| a.open_visits() > 0),
            "budget" => action.is_null() && about.is_null() && *self.data("role") == *self.owner(),
            _ => action.is_null() && about.is_null(),
        };
        must(fits && self.program.has_role(role), "wait_order")?;
        if !about.is_null() {
            let by = self.program.criterion(about)?;
            let asked = by.get("method").str() == "human" && by.get("role").str() == role;
            must(asked, "contract_mismatch")?;
        }
        let ask = self.asked(self.event.get("data"));
        if ask == "sample" {
            let first = self.sample.replace(false).is_none();
            must(first && *self.data("role") == *self.owner(), "wait_order")?;
        }
        let counts = ask == "question" || kind == "budget" || !about.is_null();
        self.asks = self.asks.saturating_add(usize::from(counts));
        let most = self.limits.get("asks").int();
        let within = most.is_none_or(|most| Value::from(self.asks).num() <= most);
        must(within, "limits_mismatch")?;
        let wait = Wait {
            asked: self.event.get("data"),
            hash: self.hash,
            open: true,
            late_visit: false,
            cards: Vec::new(),
        };
        self.waits.insert(command, wait);
        Ok(())
    }

    fn owner(&self) -> &'a Value {
        self.accepted.get("owner")
    }

    fn open_wait(&mut self) -> Check<&mut Wait<'a>> {
        let wait = self.waits.get_mut(self.command());
        wait.filter(|wait| wait.open).ok_or(fault("wait_order"))
    }

    fn decision_received(&mut self) -> Check {
        let (id, command) = (self.data("decision").str(), self.command());
        must(!self.received.contains_key(id), "decision_reused")?;
        let revision = self.event.get("revision");
        let signed = self
            .decisions
            .get(id)
            .map(|envelope| envelope.get("record"));
        let text = signed.map_or("", |record| record.get("shown").get("text").str());
        let wait = self.open_wait()?;
        let (asked, hash) = (wait.asked, wait.hash);
        let mut cards = wait.cards.iter().rev();
        let card = cards.find(|(card, _)| card.get("text").get("commit").str() == text);
        let card = card.filter(|(_, shown_in)| *shown_in == revision.num());
        let card = card.map(|(card, _)| *card);
        let kinds: &[&str] = match asked.get("kind").str() {
            "approve" => &["approve", "decline"],
            "budget" => &["raise_limits", "decline"],
            "reconcile" => &["reconcile"],
            _ => &["answer"],
        };
        let context = [
            (
                "kinds",
                Value::List(kinds.iter().map(|kind| Value::from(*kind)).collect()),
            ),
            ("role", asked.get("role").clone()),
            ("subject", Value::from(hash)),
            ("package", self.accepted.get("package").clone()),
            ("binding", self.accepted.get("binding").clone()),
            ("run", self.event.get("run").clone()),
            ("command", Value::from(command)),
            ("revision", revision.clone()),
            ("payload", self.data("payload").get("commit").clone()),
            ("expires", asked.get("deadline").clone()),
            ("shown", card.map_or(Value::Null, shown)),
            (
                "hidden",
                card.map_or(Value::Null, |card| card.get("hidden").clone()),
            ),
        ];
        let record = self.check(id, &context)?;
        self.open_wait()?.open = false;
        if let Some(action) = self.actions.get_mut(asked.get("action").str()) {
            action.declined |= record.get("kind").str() == "decline";
            let answer = record.get("terms").get("answer").str();
            action.never_again |= matches!(answer, "applied" | "unknown");
        }
        let answer = self.values.get(self.data("payload").get("commit").str());
        if self.asked(asked) == "sample" {
            self.sample = Some(answer.is_none_or(|answer| **answer == Value::Bool(true)));
        }
        let used = false;
        let received = Received {
            record,
            command,
            used,
        };
        self.received.insert(id, received);
        Ok(())
    }

    fn rests_on(&self, kinds: &[&str], reason: &'static str) -> Check<(&'a Value, &Wait<'a>)> {
        let received = self.received.get(self.data("decision").str());
        let received = received.filter(|r| kinds.contains(&r.record.get("kind").str()));
        must(received.is_none_or(|r| !r.used), "decision_reused")?;
        let wait = received.and_then(|r| Some((r.record, self.waits.get(r.command)?)));
        wait.ok_or(fault(reason))
    }

    fn use_decision(&mut self) -> Check {
        let received = self.received.get_mut(self.data("decision").str());
        received.ok_or(fault("decision_mismatch"))?.used = true;
        Ok(())
    }

    fn limits_raised(&mut self) -> Check {
        let (record, _) = self.rests_on(&["raise_limits"], "decision_mismatch")?;
        let to = self.data("to");
        must(record.get("terms").get("limits") == to, "terms_mismatch")?;
        must(self.data("from") == self.limits, "limits_mismatch")?;
        must(raised(self.limits, to), "limits_mismatch")?;
        self.limits = to;
        self.use_decision()
    }

    fn evidence_recorded(&mut self) -> Check {
        let id = self.data("evidence").str();
        let passed = self.data("passed").is_true();
        if self.data("method").str() == "static" {
            must(self.data("decision").is_null(), "decision_mismatch")?;
        } else {
            let (decided, wait) = self.rests_on(&["approve", "decline"], "decision_mismatch")?;
            let about = wait.asked.get("about");
            let evidence = self.records.get(id).copied();
            let evidence = evidence.ok_or(fault("evidence_missing"))?;
            let same = !about.is_null()
                && about
                    .members()
                    .all(|(name, value)| evidence.get(name) == value)
                && passed == (decided.get("kind").str() == "approve");
            must(same, "decision_mismatch")?;
            self.use_decision()?;
        }
        if passed {
            self.evidence.insert(id);
        }
        Ok(())
    }

    fn about_criterion(&self, received: &Received) -> bool {
        let wait = self.waits.get(received.command);
        wait.is_some_and(|wait| !wait.asked.get("about").is_null())
    }

    fn owes_evidence(&self) -> bool {
        let mut received = self.received.values();
        received.any(|received| !received.used && self.about_criterion(received))
    }

    pub(crate) fn unused_decisions(&self) -> usize {
        let unused = self.received.values().filter(|received| {
            let kind = received.record.get("kind").str();
            let spent = kind == "answer" || kind == "decline" && !self.about_criterion(received);
            !received.used && !spent
        });
        unused.count()
    }

    fn action(&mut self, kind: &str) -> Check {
        match kind {
            "action_prepared" => return self.action_prepared(),
            "action_authorized" => return self.action_authorized(),
            "action_committed" => return self.action_committed(),
            "action_reconciled" => return self.action_reconciled(),
            _ => {}
        }
        let rehearsal = matches!(self.accepted.get("mode").str(), "test" | "dry_run");
        let visit = usize::try_from(self.data("visit").num()).unwrap_or_default();
        let action = self.live_action()?;
        let open = action.open_visits();
        if matches!(kind, "action_cancelled" | "action_would_apply") {
            let applies = rehearsal && !action.declined;
            let fits = open == 0 && (kind == "action_cancelled" || applies);
            must(fits, "action_order")?;
            action.done = true;
            return Ok(());
        }
        let visit = visit
            .checked_sub(1)
            .and_then(|at| action.visits.get_mut(at));
        let visit = visit.filter(|visit| **visit != Visit::Settled);
        let visit = visit.ok_or(fault("action_order"))?;
        match kind {
            "action_unknown" => *visit = Visit::Unknown,
            "action_not_sent" => {
                must(*visit == Visit::Open, "action_order")?;
                *visit = Visit::Settled;
            }
            _ => {
                must(kind == "action_confirmed" || open == 1, "action_order")?;
                action.settle();
                action.done = true;
            }
        }
        Ok(())
    }

    fn live_action(&mut self) -> Check<&mut Action<'a>> {
        let action = self.actions.get_mut(self.command());
        action
            .filter(|action| !action.done)
            .ok_or(fault("action_order"))
    }

    fn action_prepared(&mut self) -> Check {
        let command = self.command();
        must(!self.actions.contains_key(command), "action_order")?;
        let mut evidence = self.data("evidence").items().iter();
        let proved = evidence.all(|id| self.evidence.contains(id.str()));
        must(proved, "evidence_missing")?;
        must(!self.time_is_up(), "limits_mismatch")?;
        let action = Action {
            prepared: self.event.get("data"),
            visits: Vec::new(),
            allowed: Vec::new(),
            declined: false,
            never_again: false,
            done: false,
        };
        self.actions.insert(command, action);
        Ok(())
    }

    fn action_authorized(&mut self) -> Check {
        let (command, expires) = (self.command(), self.data("expires"));
        let supervised = self.accepted.get("mode").str() == "supervised";
        let action = self.live_action()?;
        must(!action.declined, "action_declined")?;
        let irreversible = action.prepared.get("irreversible").is_true();
        if self.data("by").str() == "person" {
            let (record, wait) = self.rests_on(&["approve"], "authorization_missing")?;
            let fits =
                wait.asked.get("action").str() == command && record.get("expires") == expires;
            must(fits, "authorization_missing")?;
            self.use_decision()?;
        } else {
            let decided = !self.data("decision").is_null();
            let fits = !supervised && !irreversible && !decided && !expires.is_null();
            must(fits, "authorization_missing")?;
        }
        self.live_action()?.allowed.push(expires);
        Ok(())
    }

    fn action_committed(&mut self) -> Check {
        let mode = self.accepted.get("mode").str();
        must(!matches!(mode, "test" | "dry_run"), "mode_forbids_send")?;
        must(!self.stopped, "send_after_stop")?;
        let fence = self.data("fence").num();
        must(self.leased && fence == self.fence, "lease_order")?;
        let (command, at) = (self.command(), self.at());
        let owes = self.owes_evidence();
        let action = self.actions.get(command).ok_or(fault("action_order"))?;
        must(!action.declined, "action_declined")?;
        must(!action.never_again, "resend_forbidden")?;
        must(!action.done, "action_order")?;
        if let Some(operation) = action.prepared.get("operation").text() {
            let operation = self.operations.get(operation);
            must(operation.is_none_or(|o| !o.reused), "claim_order")?;
            let owner = operation.and_then(|operation| operation.owner);
            let ours = owner == Some((command, action.prepared.get("params")));
            must(ours, "claim_missing")?;
        }
        must(!owes, "evidence_missing")?;
        must(self.sample != Some(false), "sample_refused")?;
        must(!action.allowed.is_empty(), "authorization_missing")?;
        let in_time = action.allowed.iter().any(|expires| until(expires, at));
        must(in_time, "authorization_expired")?;
        let next = Value::from(action.visits.len().saturating_add(1));
        must(*self.data("visit") == next, "action_order")?;
        let again = action.prepared.get("retry").str() == "idempotent";
        must(again || action.open_visits() == 0, "resend_forbidden")?;
        self.live_action()?.visits.push(Visit::Open);
        for wait in self.waits.values_mut() {
            wait.late_visit |= wait.asked.get("action").str() == command;
        }
        Ok(())
    }

    fn action_reconciled(&mut self) -> Check {
        let (command, answer) = (self.command(), self.data("answer").str());
        let person = self.data("source").str() == "person";
        let open = self.live_action()?.open_visits() > 0;
        let receipt = !self.data("receipt").is_null();
        let fits = open && receipt == (answer == "applied" && !person);
        must(fits, "action_order")?;
        if person {
            let (record, wait) = self.rests_on(&["reconcile"], "decision_mismatch")?;
            let ours = wait.asked.get("action").str() == command && !wait.late_visit;
            must(ours, "decision_mismatch")?;
            let signed = record.get("terms").get("answer").str();
            must(signed == answer, "terms_mismatch")?;
            self.use_decision()?;
        } else {
            must(self.data("decision").is_null(), "decision_mismatch")?;
        }
        let unknown = person && answer == "unknown";
        let action = self.live_action()?;
        if unknown || answer != "unknown" {
            action.settle();
            action.done = answer != "not_applied";
        }
        if unknown {
            self.unknown_outcomes = self.unknown_outcomes.saturating_add(1);
        }
        Ok(())
    }

    fn operation(&mut self, kind: &str) -> Check {
        let (command, params) = (self.command(), self.data("params"));
        let operation = self.operations.entry(self.data("operation").str());
        let operation = operation.or_default();
        let own = operation.owner.is_some_and(|(owner, _)| owner == command);
        match kind {
            "operation_claimed" | "operation_taken_over" => {
                let free = operation.owner.is_none() && !operation.reused && !operation.conflict;
                must(free, "claim_order")?;
                operation.owner = Some((command, params));
            }
            "operation_reconciled" => {}
            _ => {
                must(!own, "claim_order")?;
                operation.reused |= kind == "operation_reused";
                operation.conflict |= kind == "operation_conflict";
            }
        }
        Ok(())
    }

    fn payload_erased(&mut self) -> Check {
        let (decided, card) = (self.data("decision"), self.data("card"));
        if self.data("reason").str() == "request" {
            let named = !decided.is_null() && !card.is_null();
            must(named, "erasure_unauthorized")?;
            let statement = Value::object([
                ("format", Value::from("mandate/erasure/1.0")),
                ("ledger", self.event.get("ledger").clone()),
                ("commits", self.data("commits").clone()),
            ]);
            let subject = Value::from(digest(&statement).as_str());
            self.spend()?;
            return self.unasked("erase", subject, [&Value::Null; 2]).map(drop);
        }
        let bare = decided.is_null() && card.is_null() && self.data("origin").is_null();
        let days = self.accepted.get("retention_days").int();
        let due = days.map(|days| self.ended_at.saturating_add(days.saturating_mul(DAY)));
        let past = due.is_some_and(|due| millis(self.at()).is_some_and(|at| at >= due));
        must(bare && past, "erasure_unauthorized")
    }
}

fn set(list: &Value) -> BTreeSet<&str> {
    list.items().iter().map(Value::str).collect()
}

fn shown(card: &Value) -> Value {
    if card.is_null() {
        return Value::Null;
    }
    Value::object([
        ("locale", card.get("locale").clone()),
        ("template", card.get("template").clone()),
        ("text", card.get("text").get("commit").clone()),
    ])
}

fn is_nothing(amounts: &Value) -> bool {
    amounts
        .members()
        .all(|(name, amount)| name == "spend" && is_nothing(amount))
        && amounts.get("spend").members().next().is_none()
}

fn raised(from: &Value, to: &Value) -> bool {
    let names = |value: &Value| -> Vec<String> {
        value.members().map(|(name, _)| name.to_owned()).collect()
    };
    let no_lower = from.members().all(|(name, old)| match (old, to.get(name)) {
        (Value::Int(old), Value::Int(new)) => new >= old,
        (Value::Text(old), Value::Text(new)) => decimals(new, old) != Ordering::Less,
        (Value::Object(_), new) => raised(old, new),
        _ => false,
    });
    names(from) == names(to) && no_lower
}
