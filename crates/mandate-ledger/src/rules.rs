use std::collections::{BTreeMap, BTreeSet};

use mandate_runtime::{Dec, Json};

use crate::Amounts;
use crate::bytes::{
    as_text, digest, from_base64url, get, int, is, list, members, object, text, texts, time_ms,
    word,
};
use crate::shape;

const DAY: i64 = 86_400_000;
/// The most that one silence counts as work (IR-56).
const SILENCE: i64 = 600_000;
/// How many deaths of a worker in a row cost no time (IR-56).
const DEATHS: u32 = 3;

type Judged = Result<(), &'static str>;

/// The state of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Stored, not started.
    Accepted,
    /// A worker owns it.
    Running,
    /// It waits for people.
    Waiting,
    /// It cannot go on alone.
    AttentionRequired,
    /// Ended well.
    Succeeded,
    /// Ended with a fault.
    Failed,
    /// Ended by a person or a halt.
    Cancelled,
}

impl State {
    /// The name in the journal.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            State::Accepted => "accepted",
            State::Running => "running",
            State::Waiting => "waiting",
            State::AttentionRequired => "attention_required",
            State::Succeeded => "succeeded",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }

    /// Whether the run has ended.
    #[must_use]
    pub fn is_end(self) -> bool {
        matches!(self, State::Succeeded | State::Failed | State::Cancelled)
    }

    pub(crate) fn of(event: &str) -> Option<State> {
        Some(match event {
            "run_accepted" => State::Accepted,
            "run_running" => State::Running,
            "run_waiting" => State::Waiting,
            "run_attention_required" => State::AttentionRequired,
            "run_succeeded" => State::Succeeded,
            "run_failed" => State::Failed,
            "run_cancelled" => State::Cancelled,
            _ => return None,
        })
    }

    fn follows(self, old: State) -> bool {
        use State::{Accepted, AttentionRequired, Cancelled, Failed, Running, Succeeded, Waiting};
        match self {
            Accepted => false,
            Running => matches!(old, Accepted | Waiting | AttentionRequired),
            Waiting | Succeeded | Failed => old == Running,
            AttentionRequired => matches!(old, Accepted | Running | Waiting),
            Cancelled => !old.is_end(),
        }
    }

    fn allows(self, event: &str) -> bool {
        match self {
            State::Accepted => matches!(
                event,
                "package_approved"
                    | "egress_approved"
                    | "tariff_recorded"
                    | "lease_acquired"
                    | "lease_revoked"
                    | "cancel_requested"
            ),
            State::Running => !matches!(event, "package_approved" | "payload_erased"),
            State::Waiting | State::AttentionRequired => {
                (event == "wait_opened" && self == State::AttentionRequired)
                    || matches!(
                        event,
                        "card_shown"
                            | "decision_received"
                            | "decision_refused"
                            | "wait_expired"
                            | "wait_closed"
                            | "limits_raised"
                            | "evidence_recorded"
                            | "action_authorized"
                            | "action_reconciled"
                            | "action_cancelled"
                            | "charge_possible"
                            | "charge_settled"
                            | "lease_acquired"
                            | "lease_revoked"
                            | "cancel_requested"
                    )
            }
            _ => matches!(event, "charge_settled" | "payload_erased"),
        }
    }
}

/// Whether the ledger key signs the event (JNL-40).
pub(crate) fn is_anchored(event: &str) -> bool {
    State::of(event).is_some()
        || matches!(
            event,
            "package_approved"
                | "egress_approved"
                | "decision_received"
                | "action_committed"
                | "payload_erased"
        )
}

/// The slots in the data of an event or a record, in their order.
pub(crate) fn slots<'a>(value: &'a Json, out: &mut Vec<&'a Json>) {
    match value {
        Json::List(items) => items.iter().for_each(|item| slots(item, out)),
        Json::Object(inner) => {
            if ["commit", "of", "class"]
                .iter()
                .all(|k| inner.contains_key(*k))
            {
                out.push(value);
            } else {
                inner.values().for_each(|item| slots(item, out));
            }
        }
        _ => {}
    }
}

/// A question.
#[derive(Clone, Debug)]
pub struct Wait {
    /// The data of its `wait_opened`.
    pub data: Json,
    /// The hash of that event, which a decision has as its subject.
    pub hash: String,
    /// Whether it is still open.
    pub open: bool,
    /// The decision that answered it.
    pub decision: Option<String>,
    cards: Vec<(Json, i64)>,
    visits: i64,
}

/// An action.
#[derive(Clone, Debug)]
pub struct Action {
    /// The data of its `action_prepared`.
    pub data: Json,
    /// How often it was tried.
    pub visits: i64,
    /// The visits that nothing has settled yet.
    pub open: BTreeSet<i64>,
    /// The data of every `action_authorized`. One of them that has not
    /// ended is enough: a later one takes none back (JNL-84).
    pub authorizations: Vec<Json>,
    /// Whether it is over.
    pub done: bool,
    /// What became of it: `prepared`, `sent`, `applied`, `rejected`,
    /// `cancelled`, `unknown` or `would_apply`.
    pub outcome: &'static str,
    /// The commitment to its receipt.
    pub receipt: Option<String>,
    declined: bool,
    settled: bool,
    lost: BTreeSet<i64>,
}

#[derive(Clone, Debug)]
struct Command {
    state: &'static str,
    asks: bool,
    attempt: i64,
    reserved: Json,
    unknown_costs: BTreeSet<i64>,
    /// The last attempt that was sent before a tariff was recorded.
    unpriced: i64,
}

#[derive(Clone, Debug)]
struct Received {
    record: Json,
    wait: String,
    spent: bool,
}

/// What an attempt of a command holds of the budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reservation {
    pub(crate) state: &'static str,
    pub(crate) reserved: Json,
    pub(crate) cost: Json,
}

/// The documents that an event names by their ids.
#[derive(Clone, Copy, Default)]
pub(crate) struct Named<'a> {
    pub(crate) envelope: Option<&'a Json>,
    pub(crate) evidence: Option<&'a Json>,
}

