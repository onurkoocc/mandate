use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mandate_engine::{Engine, Error, Outside, Report};
use mandate_host::files::OutputFolder;
use mandate_lang::ir::Feature;
use mandate_lang::lock::Package;
use mandate_ledger::{BUSY_WAIT, Export, Ledger, Payload, Tx};
use mandate_runtime::{Dec, Json, Origin, Value};

use crate::home::{Bound, Home, System, Worker};
use crate::json::{NULL, as_text, get, int, list, members, number, object, text, word};
use crate::keys::Opened;
use crate::local::{Local, RECORDED};
use crate::program::{places, roles, workflow};
use crate::say::{Fail, sentence};
use crate::target::is_live;

/// One process over the ledger of this account.
pub(crate) struct Session {
    pub(crate) home: Home,
    pub(crate) local: Local,
    pub(crate) system: System,
    pub(crate) opened: Opened,
    worker: Worker,
}

/// Where the files of a run are, by the names of the program.
pub(crate) type Paths = BTreeMap<String, PathBuf>;

/// What a person can know of a run without its data.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    pub(crate) run: String,
    pub(crate) state: String,
    pub(crate) mode: String,
    pub(crate) workflow: String,
    pub(crate) package: String,
    /// The fault of a run that failed, or why one needs a person.
    pub(crate) reason: String,
    /// What was said about it. It may hold data of the run.
    pub(crate) detail: Option<String>,
    pub(crate) waits: Vec<Waits>,
    pub(crate) files: Vec<(String, String)>,
    /// What a `test` or `dry_run` would have written.
    pub(crate) planned: Vec<Planned>,
    /// What came of each read: how much was read, what was not and why, and
    /// what the reader noted. It may hold data of the run.
    pub(crate) notes: Vec<String>,
    /// Whether its answers come from a file.
    pub(crate) is_recorded: bool,
    /// Whether somebody asked it to stop, and it has not ended yet.
    pub(crate) is_stopping: bool,
}

/// A file that was not written, because the mode writes none.
#[derive(Clone, Debug)]
pub(crate) struct Planned {
    pub(crate) output: String,
    pub(crate) file: String,
    pub(crate) sheets: Vec<Sheet>,
}

/// Rows as a person reads them.
#[derive(Clone, Debug)]
pub(crate) struct Sheet {
    pub(crate) name: String,
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Vec<String>>,
}

/// An open question.
#[derive(Clone, Debug)]
pub(crate) struct Waits {
    pub(crate) command: String,
    pub(crate) kind: String,
    pub(crate) role: String,
    pub(crate) label: String,
    pub(crate) deadline: Option<String>,
    /// Whether the deadline has passed.
    pub(crate) is_over: bool,
}

impl Waits {
    /// Refuses an answer that would come too late.
    pub(crate) fn in_time(&self) -> Result<(), Fail> {
        match &self.deadline {
            Some(deadline) if self.is_over => Err(Fail::about(
                "expired",
                &format!("it could be answered until {deadline}"),
            )),
            _ => Ok(()),
        }
    }
}

pub(crate) fn planned(params: &Json) -> Planned {
    let cell = |cell: &Json| match cell {
        Json::Null => String::new(),
        Json::Bool(true) => "yes".to_owned(),
        Json::Bool(false) => "no".to_owned(),
        Json::Text(text) => text.clone(),
        other => other.to_canonical(),
    };
    let sheet = |sheet: &Json| Sheet {
        name: text(sheet, "name").to_owned(),
        columns: list(sheet, "columns")
            .iter()
            .map(|column| text(column, "name").to_owned())
            .collect(),
        rows: list(sheet, "rows")
            .iter()
            .map(|row| match row {
                Json::List(cells) => cells.iter().map(cell).collect(),
                _ => Vec::new(),
            })
            .collect(),
    };
    let sheets = match get(params, "sheets") {
        Json::List(sheets) => sheets.iter().map(sheet).collect(),
        _ => vec![sheet(params)],
    };
    Planned {
        output: text(params, "output").to_owned(),
        file: text(params, "name").to_owned(),
        sheets,
    }
}

