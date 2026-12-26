//! The exam of a model at a terminal, and that a model without one is neither
//! bound nor asked.

use std::fmt::Write as _;

use mandate_ledger::Host as _;
use mandate_models::Profile;
use mandate_models::qualify::{
    CONTRACT, Exam, Identity, MOST_WRONG_PERCENT, Record, Unfinished, WORK, Why, qualified,
};
use mandate_net::errand::Said;
use mandate_runtime::{Currency, Dec, Json, Money};

use crate::home::{Home, hex, put, random};
use crate::json::{NULL, as_text, get, members, object, text, word};
use crate::local::RECORDED;
use crate::say::{Fail, code, harmless_name, quoted, sentence};
use crate::session::Session;
use crate::target::{Wanted, models, rate_of, table, unpriced};
use crate::terminal::{agree_to, tell};

const BEGUN: &str = "mandate/exam-begun/1.0";

/// An exam that came to no result.
struct Open {
    provider: String,
    model: String,
    endpoint: String,
}

/// The exams of this computer.
pub(crate) struct Exams {
    records: Vec<Record>,
    open: Vec<Open>,
}

fn begun(model: &Json, reason: &str) -> Json {
    object([
        ("endpoint", get(model, "endpoint").clone()),
        ("format", word(BEGUN)),
        ("model", get(model, "model").clone()),
        ("provider", get(model, "provider").clone()),
        ("reason", word(reason)),
    ])
}

fn with(model: &Json, revision: Json) -> Json {
    let mut model = model.clone();
    if let Json::Object(all) = &mut model {
        all.insert("revision".to_owned(), revision);
    }
    model
}

impl Home {
    pub(crate) fn exams(&self) -> Result<Exams, Fail> {
        let folder = self.place("exams");
        let mut exams = Exams {
            records: Vec::new(),
            open: Vec::new(),
        };
        let entries =
            std::fs::read_dir(&folder).map_err(|e| Fail::storage(folder.display(), &e))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|kind| kind != "json") {
                continue;
            }
            let bytes = std::fs::read(&path).map_err(|e| Fail::storage(path.display(), &e))?;
            let json = Json::read(&bytes).unwrap_or(NULL);
            if text(&json, "format") == BEGUN {
                exams.open.push(Open {
                    provider: text(&json, "provider").to_owned(),
                    model: text(&json, "model").to_owned(),
                    endpoint: text(&json, "endpoint").to_owned(),
                });
                continue;
            }
            let record = Record::read(&bytes).map_err(|what| {
                let told = format!("{} is no record of an exam: {what}.", path.display());
                Fail::new("damaged", told)
            })?;
            exams.records.push(record);
        }
        Ok(exams)
    }
}

/// The words with which a person puts the exam to a model.
fn command(model: &Json) -> String {
    let mut said = format!(
        "mandate qualify {} --endpoint {}",
        quoted(&format!(
            "{}/{}",
            text(model, "provider"),
            text(model, "model")
        )),
        quoted(text(model, "endpoint"))
    );
    if let Some(effort) = as_text(get(model, "effort")) {
        let _ = write!(said, " --effort {effort}");
    }
    if let Json::Number(most) = get(model, "max_output_tokens") {
        let _ = write!(said, " --max-output {most}");
    }
    harmless_name(&said)
}

fn faults(names: &[String]) -> String {
    let one = |name: &String| format!("\n  {name}: {}", sentence(name));
    names.iter().map(one).collect()
}

/// How often a model failed or came to no end before.
fn counted(failed: usize, open: usize) -> Option<String> {
    let exams = |n: usize| if n == 1 { "exam" } else { "exams" };
    let told = match (failed, open) {
        (0, 0) => return None,
        (failed, 0) => format!("failed {failed} {} before this one", exams(failed)),
        (0, open) => format!("began {open} {} that ended without a result", exams(open)),
        (failed, open) => format!(
            "failed {failed} {} before this one, and {open} ended without a result",
            exams(failed)
        ),
    };
    Some(format!(
        "{told}. The questions are the same each time, so a model that sits often enough passes by luck."
    ))
}

impl Exams {
    fn open_of(&self, model: &Json) -> usize {
        let is_it = |one: &&Open| {
            one.provider == text(model, "provider")
                && one.model == text(model, "model")
                && one.endpoint == text(model, "endpoint")
        };
        self.open.iter().filter(is_it).count()
    }

    /// The model with the revision that its newest exam saw, where the binding
    /// has none and the service shows one.
    pub(crate) fn with_revision(&self, model: &Json) -> Json {
        if get(model, "revision") != &NULL {
            return model.clone();
        }
        let of_model = |record: &&Record| {
            let revision = record.identity.revision.clone().map_or(NULL, word);
            Identity::of(&with(model, revision)).as_ref() == Some(&record.identity)
        };
        let newest = self
            .records
            .iter()
            .filter(of_model)
            .max_by_key(|one| one.at);
        let revision = newest.and_then(|record| record.identity.revision.clone());
        with(model, revision.map_or(NULL, word))
    }

