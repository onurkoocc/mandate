use std::collections::{BTreeMap, BTreeSet};

use mandate_lang::binding::{Binding, Model, Needs, model_steps};
use mandate_lang::ir::{DefinitionKind, Workflow};
use mandate_lang::lock::{Library, Package};
use mandate_lang::tariff::Tariff;
use mandate_ledger::{Class, Purpose, State, Tx};
use mandate_runtime::{Dec, Json};

use crate::drive::{Installed, installed};
use crate::json::{NULL, as_text, get, int, members, number, object, text, word};
use crate::keys;
use crate::{Error, Outside, Settings};

const DAY: i64 = 24 * 60 * 60 * 1000;

pub(crate) fn refuse<T>(reason: &str) -> Result<T, Error> {
    Err(Error::Refused(reason.to_owned()))
}

/// The documents of a package as the ledger keeps them: the one whose digest
/// is K, and the program.
pub(crate) fn documents(package: &Package) -> (Json, Json) {
    let mut document = match package.portable.to_json() {
        Json::Object(members) => members,
        _ => BTreeMap::new(),
    };
    document.retain(|name, _| {
        matches!(
            name.as_str(),
            "libraries" | "adapters" | "assurance" | "isolation"
        )
    });
    document.insert("format".to_owned(), word("mandate/package/1.0"));
    document.insert("program".to_owned(), word(package.program_digest.as_str()));
    (
        Json::Object(document),
        mandate_lang::to_json(&package.program),
    )
}

/// The adapters of a package that are installed here as it pins them.
pub(crate) fn adapters(
    package: &Package,
    outside: &Outside<'_>,
) -> Result<BTreeMap<String, Installed>, Error> {
    let pins = package.portable.adapters.iter();
    pins.map(|(name, pin)| {
        let one = installed(outside, name, pin.digest.as_str()).map_err(Error::Refused)?;
        Ok((name.clone(), one))
    })
    .collect()
}

/// Holds the libraries that a package pins to those of this engine, which
/// carries out their functions (LOCK-30, LOCK-31).
pub(crate) fn libraries(pins: &Json) -> Result<(), Error> {
    let own = Library::std_table();
    let same = members(pins).all(|(name, pin)| {
        name == own.name
            && text(pin, "version") == own.version
            && text(pin, "digest") == own.digest().as_str()
    });
    if same {
        Ok(())
    } else {
        refuse("library_mismatch")
    }
}

/// Reads a binding for a package.
pub(crate) fn bound(
    package: &Package,
    binding: &Json,
    adapters: &BTreeMap<String, Installed>,
) -> Result<Binding, Error> {
    let adapters: Vec<_> = adapters.values().map(|one| one.adapter.clone()).collect();
    Binding::read(binding, &Needs::of(package, &adapters))
        .map_err(|refusal| Error::Refused(refusal.reason.to_owned()))
}

/// Every model that a binding names.
fn models(binding: &Binding) -> impl Iterator<Item = &Model> {
    binding.model.iter().chain(binding.models_by_step.values())
}

pub(crate) fn workflow(package: &Package) -> Option<(&str, &Workflow)> {
    let mut all = package.program.defs.iter();
    all.find_map(|(name, one)| match &one.kind {
        DefinitionKind::Workflow(workflow) => Some((name.as_str(), workflow)),
        _ => None,
    })
}

fn limits(flow: &Workflow) -> Result<Json, Error> {
    let whole = |n: u64| Json::Number(n.to_string());
    let budget = &flow.budget;
    let seconds = budget.time_minutes.saturating_mul(60);
    let mut limits = BTreeMap::from([("seconds".to_owned(), whole(seconds))]);
    for (name, limit) in [("tokens", budget.tokens), ("asks", budget.asks)] {
        if let Some(limit) = limit {
            limits.insert(name.to_owned(), whole(limit));
        }
    }
    if let Some(spend) = &budget.spend {
        let amount = Dec::parse(&spend.amount);
        let amount = amount.map_err(|fault| Error::Refused(fault.name().to_owned()))?;
        let amount = Json::Text(amount.to_string());
        let spend = object([(spend.currency.as_str(), amount)]);
        limits.insert("spend".to_owned(), spend);
    }
    Ok(Json::Object(limits))
}