/// How many unreadable rows are named.
const MOST_TOLD: usize = 5;

fn place(value: Option<&Value>) -> String {
    let Some(Value::Source(sources)) = value else {
        return String::new();
    };
    let one = |origin: &Origin| match origin.row() {
        Some(row) => format!("{} row {row}", origin.name()),
        None => origin.name().to_owned(),
    };
    let all: Vec<String> = sources.origins().iter().map(one).collect();
    all.join(", ")
}

/// Why an answer of a model was not used, for the row that it was given for.
fn unusable(fault: &str) -> String {
    let why = match fault {
        "empty_answer" => "The model left a value empty that the program needs.",
        "missing_field" => "The model left out a field that the program asks for.",
        "not_json" => "The model gave an answer that is no valid JSON.",
        "refinement_failed" => {
            "The model gave a value that does not hold a condition of the program."
        }
        "unstorable_result" => "The model gave a text with characters that cannot be stored.",
        "wrong_answer" => "The model gave an answer of another form than the program asks for.",
        other => return sentence(other),
    };
    format!("{why} Its row was put aside for a person.")
}

/// What a person should know of all reads. A folder of invoices is read once
/// for each currency; an invoice that one of these reads took is not unread.
fn reads_told(reads: &[(Json, Json)]) -> Vec<String> {
    let places = |result: &Json, name: &str| -> Vec<Json> {
        let rows = list(result, name).iter();
        rows.map(|row| get(row, "source").clone()).collect()
    };
    let mut out = Vec::new();
    for (request, result) in reads {
        let input = text(request, "input");
        let by_currency = |request: &Json| as_text(get(request, "currency")).is_some();
        if !by_currency(request) {
            out.extend(read_told(input, result));
            continue;
        }
        let others = reads.iter().filter(|(other, _)| {
            by_currency(other) && text(other, "input") == input && other != request
        });
        let taken: BTreeSet<String> = others
            .flat_map(|(_, result)| places(result, "rows"))
            .map(|place| place.to_canonical())
            .collect();
        let mut result = result.clone();
        if let Json::Object(all) = &mut result
            && let Some(Json::List(rejected)) = all.get_mut("rejected")
        {
            let before = rejected.len();
            rejected.retain(|row| !taken.contains(&get(row, "source").to_canonical()));
            let is_of_others = before > 0 && rejected.is_empty();
            if is_of_others && list(&result, "rows").is_empty() {
                continue;
            }
        }
        out.extend(read_told(input, &result));
    }
    out
}

/// What a person should know of the read of an input, from its stored result.
fn read_told(input: &str, result: &Json) -> Vec<String> {
    let count = |name: &str| list(result, name).len();
    if count("rows") == 0 && count("rejected") == 0 {
        return vec![format!("{input}: nothing is there to read")];
    }
    let mut read = format!(
        "{input}: {} rows read, {} unreadable",
        count("rows"),
        count("rejected")
    );
    for one in list(result, "rejected").iter().take(MOST_TOLD) {
        let row = match Value::from_json(one) {
            Ok(Value::Row(row)) => row.fields,
            Ok(Value::Record(fields)) => fields,
            _ => continue,
        };
        let reason = match row.get("reason") {
            Some(Value::Text(reason)) => reason.as_str(),
            _ => "",
        };
        let _ = write!(read, "; {}: {reason}", place(row.get("source")));
    }
    if count("rejected") > MOST_TOLD {
        read.push_str("; and more");
    }
    let mut out = vec![read];
    for note in list(result, "notes") {
        let places = list(note, "places").iter().filter_map(as_text);
        let places: Vec<&str> = places.filter(|place| !place.is_empty()).collect();
        let name = mandate_card::noted(text(note, "note"));
        out.push(if places.is_empty() {
            format!("{input}: {name}")
        } else {
            let more = int(note, "count").is_some_and(|n| n > places.len() as i64);
            let more = if more { ", and more" } else { "" };
            format!("{input}: {name}: {}{more}", places.join(", "))
        });
    }
    out
}