    /// Lets every model of a binding pass that has an exam behind it, and says
    /// what a person should know of it.
    pub(crate) fn hold(&self, binding: &Json, now: i64) -> Result<Vec<String>, Fail> {
        let mut told = Vec::new();
        let all = models(binding).into_iter();
        for model in all.filter(|one| text(one, "provider") != RECORDED) {
            let name = harmless_name(text(model, "model"));
            match qualified(&self.records, model, now) {
                Err(refusal) => {
                    let why = match &refusal.why {
                        Why::Never => "sat no exam on this computer.".to_owned(),
                        Why::Failed(names) => {
                            format!("did not pass its exam on this computer:{}", faults(names))
                        }
                        Why::Changed(part) => format!(
                            "sat its exam with another {}, so that exam does not count.",
                            part.replace('_', " ")
                        ),
                        Why::Unnamed => {
                            "is bound without the revision that sat the exam. Bind it again after the exam.".to_owned()
                        }
                        Why::Old => "shows no revision, and its exam is more than 30 days old.".to_owned(),
                    };
                    return Err(Fail::new(
                        "model_not_qualified",
                        format!(
                            "{name} of {} {why}\nNothing was asked. A person puts the exam to it in a terminal: {}",
                            text(model, "provider"),
                            command(model)
                        ),
                    ));
                }
                Ok(passed) => {
                    let counted = counted(passed.failed_before, self.open_of(model));
                    let note = counted.map(|counted| format!("{name} {counted}"));
                    told.extend(note.filter(|note| !told.contains(note)));
                }
            }
        }
        Ok(told)
    }
}

fn money(millionths: u64, currency: &str) -> String {
    let amount = Dec::new(i128::from(millionths), 6);
    amount.map_or_else(|_| String::new(), |amount| format!("{amount} {currency}"))
}

fn ended(unfinished: &Unfinished, currency: &str) -> Fail {
    let why = match unfinished.reason.as_str() {
        "stopped" => "It was stopped.".to_owned(),
        reason => sentence(reason)
            .replace("go on with `resume`", "start the exam again")
            .replace("Go on later with `resume`", "Start the exam again later"),
    };
    let told = format!(
        "The exam came to no result at the question {}. {why} It may have cost up to {}. It is counted among the exams of the model.",
        unfinished.question,
        money(unfinished.spend, currency)
    );
    Fail {
        code: code::FAILED,
        ..Fail::new(&unfinished.reason, told)
    }
}

impl Session {
    fn tariff_of(&self, model: &Json, currency: Currency) -> Result<Json, Fail> {
        let rate = self.home.rate()?.as_ref().and_then(rate_of);
        let found = table()?.tariff(model, currency, self.today()?, rate.as_ref());
        found.map_err(|missing| Fail::named(unpriced(missing)))
    }