/// The tariffs that a run uses, one for each model (LOCK-63).
fn prices(flow: &Workflow, binding: &Binding, tariffs: &[Json]) -> Result<Vec<Json>, Error> {
    if binding.model.is_none() {
        return Ok(Vec::new());
    }
    let read = tariffs.iter().map(|json| Ok((json, Tariff::read(json)?)));
    let read: Vec<_> = read
        .collect::<Result<_, mandate_lang::Refusal>>()
        .map_err(|refusal| Error::Refused(refusal.reason.to_owned()))?;
    let limit = flow.budget.spend.as_ref();
    let mut used: Vec<Json> = Vec::new();
    for model in models(binding) {
        let mut fits = read.iter().filter(|(_, tariff)| {
            tariff.model == model.model
                && tariff.provider == model.provider
                && limit.is_none_or(|limit| limit.currency == tariff.currency.code())
        });
        let one = fits.next();
        if fits.next().is_some() {
            return refuse("two_tariffs");
        }
        match one {
            Some((json, _)) if !used.contains(json) => used.push((*json).clone()),
            None if limit.is_some() => return refuse("no_tariff"),
            _ => {}
        }
    }
    Ok(used)
}

/// Whether data may leave this computer for one of the models.
fn leaves(package: &Package, raw: &Json, outside: &Outside<'_>) -> bool {
    let steps = model_steps(&package.program);
    let of_steps = steps.iter().map(|step| crate::drive::model_of(raw, step));
    let mut all = std::iter::once(get(raw, "model")).chain(of_steps);
    all.any(|model| crate::drive::leaves(model, outside))
}

/// What the requests of each step have beside their texts.
fn shares(package: &Package, binding: &Binding, raw: &Json, outside: &Outside<'_>) -> Vec<Json> {
    if binding.model.is_none() {
        return Vec::new();
    }
    let steps: BTreeSet<String> = model_steps(&package.program).into_iter().collect();
    let one = |step: String| {
        let tokens = outside.model.share(crate::drive::model_of(raw, &step));
        object([("step", word(&step)), ("tokens", number(tokens.max(0)))])
    };
    steps.into_iter().map(one).collect()
}

/// What a run is started from.
pub(crate) struct Order<'o> {
    pub(crate) package: &'o Package,
    pub(crate) binding: &'o Json,
    pub(crate) tariffs: &'o [Json],
    pub(crate) mode: &'o str,
    pub(crate) input: &'o Json,
}

/// A run that is allowed, and what its first events say.
pub(crate) struct Ready {
    pub(crate) adapters: BTreeMap<String, String>,
    document: Json,
    program: Json,
    accepted: BTreeMap<String, Json>,
    input: Json,
    paths: Json,
    tariffs: Vec<Json>,
    shares: Vec<Json>,
    /// Whether a model of it is not on this computer.
    leaves: bool,
    /// The entries of the safe that it needs.
    entries: BTreeSet<String>,
}

/// Holds an order to every rule that needs no ledger.
pub(crate) fn ready(
    order: &Order<'_>,
    outside: &Outside<'_>,
    settings: &Settings,
) -> Result<Ready, Error> {
    let package = order.package;
    if !matches!(order.mode, "test" | "dry_run" | "supervised" | "live") {
        return refuse("unknown_mode");
    }
    let input = crate::eval::bind(&package.program, order.input).map_err(Error::Refused)?;
    let Some((name, flow)) = workflow(package) else {
        return refuse("workflow_count");
    };
    let (document, program) = documents(package);
    libraries(get(&document, "libraries"))?;
    let adapters = adapters(package, outside)?;
    let binding = bound(package, order.binding, &adapters)?;
    let tariffs = prices(flow, &binding, order.tariffs)?;
    let entries = binding.secrets.values().flat_map(BTreeMap::values);
    let of_models = models(&binding).filter_map(|model| model.secret.as_ref());
    let entries = entries.chain(of_models).cloned().collect();
    let mut paths = BTreeMap::new();
    for (name, one) in package.program.defs.iter() {
        let places = matches!(
            one.kind,
            DefinitionKind::Input { .. } | DefinitionKind::Output { .. }
        );
        if places {
            let Some(path) = outside.places.path(name) else {
                return refuse("missing_path");
            };
            paths.insert(name.clone(), Json::Text(path));
        }
    }
    let least = package.portable.assurance;
    let assurance = settings.assurance.map_or(least, |own| own.strictest(least));
    let days = settings.retention_days.map_or(Json::Null, number);
    let accepted = [
        ("features", Json::List(Vec::new())),
        ("package", word(package.package_digest.as_str())),
        ("binding", word(&mandate_ledger::digest(order.binding))),
        ("workflow", word(name)),
        ("owner", word(&flow.owner.name)),
        ("mode", word(order.mode)),
        ("trigger", word("manual")),
        ("assurance", assurance.to_json()),
        ("limits", limits(flow)?),
        ("retention_days", days),
    ];
    Ok(Ready {
        adapters: adapters
            .into_iter()
            .map(|(name, one)| (name, one.digest))
            .collect(),
        document,
        program,
        accepted: accepted
            .map(|(name, value)| (name.to_owned(), value))
            .into(),
        input,
        paths: object([("paths", Json::Object(paths))]),
        tariffs,
        shares: shares(package, &binding, order.binding, outside),
        leaves: leaves(package, order.binding, outside),
        entries,
    })
}