impl<'a> Named<'a> {
    fn decision(&self) -> Option<&'a Json> {
        self.envelope.map(|envelope| get(envelope, "record"))
    }
}

/// A run as its events tell it.
#[derive(Clone, Debug)]
pub struct Run {
    pub(crate) ledger: String,
    pub(crate) id: String,
    pub(crate) seq: i64,
    pub(crate) head: Option<String>,
    pub(crate) revision: i64,
    state: Option<State>,
    accepted: Json,
    roles: BTreeSet<String>,
    contracts: BTreeMap<String, Json>,
    limits: Json,
    /// Whether a tariff was recorded.
    priced: bool,
    approved: BTreeSet<String>,
    fence: i64,
    leased: bool,
    stopping: bool,
    ended_at: Option<i64>,
    last: i64,
    worked: i64,
    /// The deaths of a worker since the run was last set running.
    deaths: u32,
    waits: BTreeMap<String, Wait>,
    commands: BTreeMap<String, Command>,
    actions: BTreeMap<String, Action>,
    maps: BTreeMap<String, Option<i64>>,
    received: BTreeMap<String, Received>,
    used: BTreeSet<String>,
    proved: BTreeSet<String>,
    recorded: BTreeSet<String>,
    unknown: bool,
    pub(crate) claims: BTreeMap<String, (String, String)>,
    pub(crate) taken_from: BTreeSet<(String, String)>,
    pub(crate) found_applied: BTreeSet<String>,
    elsewhere: BTreeSet<String>,
    reused: BTreeSet<String>,
    pub(crate) cited: BTreeMap<String, (String, String, i64)>,
    pub(crate) erased: BTreeSet<String>,
    pub(crate) reservations: BTreeMap<(String, i64), Reservation>,
    settled: Amounts,
}

fn need(holds: bool, reason: &'static str) -> Judged {
    if holds { Ok(()) } else { Err(reason) }
}

fn is_null(value: &Json) -> bool {
    value == &Json::Null
}

fn same_names<'a>(named: &[&'a str], open: impl Iterator<Item = &'a String>) -> bool {
    let named: BTreeSet<&str> = named.iter().copied().collect();
    named == open.map(String::as_str).collect()
}

struct Asked<'a> {
    kinds: &'a [&'a str],
    role: &'a str,
    package: &'a Json,
    binding: &'a Json,
    run: Json,
    command: Json,
    revision: Json,
    subject: String,
    payload: &'a Json,
    expires: &'a Json,
    card: &'a Json,
}

/// Whether a cost names the tokens of each kind when a model was asked, their
/// sum and an amount in the currency of the limit, and no token and no money
/// when none was (JNL-94). What the tokens cost follows from payloads, which a
/// reader of an export checks.
fn fits_cost(command: &Command, attempt: i64, cost: &Json, limits: &Json) -> bool {
    if is_null(cost) {
        return true;
    }
    let (by_kind, spend) = (get(cost, "by_kind"), get(cost, "spend"));
    if !command.asks {
        return is_null(by_kind) && is_null(spend) && is_null(get(cost, "tokens"));
    }
    let mut sum = Some(0_i64);
    for (_, n) in members(by_kind) {
        sum = sum.and_then(|sum| sum.checked_add(crate::bytes::as_int(n)?));
    }
    let limit = get(limits, "spend");
    let mut currencies = members(spend);
    let limited = currencies
        .next()
        .is_some_and(|(currency, _)| !is_null(get(limit, currency)));
    !is_null(by_kind)
        && sum == crate::bytes::as_int(get(cost, "tokens"))
        && limited
        && currencies.next().is_none()
        && attempt > command.unpriced
}

/// Whether the members of a record fit its kind (DEC-3).
pub(crate) fn fits_kind(record: &Json) -> bool {
    let kind = text(record, "kind");
    let null = |name: &str| is_null(get(record, name));
    let no_run = matches!(kind, "erase" | "approve_package");
    (kind == "answer") != null("payload")
        && (kind == "erase") == null("package")
        && (kind == "erase") == null("binding")
        && no_run == null("run")
        && no_run == null("revision")
        && no_run == null("command")
}

/// The origin of the page on which a decision was signed (DEC-38).
fn signed_origin(envelope: &Json) -> Result<Json, &'static str> {
    let signature = get(envelope, "signature");
    if text(signature, "alg") == "ed25519" {
        return Ok(Json::Null);
    }
    let data = from_base64url(text(signature, "client_data_json")).ok_or("base64url")?;
    let data = Json::read(&data).or_else(|_| Json::read_outside(&data));
    match data.as_ref().map(|data| get(data, "origin")) {
        Ok(origin @ Json::Text(_)) => Ok(origin.clone()),
        Ok(_) => Err("origin_mismatch"),
        Err(_) => Err("bad_client_data"),
    }
}

/// Whether nothing of the budget is held.
fn is_free(reserved: &Json) -> bool {
    Amounts::read(reserved).is_ok_and(|amounts| amounts.is_empty())
}

fn erasure(ledger: &str, commits: &Json) -> String {
    digest(&object([
        ("commits", commits.clone()),
        ("format", word("mandate/erasure/1.0")),
        ("ledger", word(ledger)),
    ]))
}

fn within(limits: &Amounts, budget: &Json) -> bool {
    let minutes = match get(budget, "time_minutes") {
        Json::Null => None,
        _ => Some(int(budget, "time_minutes").saturating_mul(60)),
    };
    let whole = |name| (!is_null(get(budget, name))).then(|| int(budget, name));
    let fits = |name, most: Option<i64>| {
        most.is_none_or(|most| limits.count(name).is_some_and(|n| n <= most))
    };
    let spend = get(budget, "spend");
    let money = || {
        let most = Dec::parse(text(spend, "amount")).ok()?;
        Some(limits.spend(text(spend, "currency"))? <= most)
    };
    fits("seconds", minutes)
        && fits("tokens", whole("tokens"))
        && fits("asks", whole("asks"))
        && (is_null(spend) || money().unwrap_or(false))
}

