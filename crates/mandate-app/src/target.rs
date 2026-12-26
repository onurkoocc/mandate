//! The models that a person binds: who is asked, where the data goes, and what
//! an answer costs.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use mandate_engine::Asked;
use mandate_lang::binding::model_steps;
use mandate_lang::ir::{CapabilityKind, Class};
use mandate_lang::lock::Package;
use mandate_ledger::Host as _;
use mandate_models::tariff::{Missing, Rate, Table};
use mandate_models::{Place, Profile, Runs};
use mandate_runtime::{Currency, Date, Dec, Int, Json};

use crate::home::Home;
use crate::json::{NULL, as_text, get, members, number, object, text, word};
use crate::local::RECORDED;
use crate::program::workflow;
use crate::say::{Fail, harmless_name};
use crate::session::Session;

const USUAL_LENGTH: u64 = 4096;
const LONGEST: u64 = 1_000_000;
const DAY: i64 = 24 * 60 * 60 * 1000;

/// What a person wrote for the models, by the names of the steps. The empty
/// name stands for every step that has no model of its own.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub(crate) models: BTreeMap<String, String>,
    pub(crate) endpoints: BTreeMap<String, String>,
    pub(crate) efforts: BTreeMap<String, String>,
    pub(crate) lengths: BTreeMap<String, String>,
    pub(crate) countries: BTreeMap<String, String>,
}

/// The models of a binding, and what a person has to see before.
#[derive(Debug)]
pub(crate) struct Chosen {
    pub(crate) usual: Json,
    pub(crate) by_step: BTreeMap<String, Json>,
    /// The entries of the secrets that they need.
    pub(crate) entries: Vec<String>,
    /// Where the data would go, or nothing when it surely stays here.
    pub(crate) told: String,
}

/// The highest class that a program gives to a model.
pub(crate) fn class_of(package: &Package) -> Class {
    let caps = workflow(&package.program).map(|(_, flow)| flow.caps.as_slice());
    let caps = caps.unwrap_or_default().iter();
    let classes = caps.filter_map(|cap| match &cap.kind {
        CapabilityKind::Infer { max_class } => Some(*max_class),
        _ => None,
    });
    classes.max().unwrap_or(Class::Public)
}

pub(crate) fn class_name(class: Class) -> &'static str {
    match class {
        Class::Public => "public",
        Class::Internal => "internal",
        Class::Confidential => "confidential",
        Class::Restricted => "restricted",
    }
}

/// Every model of a binding.
pub(crate) fn models(binding: &Json) -> Vec<&Json> {
    let by_step = members(get(binding, "models_by_step")).map(|(_, model)| model);
    let all = std::iter::once(get(binding, "model")).chain(by_step);
    all.filter(|model| *model != &NULL).collect()
}

/// Whether a real model stands behind a binding, and no recorded answers.
pub(crate) fn is_live(binding: &Json) -> bool {
    let mut all = models(binding).into_iter();
    all.any(|model| text(model, "provider") != RECORDED)
}

/// Whether data may leave this computer for a model.
pub(crate) fn goes_out(model: &Json) -> bool {
    let provider = text(model, "provider");
    provider != RECORDED && Profile::named(provider).is_none_or(|one| one.runs != Runs::Ollama)
}

fn no_leave(home: &Home, provider: &str, class: Class) -> Fail {
    let class = class_name(class);
    let (path, text) = match home.letting(provider, class) {
        Ok(letting) => letting,
        Err(fail) => return fail,
    };
    Fail::new(
        "egress_class",
        format!(
            "The program gives its model data up to {class}, and the settings of this computer let no such data go to {provider}. Nothing was sent. If your company allows it, a person writes this as the whole file {}: {text}",
            path.display()
        ),
    )
}

/// The rate that a person gave, as it is kept.
pub(crate) fn rate_json(rate: &Rate) -> Json {
    object([
        ("day", word(rate.day().to_string())),
        ("from", word(rate.from())),
        ("lira", word(rate.lira().to_string())),
    ])
}

