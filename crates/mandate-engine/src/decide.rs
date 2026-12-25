use std::collections::{BTreeMap, BTreeSet};

use mandate_card::{Card, Erasure, Kept, Request, Setting};
use mandate_ledger::{Class, Evidence, Grant, Purpose, Slot, Tx};
use mandate_runtime::{Json, Value};

use crate::drive::class;
use crate::journal::role_label;
use crate::json::{NULL, as_text, get, int, list, number, object, text, word};
use crate::log::Log;
use crate::start::{judge, refuse};
use crate::{Deed, Error, Prepared, Settings, keys};

/// The parts of a record that depend on what is decided.
struct Draft<'d> {
    kind: &'d str,
    terms: Json,
    package: Json,
    binding: Json,
    run: Json,
    revision: Json,
    command: Json,
    subject: String,
    payload: Json,
    expires: Json,
    role: &'d str,
    holders: Vec<String>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl By<'_> {
    fn key(&self, role: &str, holders: &[String], at: &str) -> Result<(String, Kept), Error> {
        let keys = &self.settings.keys;
        let key = keys::key_for(keys, self.member, role, Some(holders), at);
        let key = key.map_err(Error::Refused)?;
        let kept = match text(key, "protection") {
            "software" => Kept::Software,
            _ => Kept::Authenticator,
        };
        Ok((text(key, "key").to_owned(), kept))
    }

    fn record(&self, draft: Draft<'_>, key: &str, card: &Json, at: &str) -> Json {
        let shown = object([
            ("locale", get(card, "locale").clone()),
            ("template", get(card, "template").clone()),
            ("text", get(get(card, "text"), "commit").clone()),
        ]);
        object([
            ("format", word("mandate/decision/1.0")),
            ("features", Json::List(Vec::new())),
            ("kind", word(draft.kind)),
            ("terms", draft.terms),
            ("ledger", word(self.ledger)),
            ("package", draft.package),
            ("binding", draft.binding),
            ("run", draft.run),
            ("revision", draft.revision),
            ("command", draft.command),
            ("subject", Json::Text(draft.subject)),
            ("payload", draft.payload),
            ("expires", draft.expires),
            ("shown", shown),
            ("member", word(self.member)),
            ("role", word(draft.role)),
            ("key", word(key)),
            ("nonce", Json::Text(hex(&self.nonce))),
            ("at", word(at)),
        ])
    }
}

fn card_of(card: &Card, slot: &Slot) -> Json {
    object([
        ("hidden", number(0)),
        ("locale", word(&card.locale)),
        ("template", word(&card.template)),
        ("text", slot.json()),
    ])
}

/// The highest class that a role may see.
fn may_see(settings: &Settings, role: &str) -> Class {
    let sees = settings.sees.get(role).copied();
    sees.map_or(Class::Confidential, class)
}

/// Who decides, and what draws the number of a record.
pub(crate) struct By<'b> {
    pub(crate) ledger: &'b str,
    pub(crate) member: &'b str,
    pub(crate) nonce: [u8; 32],
    pub(crate) settings: &'b Settings,
}

/// A package with a binding, as documents.
pub(crate) struct Candidate<'c> {
    pub(crate) package: &'c str,
    pub(crate) document: Json,
    pub(crate) program: Json,
    pub(crate) binding: &'c Json,
    pub(crate) manifests: Vec<Json>,
    pub(crate) owner: &'c str,
    pub(crate) mode: &'c str,
}

pub(crate) fn prepare_package(
    tx: &mut Tx<'_>,
    by: &By<'_>,
    one: &Candidate<'_>,
) -> Result<Prepared, Error> {
    let settings = by.settings;
    let at = tx.at().to_owned();
    let binding = tx.keep_binding(one.binding)?;
    let draft = Draft {
        kind: "approve_package",
        terms: object([("mode", word(one.mode))]),
        package: word(one.package),
        binding: word(&binding),
        run: Json::Null,
        revision: Json::Null,
        command: Json::Null,
        subject: one.package.to_owned(),
        payload: Json::Null,
        expires: Json::Null,
        role: one.owner,
        holders: keys::holders(one.binding, one.owner),
    };
    let (key, kept) = by.key(draft.role, &draft.holders, &at)?;
    let card = mandate_card::package(
        &one.document,
        &one.program,
        one.binding,
        &one.manifests,
        one.mode,
        kept,
        &settings.locale,
    );
    let Some(card) = card else {
        return refuse("no_card");
    };
    offer(tx, by, draft, &key, &card, BTreeMap::new())
}

