use std::collections::BTreeMap;
use std::fmt;

use mandate_lang::canonical::raw_digest;
use mandate_net::errand::Target;
use mandate_runtime::Json;

use super::questions::{Questions, set_digest};
use super::{CONTRACT, WORK};
use crate::exam::{bodies, target};
use crate::fields::{Fields, text};
use crate::profile::{Profile, Revision, Schema};

const FORMAT: &str = "mandate/qualification/1.0";
/// It goes up when this crate reads the answers of a service in another way.
/// What it sends is in the digest of the requests.
const ADAPTER: &str = "1";
const DAY: i64 = 86_400_000;
/// The days for which an exam counts when nothing shows the revision of the
/// model, so that it may change without a sign.
const DAYS_UNSEEN: i64 = 30;

/// Everything that an answer depends on. When a part of it changes, the exam
/// counts no longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The service.
    pub provider: String,
    /// The address.
    pub endpoint: String,
    /// The model.
    pub model: String,
    /// The revision, or `None` when the service shows none.
    pub revision: Option<String>,
    /// The effort that is sent.
    pub effort: Option<String>,
    /// The most tokens of an answer.
    pub max_output_tokens: u32,
    /// How the service takes the schema: `strict`, `shown` or `both`.
    pub schema: String,
    /// The version of what reads the answers.
    pub adapter: String,
    /// The digest of the requests as this build writes them, without the key.
    pub requests: String,
    /// The digest of the set of questions with its key.
    pub questions: String,
}

impl Identity {
    /// The identity of a model that a binding names. `None` when no question
    /// can be put to it.
    #[must_use]
    pub fn of(model: &Json) -> Option<Identity> {
        let revision = text(model, "revision").map(str::to_owned);
        Identity::with(&target(model)?, revision)
    }

    pub(super) fn with(target: &Target, revision: Option<String>) -> Option<Identity> {
        let profile = Profile::named(target.provider())?;
        let default = profile.offer(target.model())?.default.clone();
        let mut requests = String::new();
        for body in bodies::<Questions>(target)? {
            requests.push_str(raw_digest(&body).as_str());
        }
        let schema = match profile.schema {
            Schema::Strict => "strict",
            Schema::Shown => "shown",
            Schema::Both => "both",
        };
        Some(Identity {
            provider: target.provider().to_owned(),
            endpoint: target.endpoint().to_owned(),
            model: target.model().to_owned(),
            revision,
            effort: target.effort().map(str::to_owned).or(default),
            max_output_tokens: target.most_output(),
            schema: schema.to_owned(),
            adapter: ADAPTER.to_owned(),
            requests: raw_digest(requests.as_bytes()).to_string(),
            questions: set_digest(),
        })
    }

    /// The first part in which another identity differs.
    fn differs(&self, other: &Identity) -> Option<&'static str> {
        let parts = [
            ("provider", self.provider == other.provider),
            ("endpoint", self.endpoint == other.endpoint),
            ("model", self.model == other.model),
            ("revision", self.revision == other.revision),
            ("effort", self.effort == other.effort),
            (
                "max_output_tokens",
                self.max_output_tokens == other.max_output_tokens,
            ),
            ("schema", self.schema == other.schema),
            ("adapter", self.adapter == other.adapter),
            ("questions", self.questions == other.questions),
            ("requests", self.requests == other.requests),
        ];
        let first = parts.into_iter().find(|(_, is_same)| !is_same);
        first.map(|(name, _)| name)
    }

    fn json(&self) -> Json {
        let word = |said: &str| Json::Text(said.to_owned());
        let maybe = |said: &Option<String>| said.as_deref().map_or(Json::Null, word);
        object([
            ("adapter", word(&self.adapter)),
            ("effort", maybe(&self.effort)),
            ("endpoint", word(&self.endpoint)),
            ("max_output_tokens", number(self.max_output_tokens)),
            ("model", word(&self.model)),
            ("provider", word(&self.provider)),
            ("questions", word(&self.questions)),
            ("requests", word(&self.requests)),
            ("revision", maybe(&self.revision)),
            ("schema", word(&self.schema)),
        ])
    }

    fn read(json: Json) -> Result<Identity, String> {
        let mut fields = Fields::of(json, "identity")?;
        let identity = Identity {
            provider: fields.text("provider")?,
            endpoint: fields.text("endpoint")?,
            model: fields.text("model")?,
            revision: fields.maybe("revision")?,
            effort: fields.maybe("effort")?,
            max_output_tokens: fields.number("max_output_tokens")?,
            schema: fields.text("schema")?,
            adapter: fields.text("adapter")?,
            requests: fields.text("requests")?,
            questions: fields.text("questions")?,
        };
        fields.done()?;
        Ok(identity)
    }
}