pub(crate) fn rate_of(json: &Json) -> Option<Rate> {
    let lira = Dec::parse(text(json, "lira")).ok()?;
    let day = Date::parse(text(json, "day")).ok()?;
    Rate::by_hand(lira, day, text(json, "from"))
}

pub(crate) fn table() -> Result<Table, Fail> {
    Table::of_package().map_err(|_| Fail::named("price_missing"))
}

/// The name of why there is no tariff.
pub(crate) fn unpriced(missing: Missing) -> &'static str {
    match missing {
        Missing::Price => "price_missing",
        Missing::Rate => "rate_missing",
        Missing::RateOld => "rate_old",
        Missing::Currency => "price_currency",
    }
}

/// What the runs of a binding cost.
#[derive(Debug, Default)]
pub(crate) struct Prices {
    pub(crate) tariffs: Vec<Json>,
    pub(crate) notes: Vec<String>,
}

/// One model, with the entry of its secret and what a person has to know.
pub(crate) struct One {
    pub(crate) model: Json,
    pub(crate) entry: Option<String>,
    pub(crate) told: String,
}

fn place_told(place: &Place) -> String {
    let country = place.country.as_deref();
    let country = country.map_or(String::new(), |country| format!(" ({country})"));
    format!("{}{country}", place.url)
}

fn addresses(profile: &Profile) -> String {
    let all: Vec<String> = profile.endpoints.iter().map(place_told).collect();
    all.join(", ")
}

fn is_country(text: &str) -> bool {
    text.len() == 2 && text.bytes().all(|b| b.is_ascii_uppercase())
}

impl Wanted {
    fn is_empty(&self) -> bool {
        self.models.is_empty()
            && [
                &self.endpoints,
                &self.efforts,
                &self.lengths,
                &self.countries,
            ]
            .iter()
            .all(|all| all.is_empty())
    }

    /// Finds every model, and says of each what a person has to know. The only
    /// question that leaves the program is that for the list of the Ollama of
    /// this computer.
    ///
    /// # Errors
    ///
    /// What is missing or wrong, before anything is bound.
    pub(crate) fn choose(
        &self,
        session: &Session,
        package: &Package,
        has_secret: &dyn Fn(&str) -> bool,
    ) -> Result<Option<Chosen>, Fail> {
        if self.is_empty() {
            return Ok(None);
        }
        let steps = model_steps(&package.program);
        if steps.is_empty() {
            return Err(Fail::usage("The program asks no model. Leave --model out."));
        }
        let others = [
            ("endpoint", &self.endpoints),
            ("effort", &self.efforts),
            ("max-output", &self.lengths),
            ("country", &self.countries),
        ];
        for (option, all) in others {
            if let Some(step) = all.keys().find(|step| !self.models.contains_key(*step)) {
                let of = if step.is_empty() {
                    String::new()
                } else {
                    format!("{}=", harmless_name(step))
                };
                return Err(Fail::usage(format!(
                    "--{option} belongs to a model. Name it too: --model {of}PROVIDER/MODEL"
                )));
            }
        }
        let named = self.models.keys().filter(|step| !step.is_empty());
        for step in named {
            let count = steps.iter().filter(|one| *one == step).count();
            if count != 1 {
                let why = if count == 0 {
                    "The program has no step"
                } else {
                    "More than one step of the program has the name"
                };
                return Err(Fail::usage(format!(
                    "{why} {} that asks a model. Its steps are: {}",
                    harmless_name(step),
                    steps.join(", ")
                )));
            }
        }
        if !self.models.contains_key("") {
            return Err(Fail::usage(
                "Name the model of the other steps too, without a step: --model PROVIDER/MODEL",
            ));
        }
        let mut chosen = Chosen {
            usual: NULL,
            by_step: BTreeMap::new(),
            entries: Vec::new(),
            told: String::new(),
        };
        let mut told = Vec::new();
        for step in self.models.keys() {
            let one = self.one(step, session, Some(class_of(package)), has_secret)?;
            chosen.entries.extend(one.entry);
            if !one.told.is_empty() && !told.contains(&one.told) {
                told.push(one.told);
            }
            if step.is_empty() {
                chosen.usual = one.model;
            } else {
                chosen.by_step.insert(step.clone(), one.model);
            }
        }
        chosen.told = told.concat();
        Ok(Some(chosen))
    }