/// Keeps the card and what the decision will do until it is signed.
fn offer(
    tx: &mut Tx<'_>,
    by: &By<'_>,
    draft: Draft<'_>,
    key: &str,
    card: &Card,
    mut about: BTreeMap<String, Json>,
) -> Result<Prepared, Error> {
    let at = tx.at().to_owned();
    for (name, value) in [("locale", &card.locale), ("template", &card.template)] {
        about.insert(name.to_owned(), word(value));
    }
    for (name, value) in [
        ("kind", word(draft.kind)),
        ("role", word(draft.role)),
        ("terms", draft.terms.clone()),
        ("package", draft.package.clone()),
        ("binding", draft.binding.clone()),
        ("subject", word(&draft.subject)),
    ] {
        about.insert(name.to_owned(), value);
    }
    let text = Json::Text(card.text.clone());
    let about = Json::Object(about);
    let slot = tx.offer(Purpose::Card, Class::Confidential, &text, None, &about)?;
    Ok(Prepared {
        record: by.record(draft, key, &card_of(card, &slot), &at),
        card: card.text.clone(),
    })
}

/// The card of an offer as an event holds it.
pub(crate) fn offered_card(about: &Json, commit: &str) -> Json {
    let slot = Slot {
        commit: commit.to_owned(),
        of: Purpose::Card,
        class: Class::Confidential,
    };
    object([
        ("hidden", number(0)),
        ("locale", get(about, "locale").clone()),
        ("template", get(about, "template").clone()),
        ("text", slot.json()),
    ])
}

pub(crate) fn log_of(tx: &mut Tx<'_>, run: &str) -> Result<Log, Error> {
    let mut log = Log::new(tx.unwritten(run));
    for (event, hash) in tx.events(run, 0)? {
        log.take(tx, &event, &hash)?;
    }
    Ok(log)
}

/// Whose keys count for a decision about a run (DEC-64).
fn holders_of(
    tx: &Tx<'_>,
    accepted: &Json,
    role: &str,
    latest: bool,
) -> Result<Vec<String>, Error> {
    let own = text(accepted, "binding").to_owned();
    let approved = if latest {
        tx.approved_binding(text(accepted, "package"))?
    } else {
        None
    };
    let binding = tx.binding(&approved.unwrap_or(own))?;
    Ok(binding.map_or_else(Vec::new, |binding| keys::holders(&binding, role)))
}

fn deed(deed: &Deed<'_>, limits: &Json) -> (&'static str, Json) {
    match deed {
        Deed::Approve => ("approve", Json::Null),
        Deed::Decline => ("decline", Json::Null),
        Deed::Answer(_) => ("answer", Json::Null),
        Deed::RaiseLimits(new) => {
            let new = if *new == &NULL { limits } else { new };
            ("raise_limits", object([("limits", new.clone())]))
        }
        Deed::Reconcile(answer) => ("reconcile", object([("answer", word(answer))])),
    }
}

/// Whether a value is an answer that the question takes.
fn takes(request: &Request, answer: &Json) -> bool {
    let Ok(answer) = Value::from_json(answer) else {
        return false;
    };
    match request {
        Request::Ask { answer: form, .. } => form.takes(&answer),
        Request::Sample { .. } | Request::Retest { .. } => matches!(answer, Value::Bool(_)),
        _ => false,
    }
}