    /// Puts the exam to a model, after a person read where it goes and what it
    /// can cost. Gives what to say and whether the model passed.
    pub(crate) fn examine(
        &self,
        wanted: &Wanted,
        limit: Option<Money>,
        place: Option<&str>,
    ) -> Result<(String, Record), Fail> {
        let kept = |entry: &str| {
            place.is_some() || self.home.secret_place(entry).is_ok_and(|at| !at.is_empty())
        };
        let one = wanted.one("", self, None, &kept)?;
        let model = one.model;
        let currency = limit.map_or_else(|| Currency::parse("USD"), |limit| Ok(limit.currency()));
        let currency = currency.map_err(|fault| Fail::named(fault.name()))?;
        let tariff = self.tariff_of(&model, currency)?;
        let needs_limit = Profile::named(text(&model, "provider"))
            .is_none_or(|profile| profile.runs == mandate_models::Runs::Outside);
        let least = Money::new(Dec::ZERO, currency).ok();
        let priced = Exam::of(&model, &tariff, if needs_limit { least } else { None });
        let most = priced.map_err(Fail::named)?.most();
        let limit = match limit {
            None if needs_limit => {
                return Err(Fail::usage(format!(
                    "Say how much the exam may cost: --limit \"AMOUNT {0}\". It costs at most {1} when each question is asked once.",
                    currency.code(),
                    money(most, currency.code())
                )));
            }
            Some(limit) if needs_limit => {
                let covers = Dec::new(i128::from(most), 6).is_ok_and(|most| most <= limit.amount());
                if !covers {
                    return Err(Fail::usage(format!(
                        "The exam costs at most {} when each question is asked once, so a lower limit may stop it before its end. Give a higher --limit.",
                        money(most, currency.code())
                    )));
                }
                Some(limit)
            }
            _ => None,
        };
        let exam = Exam::of(&model, &tariff, limit).map_err(Fail::named)?;
        let all = CONTRACT.saturating_add(WORK);
        let mut refused = None;
        let leave = exam.after_a_person_said(|target, ceiling| {
            let cost = ceiling.spend().map_or_else(
                || "It costs nothing.".to_owned(),
                |spend| {
                    format!(
                        "It may cost at most {spend}; when each question is asked once, at most {}.",
                        money(most, currency.code())
                    )
                },
            );
            let told = format!(
                "The exam of {} puts {all} made-up questions to {}. No document of yours is among them. When the service is busy a question is asked again, so there are {all} requests as a rule and {} at most. {cost}\n{}",
                harmless_name(target.model()),
                harmless_name(target.endpoint()),
                ceiling.requests(),
                one.told
            );
            match agree_to(&told, "put the exam to it") {
                Ok(()) => Said::Yes,
                Err(fail) => {
                    refused = Some(fail);
                    Said::No
                }
            }
        });
        let Some(leave) = leave else {
            return Err(refused.unwrap_or_else(|| Fail::named("spend_limit")));
        };
        let secret = match &one.entry {
            Some(entry) => {
                if let Some(place) = place {
                    self.home.secret_from(entry, place)?;
                    self.home.save_secret(entry, place)?;
                }
                Some(self.home.secret(entry)?)
            }
            None => None,
        };
        let models = self.local.models()?;
        let name = format!("{:015}-{}.json", self.system.now(), hex(&random::<4>()?));
        let at = self.home.place("exams").join(name);
        put(&at, begun(&model, "stopped").to_canonical().as_bytes())?;
        let wait = |ms: i64| {
            std::thread::sleep(std::time::Duration::from_millis(ms.unsigned_abs()));
            true
        };
        let mut seen = |seen: mandate_models::qualify::Seen| {
            if seen.done.is_multiple_of(12) || seen.done == seen.of {
                let _ = tell(&format!("{} of {} questions\n", seen.done, seen.of));
            }
        };
        let now = self.system.now();
        let came = leave.sit(models, secret.as_deref(), now, &wait, &mut seen);
        self.local.note_root(models);
        let record = came.map_err(|unfinished| {
            let kept = begun(&model, &unfinished.reason).to_canonical();
            let _ = put(&at, kept.as_bytes());
            ended(&unfinished, currency.code())
        })?;
        put(&at, record.json().to_canonical().as_bytes())?;
        Ok((self.result(&model, &record)?, record))
    }

    fn result(&self, model: &Json, record: &Record) -> Result<String, Fail> {
        let name = harmless_name(text(model, "model"));
        let mut told = format!(
            "\nIt cost at most {}.\n",
            money(record.spend, &record.currency)
        );
        if !record.is_passed() {
            let _ = writeln!(
                told,
                "{name} did not pass:{}\nIt is not bound. Choose another model, or a higher --effort or --max-output, and put the exam to it.",
                faults(&record.reasons())
            );
            return Ok(told);
        }
        let _ = writeln!(
            told,
            "{name} passed: {} of {CONTRACT} questions of the contract, and {} invoices without a wrong value. On such invoices it is wrong in at most {MOST_WRONG_PERCENT} of 100, with a confidence of 95%. It says nothing about other documents, and the questions are public, so a model may have learned them.",
            record.counts.contract, record.counts.invoices
        );
        let exams = self.home.exams()?;
        let bound = exams.with_revision(model);
        for note in exams.hold(&object([("model", bound)]), self.system.now())? {
            let _ = writeln!(told, "{note}");
        }
        Ok(told)
    }

    /// Refuses a binding with a model that has no exam behind it.
    pub(crate) fn hold_exams(&self, binding: &Json) -> Result<Vec<String>, Fail> {
        self.home.exams()?.hold(binding, self.system.now())
    }

    /// Names the revision that was examined, for every model that has none.
    pub(crate) fn name_revisions(
        &self,
        usual: &mut Json,
        by_step: &mut std::collections::BTreeMap<String, Json>,
    ) -> Result<(), Fail> {
        let exams = self.home.exams()?;
        for model in std::iter::once(usual).chain(by_step.values_mut()) {
            if members(model).next().is_some() {
                *model = exams.with_revision(model);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use mandate_models::QuestionSet as _;
    use mandate_models::qualify::Questions;
    use mandate_runtime::Json;

    use crate::json::text;
    use crate::reasons::known;

    #[test]
    fn every_name_of_the_exam_has_a_sentence() {
        let Json::List(all) = Json::read_outside(Questions::TEXT.as_bytes()).unwrap() else {
            panic!("the questions are no list");
        };
        let of_questions = all
            .iter()
            .filter(|one| text(one, "part") == "contract")
            .map(|one| text(one, "name"));
        let others = [
            "blank_value",
            "contract",
            "model_busy",
            "no_answer",
            "no_revision",
            "no_usage",
            "spend_limit",
            "too_many_blanks",
            "work",
            "wrong_value",
        ];
        let names: Vec<&str> = of_questions.chain(others).collect();
        assert_eq!(names.len(), 22);
        let left: Vec<&&str> = names.iter().filter(|name| known(name).is_none()).collect();
        assert!(left.is_empty(), "no sentence: {left:?}");
    }
}
