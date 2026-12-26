//! Why a row of a written file is as it is: the rows it came from, the rules
//! it passed, what people said and what was not read. The body of the program
//! is evaluated again over what the journal holds; nothing is called.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use mandate_card::{Shown, Sight};
use mandate_engine::eval;
use mandate_engine::seam::{
    Approval, Ask, Core, Fault, Infer, Judged, Proof, Read, Stop, Verdict, Write,
};
use mandate_lang::ir::{DefinitionKind, Program};
use mandate_ledger::Tx;
use mandate_runtime::{Json, Origin, Value, text as texts};

use crate::json::{as_text, get, int, list, number, object, text, word};
use crate::say::Fail;
use crate::session::{Planned, Session, planned};

/// How many places or rows are named one by one.
const MOST: usize = 20;

/// The row that somebody asks about, by its number in the spreadsheet.
pub(crate) struct Which<'w> {
    pub(crate) row: usize,
    pub(crate) sheet: Option<&'w str>,
    pub(crate) file: Option<&'w str>,
}

/// What the journal of a run holds for its commands.
struct Stored {
    state: String,
    input: Json,
    program: Json,
    commands: BTreeMap<String, Result<Json, String>>,
    answers: BTreeMap<String, Json>,
    evidence: BTreeMap<String, Vec<(String, bool)>>,
    said: BTreeMap<String, Vec<Said>>,
    writes: Vec<Put>,
}

/// A file that the run wrote, or would have.
struct Put {
    command: String,
    seq: i64,
    outcome: String,
    params: Json,
}

/// What a member said to a question or a file.
#[derive(Clone)]
struct Said {
    member: String,
    kind: String,
    at: String,
}

fn commit<'j>(data: &'j Json, slot: &str) -> Option<&'j str> {
    as_text(get(get(data, slot), "commit"))
}

/// The stored value of a slot. An erased one ends the whole look.
fn value(
    tx: &Tx<'_>,
    slot: Option<&str>,
    erased: &mut bool,
) -> Result<Json, mandate_ledger::Error> {
    let payload = match slot {
        Some(slot) => tx.payload(slot)?,
        None => None,
    };
    *erased |= payload.is_none();
    Ok(payload.map_or(Json::Null, |payload| payload.value))
}

fn stored(tx: &mut Tx<'_>, run: &str) -> Result<Option<Stored>, mandate_ledger::Error> {
    let events = tx.events(run, 0)?;
    let known = tx.run(run)?;
    let accepted = known.accepted().clone();
    let state = known.state().name().to_owned();
    let outcomes: BTreeMap<String, String> = known
        .actions()
        .iter()
        .map(|(command, action)| (command.clone(), action.outcome.to_owned()))
        .collect();
    let mut records = BTreeMap::new();
    for (event, _) in &events {
        let id = text(get(event, "data"), "decision");
        if let Some(record) = known.decision(id) {
            records.insert(id.to_owned(), record.clone());
        }
    }
    let mut erased = false;
    let (_, program) = tx.package(text(&accepted, "package"))?;
    let mut out = Stored {
        state,
        input: value(tx, commit(&accepted, "input"), &mut erased)?,
        program,
        commands: BTreeMap::new(),
        answers: BTreeMap::new(),
        evidence: BTreeMap::new(),
        said: BTreeMap::new(),
        writes: Vec::new(),
    };
    let mut of_action = BTreeMap::new();
    for (event, _) in &events {
        let data = get(event, "data");
        let command = text(data, "command").to_owned();
        match text(event, "type") {
            "command_completed" => {
                let fault = text(data, "fault");
                let result = if fault.is_empty() {
                    Ok(value(tx, commit(data, "result"), &mut erased)?)
                } else {
                    Err(fault.to_owned())
                };
                out.commands.insert(command, result);
            }
            "wait_opened" => {
                if let Some(action) = as_text(get(data, "action")) {
                    of_action.insert(command, action.to_owned());
                }
            }
            "decision_received" => {
                if let Some(record) = records.get(text(data, "decision")) {
                    let about = of_action.get(&command).unwrap_or(&command);
                    out.said.entry(about.clone()).or_default().push(Said {
                        member: text(record, "member").to_owned(),
                        kind: text(record, "kind").to_owned(),
                        at: text(record, "at").to_owned(),
                    });
                }
                if let Some(slot) = commit(data, "payload") {
                    let answer = value(tx, Some(slot), &mut erased)?;
                    out.answers.insert(command, answer);
                }
            }
            "evidence_recorded" => {
                let passed = get(data, "passed") == &Json::Bool(true);
                let id = text(data, "evidence").to_owned();
                out.evidence.entry(command).or_default().push((id, passed));
            }
            "action_prepared" => out.writes.push(Put {
                outcome: outcomes.get(&command).cloned().unwrap_or_default(),
                command,
                seq: int(event, "seq").unwrap_or_default(),
                params: value(tx, commit(data, "params"), &mut erased)?,
            }),
            _ => {}
        }
    }
    Ok((!erased).then_some(out))
}