pub(crate) fn prepare_question(
    tx: &mut Tx<'_>,
    by: &By<'_>,
    run: &str,
    nth: usize,
    said: &Deed<'_>,
) -> Result<Prepared, Error> {
    let settings = by.settings;
    let log = log_of(tx, run)?;
    if log.state().is_end() {
        return refuse("run_ended");
    }
    let name = nth
        .checked_sub(1)
        .and_then(|nth| log.open_waits().nth(nth).cloned());
    let Some((name, wait)) = name.and_then(|name| {
        let wait = log.run.waits().get(&name)?.clone();
        Some((name, wait))
    }) else {
        return refuse("no_question");
    };
    let role = text(&wait.data, "role");
    let slot = get(&wait.data, "request");
    let Some(request) = tx.payload(text(slot, "commit"))? else {
        return refuse("payload_erased");
    };
    if may_see(settings, role) < request.slot.class {
        return refuse("not_visible_to_role");
    }
    let (kind, terms) = deed(said, log.run.limits());
    let allowed = match text(&wait.data, "kind") {
        "approve" => matches!(kind, "approve" | "decline"),
        "budget" => matches!(kind, "raise_limits" | "decline"),
        other => other == kind,
    };
    if !allowed {
        return refuse("wrong_kind");
    }
    let accepted = log.run.accepted();
    let (_, program) = tx.package(text(accepted, "package"))?;
    let label = role_label(&program, role);
    let setting = Setting {
        role: &label,
        workflow: text(accepted, "workflow"),
        deadline: as_text(get(&wait.data, "deadline")),
    };
    let at = tx.at().to_owned();
    let holders = holders_of(tx, accepted, role, kind == "reconcile")?;
    let (key, kept) = by.key(role, &holders, &at)?;
    let card = mandate_card::question(&request.value, &setting, kept, &settings.locale);
    let Some(card) = card else {
        return refuse("no_card");
    };
    let mut draft = Draft {
        kind,
        terms,
        package: get(accepted, "package").clone(),
        binding: get(accepted, "binding").clone(),
        run: word(run),
        revision: number(log.run.revision()),
        command: word(&name),
        subject: wait.hash.clone(),
        payload: Json::Null,
        expires: get(&wait.data, "deadline").clone(),
        role,
        holders,
    };
    if let Deed::Answer(answer) = said {
        if !Request::read(&request.value).is_some_and(|request| takes(&request, answer)) {
            return refuse("wrong_answer");
        }
        let about = object([("command", word(&name))]);
        let of = Purpose::DecisionPayload;
        let slot = tx.offer(of, request.slot.class, answer, Some(run), &about)?;
        draft.payload = word(&slot.commit);
    }
    let text = Json::Text(card.text.clone());
    let slot = tx.keep(Purpose::Card, request.slot.class, &text)?;
    let shown = card_of(&card, &slot);
    let data = object([("card", shown.clone()), ("command", word(&name))]);
    tx.append(run, "card_shown", data)?;
    Ok(Prepared {
        record: by.record(draft, &key, &shown, &at),
        card: card.text,
    })
}

fn is_ended(tx: &mut Tx<'_>, run: &str) -> Result<bool, Error> {
    Ok(tx.run(run)?.state().is_end())
}

pub(crate) fn prepare_erasure(
    tx: &mut Tx<'_>,
    by: &By<'_>,
    run: &str,
    purpose: &str,
) -> Result<Prepared, Error> {
    let settings = by.settings;
    let log = log_of(tx, run)?;
    if !log.state().is_end() {
        return refuse("run_order");
    }
    let (mut commits, mut runs, mut waiting) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let of_purpose = log.cited.iter().filter(|(_, of)| *of == purpose);
    for (commit, _) in of_purpose {
        if tx.payload(commit)?.is_none() {
            continue;
        }
        let cited_by = tx.cited_by(commit)?;
        let mut open = Vec::new();
        for other in &cited_by {
            if !is_ended(tx, other)? {
                open.push(other.clone());
            }
        }
        if open.is_empty() {
            commits.insert(commit.clone());
            runs.extend(cited_by);
        } else {
            waiting.extend(open);
        }
    }
    if commits.is_empty() {
        return refuse("nothing_to_erase");
    }
    let accepted = log.run.accepted();
    let owner = text(accepted, "owner");
    let (_, program) = tx.package(text(accepted, "package"))?;
    let (runs, waiting): (Vec<String>, Vec<String>) =
        (runs.into_iter().collect(), waiting.into_iter().collect());
    let at = tx.at().to_owned();
    let holders = holders_of(tx, accepted, owner, true)?;
    let (key, kept) = by.key(owner, &holders, &at)?;
    let card = mandate_card::erasure(
        &Erasure {
            owner: &role_label(&program, owner),
            purposes: &[(purpose.to_owned(), commits.len())],
            runs: &runs,
            waiting: &waiting,
        },
        kept,
        &settings.locale,
    );
    let Some(card) = card else {
        return refuse("no_card");
    };
    let commits = Json::List(commits.iter().map(|commit| word(commit)).collect());
    let subject = mandate_ledger::digest(&object([
        ("commits", commits.clone()),
        ("format", word("mandate/erasure/1.0")),
        ("ledger", word(by.ledger)),
    ]));
    let draft = Draft {
        kind: "erase",
        terms: Json::Null,
        package: Json::Null,
        binding: Json::Null,
        run: Json::Null,
        revision: Json::Null,
        command: Json::Null,
        subject,
        payload: Json::Null,
        expires: Json::Null,
        role: owner,
        holders,
    };
    let about = BTreeMap::from([("commits".to_owned(), commits)]);
    offer(tx, by, draft, &key, &card, about)
}