impl Run {
    pub(crate) fn new(ledger: &str, id: &str) -> Run {
        Run {
            ledger: ledger.to_owned(),
            id: id.to_owned(),
            seq: 0,
            head: None,
            revision: 0,
            state: None,
            accepted: Json::Null,
            roles: BTreeSet::new(),
            contracts: BTreeMap::new(),
            limits: Json::Null,
            priced: false,
            approved: BTreeSet::new(),
            fence: 0,
            leased: false,
            stopping: false,
            ended_at: None,
            last: 0,
            worked: 0,
            deaths: 0,
            waits: BTreeMap::new(),
            commands: BTreeMap::new(),
            actions: BTreeMap::new(),
            maps: BTreeMap::new(),
            received: BTreeMap::new(),
            used: BTreeSet::new(),
            proved: BTreeSet::new(),
            recorded: BTreeSet::new(),
            unknown: false,
            claims: BTreeMap::new(),
            taken_from: BTreeSet::new(),
            found_applied: BTreeSet::new(),
            elsewhere: BTreeSet::new(),
            reused: BTreeSet::new(),
            cited: BTreeMap::new(),
            erased: BTreeSet::new(),
            reservations: BTreeMap::new(),
            settled: Amounts::default(),
        }
    }

    /// The id of the run.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The state.
    #[must_use]
    pub fn state(&self) -> State {
        self.state.unwrap_or(State::Accepted)
    }

    /// The number of the last event.
    #[must_use]
    pub fn seq(&self) -> i64 {
        self.seq
    }

    /// The hash of the last event.
    #[must_use]
    pub fn head(&self) -> &str {
        self.head.as_deref().unwrap_or_default()
    }

    /// The number of state events.
    #[must_use]
    pub fn revision(&self) -> i64 {
        self.revision
    }

    /// The data of `run_accepted`.
    #[must_use]
    pub fn accepted(&self) -> &Json {
        &self.accepted
    }

    /// The limits in force.
    #[must_use]
    pub fn limits(&self) -> &Json {
        &self.limits
    }

    /// The fence of the last lease.
    #[must_use]
    pub fn fence(&self) -> i64 {
        self.fence
    }

    /// Whether `cancel_requested` stands in the journal.
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// The questions, by command.
    #[must_use]
    pub fn waits(&self) -> &BTreeMap<String, Wait> {
        &self.waits
    }

    /// The actions, by command.
    #[must_use]
    pub fn actions(&self) -> &BTreeMap<String, Action> {
        &self.actions
    }

    /// The record of a decision that was received.
    #[must_use]
    pub fn decision(&self, id: &str) -> Option<&Json> {
        self.received.get(id).map(|one| &one.record)
    }

    /// What is spent: the costs that are known, and for the others what was
    /// reserved. `None` when the sum is too large to be written.
    #[must_use]
    pub fn used(&self) -> Option<Amounts> {
        let mut held = self.reservations.values().filter(|r| r.state != "settled");
        held.try_fold(self.settled.clone(), |sum, r| {
            sum.plus(&Amounts::read(&r.reserved).ok()?)
        })
    }

    /// How long workers drove the run until now, in milliseconds (IR-56).
    #[must_use]
    pub fn worked(&self, now: i64) -> i64 {
        if self.state != Some(State::Running) {
            return self.worked;
        }
        let silent = now.saturating_sub(self.last).clamp(0, SILENCE);
        self.worked.saturating_add(silent)
    }

    fn time_is_up(&self) -> bool {
        self.worked >= int(&self.limits, "seconds").saturating_mul(1000)
    }

    fn mode(&self) -> &str {
        text(&self.accepted, "mode")
    }

    fn sends(&self) -> bool {
        !matches!(self.mode(), "test" | "dry_run")
    }

    fn unjudged(&self) -> bool {
        self.received
            .values()
            .any(|one| !one.spent && self.about(&one.wait).is_some())
    }

    fn about(&self, wait: &str) -> Option<&Json> {
        let about = get(&self.waits.get(wait)?.data, "about");
        (!is_null(about)).then_some(about)
    }

    fn contract_fits(&self, holder: &Json, method: &str, role: Option<&str>) -> bool {
        let name = text(holder, "contract");
        let Some(definition) = self.contracts.get(name) else {
            return false;
        };
        let criterion = list(get(definition, "accept"))
            .iter()
            .find(|one| text(one, "name") == text(holder, "criterion"));
        let by = criterion.map_or(&crate::bytes::NULL, |one| get(one, "by"));
        let whole = object([
            ("definition", definition.clone()),
            ("format", word("mandate/definition/1.0")),
            ("name", word(name)),
        ]);
        text(by, "method") == method
            && role.is_none_or(|role| text(by, "role") == role)
            && digest(&whole) == text(holder, "contract_digest")
    }

    fn cite(&mut self, holder: &Json, seq: i64) -> Judged {
        let mut found = vec![];
        slots(holder, &mut found);
        for slot in found {
            let (of, class) = (text(slot, "of"), text(slot, "class"));
            let old = self
                .cited
                .entry(text(slot, "commit").to_owned())
                .or_insert_with(|| (of.to_owned(), class.to_owned(), seq));
            need(old.0 == of && old.1 == class, "payload_mismatch")?;
        }
        Ok(())
    }

    /// Holds the run to its package (JNL-65, JNL-68) and keeps what later
    /// events are held to.
    pub(crate) fn follow_package(
        &mut self,
        accepted: &Json,
        document: &Json,
        program: &Json,
    ) -> Judged {
        let fits = digest(document) == text(accepted, "package")
            && digest(program) == text(document, "program");
        need(fits, "package_mismatch")?;
        let mut flows = vec![];
        for (name, definition) in members(get(program, "defs")) {
            match text(definition, "kind") {
                "workflow" => flows.push((name, definition)),
                "role" => {
                    self.roles.insert(name.to_owned());
                }
                "contract" => {
                    self.contracts.insert(name.to_owned(), definition.clone());
                }
                _ => {}
            }
        }
        let [(name, flow)] = flows[..] else {
            return Err("workflow_mismatch");
        };
        let named =
            name == text(accepted, "workflow") && text(flow, "owner") == text(accepted, "owner");
        need(named, "workflow_mismatch")?;
        let limits = Amounts::read(get(accepted, "limits"))?;
        need(within(&limits, get(flow, "budget")), "limits_mismatch")?;
        let (now, least) = (get(accepted, "assurance"), get(document, "assurance"));
        let strict = (text(least, "retest") == "auto" || text(now, "retest") == "stop")
            && int(now, "sample_rows") >= int(least, "sample_rows")
            && int(now, "supervised_runs") >= int(least, "supervised_runs");
        need(strict, "assurance_loosened")
    }