/// One thing that was not as it has to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What the exam calls it: the name of a question of the contract,
    /// `no_usage`, `no_revision`, `wrong_value`, `blank_value` or `no_answer`.
    pub name: String,
    /// The question it was first seen at.
    pub question: String,
    /// The fields that were wrong or blank.
    pub fields: Vec<String>,
    /// Why an answer was none, by the names of the engine.
    pub fault: Option<String>,
}

/// How the exam went, in numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// The questions of the contract that were answered as they have to be.
    pub contract: u32,
    /// The invoices that were asked about.
    pub invoices: u32,
    /// The invoices with a value that is not that of the page.
    pub wrong: u32,
    /// The invoices without a wrong value that have a blank in the place of a
    /// value, or no answer.
    pub open: u32,
}

/// What came of an exam. It is a file of this computer and no permanent format
/// of Mandate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Who was examined.
    pub identity: Identity,
    /// When, in milliseconds since 1970.
    pub at: i64,
    /// The numbers.
    pub counts: Counts,
    /// All that was not as it has to be.
    pub failures: Vec<Failure>,
    /// The tokens that the service said it counted.
    pub tokens: u64,
    /// What it cost at most, in millionths of the currency.
    pub spend: u64,
    /// The currency of the tariff.
    pub currency: String,
}

fn number(n: impl fmt::Display) -> Json {
    Json::Number(n.to_string())
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    let members = members.map(|(name, value)| (name.to_owned(), value));
    Json::Object(BTreeMap::from(members))
}

fn words(all: &[String]) -> Json {
    Json::List(all.iter().cloned().map(Json::Text).collect())
}

fn failure(json: Json) -> Result<Failure, String> {
    let mut fields = Fields::of(json, "failures")?;
    let failure = Failure {
        name: fields.text("name")?,
        question: fields.text("question")?,
        fields: fields.texts("fields")?,
        fault: fields.maybe("fault")?,
    };
    fields.done()?;
    Ok(failure)
}

impl Record {
    /// Why the model did not pass, by names, or nothing when it passed.
    #[must_use]
    pub fn reasons(&self) -> Vec<String> {
        let whole = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let counts = &self.counts;
        let mut reasons: Vec<String> = Vec::new();
        for failure in &self.failures {
            let of_work = ["blank_value", "no_answer", "wrong_value"];
            if !of_work.contains(&failure.name.as_str()) && !reasons.contains(&failure.name) {
                reasons.push(failure.name.clone());
            }
        }
        if counts.contract != whole(CONTRACT) && reasons.is_empty() {
            reasons.push("contract".to_owned());
        }
        if counts.wrong > 0 {
            reasons.push("wrong_value".to_owned());
        }
        if counts.open.saturating_mul(10) > whole(WORK) {
            reasons.push("too_many_blanks".to_owned());
        }
        if counts.invoices != whole(WORK) && reasons.is_empty() {
            reasons.push("work".to_owned());
        }
        reasons
    }

    /// Whether the model passed.
    #[must_use]
    pub fn is_passed(&self) -> bool {
        self.reasons().is_empty()
    }

    /// The record as a document.
    #[must_use]
    pub fn json(&self) -> Json {
        let word = |said: &str| Json::Text(said.to_owned());
        let failures = self.failures.iter().map(|failure| {
            object([
                ("fault", failure.fault.as_deref().map_or(Json::Null, word)),
                ("fields", words(&failure.fields)),
                ("name", word(&failure.name)),
                ("question", word(&failure.question)),
            ])
        });
        let counts = &self.counts;
        object([
            ("at", number(self.at)),
            (
                "counts",
                object([
                    ("contract", number(counts.contract)),
                    ("invoices", number(counts.invoices)),
                    ("open", number(counts.open)),
                    ("wrong", number(counts.wrong)),
                ]),
            ),
            ("currency", word(&self.currency)),
            ("failures", Json::List(failures.collect())),
            ("format", word(FORMAT)),
            ("identity", self.identity.json()),
            ("reasons", words(&self.reasons())),
            ("spend_millionths", number(self.spend)),
            ("tokens", number(self.tokens)),
        ])
    }