/// Compares a decision about no run with what was offered for it: DEC-45 to
/// DEC-55 for a package. The ledger does the same for an erasure.
fn offered(tx: &Tx<'_>, ledger: &str, record: &Json) -> Result<Json, Error> {
    if text(record, "ledger") != ledger {
        return refuse("foreign_ledger");
    }
    let shown = get(record, "shown");
    let Some(about) = tx.offered(text(shown, "text"))? else {
        return refuse("shown_mismatch");
    };
    for (name, reason) in [
        ("kind", "wrong_kind"),
        ("role", "wrong_role"),
        ("package", "wrong_package"),
        ("binding", "wrong_binding"),
        ("subject", "wrong_subject"),
        ("terms", "terms_mismatch"),
    ] {
        if get(record, name) != get(&about, name) {
            return refuse(reason);
        }
    }
    for name in ["run", "command", "revision", "payload"] {
        if get(record, name) != &NULL {
            return refuse("shape");
        }
    }
    let same = ["locale", "template"]
        .iter()
        .all(|name| get(shown, name) == get(&about, name));
    if !same || tx.payload(text(shown, "text"))?.is_none() {
        return refuse("shown_mismatch");
    }
    if !keys::until(get(record, "expires"), tx.at()) {
        return refuse("expired");
    }
    Ok(about)
}

pub(crate) fn approve_package(
    tx: &mut Tx<'_>,
    ledger: &str,
    envelope: &Json,
    settings: &Settings,
) -> Result<(), Error> {
    let record = get(envelope, "record");
    let binding = tx.binding(text(record, "binding"))?;
    let holders = binding.map_or_else(Vec::new, |binding| {
        keys::holders(&binding, text(record, "role"))
    });
    let at = tx.at().to_owned();
    let id = tx.keep_decision(envelope, |envelope| {
        judge(envelope, settings, &holders, &at)
    })?;
    offered(tx, ledger, record)?;
    tx.approve(&id)?;
    Ok(())
}

pub(crate) fn erase(
    tx: &mut Tx<'_>,
    ledger: &str,
    envelope: &Json,
    settings: &Settings,
) -> Result<(), Error> {
    let record = get(envelope, "record");
    let role = text(record, "role");
    let shown = text(get(record, "shown"), "text");
    let about = tx.offered(shown)?.unwrap_or(Json::Null);
    let commits = list(get(&about, "commits")).iter().filter_map(as_text);
    let commits: Vec<&str> = commits.collect();
    let mut runs = BTreeSet::new();
    for commit in &commits {
        runs.extend(tx.cited_by(commit)?);
    }
    let mut holders = Vec::new();
    for run in &runs {
        let accepted = tx.run(run)?.accepted().clone();
        holders.push(holders_of(tx, &accepted, role, true)?);
    }
    let at = tx.at().to_owned();
    let id = tx.keep_decision(envelope, |envelope| {
        if holders.is_empty() {
            return judge(envelope, settings, &[], &at);
        }
        let mut each = holders.iter();
        each.try_for_each(|holders| judge(envelope, settings, holders, &at))
    })?;
    offered(tx, ledger, record)?;
    let card = offered_card(&about, shown);
    let origin = keys::origin_of(envelope).map_err(Error::Refused)?;
    let grants: Vec<Grant<'_>> = runs
        .iter()
        .map(|run| Grant {
            run,
            decision: Some(&id),
            card: Some(&card),
            origin: as_text(&origin),
        })
        .collect();
    tx.erase(&commits, &grants)?;
    Ok(())
}