/// A payload, or `None` when it is erased or its key is lost.
fn readable(tx: &Tx<'_>, commit: &str) -> Result<Option<Payload>, mandate_ledger::Error> {
    match tx.payload(commit) {
        Err(mandate_ledger::Error::KeyLost) => Ok(None),
        found => found,
    }
}

fn seen(tx: &mut Tx<'_>, run: &str) -> Result<Seen, mandate_ledger::Error> {
    let events = tx.events(run, 0)?;
    let known = tx.run(run)?;
    let accepted = known.accepted().clone();
    let mut out = Seen {
        run: run.to_owned(),
        state: known.state().name().to_owned(),
        mode: text(&accepted, "mode").to_owned(),
        workflow: text(&accepted, "workflow").to_owned(),
        package: text(&accepted, "package").to_owned(),
        is_stopping: known.is_stopping() && !known.state().is_end(),
        ..Seen::default()
    };
    let open: BTreeSet<String> = known
        .waits()
        .iter()
        .filter(|(_, wait)| wait.open)
        .map(|(name, _)| name.clone())
        .collect();
    let receipts: Vec<String> = known
        .actions()
        .values()
        .filter_map(|action| action.receipt.clone())
        .collect();
    let would: Vec<String> = known
        .actions()
        .values()
        .filter(|action| action.outcome == "would_apply")
        .map(|action| text(get(&action.data, "params"), "commit").to_owned())
        .collect();
    let (_, program) = tx.package(&out.package)?;
    let at = tx.at().to_owned();
    let mut detail = None;
    let mut reads = BTreeMap::new();
    let mut done = Vec::new();
    let mut said = BTreeMap::new();
    let mut asked = BTreeSet::new();
    let mut aside: BTreeMap<String, usize> = BTreeMap::new();
    let binding = tx.binding(text(&accepted, "binding"))?;
    out.is_recorded = binding.is_some_and(|binding| !is_live(&binding));
    for (event, _) in &events {
        let data = get(event, "data");
        match text(event, "type") {
            "wait_opened" if open.contains(text(data, "command")) => {
                let role = text(data, "role");
                let label = text(get(get(&program, "defs"), role), "label");
                out.waits
                    .retain(|wait| wait.command != text(data, "command"));
                out.waits.push(Waits {
                    command: text(data, "command").to_owned(),
                    kind: text(data, "kind").to_owned(),
                    role: role.to_owned(),
                    label: if label.is_empty() { role } else { label }.to_owned(),
                    deadline: as_text(get(data, "deadline")).map(str::to_owned),
                    is_over: as_text(get(data, "deadline")).is_some_and(|end| *at > *end),
                });
            }
            "command_dispatched" if text(data, "kind") == "adapter" => {
                let request = text(get(data, "request"), "commit").to_owned();
                reads.insert(text(data, "command").to_owned(), request);
            }
            "command_dispatched" if text(data, "kind") == "infer" => {
                asked.insert(text(data, "command").to_owned());
            }
            "command_completed" if asked.contains(text(data, "command")) => {
                if let Some(fault) = as_text(get(data, "fault")) {
                    let count = aside.entry(fault.to_owned()).or_default();
                    *count = count.saturating_add(1);
                }
            }
            "command_completed" if reads.contains_key(text(data, "command")) => {
                if text(data, "outcome") == "succeeded" {
                    let request = reads.get(text(data, "command")).cloned();
                    let result = text(get(data, "result"), "commit").to_owned();
                    done.push((request.unwrap_or_default(), result));
                }
                said.insert(
                    text(data, "command").to_owned(),
                    get(data, "result").clone(),
                );
            }
            "action_rejected" => {
                said.insert(
                    text(data, "command").to_owned(),
                    get(data, "detail").clone(),
                );
            }
            "run_failed" => {
                text(data, "fault").clone_into(&mut out.reason);
                let own = get(data, "detail");
                let of_command = said.get(text(data, "command"));
                let own = of_command.filter(|_| own == &NULL).unwrap_or(own);
                detail = Some(own.clone());
            }
            "run_attention_required" => {
                text(data, "reason").clone_into(&mut out.reason);
                detail = Some(get(data, "detail").clone());
            }
            "run_running" | "run_succeeded" | "run_cancelled" => {
                out.reason.clear();
                detail = None;
            }
            _ => {}
        }
    }
    if let Some(slot) = detail
        .as_ref()
        .and_then(|slot| as_text(get(slot, "commit")))
    {
        out.detail = readable(tx, slot)?.map(|payload| match payload.value {
            Json::Text(text) => text,
            json => json.to_canonical(),
        });
    }
    let mut reads = Vec::new();
    for (request, result) in done {
        if let (Some(request), Some(result)) = (readable(tx, &request)?, readable(tx, &result)?) {
            reads.push((request.value, result.value));
        }
    }
    for note in reads_told(&reads) {
        if !out.notes.contains(&note) {
            out.notes.push(note);
        }
    }
    for (fault, count) in aside {
        let rows = if count == 1 { "row" } else { "rows" };
        out.notes.push(format!(
            "{count} {rows} without an answer that can be used [{fault}]. {}",
            unusable(&fault)
        ));
    }
    for params in would {
        if let Some(params) = readable(tx, &params)? {
            out.planned.push(planned(&params.value));
        }
    }
    for receipt in receipts {
        if let Some(payload) = readable(tx, &receipt)? {
            let receipt = get(&payload.value, "$receipt");
            let receipt = if receipt == &NULL {
                &payload.value
            } else {
                receipt
            };
            let named = (text(receipt, "output"), text(receipt, "file"));
            out.files.push((named.0.to_owned(), named.1.to_owned()));
        }
    }
    Ok(out)
}