    /// Finds the model of one step. `class` is that of the data that would go to
    /// it, or nothing when only the questions of the exam do.
    pub(crate) fn one(
        &self,
        step: &str,
        session: &Session,
        class: Option<Class>,
        has_secret: &dyn Fn(&str) -> bool,
    ) -> Result<One, Fail> {
        let of = if step.is_empty() {
            String::new()
        } else {
            format!("{step}=")
        };
        let given = |all: &BTreeMap<String, String>| all.get(step).cloned();
        let profiles = Profile::all();
        let names: Vec<&str> = profiles.iter().map(|one| one.provider.as_str()).collect();
        let names = names.join(", ");
        let wanted = given(&self.models).unwrap_or_default();
        let Some((provider, model)) = wanted
            .split_once('/')
            .filter(|(_, model)| !model.is_empty())
        else {
            return Err(Fail::usage(format!(
                "Write --model {of}PROVIDER/MODEL. The providers are: {names}"
            )));
        };
        let Some(profile) = profiles.iter().find(|one| one.provider == provider) else {
            return Err(Fail::usage(format!(
                "There is no provider {}. The providers are: {names}",
                harmless_name(provider)
            )));
        };
        let Some(offer) = profile.offer(model) else {
            let models: Vec<&str> = profile.models.iter().map(|one| &*one.name).collect();
            return Err(Fail::usage(format!(
                "This release knows no model {} of {provider}. It knows: {}",
                harmless_name(model),
                models.join(", ")
            )));
        };
        let endpoint = match (given(&self.endpoints), profile.endpoints.as_slice()) {
            (Some(endpoint), _) => endpoint,
            (None, [only]) if !only.url.contains('*') => only.url.clone(),
            (None, _) => {
                return Err(Fail::usage(format!(
                    "The address says where the data goes. Choose one with --endpoint {of}ADDRESS: {}. A * stands for the name of your workspace.",
                    addresses(profile)
                )));
            }
        };
        let Some(place) = profile.place(&endpoint) else {
            return Err(Fail::usage(format!(
                "{} is no address of {provider}. The addresses are: {}",
                harmless_name(&endpoint),
                addresses(profile)
            )));
        };
        let destination = destination(profile, place, given(&self.countries).as_deref(), &of)?;
        let effort = given(&self.efforts);
        if let Some(effort) = effort.as_ref().filter(|one| !offer.effort.contains(one)) {
            let takes = if offer.effort.is_empty() {
                "none".to_owned()
            } else {
                offer.effort.join(", ")
            };
            return Err(Fail::usage(format!(
                "{model} does not take the effort {}. It takes: {takes}",
                harmless_name(effort)
            )));
        }
        let length = given(&self.lengths).map_or(Some(USUAL_LENGTH), |n| n.parse().ok());
        let Some(length) = length.filter(|n| (1..=LONGEST).contains(n)) else {
            return Err(Fail::usage(format!(
                "Write --max-output {of}N with the most tokens of one answer, from 1 to {LONGEST}."
            )));
        };
        let entry = format!("model.{provider}");
        let is_kept = profile.runs != Runs::Ollama && has_secret(&entry);
        if !is_kept && profile.runs == Runs::Outside {
            return Err(Fail::usage(format!(
                "Say where the key of {provider} is found: --secret {entry}=vault:NAME after secret set NAME, --secret {entry}=env:VARIABLE or --secret {entry}=file:PATH"
            )));
        }
        let goes_out = profile.runs != Runs::Ollama;
        if let Some(class) = class.filter(|_| goes_out)
            && !session.home.lets(provider, class)?
        {
            return Err(no_leave(&session.home, provider, class));
        }
        let revision = if goes_out {
            NULL
        } else {
            word(installed(session, &endpoint, model)?)
        };
        let told = if goes_out {
            facts(profile, model, &endpoint, &destination, class)
        } else {
            String::new()
        };
        Ok(One {
            model: object([
                ("destination", destination),
                ("effort", effort.map_or(NULL, word)),
                ("endpoint", word(endpoint)),
                ("max_output_tokens", number(length)),
                ("model", word(model)),
                ("provider", word(provider)),
                ("revision", revision),
                ("secret", if is_kept { word(&entry) } else { NULL }),
            ]),
            entry: is_kept.then_some(entry),
            told,
        })
    }
}