/// Stores a decision about a question with what follows from it.
pub(crate) fn answer(
    tx: &mut Tx<'_>,
    envelope: &Json,
    payload: Option<&Json>,
    settings: &Settings,
) -> Result<(), Error> {
    let record = get(envelope, "record");
    let run = text(record, "run");
    let command = text(record, "command");
    let known = tx.run(run)?;
    let accepted = known.accepted().clone();
    let limits = known.limits().clone();
    let wait = known.waits().get(command).cloned();
    let kind = text(record, "kind");
    let role = text(record, "role");
    let holders = holders_of(tx, &accepted, role, kind == "reconcile")?;
    let at = tx.at().to_owned();
    let id = tx.keep_decision(envelope, |envelope| {
        judge(envelope, settings, &holders, &at)
    })?;
    let Some(wait) = wait else {
        return refuse("wrong_command");
    };
    let slot = match as_text(get(record, "payload")) {
        None if payload.is_some() => return refuse("payload_mismatch"),
        None => Json::Null,
        Some(commit) => {
            let kept = tx.payload(commit)?;
            let same = match payload {
                Some(value) => tx.is_value(commit, value)? == Some(true),
                None => false,
            };
            let Some(kept) = kept.filter(|_| same) else {
                return refuse("payload_mismatch");
            };
            let request = tx.payload(text(get(&wait.data, "request"), "commit"))?;
            let request = request.and_then(|request| Request::read(&request.value));
            if !request.is_some_and(|request| takes(&request, &kept.value)) {
                return refuse("wrong_answer");
            }
            kept.slot.json()
        }
    };
    if kind == "answer" && slot == Json::Null {
        return refuse("payload_mismatch");
    }
    let origin = keys::origin_of(envelope).map_err(Error::Refused)?;
    let data = object([
        ("command", word(command)),
        ("decision", word(&id)),
        ("payload", slot),
        ("origin", origin),
    ]);
    tx.append(run, "decision_received", data)?;
    follow(tx, run, &wait.data, record, &id, &limits)
}

fn follow(
    tx: &mut Tx<'_>,
    run: &str,
    wait: &Json,
    record: &Json,
    id: &str,
    limits: &Json,
) -> Result<(), Error> {
    let kind = text(record, "kind");
    let (about, action) = (get(wait, "about"), get(wait, "action"));
    match kind {
        "approve" | "decline" if about != &NULL => {
            let subject = get(about, "subject");
            let subject = Slot {
                commit: text(subject, "commit").to_owned(),
                of: Purpose::Subject,
                class: Class::of(text(subject, "class")).unwrap_or(Class::Restricted),
            };
            let evidence = Evidence {
                command: text(about, "command"),
                contract: text(about, "contract"),
                criterion: text(about, "criterion"),
                by_person: true,
                passed: kind == "approve",
                subject: &subject,
                detail: None,
                decision: Some(id),
            };
            tx.prove(run, &evidence)?;
        }
        "approve" => {
            let data = object([
                ("command", action.clone()),
                ("by", word("person")),
                ("decision", word(id)),
                ("expires", get(record, "expires").clone()),
            ]);
            tx.append(run, "action_authorized", data)?;
        }
        "raise_limits" => {
            let data = object([
                ("decision", word(id)),
                ("from", limits.clone()),
                ("to", get(get(record, "terms"), "limits").clone()),
            ]);
            tx.append(run, "limits_raised", data)?;
        }
        "reconcile" => {
            let data = object([
                ("command", action.clone()),
                ("answer", get(get(record, "terms"), "answer").clone()),
                ("source", word("person")),
                ("decision", word(id)),
                ("receipt", Json::Null),
            ]);
            tx.append(run, "action_reconciled", data)?;
        }
        _ => {}
    }
    Ok(())
}

/// Notes in the journal of the run that a decision was refused.
pub(crate) fn refused(tx: &mut Tx<'_>, record: &Json, reason: &str) -> Result<(), Error> {
    let run = text(record, "run");
    let known = tx.run(run)?;
    if known.state().is_end() || int(record, "revision") > known.revision() {
        return Ok(());
    }
    let command = text(record, "command");
    let command = if known.waits().contains_key(command) {
        word(command)
    } else {
        Json::Null
    };
    let key = text(record, "key");
    let is_digest = key.strip_prefix("sha256:").is_some_and(|hex| {
        let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        hex.len() == 64 && hex.bytes().all(is_hex)
    });
    let key = if is_digest { word(key) } else { Json::Null };
    let data = object([
        ("command", command),
        ("reason", word(&crate::drive::name_or(reason, "shape"))),
        ("key", key),
    ]);
    tx.append(run, "decision_refused", data)?;
    Ok(())
}