/// What only another binding mends, which a run never takes.
const NEEDS_NEW_RUN: [&str; 6] = [
    "endpoint",
    "model_changed",
    "model_not_local",
    "model_not_qualified",
    "model_redirected",
    "request_too_large",
];

impl Seen {
    /// Why the run failed or needs a person.
    pub(crate) fn sentence(&self) -> String {
        match self.reason.as_str() {
            "model_unavailable" if self.is_recorded => "The file of recorded answers has none for one of the rows. Add it to the file, bind the file again and start a new run.".to_owned(),
            "model_unavailable" => "The model gave no answer that can be used, also when it was asked again. Go on later.".to_owned(),
            reason => sentence(reason),
        }
    }

    /// How to end a run that was asked to stop and still stands. A write without
    /// an answer has to be decided first.
    pub(crate) fn to_end(&self) -> Option<String> {
        let is_open = self.waits.iter().any(|wait| wait.kind == "reconcile");
        (self.is_stopping && !is_open).then(|| {
            format!(
                "The run was asked to stop. If it does not end by itself, run: cancel {}",
                self.run
            )
        })
    }

    /// What a person has to do now, if anything.
    pub(crate) fn needs(&self) -> Option<String> {
        if let Some(end) = self.to_end() {
            return Some(end);
        }
        if self.waits.iter().any(|wait| wait.is_over) {
            return Some(
                "The time to answer is over. Run: tick. It closes the question and the run fails as answer_expired; then start the run again."
                    .to_owned(),
            );
        }
        if !self.waits.is_empty() {
            let who: BTreeSet<&str> = self.waits.iter().map(|wait| wait.label.as_str()).collect();
            let who: Vec<&str> = who.into_iter().collect();
            return Some(format!(
                "{} has to decide. In a terminal: decide {}",
                who.join(" and "),
                self.run
            ));
        }
        match self.state.as_str() {
            "attention_required" => {
                let is_over = NEEDS_NEW_RUN.contains(&self.reason.as_str())
                    || (self.is_recorded && self.reason == "model_unavailable");
                let next = if is_over {
                    "This run stays with its old binding, so end it with: cancel"
                } else {
                    "When it is seen to, run: resume"
                };
                Some(format!("{} {next} {}", self.sentence(), self.run))
            }
            "accepted" | "running" | "waiting" => Some(format!(
                "If no process works on it any more, run: resume {}",
                self.run
            )),
            _ => None,
        }
    }