/// What a reader gave, and which columns it was asked for.
struct Reading {
    input: String,
    columns: BTreeSet<String>,
    value: Value,
}

/// Gives the body what the journal holds, and keeps what passed by.
struct Again<'s> {
    stored: &'s Stored,
    reads: Vec<Reading>,
    asks: Vec<Ask>,
    judged: Vec<Judged>,
    approvals: Vec<Approval>,
    model: usize,
}

fn missing(command: &str) -> Stop {
    Stop::Fault(Fault {
        name: "run_order".to_owned(),
        command: Some(command.to_owned()),
        detail: None,
    })
}

impl Again<'_> {
    fn result(&self, command: &str) -> Result<Result<Value, String>, Stop> {
        match self.stored.commands.get(command) {
            Some(Ok(value)) => Ok(Ok(Value::from_json(value)?)),
            Some(Err(fault)) => Ok(Err(fault.clone())),
            None => Err(missing(command)),
        }
    }
}

impl Core for Again<'_> {
    fn read(&mut self, read: &Read<'_>) -> Result<Value, Stop> {
        let value = self
            .result(read.command)?
            .map_err(|fault| Stop::fault(&fault))?;
        let input = text(&read.params, "input").to_owned();
        let columns = match read.columns {
            Some(Json::List(columns)) => columns.as_slice(),
            _ => &[],
        };
        self.reads.push(Reading {
            input,
            columns: columns
                .iter()
                .map(|one| text(one, "label").to_owned())
                .collect(),
            value: value.clone(),
        });
        Ok(value)
    }

    fn infer(&mut self, infer: &Infer<'_>) -> Result<Vec<Result<Value, String>>, Stop> {
        self.model = self.model.saturating_add(infer.give.len());
        (1..=infer.give.len())
            .map(|n| self.result(&format!("{}/{n}", infer.command)))
            .collect()
    }

    fn ask(&mut self, asks: &[Ask]) -> Result<Vec<Value>, Stop> {
        self.asks.extend_from_slice(asks);
        let answer = |ask: &Ask| {
            let answer = self.stored.answers.get(&ask.command);
            let answer = answer.ok_or_else(|| missing(&ask.command))?;
            Ok(Value::from_json(answer)?)
        };
        asks.iter().map(answer).collect()
    }

    fn prove(&mut self, command: &str, proofs: &[Proof]) -> Result<Vec<String>, Stop> {
        for proof in proofs {
            let one = (proof.criterion.clone(), proof.passed);
            let mut origins = Places::new();
            places_of(&proof.subject, &mut origins);
            match self.judged.last_mut() {
                Some(last)
                    if last.contract == proof.contract
                        && last.origins == origins
                        && !last.criteria.iter().any(|(name, _)| *name == one.0) =>
                {
                    last.criteria.push(one);
                }
                _ => self.judged.push(Judged {
                    contract: proof.contract.clone(),
                    criteria: vec![one],
                    origins,
                }),
            }
        }
        let known = self.stored.evidence.get(command);
        let known = known.ok_or_else(|| missing(command))?;
        Ok(known.iter().map(|(id, _)| id.clone()).collect())
    }

    fn approve(&mut self, approval: &Approval) -> Result<Verdict, Stop> {
        self.approvals.push(approval.clone());
        let known = self.stored.evidence.get(&approval.command);
        let last = known.and_then(|all| all.last());
        let (evidence, passed) = last.cloned().ok_or_else(|| missing(&approval.command))?;
        Ok(Verdict { passed, evidence })
    }

    fn judged(&mut self, pairs: &[Judged]) {
        self.judged.extend_from_slice(pairs);
    }
}

type Places = BTreeSet<Origin>;