/// Whether the safe has every entry that a run needs. It is asked only after
/// [`allowed`].
pub(crate) fn opens(ready: &Ready, outside: &Outside<'_>) -> Result<(), Error> {
    let mut entries = ready.entries.iter();
    if entries.any(|entry| outside.places.secret(entry).is_none()) {
        return refuse("missing_secret");
    }
    Ok(())
}

/// A decision, its card, its origin and the mode that it was signed for.
type Approved = (String, Json, Json, String);

/// Whether a run in this mode writes.
fn writes(mode: &str) -> bool {
    matches!(mode, "supervised" | "live")
}

/// The approval that a new run stands on: the newest that covers it, whose
/// key still counts and whose card is there (JNL-54). For the data that a run
/// which writes nothing gives to a model an approval of `any` mode is enough,
/// also one that lets no run write any more.
fn approval(
    tx: &mut Tx<'_>,
    accepted: &BTreeMap<String, Json>,
    settings: &Settings,
    any: bool,
) -> Result<Approved, Error> {
    let member = |name: &str| accepted.get(name).and_then(as_text).unwrap_or_default();
    let (package, binding, mode) = (member("package"), member("binding"), member("mode"));
    for id in tx.approvals(package)? {
        if !any && settings.uncounted.contains(&id) {
            continue;
        }
        let envelope = tx.envelope(&id)?;
        let record = get(&envelope, "record");
        let approved = text(get(record, "terms"), "mode").to_owned();
        let covers = approved == mode || approved == "live";
        let covers = covers || any;
        let shown = text(get(record, "shown"), "text");
        let card = tx
            .offered(shown)?
            .map(|about| crate::decide::offered_card(&about, shown));
        let (Some(card), Some(kept)) = (card, tx.binding(binding)?) else {
            continue;
        };
        let origin = keys::origin_of(&envelope).unwrap_or(Json::Null);
        let holders = keys::holders(&kept, member("owner"));
        let at = tx.at().to_owned();
        let counts = covers
            && text(record, "binding") == binding
            && text(record, "role") == member("owner")
            && keys::until(get(record, "expires"), &at)
            && tx.payload(shown)?.is_some()
            && judge(&envelope, settings, &holders, &at).is_ok();
        if counts {
            return Ok((id, card, origin, approved));
        }
    }
    refuse("package_not_approved")
}

/// Writes the approval that a run stands on, or on which its data leaves. It
/// was judged in this transaction.
pub(crate) fn name_approval(
    tx: &mut Tx<'_>,
    run: &str,
    kind: &str,
    (id, card, origin, mode): Approved,
) -> Result<(), mandate_ledger::Error> {
    tx.use_decision(&id, |_| Ok(()))?;
    let data = object([
        ("decision", word(&id)),
        ("mode", word(&mode)),
        ("card", card),
        ("origin", origin),
    ]);
    tx.append(run, kind, data)?;
    Ok(())
}