    /// Takes the next event. After a refusal the run is not to be used again.
    pub(crate) fn apply(&mut self, event: &Json, hash: &str, named: Named<'_>) -> Judged {
        let kind = text(event, "type");
        let data = get(event, "data");
        let at = text(event, "at");
        let seq = int(event, "seq");
        let now = time_ms(at).ok_or("time")?;
        let after_death = kind == "lease_acquired" && text(data, "reason") == "worker_gone";
        if after_death && self.state == Some(State::Running) {
            self.deaths = self.deaths.saturating_add(1);
        }
        if !after_death || self.deaths > DEATHS {
            self.worked = self.worked(now);
        }
        self.last = now;
        self.cite(data, seq)?;
        if let Some(record) = named.evidence {
            self.cite(record, seq)?;
        }
        self.seq = seq;
        self.revision = int(event, "revision");
        self.head = Some(hash.to_owned());
        if let Some(next) = State::of(kind) {
            return self.enter(next, data, now);
        }
        let state = self.state.ok_or("run_order")?;
        if kind.starts_with("x_") {
            return Ok(());
        }
        if !state.allows(kind) {
            return Err(if state.is_end() {
                "event_after_end"
            } else {
                "run_order"
            });
        }
        let next = Next {
            data,
            at,
            seq,
            hash,
            command: text(data, "command"),
            named,
        };
        match kind {
            "package_approved" => {
                self.use_up(data)?;
                let mode = self.approval(&next)?;
                self.approved.insert(mode);
                Ok(())
            }
            "egress_approved" => {
                let signed = self.approval(&next)?;
                let covers = !self.sends() || signed == self.mode() || signed == "live";
                need(covers, "egress_not_approved")
            }
            "tariff_recorded" => {
                self.priced = true;
                Ok(())
            }
            "lease_acquired" => {
                need(int(data, "fence") > self.fence, "lease_order")?;
                self.fence = int(data, "fence");
                self.leased = true;
                Ok(())
            }
            "lease_revoked" => {
                let held = self.leased && int(data, "fence") == self.fence;
                self.leased = false;
                need(held, "lease_order")
            }
            "cancel_requested" => {
                self.stopping = true;
                Ok(())
            }
            "budget_exceeded" => {
                let reached = text(data, "dimension") != "seconds" || self.time_is_up();
                need(reached, "limits_mismatch")
            }
            "limits_raised" => self.limits_raised(&next),
            "evidence_recorded" => self.evidence_recorded(&next),
            "payload_erased" => self.payload_erased(&next),
            _ if kind.starts_with("action_") => self.action(kind, &next),
            _ if kind.starts_with("operation_") => self.operation(kind, &next),
            _ if kind.starts_with("command_") || kind.starts_with("charge_") => {
                self.command(kind, &next)
            }
            _ if kind.starts_with("map_") => self.map(kind, &next),
            "wait_opened" | "card_shown" | "decision_received" | "wait_expired" | "wait_closed" => {
                self.wait(kind, &next)
            }
            _ => Ok(()),
        }
    }

    fn enter(&mut self, next: State, data: &Json, now: i64) -> Judged {
        if next == State::Accepted {
            need(self.state.is_none(), "run_order")?;
            self.accepted = data.clone();
            self.limits = get(data, "limits").clone();
            self.state = Some(next);
            return Ok(());
        }
        let old = self.state.ok_or("run_order")?;
        need(next.follows(old), "run_order")?;
        self.state = Some(next);
        let open_waits = || self.waits.iter().filter(|(_, w)| w.open).map(|(k, _)| k);
        let open_actions = self.actions.iter().filter(|(_, a)| !a.open.is_empty());
        match next {
            State::Running => {
                self.deaths = 0;
                need(self.leased, "lease_order")?;
                let covered = !self.sends()
                    || self.approved.contains("live")
                    || self.approved.contains(self.mode());
                need(covered, "package_not_approved")
            }
            State::Waiting => {
                let names = texts(get(data, "waits"));
                need(same_names(&names, open_waits()), "wait_order")
            }
            State::AttentionRequired => {
                let names = texts(get(data, "actions"));
                let open = open_actions.map(|(k, _)| k);
                need(same_names(&names, open), "action_order")
            }
            _ => {
                need(open_waits().next().is_none(), "wait_left_open")?;
                self.ended_at = Some(now);
                self.may_end(next == State::Succeeded)
            }
        }
    }

    fn may_end(&self, well: bool) -> Judged {
        let settled = self.actions.values().all(|a| a.done) && !(well && self.unknown);
        need(settled, "open_action_at_end")?;
        let answered = self
            .commands
            .values()
            .all(|c| c.state != "dispatched" || is_free(&c.reserved));
        need(answered, "open_command_at_end")?;
        if !well {
            return Ok(());
        }
        need(!self.unjudged(), "evidence_missing")?;
        let all = self
            .commands
            .values()
            .all(|c| matches!(c.state, "succeeded" | "failed"))
            && self.maps.values().all(Option::is_none);
        need(all, "open_command_at_end")
    }

    /// No decision counts twice (JNL-26).
    fn use_up(&mut self, data: &Json) -> Judged {
        let id = text(data, "decision").to_owned();
        need(self.used.insert(id), "decision_reused")
    }