fn places_of(value: &Value, out: &mut Places) {
    match value {
        Value::Row(row) => out.extend(row.sources.origins().iter().cloned()),
        Value::Record(fields) => fields.iter().for_each(|(_, value)| places_of(value, out)),
        Value::List(items) => items.iter().for_each(|item| places_of(item, out)),
        Value::Option(Some(inside)) => places_of(inside, out),
        Value::Inferred(inside) => places_of(inside, out),
        _ => {}
    }
}

fn places_in(sight: &Sight, out: &mut Places) {
    match sight {
        Sight::Row(_, sources) => out.extend(sources.origins().iter().cloned()),
        Sight::Fields(fields) => fields.iter().for_each(|one| places_in(&one.value, out)),
        Sight::List(items) => items.iter().for_each(|item| places_in(item, out)),
        Sight::Unaccepted(inside) => places_in(inside, out),
        Sight::Plain(_) | Sight::Nothing => {}
    }
}

/// A text of a file on one line, so that it cannot pass for a line of the
/// answer.
fn flat(text: &str) -> String {
    text.replace("\r\n", "\n").replace(['\n', '\r'], " | ")
}

fn place(origin: &Origin) -> String {
    let mut told = flat(origin.name());
    if let Some(part) = origin.part() {
        let _ = write!(told, ", sheet {part}");
    }
    if let Some(row) = origin.row() {
        let _ = write!(told, ", row {row}");
    }
    told
}

fn said(program: &Program, value: &Value) -> String {
    let many = |all: Vec<String>| all.join("; ");
    match value {
        Value::Option(None) => String::new(),
        Value::Option(Some(inside)) => said(program, inside),
        Value::Inferred(inside) => said(program, inside),
        Value::List(items) => many(items.iter().map(|item| said(program, item)).collect()),
        Value::Source(sources) => many(sources.origins().iter().map(place).collect()),
        Value::Record(fields) => many(named(program, fields)),
        Value::Row(row) => many(named(program, &row.fields)),
        plain => eval::written(program, plain).unwrap_or_else(|_| plain.to_canonical()),
    }
}

fn named(program: &Program, fields: &mandate_runtime::Record) -> Vec<String> {
    let one = |(name, value): (&str, &Value)| format!("{name}: {}", said(program, value));
    fields.iter().map(one).collect()
}

fn field<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    match value {
        Value::Record(fields) => fields.get(name),
        Value::Row(row) => row.fields.get(name),
        _ => None,
    }
}

fn rows<'v>(read: &'v Value, name: &str) -> &'v [Value] {
    match field(read, name) {
        Some(Value::List(rows)) => rows,
        _ => &[],
    }
}

fn source(row: &Value) -> Option<&Origin> {
    match (row, field(row, "source")) {
        (_, Some(Value::Source(sources))) => sources.origins().first(),
        (Value::Row(row), _) => row.sources.origins().first(),
        _ => None,
    }
}

/// A row or file that a reader put aside, and no read of the same columns took.
struct Unread {
    input: String,
    place: String,
    reason: String,
    raw: String,
    /// The number of an e-invoice, or what a read of fewer columns found in the
    /// row. Without either only the whole row can be searched.
    names: Option<Vec<String>>,
}

impl Unread {
    fn names(&self, cells: &[String]) -> bool {
        let Some(names) = &self.names else {
            return is_named(&self.raw, cells);
        };
        let names: Vec<String> = names.iter().map(|name| bare(name)).collect();
        cells.iter().any(|cell| names.contains(&bare(cell)))
    }

    fn may_be_anywhere(&self) -> bool {
        self.names.as_ref().is_none_or(Vec::is_empty)
    }
}

fn bare(text: &str) -> String {
    let kept = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '\u{2013}'));
    kept.flat_map(char::to_lowercase).collect()
}

fn row_of<'v>(read: &'v Reading, origin: &Origin) -> Option<&'v Value> {
    let mut rows = rows(&read.value, "rows").iter();
    rows.find(|row| source(row) == Some(origin))
}

/// What the reads of fewer columns of the same input found in a row.
fn names_in(
    program: &Program,
    reads: &[&Reading],
    of: &Reading,
    row: &Origin,
) -> Option<Vec<String>> {
    let fewer = reads.iter().filter(|read| {
        read.input == of.input
            && !read.columns.is_empty()
            && read.columns.len() < of.columns.len()
            && read.columns.is_subset(&of.columns)
    });
    let mut out = None;
    for read in fewer {
        let found = out.get_or_insert_with(Vec::new);
        let fields = match row_of(read, row) {
            Some(Value::Row(row)) => &row.fields,
            Some(Value::Record(fields)) => fields,
            _ => continue,
        };
        let cells = fields.iter().filter(|(name, _)| *name != "source");
        let cells = cells.map(|(_, value)| said(program, value));
        found.extend(cells.filter(|cell| !cell.is_empty()));
    }
    out
}