/// The approval on which data of a run may leave now: the one that a start
/// would find.
pub(crate) fn leave(
    tx: &mut Tx<'_>,
    accepted: &Json,
    settings: &Settings,
) -> Result<Option<Approved>, Error> {
    let Json::Object(accepted) = accepted else {
        return Ok(None);
    };
    let mode = accepted.get("mode").and_then(as_text).unwrap_or_default();
    match approval(tx, accepted, settings, !writes(mode)) {
        Ok(found) => Ok(Some(found)),
        Err(Error::Refused(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Refuses to take up a run that writes when the approval that it stands on lets
/// no run write any more and no other one covers it. A run that is being
/// cancelled, or that has a question whose time is over, closed or not yet, sends
/// nothing new and may end.
pub(crate) fn goes_on(
    tx: &mut Tx<'_>,
    run: &str,
    settings: &Settings,
    model: &dyn crate::Model,
) -> Result<(), Error> {
    let at = tx.at().to_owned();
    let known = tx.run(run)?;
    let accepted = known.accepted().clone();
    let is_waiting = known.state() == State::Waiting;
    let mut open = known.waits().values().filter(|wait| wait.open);
    let is_late = is_waiting && open.any(|wait| !keys::until(get(&wait.data, "deadline"), &at));
    if known.is_stopping() || is_late {
        return Ok(());
    }
    let log = crate::decide::log_of(tx, run)?;
    if !log.expired.is_empty() {
        return Ok(());
    }
    if let Some(binding) = tx.binding(text(&accepted, "binding"))? {
        model.takes_up(&binding).map_err(Error::Refused)?;
    }
    if !writes(text(&accepted, "mode")) {
        return Ok(());
    }
    let counts = log.leave.is_none_or(|id| !settings.uncounted.contains(&id));
    if counts || leave(tx, &accepted, settings)?.is_some() {
        return Ok(());
    }
    refuse("sign_again")
}

/// The steps of `decision.md` for one envelope on this computer.
pub(crate) fn judge(
    envelope: &Json,
    settings: &Settings,
    holders: &[String],
    at: &str,
) -> Result<(), String> {
    keys::check(
        envelope,
        &settings.keys,
        Some(holders),
        settings.origin.as_deref(),
        at,
    )
}

/// The approval that a start rests on. `test` and `dry_run` need one only for
/// a model that is not on this computer. Until it is found no adapter starts
/// and no secret leaves its place.
pub(crate) fn allowed(
    tx: &mut Tx<'_>,
    ready: &Ready,
    settings: &Settings,
) -> Result<Option<Approved>, Error> {
    if tx.is_halted()? {
        return refuse("halted");
    }
    let accepted = &ready.accepted;
    let mode = accepted_mode(ready);
    let is_live = mode == "live";
    let leave = if ready.leaves {
        match approval(tx, accepted, settings, true) {
            Err(Error::Refused(_)) => return refuse("egress_not_approved"),
            found => Some(found?),
        }
    } else {
        None
    };
    let approval = if writes(mode) {
        Some(approval(tx, accepted, settings, false)?)
    } else {
        leave
    };
    if is_live {
        let wanted = accepted.get("assurance").unwrap_or(&NULL);
        let wanted = int(wanted, "supervised_runs");
        let package = accepted.get("package").and_then(as_text);
        if wanted > 0 && supervised(tx, package.unwrap_or_default(), wanted)? < wanted {
            return refuse("supervised_runs_missing");
        }
    }
    Ok(approval)
}

fn accepted_mode(ready: &Ready) -> &str {
    let mode = ready.accepted.get("mode");
    mode.and_then(as_text).unwrap_or_default()
}

/// Writes the first events of a run in one transaction, or nothing.
pub(crate) fn accept(
    tx: &mut Tx<'_>,
    ready: &Ready,
    binding: &Json,
    settings: &Settings,
) -> Result<String, Error> {
    let approval = allowed(tx, ready, settings)?;
    let mut accepted = ready.accepted.clone();
    let _ = tx.keep_binding(binding)?;
    let input = tx.keep(Purpose::Input, Class::Confidential, &ready.input)?;
    let manifest = tx.keep(Purpose::Manifest, Class::Confidential, &ready.paths)?;
    accepted.insert("input".to_owned(), input.json());
    accepted.insert("manifest".to_owned(), manifest.json());
    let run = tx.accept(&ready.document, &ready.program, Json::Object(accepted))?;
    let mode = accepted_mode(ready);
    let kind = if writes(mode) {
        "package_approved"
    } else {
        "egress_approved"
    };
    if let Some(approval) = approval {
        name_approval(tx, &run, kind, approval)?;
    }
    for tariff in &ready.tariffs {
        let tariff = tx.keep(Purpose::Tariff, Class::Internal, tariff)?;
        let data = object([("tariff", tariff.json())]);
        tx.append(&run, "tariff_recorded", data)?;
    }
    if !ready.shares.is_empty() {
        let data = object([("steps", Json::List(ready.shares.clone()))]);
        tx.append(&run, crate::log::SHARES, data)?;
    }
    Ok(run)
}

/// How many supervised runs of a package have succeeded, as far as it
/// matters (LOCK-15).
fn supervised(tx: &mut Tx<'_>, package: &str, wanted: i64) -> Result<i64, Error> {
    let mut found = 0_i64;
    for info in tx.runs(Some(State::Succeeded))? {
        let accepted = tx.run(&info.run)?.accepted();
        if text(accepted, "package") == package && text(accepted, "mode") == "supervised" {
            found = found.saturating_add(1);
        }
        if found >= wanted {
            break;
        }
    }
    Ok(found)
}

/// Whether the time is over for which the payloads of an ended run are kept.
pub(crate) fn is_due(accepted: &Json, ended: i64, now: i64) -> bool {
    let days = int(accepted, "retention_days");
    days > 0
        && days
            .checked_mul(DAY)
            .and_then(|time| ended.checked_add(time))
            .is_some_and(|due| now >= due)
}