/// The company and the country of a service outside.
fn destination(
    profile: &Profile,
    place: &Place,
    given: Option<&str>,
    of: &str,
) -> Result<Json, Fail> {
    let provider = &profile.provider;
    if profile.runs != Runs::Outside {
        return match given {
            None => Ok(NULL),
            Some(_) => Err(Fail::usage(format!(
                "{provider} is a program on this computer. Leave --country out."
            ))),
        };
    }
    if given.is_some_and(|given| !is_country(given)) {
        return Err(Fail::usage(format!(
            "Write --country {of}CC with the country as two capitals, such as US."
        )));
    }
    let country = match (place.country.as_deref(), given) {
        (Some(known), Some(given)) if known != given => {
            return Err(Fail::usage(format!(
                "The pages of {provider} say {known} for this address. Leave --country out."
            )));
        }
        (Some(country), _) | (None, Some(country)) => country,
        (None, None) => {
            return Err(Fail::usage(format!(
                "The pages of {provider} do not say in which country the data is kept. Look into your contract and name it with --country {of}CC."
            )));
        }
    };
    let company = profile.company.as_deref().unwrap_or(provider);
    Ok(object([
        ("company", word(company)),
        ("country", word(country)),
    ]))
}

/// The digest that the Ollama of this computer has for a model.
fn installed(session: &Session, endpoint: &str, model: &str) -> Result<String, Fail> {
    let shown = harmless_name(model);
    session.local.revision(endpoint, model).map_err(|asked| {
        let Asked::Refused(reason) = asked else {
            return Fail::new(
                "unreachable",
                format!("No Ollama answers at {endpoint}. Start it, then give the same command again."),
            );
        };
        match reason.as_str() {
            "model_missing" => Fail::new(
                &reason,
                format!("The Ollama of this computer has no model {shown}. ollama pull {shown} fetches it."),
            ),
            "model_not_local" => Fail::new(
                &reason,
                format!("The Ollama of this computer hands {shown} on to its cloud. Nothing was bound. Choose a model that runs here."),
            ),
            _ => Fail::new(
                &reason,
                format!("What answers at {endpoint} is no Ollama that this release understands."),
            ),
        }
    })
}

/// What is known of a service, for the person who chooses it.
fn facts(
    profile: &Profile,
    model: &str,
    endpoint: &str,
    destination: &Json,
    class: Option<Class>,
) -> String {
    let what = class.map_or_else(
        || "only made-up questions go".to_owned(),
        |class| format!("data up to {} goes", class_name(class)),
    );
    let model = harmless_name(model);
    let mut told = if destination == &NULL {
        format!(
            "{model} is asked through a program on this computer, at {endpoint}. Nobody can see here whether it hands the data on to another computer, as LM Link does; {what} to it.\n"
        )
    } else {
        format!(
            "{model}: {what} to {} in {}, at {endpoint}.\n",
            text(destination, "company"),
            text(destination, "country")
        )
    };
    let read = profile.sources.iter().map(|source| source.read.as_str());
    let read = read.min().unwrap_or("an unknown day");
    let unknown = "The pages do not say.";
    for (name, fact) in [
        ("Where", &profile.place),
        ("Training", &profile.training),
        ("Kept", &profile.kept),
    ] {
        let _ = writeln!(told, "  {name}: {}", fact.as_deref().unwrap_or(unknown));
    }
    let _ = writeln!(
        told,
        "  This is what its public pages said on {read}. Your contract may say something else."
    );
    told
}