/// The number that an e-invoice starts with in `raw`, if it surely is one: with
/// no number the kind or the day stands first.
fn invoice_number(read: &Reading, raw: &str) -> Option<Vec<String>> {
    let first = raw.split(" | ").next()?;
    let is_number = first.chars().any(|c| c.is_ascii_digit()) && !first.contains('-');
    (read.columns.is_empty() && is_number).then(|| vec![first.to_owned()])
}

fn unread(program: &Program, reads: &[Reading]) -> Vec<Unread> {
    let mut reads: Vec<&Reading> = reads.iter().collect();
    reads.sort_by_key(|read| std::cmp::Reverse(read.columns.len()));
    let mut taken: BTreeMap<&Origin, Vec<&Reading>> = BTreeMap::new();
    for read in &reads {
        for origin in rows(&read.value, "rows").iter().filter_map(source) {
            taken.entry(origin).or_default().push(read);
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for read in &reads {
        for row in rows(&read.value, "rejected") {
            let origin = source(row);
            let by = origin.and_then(|one| taken.get(one)).into_iter().flatten();
            let mut by = by.filter(|other| read.columns.is_subset(&other.columns));
            if by.next().is_some() || origin.is_some_and(|one| !seen.insert(one)) {
                continue;
            }
            let told = |name: &str| field(row, name).map_or(String::new(), |v| said(program, v));
            let raw = told("raw");
            let names = origin.and_then(|one| names_in(program, &reads, read, one));
            out.push(Unread {
                input: read.input.clone(),
                place: origin.map_or_else(String::new, place),
                reason: told("reason"),
                names: names.or_else(|| invoice_number(read, &raw)),
                raw,
            });
        }
    }
    out
}

fn is_named(raw: &str, cells: &[String]) -> bool {
    let together = raw.replace(' ', "");
    cells.iter().any(|cell| {
        let cell = Value::Text(cell.clone());
        [raw, &together]
            .iter()
            .any(|raw| texts::mentions(raw, &cell).unwrap_or(false))
    })
}

fn texts_of(sight: &Sight, out: &mut Vec<String>) {
    match sight {
        Sight::Plain(Value::Text(text)) => {
            let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
            out.extend(lines.map(str::to_owned));
        }
        Sight::List(items) => items.iter().for_each(|item| texts_of(item, out)),
        Sight::Fields(fields) | Sight::Row(fields, _) => {
            fields.iter().for_each(|one| texts_of(&one.value, out));
        }
        Sight::Unaccepted(inside) => texts_of(inside, out),
        Sight::Plain(_) | Sight::Nothing => {}
    }
}

fn label<'p>(program: &'p Program, contract: &str, criterion: &str) -> &'p str {
    match program.defs.get(contract).map(|one| &one.kind) {
        Some(DefinitionKind::Contract { accept, .. }) => accept
            .iter()
            .find(|one| one.name == criterion)
            .map_or("", |one| one.label.as_str()),
        _ => "",
    }
}

/// The run seen again.
struct Look<'l> {
    program: &'l Program,
    stored: &'l Stored,
    again: &'l Again<'l>,
    unread: &'l [Unread],
}

/// What is told of one row, for a person and as JSON.
struct Told {
    text: String,
    json: Json,
}

/// What a question, an approval or a rule was about, beside one row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum About {
    /// The row, or a part of what it comes from.
    It,
    /// The row together with others.
    More,
    /// A part of what the row comes from, together with something else.
    Part,
    /// No row at all.
    Nothing,
    Others,
}

impl About {
    fn told(self) -> &'static str {
        match self {
            About::It | About::Others => "",
            About::More => ", for this row together with others",
            About::Part => ", for a part of it together with something else",
            About::Nothing => ", for something that names no row",
        }
    }

    fn name(self) -> &'static str {
        match self {
            About::It => "row",
            About::More => "row_and_others",
            About::Part => "part_and_others",
            About::Nothing => "no_row",
            About::Others => "others",
        }
    }
}

fn about(asked: &Places, places: &Places) -> About {
    if asked.is_empty() {
        About::Nothing
    } else if asked.is_subset(places) {
        About::It
    } else if asked.is_disjoint(places) {
        About::Others
    } else if places.is_subset(asked) {
        About::More
    } else {
        About::Part
    }
}