    /// The run without any of its data.
    pub(crate) fn json(&self) -> Json {
        let none = |text: &str| {
            if text.is_empty() {
                Json::Null
            } else {
                word(text)
            }
        };
        object([
            ("run", word(&self.run)),
            ("state", word(&self.state)),
            ("mode", word(&self.mode)),
            ("workflow", word(&self.workflow)),
            ("package", word(&self.package)),
            ("reason", none(&self.reason)),
            ("questions", number(self.waits.len())),
            ("next", self.needs().map_or(Json::Null, word)),
        ])
    }
}

/// How a run is started.
pub(crate) struct Order<'o> {
    pub(crate) package: &'o Package,
    pub(crate) mode: &'o str,
    pub(crate) input: &'o Json,
    pub(crate) paths: Paths,
    /// Recorded answers, for the mode `test`.
    pub(crate) answers: Option<Json>,
}

/// A model whose answers were recorded, and its prices, which are zero.
pub(crate) fn recorded(package: &Package, digest: &str) -> (Json, Json) {
    let model = object([
        ("provider", word(RECORDED)),
        ("endpoint", word("http://localhost")),
        ("model", word("recorded-answers")),
        ("revision", word(digest)),
        ("effort", Json::Null),
        ("max_output_tokens", number(1)),
        ("secret", Json::Null),
        ("destination", Json::Null),
    ]);
    let spend = workflow(&package.program).and_then(|(_, flow)| flow.budget.spend.as_ref());
    let currency = spend.map_or("USD", |spend| spend.currency.as_str());
    let zero = || word("0");
    let band = object([
        ("from", number(0)),
        ("to", number(1440)),
        ("input", zero()),
        ("output", zero()),
        ("cache_read", zero()),
        ("cache_write", zero()),
    ]);
    let tariff = object([
        ("format", word("mandate/tariff/1.0")),
        ("provider", word(RECORDED)),
        ("model", word("recorded-answers")),
        ("currency", word(currency)),
        (
            "source",
            object([("kind", word("table")), ("ref", word("recorded answers"))]),
        ),
        ("as_of", word("2026-01-01T00:00:00.000Z")),
        ("bands", Json::List(vec![band])),
    ]);
    (model, tariff)
}

pub(crate) fn needs_model(package: &Package) -> bool {
    package.program.features.contains(&Feature::Infer)
}

/// Reads a file with recorded answers.
pub(crate) fn read_answers(path: &Path) -> Result<Json, Fail> {
    let bytes = std::fs::read(path).map_err(|e| Fail::storage(path.display(), &e))?;
    let json = Json::read(&bytes).unwrap_or(Json::Null);
    let one = |one: &Json| {
        let known = ["answer", "give", "prompt"];
        as_text(get(one, "give")).is_some()
            && get(one, "answer") != &Json::Null
            && members(one).all(|(name, _)| known.contains(&name))
    };
    let is_right = text(&json, "format") == "mandate/recorded/1.0"
        && members(&json).all(|(name, _)| name == "format" || name == "answers")
        && matches!(get(&json, "answers"), Json::List(all) if all.iter().all(one));
    if !is_right {
        return Err(Fail::new(
            "recorded_answers",
            format!(
                "{} is no file of recorded answers. docs/cli-1.0.md shows one.",
                path.display()
            ),
        ));
    }
    Ok(json)
}

impl Session {
    pub(crate) fn open() -> Result<Session, Fail> {
        let session = Session::to_look()?;
        match session.opened {
            Opened::Shut(fault) => Err(fault.into()),
            _ => Ok(session),
        }
    }

    /// Opens the ledger also when the key store does not give its key. The runs
    /// can then be looked at without their content.
    pub(crate) fn to_look() -> Result<Session, Fail> {
        let home = Home::open()?;
        let (system, opened) = home.system()?;
        let worker = home.worker()?;
        let local = Local::new(&home)?;
        Ok(Session {
            home,
            local,
            system,
            opened,
            worker,
        })
    }