    /// DEC-45 to DEC-55.
    fn decide(&self, next: &Next<'_>, asked: &Asked<'_>) -> Result<Json, &'static str> {
        let envelope = next.named.envelope.ok_or("decision_missing")?;
        let record = get(envelope, "record");
        need(fits_kind(record), "shape")?;
        let origin = signed_origin(envelope)?;
        need(get(next.data, "origin") == &origin, "origin_mismatch")?;
        need(text(record, "ledger") == self.ledger, "foreign_ledger")?;
        need(asked.kinds.contains(&text(record, "kind")), "wrong_kind")?;
        need(text(record, "role") == asked.role, "wrong_role")?;
        for (name, wanted, reason) in [
            ("package", asked.package, "wrong_package"),
            ("binding", asked.binding, "wrong_binding"),
            ("run", &asked.run, "wrong_run"),
            ("command", &asked.command, "wrong_command"),
            ("revision", &asked.revision, "stale_revision"),
        ] {
            need(get(record, name) == wanted, reason)?;
        }
        need(text(record, "subject") == asked.subject, "wrong_subject")?;
        let payload = get(asked.payload, "commit");
        need(get(record, "payload") == payload, "payload_mismatch")?;
        let expires = get(record, "expires");
        need(expires == asked.expires, "wrong_deadline")?;
        let shown = object([
            ("locale", get(asked.card, "locale").clone()),
            ("template", get(asked.card, "template").clone()),
            ("text", get(get(asked.card, "text"), "commit").clone()),
        ]);
        need(get(record, "shown") == &shown, "shown_mismatch")?;
        need(int(asked.card, "hidden") == 0, "not_visible_to_role")?;
        need(as_text(expires).is_none_or(|e| next.at <= e), "expired")?;
        Ok(record.clone())
    }

    fn spend(
        &mut self,
        id: &str,
        reason: &'static str,
        fits: impl FnOnce(&Json, &Wait) -> bool,
    ) -> Result<Json, &'static str> {
        let one = self.received.get_mut(id).ok_or(reason)?;
        need(!one.spent, "decision_reused")?;
        let wait = self.waits.get(&one.wait).ok_or(reason)?;
        need(fits(&one.record, wait), reason)?;
        one.spent = true;
        Ok(one.record.clone())
    }

    /// The mode that a person signed for this package and this binding.
    fn approval(&self, next: &Next<'_>) -> Result<String, &'static str> {
        let accepted = &self.accepted;
        let expires = next
            .named
            .decision()
            .map_or(&crate::bytes::NULL, |r| get(r, "expires"));
        let record = self.decide(
            next,
            &Asked {
                kinds: &["approve_package"],
                role: text(accepted, "owner"),
                package: get(accepted, "package"),
                binding: get(accepted, "binding"),
                run: Json::Null,
                command: Json::Null,
                revision: Json::Null,
                subject: text(accepted, "package").to_owned(),
                payload: &Json::Null,
                expires,
                card: get(next.data, "card"),
            },
        )?;
        let mode = text(next.data, "mode");
        need(
            text(get(&record, "terms"), "mode") == mode,
            "terms_mismatch",
        )?;
        Ok(mode.to_owned())
    }

    fn payload_erased(&mut self, next: &Next<'_>) -> Judged {
        let commits = get(next.data, "commits");
        let names = texts(commits);
        let sorted = names.windows(2).all(|pair| pair.first() < pair.last());
        let one_is_ours = names.iter().any(|c| self.cited.contains_key(*c));
        need(sorted && one_is_ours, "erasure_mismatch")?;
        let accepted = self.accepted.clone();
        let null = |name: &str| is_null(get(next.data, name));
        if text(next.data, "reason") == "request" {
            need(!null("decision") && !null("card"), "erasure_unauthorized")?;
            let expires = next
                .named
                .decision()
                .map_or(&crate::bytes::NULL, |r| get(r, "expires"));
            self.use_up(next.data)?;
            self.decide(
                next,
                &Asked {
                    kinds: &["erase"],
                    role: text(&accepted, "owner"),
                    package: &Json::Null,
                    binding: &Json::Null,
                    run: Json::Null,
                    command: Json::Null,
                    revision: Json::Null,
                    subject: erasure(&self.ledger, commits),
                    payload: &Json::Null,
                    expires,
                    card: get(next.data, "card"),
                },
            )?;
        } else {
            let days = crate::bytes::as_int(get(&accepted, "retention_days"));
            let due = days.zip(self.ended_at).and_then(|(days, ended)| {
                let after = ended.checked_add(days.checked_mul(DAY)?)?;
                Some(time_ms(next.at)? >= after)
            });
            let bare = null("decision") && null("card") && null("origin");
            need(bare && due == Some(true), "erasure_unauthorized")?;
        }
        let earlier = names
            .iter()
            .all(|c| self.cited.get(*c).is_none_or(|(_, _, seq)| *seq < next.seq));
        need(earlier, "erasure_mismatch")?;
        self.erased.extend(names.into_iter().map(str::to_owned));
        Ok(())
    }

    fn limits_raised(&mut self, next: &Next<'_>) -> Judged {
        let (from, to) = (get(next.data, "from"), get(next.data, "to"));
        let record = self.spend(text(next.data, "decision"), "decision_mismatch", |r, _| {
            text(r, "kind") == "raise_limits"
        })?;
        let raised = Amounts::read(to)?.raises(&Amounts::read(from)?);
        need(from == &self.limits && raised, "limits_mismatch")?;
        need(get(get(&record, "terms"), "limits") == to, "terms_mismatch")?;
        self.limits = to.clone();
        Ok(())
    }

    fn evidence_recorded(&mut self, next: &Next<'_>) -> Judged {
        let data = next.data;
        let record = next.named.evidence.ok_or("evidence_missing")?;
        let id = text(data, "evidence").to_owned();
        let agrees = [
            "command",
            "contract",
            "criterion",
            "method",
            "passed",
            "decision",
        ]
        .iter()
        .all(|name| get(record, name) == get(data, name))
            && text(record, "ledger") == self.ledger
            && text(record, "run") == self.id
            && get(record, "package") == get(&self.accepted, "package")
            && text(record, "at") <= next.at
            && self.recorded.insert(id.clone());
        need(agrees, "evidence_mismatch")?;
        let is_static = text(data, "method") == "static";
        let method = if is_static { "static" } else { "human" };
        need(
            self.contract_fits(record, method, None),
            "contract_mismatch",
        )?;
        let passed = is(data, "passed");
        if is_static {
            need(is_null(get(data, "decision")), "decision_mismatch")?;
        } else {
            let names = [
                "command",
                "contract",
                "contract_digest",
                "criterion",
                "subject",
            ];
            self.spend(text(data, "decision"), "decision_mismatch", |r, wait| {
                let about = get(&wait.data, "about");
                !is_null(about)
                    && names
                        .iter()
                        .all(|name| get(about, name) == get(record, name))
                    && passed == (text(r, "kind") == "approve")
            })?;
        }
        if passed {
            self.proved.insert(id);
        }
        Ok(())
    }

    fn command(&mut self, kind: &str, next: &Next<'_>) -> Judged {
        let attempt = int(next.data, "attempt");
        let key = (next.command.to_owned(), attempt);
        let order = "command_order";
        if kind == "command_dispatched" {
            return self.dispatched(next, key);
        }
        let command = self.commands.get_mut(next.command).ok_or(order)?;
        let current = command.state == "dispatched" && command.attempt == attempt;
        let cost = get(next.data, "cost");
        match kind {
            "command_completed" => {
                let (fault, result) = (get(next.data, "fault"), get(next.data, "result"));
                let well = text(next.data, "outcome") == "succeeded";
                let fits = if well {
                    !is_null(result) && is_null(fault)
                } else {
                    !is_null(fault)
                };
                need(current && fits, order)?;
                command.state = if well { "succeeded" } else { "failed" };
                need(
                    fits_cost(command, attempt, cost, &self.limits),
                    "cost_mismatch",
                )?;
                if is_null(cost) {
                    command.unknown_costs.insert(attempt);
                    self.hold(&key, "unknown");
                    Ok(())
                } else {
                    self.settle(&key, cost)
                }
            }
            "command_throttled" => {
                need(current, order)?;
                command.state = "throttled";
                self.settle(&key, &object([]))
            }
            "charge_possible" => {
                let reserved = get(next.data, "reserved");
                need(current && &command.reserved == reserved, order)?;
                command.state = "lost";
                command.unknown_costs.insert(attempt);
                self.hold(&key, "possible");
                Ok(())
            }
            _ => {
                need(command.unknown_costs.remove(&attempt), order)?;
                need(
                    fits_cost(command, attempt, cost, &self.limits),
                    "cost_mismatch",
                )?;
                self.settle(&key, cost)
            }
        }
    }

    fn dispatched(&mut self, next: &Next<'_>, key: (String, i64)) -> Judged {
        need(!self.stopping, "send_after_stop")?;
        let reserved = get(next.data, "reserved");
        let old = self.commands.get(next.command);
        let last = old.map_or(0, |c| c.attempt);
        need(last.checked_add(1) == Some(key.1), "command_order")?;
        let again = old.is_none_or(|c| {
            matches!(c.state, "throttled" | "lost")
                || (c.state == "dispatched" && is_free(&c.reserved))
        });
        need(again, "command_order")?;
        need(!self.time_is_up(), "limits_mismatch")?;
        let limits = Amounts::read(&self.limits)?;
        let used = self.used().ok_or("limits_mismatch")?;
        let over = Amounts::read(reserved)?.passes(&used, &limits);
        need(over.is_none(), "limits_mismatch")?;
        let unknown_costs = old.map(|c| c.unknown_costs.clone()).unwrap_or_default();
        let before = old.map_or(0, |c| c.unpriced);
        let unpriced = if self.priced { before } else { key.1 };
        self.commands.insert(
            next.command.to_owned(),
            Command {
                state: "dispatched",
                asks: text(next.data, "kind") == "infer",
                attempt: key.1,
                reserved: reserved.clone(),
                unknown_costs,
                unpriced,
            },
        );
        let held = Reservation {
            state: "held",
            reserved: reserved.clone(),
            cost: Json::Null,
        };
        self.reservations.insert(key, held);
        Ok(())
    }

    fn hold(&mut self, key: &(String, i64), state: &'static str) {
        if let Some(one) = self.reservations.get_mut(key) {
            one.state = state;
        }
    }

    fn settle(&mut self, key: &(String, i64), cost: &Json) -> Judged {
        let all = self.settled.plus(&Amounts::read(cost)?);
        self.settled = all.ok_or("limits_mismatch")?;
        if let Some(one) = self.reservations.get_mut(key) {
            one.state = "settled";
            one.cost = cost.clone();
        }
        Ok(())
    }

    fn map(&mut self, kind: &str, next: &Next<'_>) -> Judged {
        let name = next.command.to_owned();
        if kind == "map_started" {
            let items = Some(int(next.data, "items"));
            let first = self.maps.insert(name, items).is_none();
            return need(first, "command_order");
        }
        let items = self.maps.insert(name, None).flatten();
        let done = int(next.data, "succeeded").checked_add(int(next.data, "failed"));
        let fits = items.zip(done).is_some_and(|(items, done)| done <= items);
        need(fits, "command_order")
    }

    fn wait(&mut self, kind: &str, next: &Next<'_>) -> Judged {
        if kind == "wait_opened" {
            return self.wait_opened(next);
        }
        if kind == "decision_received" {
            return self.decision_received(next);
        }
        let revision = self.revision;
        let wait = self.waits.get_mut(next.command).ok_or("wait_order")?;
        need(wait.open, "wait_order")?;
        match kind {
            "card_shown" => wait.cards.push((get(next.data, "card").clone(), revision)),
            "wait_expired" => {
                let deadline = as_text(get(&wait.data, "deadline"));
                need(deadline.is_some_and(|end| next.at > end), "wait_order")?;
                wait.open = false;
            }
            _ => wait.open = false,
        }
        Ok(())
    }

    fn wait_opened(&mut self, next: &Next<'_>) -> Judged {
        let data = next.data;
        let (kind, role) = (text(data, "kind"), text(data, "role"));
        let (action, about) = (get(data, "action"), get(data, "about"));
        let known = self.actions.get(as_text(action).unwrap_or_default());
        let asked = self.roles.contains(role)
            && (kind != "budget" || role == text(&self.accepted, "owner"))
            && !self.waits.contains_key(next.command);
        need(asked, "wait_order")?;
        let fits = match kind {
            "reconcile" => known.is_some_and(|a| !a.open.is_empty()),
            "approve" => is_null(action) || known.is_some(),
            _ => is_null(action),
        };
        need(fits, "wait_order")?;
        let of_criterion = kind == "approve" && is_null(action);
        need(is_null(about) != of_criterion, "wait_order")?;
        let judged = is_null(about) || self.contract_fits(about, "human", Some(role));
        need(judged, "contract_mismatch")?;
        let visits = known.map_or(0, |a| a.visits);
        let wait = Wait {
            data: data.clone(),
            hash: next.hash.to_owned(),
            open: true,
            decision: None,
            cards: vec![],
            visits,
        };
        self.waits.insert(next.command.to_owned(), wait);
        Ok(())
    }

    fn decision_received(&mut self, next: &Next<'_>) -> Judged {
        let wait = self.waits.get(next.command).ok_or("wait_order")?.clone();
        need(wait.open, "wait_order")?;
        let signed = next
            .named
            .decision()
            .map_or("", |r| text(get(r, "shown"), "text"));
        let of_text = |(card, _): &&(Json, i64)| text(get(card, "text"), "commit") == signed;
        let shown = wait.cards.iter().rfind(of_text).or(wait.cards.last());
        let (card, revision) = shown.ok_or("shown_mismatch")?;
        let accepted = self.accepted.clone();
        let kinds: &[&str] = match text(&wait.data, "kind") {
            "approve" => &["approve", "decline"],
            "answer" => &["answer"],
            "budget" => &["raise_limits", "decline"],
            _ => &["reconcile"],
        };
        let asked = Asked {
            kinds,
            role: text(&wait.data, "role"),
            package: get(&accepted, "package"),
            binding: get(&accepted, "binding"),
            run: word(&self.id),
            command: word(next.command),
            revision: crate::bytes::number(self.revision),
            subject: wait.hash.clone(),
            payload: get(next.data, "payload"),
            expires: get(&wait.data, "deadline"),
            card,
        };
        let record = self.decide(next, &asked)?;
        need(*revision == self.revision, "shown_mismatch")?;
        if let Some(action) =
            as_text(get(&wait.data, "action")).and_then(|a| self.actions.get_mut(a))
        {
            let answer = text(get(&record, "terms"), "answer");
            match text(&record, "kind") {
                "decline" => action.declined = true,
                "reconcile" if answer != "not_applied" => action.settled = true,
                _ => {}
            }
        }
        let id = text(next.data, "decision").to_owned();
        if let Some(wait) = self.waits.get_mut(next.command) {
            wait.open = false;
            wait.decision = Some(id.clone());
        }
        let received = Received {
            record,
            wait: next.command.to_owned(),
            spent: false,
        };
        self.received.insert(id, received);
        Ok(())
    }

    fn action(&mut self, kind: &str, next: &Next<'_>) -> Judged {
        match kind {
            "action_prepared" => self.prepared(next),
            "action_authorized" => self.authorized(next),
            "action_committed" => self.committed(next),
            "action_reconciled" => self.reconciled(next),
            _ => self.ended(kind, next),
        }
    }

    fn prepared(&mut self, next: &Next<'_>) -> Judged {
        need(!self.actions.contains_key(next.command), "action_order")?;
        let evidence = texts(get(next.data, "evidence"));
        let proved = evidence.iter().all(|id| self.proved.contains(*id));
        need(proved, "evidence_missing")?;
        need(!self.time_is_up(), "limits_mismatch")?;
        let action = Action {
            data: next.data.clone(),
            visits: 0,
            open: BTreeSet::new(),
            authorizations: vec![],
            done: false,
            outcome: "prepared",
            receipt: None,
            declined: false,
            settled: false,
            lost: BTreeSet::new(),
        };
        self.actions.insert(next.command.to_owned(), action);
        Ok(())
    }

    fn authorized(&mut self, next: &Next<'_>) -> Judged {
        let missing = "authorization_missing";
        let action = self.actions.get(next.command).ok_or("action_order")?;
        need(!action.done, "action_order")?;
        need(!action.declined, "action_declined")?;
        let (decision, expires) = (get(next.data, "decision"), get(next.data, "expires"));
        if text(next.data, "by") == "policy" {
            let may = is_null(decision)
                && !is_null(expires)
                && !is(&action.data, "irreversible")
                && self.mode() != "supervised";
            need(may, missing)?;
        } else {
            self.spend(as_text(decision).unwrap_or_default(), missing, |r, wait| {
                text(r, "kind") == "approve"
                    && as_text(get(&wait.data, "action")) == Some(next.command)
                    && get(r, "expires") == expires
            })?;
        }
        if let Some(action) = self.actions.get_mut(next.command) {
            action.authorizations.push(next.data.clone());
        }
        Ok(())
    }

    fn committed(&mut self, next: &Next<'_>) -> Judged {
        let visit = int(next.data, "visit");
        let action = self.actions.get(next.command).ok_or("action_order")?;
        let is_next = action.visits.checked_add(1) == Some(visit);
        need(!action.done && is_next, "action_order")?;
        need(self.sends(), "mode_forbids_send")?;
        need(!action.declined, "action_declined")?;
        let given = &action.authorizations;
        need(!given.is_empty(), "authorization_missing")?;
        let in_force = |one: &Json| as_text(get(one, "expires")).is_none_or(|end| next.at <= end);
        need(given.iter().any(in_force), "authorization_expired")?;
        let held = self.leased && int(next.data, "fence") == self.fence;
        need(held, "lease_order")?;
        need(!self.stopping, "send_after_stop")?;
        let again = action.open.is_empty() || text(&action.data, "retry") == "idempotent";
        need(!action.settled && again, "resend_forbidden")?;
        need(!self.unjudged(), "evidence_missing")?;
        if let Some(operation) = as_text(get(&action.data, "operation")) {
            let params = text(get(&action.data, "params"), "commit");
            let owned = self
                .claims
                .get(operation)
                .is_some_and(|(command, claimed)| command == next.command && claimed == params);
            need(owned, "claim_missing")?;
            need(!self.reused.contains(operation), "claim_order")?;
        }
        if let Some(action) = self.actions.get_mut(next.command) {
            action.visits = visit;
            action.open.insert(visit);
            action.outcome = "sent";
        }
        Ok(())
    }

    fn reconciled(&mut self, next: &Next<'_>) -> Judged {
        let action = self.actions.get(next.command).ok_or("action_order")?;
        need(!action.open.is_empty(), "action_order")?;
        let visits = action.visits;
        let answer = text(next.data, "answer");
        let by_person = text(next.data, "source") == "person";
        let receipt = get(next.data, "receipt");
        let has_receipt = answer == "applied" && !by_person;
        need(has_receipt != is_null(receipt), "action_order")?;
        let decision = get(next.data, "decision");
        if by_person {
            let id = as_text(decision).unwrap_or_default();
            let record = self.spend(id, "decision_mismatch", |r, wait| {
                text(r, "kind") == "reconcile"
                    && as_text(get(&wait.data, "action")) == Some(next.command)
                    && wait.visits == visits
            })?;
            let signed = text(get(&record, "terms"), "answer");
            need(signed == answer, "terms_mismatch")?;
        } else {
            need(is_null(decision), "decision_mismatch")?;
        }
        let Some(action) = self.actions.get_mut(next.command) else {
            return Err("action_order");
        };
        match (answer, by_person) {
            ("applied", _) => {
                action.outcome = "applied";
                action.receipt = as_text(get(receipt, "commit")).map(str::to_owned);
                action.done = true;
            }
            ("unknown", true) => {
                action.outcome = "unknown";
                action.done = true;
                self.unknown = true;
            }
            ("unknown", false) => return Ok(()),
            _ => action.outcome = "prepared",
        }
        action.open.clear();
        Ok(())
    }

    fn ended(&mut self, kind: &str, next: &Next<'_>) -> Judged {
        let order = "action_order";
        let sends = self.sends();
        let visit = int(next.data, "visit");
        let action = self.actions.get_mut(next.command).ok_or(order)?;
        let is_open = action.open.contains(&visit);
        match kind {
            "action_confirmed" => {
                need(is_open, order)?;
                action.outcome = "applied";
                let receipt = get(get(next.data, "receipt"), "commit");
                action.receipt = as_text(receipt).map(str::to_owned);
            }
            "action_rejected" => {
                need(is_open && action.open.len() == 1, order)?;
                action.outcome = "rejected";
            }
            "action_not_sent" => {
                need(is_open && !action.lost.contains(&visit), order)?;
                action.open.remove(&visit);
                if action.open.is_empty() {
                    action.outcome = "prepared";
                }
                return Ok(());
            }
            "action_unknown" => {
                need(is_open, order)?;
                action.lost.insert(visit);
                return Ok(());
            }
            "action_cancelled" => {
                need(!action.done && action.open.is_empty(), order)?;
                action.outcome = "cancelled";
            }
            _ => {
                let never = !action.done && !action.declined && action.visits == 0;
                need(never && !sends, order)?;
                action.outcome = "would_apply";
            }
        }
        action.open.clear();
        action.done = true;
        Ok(())
    }

    fn operation(&mut self, kind: &str, next: &Next<'_>) -> Judged {
        let order = "claim_order";
        let operation = text(next.data, "operation").to_owned();
        let ours = self.claims.get(&operation).map(|(command, _)| command);
        let owner_run = text(next.data, "owner_run").to_owned();
        match kind {
            "operation_claimed" | "operation_taken_over" => {
                need(
                    ours.is_none() && !self.elsewhere.contains(&operation),
                    order,
                )?;
                let params = text(get(next.data, "params"), "commit").to_owned();
                if kind == "operation_taken_over" {
                    self.taken_from.insert((operation.clone(), owner_run));
                }
                let claim = (next.command.to_owned(), params);
                self.claims.insert(operation, claim);
            }
            "operation_reconciled" => {
                if text(next.data, "answer") == "applied" {
                    self.found_applied.insert(operation);
                }
            }
            _ => {
                need(ours.is_none_or(|command| command != next.command), order)?;
                if kind == "operation_reused" {
                    self.reused.insert(operation.clone());
                }
                if kind != "operation_held" {
                    self.elsewhere.insert(operation);
                }
            }
        }
        Ok(())
    }

    /// How an operation that this run claimed for a command stands. An action
    /// of that command that names another operation, or none, says nothing
    /// about it.
    pub(crate) fn operation_state(
        &self,
        operation: &str,
        command: &str,
    ) -> (&'static str, Option<&str>) {
        let action = self.actions.get(command);
        let action = action.filter(|a| as_text(get(&a.data, "operation")) == Some(operation));
        action.map_or(("claimed", None), |a| {
            let state = match a.outcome {
                "prepared" | "would_apply" => "claimed",
                other => other,
            };
            (state, a.receipt.as_deref())
        })
    }
}

struct Next<'a> {
    data: &'a Json,
    at: &'a str,
    seq: i64,
    hash: &'a str,
    command: &'a str,
    named: Named<'a>,
}

/// The shape of an event and of the slots of a note (JNL-5, JNL-60).
pub(crate) fn event_fault(event: &Json) -> Option<&'static str> {
    let kind = text(event, "type");
    if let Some(fault) = shape::fault("journal", "event", event) {
        let known = kind.starts_with("x_") || shape::defines("journal", &format!("data_{kind}"));
        return Some(if known { fault } else { "unknown_event" });
    }
    if !kind.starts_with("x_") {
        return None;
    }
    let mut found = vec![];
    slots(get(event, "data"), &mut found);
    found
        .into_iter()
        .find_map(|slot| shape::fault("journal", "slot", slot))
}

#[cfg(test)]
mod tests;
