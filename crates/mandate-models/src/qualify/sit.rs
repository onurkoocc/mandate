use mandate_engine::{Asked, Tokens};
use mandate_lang::tariff::Tariff;
use mandate_net::errand::{Ceiling, Errand, Offer, Said, Target};
use mandate_runtime::{Dec, Int, Json, Money};

use super::mark::marks;
use super::questions::{Item, Part, Questions, items};
use super::record::{Counts, Failure, Identity, Record};
use super::{CONTRACT, WORK};
use crate::exam::{Set, bodies, target};
use crate::fields::text;
use crate::models::Models;
use crate::profile::{Profile, Revision};

const MOST_PAUSES: u32 = 5;
const MOST_LOST: u32 = 3;
/// A longer wait is one for a person.
const LONGEST_PAUSE: i64 = 60_000;
const FIRST_PAUSE: i64 = 2_000;
const MILLIONTHS: u32 = 6;

const BUSY: &str = "model_busy";
const CHANGED: &str = "model_changed";
const CUT_OFF: &str = "model_cut_off";
const NOT_LOCAL: &str = "model_not_local";
const REQUEST: &str = "model_request";
const UNAVAILABLE: &str = "model_unavailable";

/// What decides over an exam besides the answers.
pub(super) struct Paper {
    target: Target,
    /// The revision that the binding names.
    approved: Option<String>,
    shows: Revision,
    share: i64,
    tariff: Tariff,
    /// The most that may be spent, in millionths.
    limit: u64,
    /// The bytes of each request.
    bytes: Vec<usize>,
}

/// An exam that nobody has agreed to yet.
pub struct Exam {
    offer: Offer<Set<Questions>>,
    pub(super) paper: Paper,
}

/// Leave of a person to put the exam to one model, once.
pub struct Leave {
    errand: Errand<Set<Questions>>,
    pub(super) paper: Paper,
}

/// How far an exam is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    /// The questions that are done.
    pub done: usize,
    /// All the questions.
    pub of: usize,
    /// What they cost at most, in millionths of the currency.
    pub spend: u64,
}

/// An exam that came to no end. It says nothing about the model, and there is
/// no record of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfinished {
    /// Why, by the names of the engine, or `spend_limit`, `stopped`, or
    /// `model_busy` when the service took no more requests for longer than the
    /// exam waits.
    pub reason: String,
    /// The question that it stopped at.
    pub question: String,
    /// What was spent at most, in millionths of the currency.
    pub spend: u64,
}

fn millionths(amount: Dec) -> Option<u64> {
    let up = MILLIONTHS.checked_sub(amount.scale().min(MILLIONTHS))?;
    let down = amount.scale().saturating_sub(MILLIONTHS);
    let whole = amount.coefficient().checked_mul(10_i128.checked_pow(up)?)?;
    u64::try_from(whole.checked_div(10_i128.checked_pow(down)?)?).ok()
}