fn places_shown(ask: &Ask) -> Places {
    let mut out = Places::new();
    ask.shown
        .iter()
        .for_each(|one| places_in(&one.value, &mut out));
    out
}

fn places_judged(approval: &Approval) -> Places {
    let mut out = Places::new();
    places_of(&approval.subject, &mut out);
    out
}

/// A criterion that bears on a row.
#[derive(PartialEq)]
struct Rule {
    contract: String,
    criterion: String,
    label: String,
    passed: bool,
    scope: About,
}

/// How the program came to take a row.
struct Way {
    /// Whether rules alone accepted all that it comes from.
    is_by_rules: bool,
    told: String,
}

impl Look<'_> {
    /// Says who or what let a row through, and never more than is known.
    fn way(&self, places: &Places) -> Way {
        let asks = self.again.asks.iter().map(places_shown);
        let approvals = self.again.approvals.iter().map(places_judged);
        let asked: Vec<About> = asks
            .chain(approvals)
            .map(|one| about(&one, places))
            .collect();
        let person = if asked.contains(&About::It) {
            " A person was asked about it or a part of it; see below."
        } else if asked.contains(&About::More) {
            " A person was asked about it together with other rows; see below."
        } else if asked.contains(&About::Part) {
            " A person was asked about a part of it together with something else; see below."
        } else if asked.contains(&About::Nothing) {
            " A person answered a question that names no row; see below. It may be about this one."
        } else {
            ""
        };
        let mut accepted = Places::new();
        let (mut has_own, mut has_other, mut has_more) = (false, false, false);
        let (mut has_unnamed, mut is_whole, mut all_hold) = (false, false, true);
        for (scope, one) in self.judged(places) {
            all_hold &= one.criteria.iter().all(|(_, passed)| *passed);
            match scope {
                About::It => {
                    has_own = true;
                    is_whole |= one.origins == *places;
                    accepted.extend(one.origins.iter().cloned());
                }
                About::More => has_more = true,
                About::Nothing => has_unnamed = true,
                About::Part | About::Others => has_other = true,
            }
        }
        let is_accepted = all_hold && !places.is_empty() && accepted == *places;
        let told = if !all_hold && person.is_empty() {
            "  Not every rule held, and no person was asked about it. A step of the program put it here.".to_owned()
        } else if !all_hold {
            format!("  Not every rule held, so rules alone did not decide it.{person}")
        } else if is_accepted {
            let how = if is_whole {
                "The rules accepted it."
            } else {
                "The rules accepted each part of what it comes from; none that is about this row alone looked at all of it."
            };
            let person = if person.is_empty() {
                " No person looked at this row alone."
            } else {
                person
            };
            format!("  {how}{person}")
        } else if has_own {
            let more = if has_more {
                " Another rule looked at all of it, together with other rows."
            } else {
                ""
            };
            format!(
                "  The rules about this row alone looked at a part of what it comes from, not at all of it.{more}{person}"
            )
        } else {
            let alone = if has_more || has_other { " alone" } else { "" };
            let (no, unnamed) = if has_unnamed {
                (
                    "It is not known that a contract accepted",
                    " A rule that names no row held; it may be about this one.",
                )
            } else {
                ("No contract accepted", "")
            };
            format!("  {no} this row{alone}; the steps of the program made it.{unnamed}{person}")
        };
        Way {
            is_by_rules: is_accepted && person.is_empty(),
            told,
        }
    }

    /// What contracts came to, wherever it can bear on a row.
    fn judged<'s>(&'s self, places: &'s Places) -> impl Iterator<Item = (About, &'s Judged)> {
        let all = self.again.judged.iter();
        let all = all.map(|one| (about(&one.origins, places), one));
        all.filter(|(scope, _)| *scope != About::Others)
    }

    fn people(&self, places: &Places, write: &Put) -> Vec<(String, Said)> {
        let mut out = Vec::new();
        let mut add = |command: &str, what: &str| {
            for one in self.stored.said.get(command).into_iter().flatten() {
                out.push((what.to_owned(), one.clone()));
            }
        };
        for ask in &self.again.asks {
            if about(&places_shown(ask), places) == About::Others {
                continue;
            }
            let answer = self.stored.answers.get(&ask.command).cloned();
            let answer = answer.and_then(|json| Value::from_json(&json).ok());
            let answer = answer.map_or(String::new(), |value| said(self.program, &value));
            add(
                &ask.command,
                &format!("{answer:?} to the question: {}", ask.question),
            );
        }
        for approval in &self.again.approvals {
            if about(&places_judged(approval), places) != About::Others {
                add(&approval.command, &approval.label);
            }
        }
        for one in self.stored.said.get(&write.command).into_iter().flatten() {
            let what = match one.kind.as_str() {
                "answer" => "a sample of the rows that the rules accepted",
                _ => "the whole file",
            };
            out.push((what.to_owned(), one.clone()));
        }
        out
    }

    fn rules(&self, places: &Places) -> Vec<Rule> {
        let mut out = Vec::new();
        for (scope, judged) in self.judged(places) {
            for (criterion, passed) in &judged.criteria {
                let one = Rule {
                    contract: judged.contract.clone(),
                    criterion: criterion.clone(),
                    label: label(self.program, &judged.contract, criterion).to_owned(),
                    passed: *passed,
                    scope,
                };
                if !out.contains(&one) {
                    out.push(one);
                }
            }
        }
        out
    }

    fn origins(&self, places: &Places) -> Vec<(Origin, Vec<String>)> {
        let mut read = BTreeMap::new();
        let mut reads: Vec<&Reading> = self.again.reads.iter().collect();
        reads.sort_by_key(|read| std::cmp::Reverse(read.columns.len()));
        for one in reads {
            let all = rows(&one.value, "rows").iter();
            for row in all.chain(rows(&one.value, "rejected")) {
                if let Some(origin) = source(row).filter(|origin| places.contains(origin)) {
                    read.entry(origin).or_insert(row);
                }
            }
        }
        let one = |origin: &Origin| {
            let fields = match read.get(origin) {
                Some(Value::Row(row)) => named(self.program, &row.fields),
                Some(Value::Record(fields)) => named(self.program, fields),
                _ => Vec::new(),
            };
            let fields = fields
                .into_iter()
                .filter(|field| !field.starts_with("source: "))
                .collect();
            (origin.clone(), fields)
        };
        places.iter().map(one).collect()
    }

    fn row(&self, planned: &Planned, put: &Put, sheet: &Shown, row: usize) -> Option<Told> {
        let Sight::List(all) = &sheet.value else {
            return None;
        };
        let sight = all.get(row.checked_sub(2)?)?;
        let (Sight::Row(cells, _) | Sight::Fields(cells)) = sight else {
            return None;
        };
        let mut places = Places::new();
        places_in(sight, &mut places);
        let mut values = Vec::new();
        texts_of(sight, &mut values);
        let origins = self.origins(&places);
        let rules = self.rules(&places);
        let way = self.way(&places);
        let people = self.people(&places, put);
        let (near, far): (Vec<&Unread>, Vec<&Unread>) =
            self.unread.iter().partition(|one| one.names(&values));
        let anywhere = far.iter().filter(|one| one.may_be_anywhere()).count();

        let mut told = format!("{}, ", planned.file);
        if sheet.label != planned.file {
            let _ = write!(told, "sheet {}, ", sheet.label);
        }
        let _ = writeln!(told, "row {row}");
        for cell in cells {
            let _ = writeln!(
                told,
                "  {}: {}",
                cell.label,
                flat(&seen(self.program, &cell.value))
            );
        }

        told.push_str("Where it comes from\n");
        if origins.is_empty() {
            told.push_str(
                "  From no row of its own: it is a text or a count that the program gives.\n",
            );
        }
        for (origin, fields) in origins.iter().take(MOST) {
            let _ = writeln!(told, "  {}: {}", origin.input(), place(origin));
            for field in fields {
                let _ = writeln!(told, "    {}", flat(field));
            }
        }
        more(&mut told, origins.len());

        told.push_str("Which rules it was held to\n");
        let mut held = Vec::new();
        for one in &rules {
            let is = if one.passed { "holds" } else { "does not hold" };
            let _ = writeln!(
                told,
                "  {}: {} -- {is}{}",
                one.contract,
                one.label,
                one.scope.told()
            );
            held.push(object([
                ("about", word(one.scope.name())),
                ("contract", word(&one.contract)),
                ("criterion", word(&one.criterion)),
                ("label", word(&one.label)),
                ("passed", Json::Bool(one.passed)),
            ]));
        }
        let _ = writeln!(told, "{}", way.told);
        if !near.is_empty() || anywhere > 0 {
            let _ = writeln!(
                told,
                "  But the row can be wrong: {} rows or files that were not read name it, and {anywhere} may belong to it. They stand below.",
                near.len()
            );
        }

        told.push_str("What people said\n");
        if people.is_empty() {
            told.push_str("  Nothing about it.\n");
        }
        for (what, one) in &people {
            let _ = writeln!(
                told,
                "  {} {}: {} ({})",
                one.member,
                verb(&one.kind),
                flat(what),
                one.at
            );
        }
        if self.again.model > 0 {
            let _ = writeln!(
                told,
                "A model was asked {} times in this run; what it read counts only where a rule or a person accepted it.",
                self.again.model
            );
        }

        told.push_str("What was not read, and is not in the result\n");
        if self.unread.is_empty() {
            told.push_str("  Nothing: every row and file of the inputs was read.\n");
        }
        for one in near.iter().take(MOST) {
            let _ = writeln!(
                told,
                "  Names this row. {}: {}: {}: {}",
                one.input,
                one.place,
                flat(&one.reason),
                flat(&one.raw)
            );
        }
        more(&mut told, near.len());
        if !far.is_empty() {
            let _ = writeln!(told, "  {} more that do not name this row:", far.len());
        }
        for one in far.iter().take(MOST) {
            let _ = writeln!(
                told,
                "    {}: {}: {}: {}",
                one.input,
                one.place,
                flat(&one.reason),
                match &one.names {
                    Some(names) if !names.is_empty() =>
                        format!("it names {}", flat(&names.join(", "))),
                    _ => "it can belong to this row".to_owned(),
                }
            );
        }
        more(&mut told, far.len());

        let from = origins.iter().map(|(origin, fields)| {
            object([
                ("input", word(origin.input())),
                ("name", word(origin.name())),
                ("part", origin.part().map_or(Json::Null, word)),
                ("read", Json::List(fields.iter().map(word).collect())),
                ("row", origin.row().map_or(Json::Null, number)),
            ])
        });
        let left = near.iter().map(|one| (*one, true));
        let left = left.chain(far.iter().map(|one| (*one, false)));
        let left = left.map(|(one, names)| {
            object([
                ("input", word(&one.input)),
                (
                    "names",
                    one.names.as_ref().map_or(Json::Null, |names| {
                        Json::List(names.iter().map(word).collect())
                    }),
                ),
                ("names_the_row", Json::Bool(names)),
                ("place", word(&one.place)),
                ("raw", word(&one.raw)),
                ("reason", word(&one.reason)),
            ])
        });
        let json = object([
            ("accepted_by_rule_alone", Json::Bool(way.is_by_rules)),
            (
                "cells",
                Json::List(
                    cells
                        .iter()
                        .map(|cell| {
                            object([
                                ("label", word(&cell.label)),
                                ("value", word(seen(self.program, &cell.value))),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("file", word(&planned.file)),
            ("from", Json::List(from.collect())),
            (
                "people",
                Json::List(
                    people
                        .iter()
                        .map(|(what, one)| {
                            object([
                                ("about", word(what)),
                                ("at", word(&one.at)),
                                ("kind", word(&one.kind)),
                                ("member", word(&one.member)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("row", number(row)),
            ("rules", Json::List(held)),
            ("sheet", word(&sheet.label)),
            ("unread", Json::List(left.collect())),
        ]);
        Some(Told { text: told, json })
    }
}

fn verb(kind: &str) -> &str {
    match kind {
        "approve" => "approved",
        "decline" => "declined",
        "answer" => "answered",
        other => other,
    }
}

fn more(told: &mut String, all: usize) {
    if let Some(rest) = all.checked_sub(MOST).filter(|rest| *rest > 0) {
        let _ = writeln!(told, "  and {rest} more; --json gives all of them");
    }
}

fn seen(program: &Program, sight: &Sight) -> String {
    let fields = |all: &[Shown]| -> Vec<String> {
        all.iter()
            .map(|one| format!("{}: {}", one.label, seen(program, &one.value)))
            .collect()
    };
    match sight {
        Sight::Plain(value) => said(program, value),
        Sight::Nothing => String::new(),
        Sight::List(items) => {
            let items: Vec<String> = items.iter().map(|item| seen(program, item)).collect();
            items.join("; ")
        }
        Sight::Fields(all) | Sight::Row(all, _) => fields(all).join("; "),
        Sight::Unaccepted(inside) => seen(program, inside),
    }
}

/// Whether the rows that came out again are those that the journal holds.
fn is_same(write: &Write, put: &Put) -> bool {
    let sheets = |params: &Json| match get(params, "sheets") {
        Json::List(sheets) => sheets.clone(),
        _ => vec![params.clone()],
    };
    let (now, then) = (sheets(&write.params), sheets(&put.params));
    let same = |(now, then): (&Json, &Json)| {
        let columns = list(now, "columns");
        let cells = |row: &Json| -> Vec<Json> {
            let one = |column: &Json| get(row, text(column, "name")).clone();
            columns.iter().map(one).collect()
        };
        let made: Vec<Json> = list(now, "rows")
            .iter()
            .map(|row| Json::List(cells(row)))
            .collect();
        get(now, "columns") == get(then, "columns") && made == list(then, "rows")
    };
    write.command == put.command
        && text(&write.params, "name") == text(&put.params, "name")
        && now.len() == then.len()
        && now.iter().zip(&then).all(same)
}

fn order(told: &str) -> Fail {
    Fail::new("run_order", told)
}

/// Tells why a row of a file of the run is there.
pub(crate) fn why(session: &Session, run: &str, which: &Which<'_>) -> Result<(String, Json), Fail> {
    let stored = session.engine(&[], |engine| engine.look(|tx| stored(tx, run)))?;
    let stored = stored.ok_or_else(|| Fail::named("payload_erased"))?;
    if stored.writes.is_empty() {
        return Err(order(
            "The run has made no file yet, and planned none. `status` with the run tells what it waits for or why it ended.",
        ));
    }
    let bytes = stored.program.to_canonical();
    let (program, checked) =
        mandate_lang::compile_ir(bytes.as_bytes()).map_err(|problems| Fail::problems(&problems))?;
    let mut again = Again {
        stored: &stored,
        reads: Vec::new(),
        asks: Vec::new(),
        judged: Vec::new(),
        approvals: Vec::new(),
        model: 0,
    };
    let ended = eval::run(&program, &checked, &stored.input, &mut again);
    let first = stored.writes.first().map_or(0, |put| put.seq);
    let differs = |seq: i64| Fail::from(mandate_engine::Error::Diverged(seq));
    let ended = ended.map_err(|_| differs(first))?;
    let unread = unread(&program, &again.reads);
    let look = Look {
        program: &program,
        stored: &stored,
        again: &again,
        unread: &unread,
    };
    let mut told = String::new();
    let mut found = Vec::new();
    for put in &stored.writes {
        let write = ended.writes.iter().find(|one| one.command == put.command);
        let write = write.ok_or_else(|| differs(put.seq))?;
        if !is_same(write, put) {
            return Err(differs(put.seq));
        }
        let planned = planned(&put.params);
        if which.file.is_some_and(|file| file != planned.file) {
            continue;
        }
        for sheet in &write.shown {
            if which.sheet.is_some_and(|name| name != sheet.label) {
                continue;
            }
            let Some(one) = look.row(&planned, put, sheet, which.row) else {
                continue;
            };
            if !told.is_empty() {
                told.push('\n');
            }
            told.push_str(&one.text);
            if put.outcome != "applied" {
                told.push_str("This file is not known to be written: ");
                told.push_str(match put.outcome.as_str() {
                    "would_apply" => "the mode of the run writes nothing.\n",
                    "rejected" | "cancelled" => "it was refused or taken back.\n",
                    _ => "the run has not got that far.\n",
                });
            }
            found.push(one.json);
        }
    }
    if found.is_empty() {
        let mut has = Vec::new();
        for put in &stored.writes {
            let planned = planned(&put.params);
            for sheet in &planned.sheets {
                let last = sheet.rows.len().saturating_add(1);
                let name = if sheet.name.is_empty() {
                    planned.file.clone()
                } else {
                    format!("{} / {}", planned.file, sheet.name)
                };
                has.push(format!(
                    "{name}: {}",
                    if last < 2 {
                        "no rows".to_owned()
                    } else {
                        format!("rows 2 to {last}")
                    }
                ));
            }
        }
        return Err(Fail::usage(format!(
            "There is no such row. The rows are counted as the spreadsheet shows them; row 1 holds the names of the columns. {}",
            has.join("; ")
        )));
    }
    let json = object([
        ("model_questions", number(again.model)),
        ("rows", Json::List(found)),
        ("run", word(run)),
        ("state", word(&stored.state)),
    ]);
    Ok((told, json))
}