    /// Reads a record.
    ///
    /// # Errors
    ///
    /// The name of a field that is missing, unknown or wrong, or `reasons` when
    /// they are not those of the numbers.
    pub fn read(bytes: &[u8]) -> Result<Record, String> {
        let json = Json::read(bytes).map_err(|fault| fault.name().to_owned())?;
        let mut fields = Fields::of(json, "the record")?;
        fields.one_of("format", &[(FORMAT, ())])?;
        let mut counts = Fields::of(fields.take("counts")?, "counts")?;
        let record = Record {
            identity: Identity::read(fields.take("identity")?)?,
            at: fields.number("at")?,
            counts: Counts {
                contract: counts.number("contract")?,
                invoices: counts.number("invoices")?,
                wrong: counts.number("wrong")?,
                open: counts.number("open")?,
            },
            failures: fields
                .list("failures")?
                .into_iter()
                .map(failure)
                .collect::<Result<_, _>>()?,
            tokens: fields.number("tokens")?,
            spend: fields.number("spend_millionths")?,
            currency: fields.text("currency")?,
        };
        counts.done()?;
        if fields.texts("reasons")? != record.reasons() {
            return Err("reasons of the record are wrong".to_owned());
        }
        fields.done()?;
        Ok(record)
    }

    /// Whether this is an exam of a model. One that was failed without seeing a
    /// revision counts against every revision of its model.
    fn is_of(&self, identity: &Identity) -> bool {
        if self.identity.revision.is_some() || self.is_passed() {
            return self.identity == *identity;
        }
        let unseen = Identity {
            revision: None,
            ..identity.clone()
        };
        self.identity == unseen
    }

    /// Whether the exam is too old at a time to count, which it can only be when
    /// nothing shows the revision.
    fn is_old(&self, now: i64) -> bool {
        let is_unseen = self.identity.revision.is_none();
        let age = now.saturating_sub(self.at);
        is_unseen && !(0..=DAYS_UNSEEN.saturating_mul(DAY)).contains(&age)
    }
}

/// Why a model may not be asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It sat no exam on this computer.
    Never,
    /// It did not pass, for these reasons.
    Failed(Vec<String>),
    /// This part of it is not what was examined.
    Changed(&'static str),
    /// The service shows a revision, and the binding names none.
    Unnamed,
    /// Nothing shows its revision, and the exam is more than 30 days old.
    Old,
}

/// The refusal of a model that has no exam behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The service.
    pub provider: String,
    /// The model.
    pub model: String,
    /// Why.
    pub why: Why,
}

impl Refusal {
    /// The name of every such refusal.
    pub const NAME: &'static str = "model_not_qualified";
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Refusal {
            provider, model, ..
        } = self;
        write!(f, "{}: {model} of {provider} ", Refusal::NAME)?;
        match &self.why {
            Why::Never => write!(f, "sat no exam on this computer"),
            Why::Failed(names) => write!(f, "did not pass its exam: {}", names.join(", ")),
            Why::Changed(part) => write!(f, "was examined with another {part}"),
            Why::Unnamed => write!(f, "is bound without the revision that was examined"),
            Why::Old => write!(
                f,
                "shows no revision, and its exam is more than {DAYS_UNSEEN} days old"
            ),
        }
    }
}

/// The exam that lets a run ask a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Qualified<'r> {
    /// The record of the exam.
    pub record: &'r Record,
    /// How many exams the same model failed before it. A person has to see the
    /// number when it is not 0: a model that sits often enough passes by luck.
    pub failed_before: usize,
}

/// The exam that lets a run ask the model of a binding, which is the newest one
/// of that very model.
///
/// # Errors
///
/// The [`Refusal`], when there is none.
pub fn qualified<'r>(
    records: &'r [Record],
    model: &Json,
    now: i64,
) -> Result<Qualified<'r>, Refusal> {
    let said = |name| text(model, name).unwrap_or_default().to_owned();
    let (provider, name) = (said("provider"), said("model"));
    let refused = |why| Refusal {
        provider: provider.clone(),
        model: name.clone(),
        why,
    };
    let identity = Identity::of(model).ok_or_else(|| refused(Why::Never))?;
    let newest = |is_it: &dyn Fn(&&Record) -> bool| {
        records.iter().filter(is_it).max_by_key(|record| record.at)
    };
    let Some(record) = newest(&|record| record.is_of(&identity)) else {
        let near =
            newest(&|record| record.identity.provider == provider && record.identity.model == name);
        let why = match near.and_then(|near| identity.differs(&near.identity)) {
            Some("revision") if identity.revision.is_none() => Why::Unnamed,
            Some(part) => Why::Changed(part),
            None => Why::Never,
        };
        return Err(refused(why));
    };
    let shows = Profile::named(&provider).map(|profile| profile.revision);
    if identity.revision.is_none() && shows != Some(Revision::None) {
        return Err(refused(Why::Unnamed));
    }
    let reasons = record.reasons();
    if !reasons.is_empty() {
        return Err(refused(Why::Failed(reasons)));
    }
    if record.is_old(now) {
        return Err(refused(Why::Old));
    }
    let failed = |other: &&Record| other.is_of(&identity) && !other.is_passed();
    Ok(Qualified {
        record,
        failed_before: records.iter().filter(failed).count(),
    })
}