impl Exam {
    /// The exam for the model that a binding names, at the prices of a tariff.
    /// `limit` is the most money that may be spent; a model of this computer
    /// needs none. The ceiling holds a request for each time that a question may
    /// be asked again.
    ///
    /// # Errors
    ///
    /// `model_missing` when the binding names no model that can be asked,
    /// `tariff` when the tariff is not one of that model, and `spend_limit`
    /// when the limit is missing or in another currency.
    pub fn of(model: &Json, tariff: &Json, limit: Option<Money>) -> Result<Exam, &'static str> {
        let target = target(model).ok_or("model_missing")?;
        let profile = Profile::named(target.provider()).ok_or("model_missing")?;
        let bodies = bodies::<Questions>(&target).ok_or("model_missing")?;
        let tariff = Tariff::read(tariff).map_err(|_| "tariff")?;
        if tariff.provider != target.provider() || tariff.model != target.model() {
            return Err("tariff");
        }
        let all = u32::try_from(CONTRACT.saturating_add(WORK)).unwrap_or(u32::MAX);
        let requests = all.saturating_mul(MOST_PAUSES.saturating_add(1));
        let (ceiling, most) = match limit {
            Some(limit) if limit.currency() == tariff.currency => (
                Ceiling::of(
                    requests,
                    &format!("{} {}", limit.amount(), limit.currency().code()),
                ),
                millionths(limit.amount()).ok_or("spend_limit")?,
            ),
            None if target.is_here() => (Ceiling::free(requests), 0),
            _ => return Err("spend_limit"),
        };
        let offer = Offer::of(target.clone(), ceiling).ok_or("spend_limit")?;
        let paper = Paper {
            approved: text(model, "revision").map(str::to_owned),
            shows: profile.revision,
            share: profile.share,
            tariff,
            limit: most,
            bytes: bodies.iter().map(Vec::len).collect(),
            target,
        };
        Ok(Exam { offer, paper })
    }

    /// The most that the exam can cost when each question is asked once, in
    /// millionths of the currency of the tariff. A limit below it may stop the
    /// exam before its end.
    #[must_use]
    pub fn most(&self) -> u64 {
        let all = items();
        let each = all
            .iter()
            .zip(0..)
            .map(|(item, n)| self.paper.most(n, item));
        each.fold(0, |sum, one| sum.saturating_add(one.unwrap_or(u64::MAX)))
    }

    /// Lets `person` put the target and the ceiling to a person at a terminal,
    /// as [`Offer::after_a_person_said`] does.
    pub fn after_a_person_said(
        self,
        person: impl FnOnce(&Target, &Ceiling) -> Said,
    ) -> Option<Leave> {
        let paper = self.paper;
        let errand = self.offer.after_a_person_said(person)?;
        Some(Leave { errand, paper })
    }
}

impl Leave {
    /// Puts the exam to the model. `at` is the time in milliseconds since 1970,
    /// and `wait` lets so many milliseconds pass, or says `false` when the exam
    /// has to stop.
    ///
    /// # Errors
    ///
    /// [`Unfinished`], when it could not be put to its end.
    pub fn sit(
        self,
        models: &Models,
        secret: Option<&str>,
        at: i64,
        wait: &dyn Fn(i64) -> bool,
        seen: &mut dyn FnMut(Seen),
    ) -> Result<Record, Unfinished> {
        let mut ask = |number| models.examine(&self.errand, number, secret);
        sit(&self.paper, &mut ask, at, wait, seen)
    }
}

impl Paper {
    /// The most that one question can cost, as a run would reserve it
    /// (LOCK-62).
    pub(super) fn most(&self, number: usize, item: &Item) -> Option<u64> {
        let bytes = i64::try_from(*self.bytes.get(number)?).ok()?;
        let given = Int::new(bytes.checked_add(self.share)?)?;
        let made = item.most_output.unwrap_or(u32::MAX);
        let made = Int::new(i64::from(made.min(self.target.most_output())))?;
        self.tariff.reserve(given, made).ok()
    }

    /// What an answer cost, at the highest price of the day for each kind of
    /// token.
    fn cost(&self, tokens: &Tokens) -> Option<(u64, u64)> {
        let highest = |of: fn(&mandate_lang::tariff::Band) -> Dec| {
            let prices = self.tariff.bands.iter().map(of);
            prices.fold(Dec::ZERO, Ord::max)
        };
        let kinds = [
            (tokens.input, highest(|band| band.input)),
            (tokens.cache_read, highest(|band| band.cache_read)),
            (tokens.cache_write, highest(|band| band.cache_write)),
            (tokens.output, highest(|band| band.output)),
        ];
        let (mut sum, mut all) = (Dec::ZERO, 0_u64);
        for (count, price) in kinds {
            all = all.checked_add(u64::try_from(count).ok()?)?;
            let cost = price.times(Dec::new(i128::from(count), 0).ok()?).ok()?;
            sum = sum.plus(cost).ok()?;
        }
        let unit = 10_i128.checked_pow(sum.scale())?;
        let up = sum.coefficient().checked_add(unit.checked_sub(1)?)?;
        let spend = u64::try_from(up.checked_div(unit)?).ok()?;
        Some((spend, all))
    }
}