    fn ledger(&self) -> Result<Ledger<'_>, Fail> {
        let path = self.home.place("ledger.db");
        let access = self.opened.access();
        Ok(Ledger::open_as(&path, &self.system, access, BUSY_WAIT)?)
    }

    /// The ledger without its key, after a look at all that can be read. An
    /// engine does not work on it.
    fn without_key(&self) -> Result<Ledger<'_>, Fail> {
        let mut ledger = self.ledger()?;
        match ledger.check() {
            Ok(()) | Err(mandate_ledger::Error::KeyLost) => Ok(ledger),
            Err(error) => Err(error.into()),
        }
    }

    /// Reads the ledger, also without its key.
    fn look<T>(
        &self,
        look: impl FnOnce(&mut Tx<'_>) -> Result<T, mandate_ledger::Error>,
    ) -> Result<T, Fail> {
        if !self.opened.is_open() {
            return Ok(self.without_key()?.read(look)?);
        }
        self.engine(&[], |engine| engine.look(look))
    }

    /// The signed export of a run, the keys to trust, and whether the content
    /// is withheld because its key is lost.
    pub(crate) fn export(&self, run: &str) -> Result<(Vec<u8>, Json, bool), Fail> {
        if matches!(self.opened, Opened::Lost) {
            let mut ledger = self.without_key()?;
            let withhold = Export {
                withhold: Some(&|_, _| true),
                ..Export::default()
            };
            let bytes = ledger.export(run, &withhold)?;
            return Ok((bytes, self.trust(&ledger)?, true));
        }
        let all = self.test_roles(run)?;
        self.engine(&all, |engine| {
            Ok((engine.export(run)?, engine.trust(), false))
        })
    }

    /// The trust document that an engine gives, where there can be none.
    fn trust(&self, ledger: &Ledger<'_>) -> Result<Json, Fail> {
        let mut members = self.home.settings(&self.worker.name)?.keys;
        members.retain(|key| !list(key, "roles").is_empty());
        let key = object([
            ("key", word(ledger.key())),
            ("public_key", word(ledger.public_key())),
        ]);
        Ok(object([
            ("format", word("mandate/trust/1.0")),
            ("ledger", word(ledger.id())),
            ("ledger_keys", Json::List(vec![key])),
            ("member_keys", Json::List(members)),
        ]))
    }

    /// Works with an engine over the ledger. In a run of the mode `test`
    /// every member here holds every role of the program, `all`.
    pub(crate) fn engine<T>(
        &self,
        all: &[String],
        work: impl FnOnce(&mut Engine<'_>) -> Result<T, Error>,
    ) -> Result<T, Fail> {
        if let Opened::Shut(fault) = self.opened {
            return Err(fault.into());
        }
        let mut settings = self.home.settings(&self.worker.name)?;
        self.local.judges_with(&settings.keys);
        if !all.is_empty() {
            for key in &mut settings.keys {
                if let Json::Object(key) = key {
                    key.insert(
                        "roles".to_owned(),
                        Json::List(all.iter().map(word).collect()),
                    );
                }
            }
        }
        let ledger = self.ledger()?;
        let outside = Outside {
            host: &self.system,
            adapters: &self.local,
            model: &self.local,
            places: &self.local,
        };
        let mut engine = Engine::open(ledger, outside, settings)?;
        work(&mut engine).map_err(|error| self.local.explained(Fail::from(error)))
    }

    /// The roles that count for everybody in this run: all of its program
    /// when it is a test that asks no live model, and none otherwise. What goes
    /// to a live model stands on an approval, for which only real roles count.
    pub(crate) fn test_roles(&self, run: &str) -> Result<Vec<String>, Fail> {
        self.engine(&[], |engine| {
            engine.look(|tx| {
                let accepted = tx.run(run)?.accepted().clone();
                if text(&accepted, "mode") != "test" {
                    return Ok(Vec::new());
                }
                let binding = tx.binding(text(&accepted, "binding"))?;
                if binding.is_none_or(|binding| is_live(&binding)) {
                    return Ok(Vec::new());
                }
                let (_, program) = tx.package(text(&accepted, "package"))?;
                let roles = members(get(&program, "defs"));
                let roles = roles.filter(|(_, one)| text(one, "kind") == "role");
                Ok(roles.map(|(name, _)| name.to_owned()).collect())
            })
        })
    }

    /// Refuses what a halt would turn into the end of a run.
    pub(crate) fn goes_on(&self) -> Result<(), Fail> {
        if self.look(|tx| tx.is_halted())? {
            return Err(Fail::named("halted"));
        }
        Ok(())
    }

    pub(crate) fn seen(&self, run: &str) -> Result<Seen, Fail> {
        self.look(|tx| seen(tx, run))
    }

    /// All runs, the oldest first, and whether everything is halted.
    pub(crate) fn all(&self) -> Result<(Vec<Seen>, bool), Fail> {
        self.look(|tx| {
            let runs = tx.runs(None)?;
            let runs = runs.iter().map(|info| seen(tx, &info.run));
            let runs = runs.collect::<Result<_, _>>()?;
            Ok((runs, tx.is_halted()?))
        })
    }

    /// The binding of a run in the mode `test` without one: made-up holders
    /// where there is no member, and recorded answers as the model.
    fn test_binding(&self, package: &Package, answers: Option<&Json>) -> Result<Bound, Fail> {
        let members = self.home.members()?;
        let mut keys: Vec<&str> = members.iter().map(|one| text(one, "key")).collect();
        keys.sort_unstable();
        let nobody = mandate_lang::canonical::raw_digest(b"nobody");
        if keys.is_empty() {
            keys.push(nobody.as_str());
        }
        let holders = Json::List(keys.into_iter().map(word).collect());
        let roles = roles(&package.program).into_keys();
        let (model, tariff) = self.model(package, answers)?;
        Ok(Bound {
            binding: object([
                ("format", word("mandate/binding/1.0")),
                ("package", word(package.package_digest.as_str())),
                ("model", model),
                (
                    "roles",
                    Json::Object(roles.map(|role| (role, holders.clone())).collect()),
                ),
                ("secrets", Json::Object(BTreeMap::new())),
            ]),
            tariff,
            paths: BTreeMap::new(),
        })
    }

    /// The model of a binding and its prices.
    pub(crate) fn model(
        &self,
        package: &Package,
        answers: Option<&Json>,
    ) -> Result<(Json, Option<Json>), Fail> {
        if !needs_model(package) {
            return Ok((Json::Null, None));
        }
        let Some(answers) = answers else {
            return Err(Fail::new(
                "no_model",
                "The program asks a model and none is bound. In a terminal, bind one with --model PROVIDER/MODEL. For a trial, name a file of recorded answers with --answers.",
            ));
        };
        let digest = self.home.keep_answers(answers)?;
        let (model, tariff) = recorded(package, &digest);
        Ok((model, Some(tariff)))
    }

    /// Finds the files of a run and copies its inputs.
    fn paths(&self, order: &Order<'_>, bound: &Bound) -> Result<BTreeMap<String, String>, Fail> {
        let spots = places(&order.package.program);
        if let Some(name) = order
            .paths
            .keys()
            .find(|name| !spots.iter().any(|spot| spot.name == **name))
        {
            return Err(Fail::usage(format!(
                "The program has no input or output named {name}."
            )));
        }
        let writes = matches!(order.mode, "supervised" | "live");
        let mut out = BTreeMap::new();
        for spot in spots {
            let given = order.paths.get(&spot.name).cloned();
            let bound = || bound.paths.get(&spot.name).map(PathBuf::from);
            let path = given.or_else(bound);
            let path = match (path, spot.input) {
                (Some(path), Some(folder)) => {
                    let path = absolute(&path)?;
                    self.local.freeze(&self.worker.name, &path, folder)?
                }
                (Some(path), None) => {
                    let path = absolute(&path)?;
                    if writes {
                        OutputFolder::open(&path)?;
                    }
                    path.to_string_lossy().into_owned()
                }
                (None, None) if !writes => "nothing is written".to_owned(),
                (None, input) => {
                    let option = if input.is_some() { "--in" } else { "--out" };
                    return Err(Fail::new(
                        "missing_path",
                        format!(
                            "Name the file or folder for {} ({}): {option} {}=PATH",
                            spot.name, spot.label, spot.name
                        ),
                    ));
                }
            };
            out.insert(spot.name, path);
        }
        Ok(out)
    }

    /// Starts a run and drives it until it ends or rests.
    pub(crate) fn start(&self, order: &Order<'_>) -> Result<Seen, Fail> {
        let package = order.package;
        let saved = self.home.bound(package.package_digest.as_str())?;
        let is_test = order.mode == "test";
        let bound = match saved {
            _ if is_test => {
                let mut bound = match (&order.answers, saved) {
                    (None, Some(saved)) => saved,
                    (answers, saved) => {
                        let mut made = self.test_binding(package, answers.as_ref())?;
                        made.paths = saved.map(|saved| saved.paths).unwrap_or_default();
                        made
                    }
                };
                let inputs = places(&package.program);
                bound.paths.retain(|name, _| {
                    inputs
                        .iter()
                        .any(|spot| spot.name == *name && spot.input.is_some())
                });
                bound
            }
            Some(saved) => saved,
            None => {
                return Err(Fail::new(
                    "not_bound",
                    "This version of the program is not bound to this computer. Run: bind <program.mdt>",
                ));
            }
        };
        self.lets(package, &bound.binding)?;
        let mut tariffs: Vec<Json> = bound.tariff.iter().cloned().collect();
        if is_live(&bound.binding) {
            let counted = self.hold_exams(&bound.binding)?;
            self.local.note_all(counted);
            if matches!(order.mode, "supervised" | "live") {
                self.may_write(package, &bound.binding, order.mode)?;
            }
            let prices = self.prices(package, &bound.binding)?;
            tariffs.extend(prices.tariffs);
            self.local.note_all(prices.notes);
        }
        let paths = self.paths(order, &bound)?;
        self.local.set_paths(paths);
        let all: Vec<String> = if is_test && !is_live(&bound.binding) {
            roles(&package.program).into_keys().collect()
        } else {
            Vec::new()
        };
        let started = self.engine(&all, |engine| {
            engine.start(package, &bound.binding, &tariffs, order.mode, order.input)
        })?;
        self.seen(&started.run)
    }

    /// Drives a run in some way and shows it.
    pub(crate) fn drive(
        &self,
        run: &str,
        work: impl FnOnce(&mut Engine<'_>) -> Result<Report, Error>,
    ) -> Result<Seen, Fail> {
        let all = self.test_roles(run)?;
        self.engine(&all, work)?;
        self.seen(run)
    }

    /// Removes the copies of inputs that no unfinished run names.
    pub(crate) fn sweep(&self) -> Result<(), Fail> {
        let gone = self.home.gone()?;
        let needed = self.engine(&[], |engine| {
            engine.look(|tx| {
                let mut needed = BTreeSet::new();
                for info in tx.runs(None)? {
                    let run = tx.run(&info.run)?;
                    if run.state().is_end() {
                        continue;
                    }
                    let commit = text(get(run.accepted(), "manifest"), "commit").to_owned();
                    let Some(manifest) = tx.payload(&commit)? else {
                        continue;
                    };
                    for (_, path) in members(get(&manifest.value, "paths")) {
                        let path = as_text(path).unwrap_or_default();
                        let taken = Json::read(path.as_bytes()).unwrap_or(Json::Null);
                        needed.insert(text(&taken, "store").to_owned());
                    }
                }
                Ok(needed)
            })
        })?;
        for worker in gone.iter().filter(|worker| !needed.contains(*worker)) {
            self.home.forget(worker);
        }
        Ok(())
    }
}

pub(crate) fn absolute(path: &Path) -> Result<PathBuf, Fail> {
    std::path::absolute(path).map_err(|e| Fail::storage(path.display(), &e))
}

/// Limits as a person writes them.
pub(crate) fn limit(name: &str, limit: &Json) -> String {
    match limit {
        Json::Object(spend) => {
            let one = |(currency, amount): (&String, &Json)| {
                let amount = as_text(amount).and_then(|n| Dec::parse(n).ok());
                format!(
                    "{} {currency}",
                    amount.map_or_else(String::new, |n| n.to_string())
                )
            };
            spend.iter().map(one).collect::<Vec<_>>().join(", ")
        }
        Json::Number(n) if name == "seconds" => format!("{n} seconds"),
        Json::Number(n) => n.clone(),
        _ => String::new(),
    }
}