impl Session {
    pub(crate) fn today(&self) -> Result<Date, Fail> {
        let days = self.system.now().div_euclid(DAY);
        let days = Int::from_outside(&days.to_string());
        let first = Date::parse("1970-01-01");
        let today = days.and_then(|days| first.and_then(|first| first.add_days(days)));
        today.map_err(|fault| Fail::named(fault.name()))
    }

    /// Refuses a binding with a model that the settings of this computer let
    /// have no data of the class of the program.
    pub(crate) fn lets(&self, package: &Package, binding: &Json) -> Result<(), Fail> {
        let class = class_of(package);
        for model in models(binding).into_iter().filter(|one| goes_out(one)) {
            let provider = text(model, "provider");
            if !self.home.lets(provider, class)? {
                return Err(no_leave(&self.home, provider, class));
            }
        }
        Ok(())
    }

    /// That the prices of a service may have changed.
    pub(crate) fn old_prices(&self, binding: &Json) -> Result<Option<String>, Fail> {
        let mut all = models(binding).into_iter();
        let has_price = all.any(|model| get(model, "destination") != &NULL);
        let table = table()?;
        Ok((has_price && table.is_old(self.today()?)).then(|| {
            format!(
                "The prices of the model are those of {}. They may have changed, and the limit in money counts with them. A newer release has newer ones.",
                table.read_on()
            )
        }))
    }

    /// One tariff for each model of a binding, for a run that starts today.
    pub(crate) fn prices(&self, package: &Package, binding: &Json) -> Result<Prices, Fail> {
        let mut out = Prices::default();
        let spend = workflow(&package.program).and_then(|(_, flow)| flow.budget.spend.as_ref());
        let currency = spend.map_or("USD", |spend| spend.currency.as_str());
        let currency = Currency::parse(currency).map_err(|fault| Fail::named(fault.name()))?;
        let (table, today) = (table()?, self.today()?);
        let rate = self.home.rate()?.as_ref().and_then(rate_of);
        let live = models(binding).into_iter();
        for model in live.filter(|one| text(one, "provider") != RECORDED) {
            let tariff = match table.tariff(model, currency, today, rate.as_ref()) {
                Ok(tariff) => tariff,
                Err(_) if spend.is_none() => continue,
                Err(missing) => return Err(Fail::named(unpriced(missing))),
            };
            let is_estimate = currency.code() == "TRY" && get(model, "destination") != &NULL;
            if let Some(rate) = rate.as_ref().filter(|_| is_estimate) {
                let note = format!(
                    "The limit in TRY is an estimate: 1 USD = {} TRY, {} of {}, and 5% more. The service sends its bill in dollars.",
                    rate.lira(),
                    rate.from(),
                    rate.day()
                );
                if !out.notes.contains(&note) {
                    out.notes.push(note);
                }
            }
            if !out.tariffs.contains(&tariff) {
                out.tariffs.push(tariff);
            }
        }
        let name = |tariff: &Json| {
            let of = |name| as_text(get(tariff, name)).map(str::to_owned);
            (of("provider"), of("model"))
        };
        let mut names: Vec<_> = out.tariffs.iter().map(name).collect();
        names.sort();
        names.dedup();
        if names.len() < out.tariffs.len() {
            return Err(Fail::named("two_tariffs"));
        }
        out.notes.extend(self.old_prices(binding)?);
        Ok(out)
    }
}