/// What came of one question.
struct Answer {
    raw: Vec<u8>,
    fault: Option<String>,
    has_usage: bool,
    has_revision: bool,
}

struct Sitting<'a> {
    paper: &'a Paper,
    ask: &'a mut dyn FnMut(usize) -> Asked,
    wait: &'a dyn Fn(i64) -> bool,
    revision: Option<String>,
    spend: u64,
    tokens: u64,
}

impl Sitting<'_> {
    /// Asks one question until it is answered, or says why nobody can.
    fn put(&mut self, number: usize, item: &Item) -> Result<Answer, String> {
        let most = self.paper.most(number, item).ok_or("spend_limit")?;
        let (mut pauses, mut lost) = (0, 0);
        loop {
            if self.spend.saturating_add(most) > self.paper.limit {
                return Err("spend_limit".to_owned());
            }
            let (after, name) = match (self.ask)(number) {
                Asked::Text {
                    raw,
                    tokens,
                    revision,
                    fault,
                } => {
                    let cost = tokens.and_then(|tokens| self.paper.cost(&tokens));
                    let (spend, counted) = cost.unwrap_or((most, 0));
                    self.spend = self.spend.saturating_add(spend);
                    self.tokens = self.tokens.saturating_add(counted);
                    let has_revision = revision.is_some();
                    self.same_model(revision, fault.as_deref())?;
                    return Ok(Answer {
                        raw,
                        fault,
                        has_usage: tokens.is_some(),
                        has_revision,
                    });
                }
                Asked::Refused(name) if name == REQUEST || name == "request_too_large" => {
                    return Ok(Answer {
                        raw: Vec::new(),
                        fault: Some(name),
                        has_usage: false,
                        has_revision: false,
                    });
                }
                Asked::Refused(name) => return Err(name),
                Asked::Held(name) => {
                    self.spend = self.spend.saturating_add(most);
                    return Err(name);
                }
                Asked::Stopped => return Err("stopped".to_owned()),
                Asked::Lost => {
                    self.spend = self.spend.saturating_add(most);
                    lost = u32::saturating_add(lost, 1);
                    if lost >= MOST_LOST {
                        return Err(UNAVAILABLE.to_owned());
                    }
                    (None, UNAVAILABLE.to_owned())
                }
                Asked::Throttled(after) => (after, BUSY.to_owned()),
                Asked::NotSent(name) => (None, name),
            };
            let longer = FIRST_PAUSE.saturating_mul(2_i64.saturating_pow(pauses));
            let pause = after.unwrap_or(longer);
            pauses = pauses.saturating_add(1);
            if pauses > MOST_PAUSES || pause > LONGEST_PAUSE {
                return Err(name);
            }
            if !(self.wait)(pause) {
                return Err("stopped".to_owned());
            }
        }
    }

    /// Holds that one and the same model answers, from the first question to
    /// the last, and that it is the one of the binding.
    fn same_model(&mut self, revision: Option<String>, fault: Option<&str>) -> Result<(), String> {
        if let Some(fault) = fault.filter(|fault| [CHANGED, NOT_LOCAL].contains(fault)) {
            return Err(fault.to_owned());
        }
        let Some(revision) = revision else {
            let is_another = self.paper.approved.is_some() && self.paper.shows == Revision::None;
            return if is_another {
                Err(CHANGED.to_owned())
            } else {
                Ok(())
            };
        };
        let known = self.paper.approved.as_ref().or(self.revision.as_ref());
        if known.is_some_and(|known| *known != revision) {
            return Err(CHANGED.to_owned());
        }
        self.revision = Some(revision);
        Ok(())
    }
}

fn judge(item: &Item, answer: Answer) -> Option<Failure> {
    let failure = |name: &str, fields, fault: Option<String>| {
        Some(Failure {
            name: name.to_owned(),
            question: item.id.clone(),
            fields,
            fault,
        })
    };
    let named = |of_work| match item.part {
        Part::Contract => item.name.as_str(),
        Part::Work => of_work,
    };
    if item.most_output.is_some() {
        let is_told = matches!(answer.fault.as_deref(), Some(CUT_OFF | REQUEST));
        return if is_told {
            None
        } else {
            failure(&item.name, Vec::new(), answer.fault)
        };
    }
    if let Some(fault) = answer.fault {
        return failure(named("no_answer"), Vec::new(), Some(fault));
    }
    match marks(&item.shape, &item.expected, &answer.raw) {
        Err(fault) => failure(named("no_answer"), Vec::new(), Some(fault.to_owned())),
        Ok(marks) if !marks.wrong.is_empty() => failure(named("wrong_value"), marks.wrong, None),
        Ok(marks) if !marks.blank.is_empty() => failure(named("blank_value"), marks.blank, None),
        Ok(_) => None,
    }
}

pub(super) fn sit(
    paper: &Paper,
    ask: &mut dyn FnMut(usize) -> Asked,
    at: i64,
    wait: &dyn Fn(i64) -> bool,
    seen: &mut dyn FnMut(Seen),
) -> Result<Record, Unfinished> {
    let all = items();
    let mut sitting = Sitting {
        paper,
        ask,
        wait,
        revision: None,
        spend: 0,
        tokens: 0,
    };
    let mut counts = Counts::default();
    let mut failures: Vec<Failure> = Vec::new();
    for (number, item) in all.iter().enumerate() {
        if item.part == Part::Work && !failures.is_empty() && counts.invoices == 0 {
            break;
        }
        let answer = sitting.put(number, item).map_err(|reason| Unfinished {
            reason,
            question: item.id.clone(),
            spend: sitting.spend,
        })?;
        let is_answer = answer.fault.is_none();
        let shows = paper.shows != Revision::None;
        let lacks = [
            ("no_usage", is_answer && !answer.has_usage),
            ("no_revision", is_answer && shows && !answer.has_revision),
        ];
        for (name, is_lacking) in lacks {
            if is_lacking && !failures.iter().any(|known| known.name == name) {
                failures.push(Failure {
                    name: name.to_owned(),
                    question: item.id.clone(),
                    fields: Vec::new(),
                    fault: None,
                });
            }
        }
        let failure = judge(item, answer);
        let count = match (item.part, failure.as_ref().map(|one| one.name.as_str())) {
            (Part::Contract, None) => Some(&mut counts.contract),
            (Part::Contract, Some(_)) | (Part::Work, None) => None,
            (Part::Work, Some("wrong_value")) => Some(&mut counts.wrong),
            (Part::Work, Some(_)) => Some(&mut counts.open),
        };
        if let Some(count) = count {
            *count = count.saturating_add(1);
        }
        if item.part == Part::Work {
            counts.invoices = counts.invoices.saturating_add(1);
        }
        failures.extend(failure);
        seen(Seen {
            done: number.saturating_add(1),
            of: all.len(),
            spend: sitting.spend,
        });
    }
    let (revision, spend, tokens) = (sitting.revision, sitting.spend, sitting.tokens);
    let revision = revision.or_else(|| paper.approved.clone());
    let identity = Identity::with(&paper.target, revision).ok_or_else(|| Unfinished {
        reason: "model_missing".to_owned(),
        question: String::new(),
        spend,
    })?;
    Ok(Record {
        identity,
        at,
        counts,
        failures,
        tokens,
        spend,
        currency: paper.tariff.currency.code().to_owned(),
    })
}
