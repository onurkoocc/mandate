use std::collections::BTreeMap;

use mandate_runtime::Json;

use crate::fields::Fields;

/// Every profile, in the order of the names.
const ALL: [&str; 9] = [
    include_str!("../profiles/anthropic.json"),
    include_str!("../profiles/deepseek.json"),
    include_str!("../profiles/gemini.json"),
    include_str!("../profiles/kimi.json"),
    include_str!("../profiles/lmstudio.json"),
    include_str!("../profiles/muse.json"),
    include_str!("../profiles/ollama.json"),
    include_str!("../profiles/openai.json"),
    include_str!("../profiles/qwen.json"),
];

/// How a service is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// Messages of Anthropic.
    Messages,
    /// Chat Completions of OpenAI.
    Chat,
}

/// Where the model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// At a service outside.
    Outside,
    /// On this computer, which the list of Ollama shows before and after each
    /// call.
    Ollama,
    /// The program is on this computer, but it may hand the question to
    /// another one, and nothing shows it. A person has to treat it as a
    /// service outside. An Ollama is refused here.
    Unproven,
}

/// How a service takes the schema of the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Schema {
    /// It keeps the answer to the schema.
    Strict,
    /// It promises JSON alone, so the schema stands in the text.
    Shown,
    /// It keeps the answer to the schema and does not show it to the model, so
    /// the schema stands in the text too.
    Both,
}

/// What shows the revision that answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revision {
    /// The answer names it.
    Answer,
    /// The digest in the list of Ollama.
    Digest,
    /// Nothing.
    None,
}

/// What an error means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The service has no room now.
    Busy,
    /// There is no money, or a limit of spending is reached.
    Credit,
    /// The key does not open it.
    Key,
    /// It may have been carried out.
    Lost,
    /// The model is not there for this account.
    Missing,
    /// The service will not read this text.
    Refused,
    /// The request is wrong.
    Request,
}

/// An address of a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The address. A `*` stands for one name of the customer.
    pub url: String,
    /// What the prices are multiplied by there.
    pub factor: String,
    /// The country, or `EU`, where content is kept, when the pages say it.
    pub country: Option<String>,
}

/// A model of a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Its name, or `*` for every one.
    pub name: String,
    /// The efforts that it takes.
    pub effort: Vec<String>,
    /// The effort that is sent when the binding names none.
    pub default: Option<String>,
}

/// A page that the facts of a profile were read on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Its address.
    pub url: String,
    /// The day, as `2026-12-25`.
    pub read: String,
}

/// What is known of one service. It is data with a date, not a promise of the
/// service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The `provider` of a binding.
    pub provider: String,
    /// Who runs it.
    pub company: Option<String>,
    /// How it is asked.
    pub protocol: Protocol,
    /// Where the model runs.
    pub runs: Runs,
    /// Its addresses.
    pub endpoints: Vec<Place>,
    /// How it takes the schema.
    pub schema: Schema,
    /// The field that limits the tokens of the answer.
    pub limit: String,
    /// What every request has besides.
    pub body: BTreeMap<String, Json>,
    /// Its models.
    pub models: Vec<Offer>,
    /// What shows the revision.
    pub revision: Revision,
    /// What an error means by its code.
    pub codes: BTreeMap<String, Outcome>,
    /// What an error means by its status, when its code is not known.
    pub statuses: BTreeMap<String, Outcome>,
    /// What an error means by the start of its message.
    pub messages: BTreeMap<String, Outcome>,
    /// The tokens of a request that its prompt, its schema and its row do not
    /// account for, at most.
    pub share: i64,
    /// Whether content is used to train models.
    pub training: Option<String>,
    /// How long content is kept.
    pub kept: Option<String>,
    /// Where content is kept and worked on.
    pub place: Option<String>,
    /// The pages that all this was read on.
    pub sources: Vec<Source>,
    /// What none of the pages says.
    pub unread: Vec<String>,
}

type Result<T> = std::result::Result<T, String>;

const OUTCOMES: [(&str, Outcome); 7] = [
    ("busy", Outcome::Busy),
    ("credit", Outcome::Credit),
    ("key", Outcome::Key),
    ("lost", Outcome::Lost),
    ("missing", Outcome::Missing),
    ("refused", Outcome::Refused),
    ("request", Outcome::Request),
];

/// The end of a name whose use permits training on what is sent.
const CONTRIBUTOR: &str = "-contributor";

fn outcomes(fields: &mut Fields, name: &str) -> Result<BTreeMap<String, Outcome>> {
    let mut members = Fields::of(Json::Object(fields.members(name)?), name)?;
    let codes = members.names();
    let read = codes.into_iter().map(|code| {
        let outcome = members.one_of(&code, &OUTCOMES)?;
        Ok((code, outcome))
    });
    read.collect()
}

fn place(json: Json) -> Result<Place> {
    let mut fields = Fields::of(json, "endpoints")?;
    let place = Place {
        url: fields.text("url")?,
        factor: fields.text("factor")?,
        country: fields.maybe("country")?,
    };
    fields.done()?;
    Ok(place)
}

fn offer(json: Json) -> Result<Offer> {
    let mut fields = Fields::of(json, "models")?;
    let offer = Offer {
        name: fields.text("name")?,
        effort: fields.texts("effort")?,
        default: fields.maybe("default")?,
    };
    fields.done()?;
    if offer.name.ends_with(CONTRIBUTOR) {
        return Err(format!("{} lets the service train on content", offer.name));
    }
    if let Some(default) = &offer.default
        && !offer.effort.contains(default)
    {
        return Err(format!("default of {} is no effort of it", offer.name));
    }
    Ok(offer)
}

fn source(json: Json) -> Result<Source> {
    let mut fields = Fields::of(json, "sources")?;
    let source = Source {
        url: fields.text("url")?,
        read: fields.text("read")?,
    };
    fields.done()?;
    Ok(source)
}

fn each<T>(items: Vec<Json>, read: impl Fn(Json) -> Result<T>) -> Result<Vec<T>> {
    items.into_iter().map(read).collect()
}

impl Profile {
    /// The profiles of this package, in the order of their names.
    #[must_use]
    pub fn all() -> Vec<Profile> {
        let read = ALL.iter().map(|text| Profile::read(text.as_bytes()));
        read.filter_map(Result::ok).collect()
    }

    /// The profile of a provider.
    #[must_use]
    pub fn named(provider: &str) -> Option<Profile> {
        Profile::all()
            .into_iter()
            .find(|profile| profile.provider == provider)
    }

    /// Reads a profile.
    ///
    /// # Errors
    ///
    /// The name of a field that is missing, unknown or wrong.
    pub fn read(bytes: &[u8]) -> Result<Profile> {
        let json = Json::read(bytes).map_err(|fault| fault.name().to_owned())?;
        let mut fields = Fields::of(json, "the profile")?;
        let profile = Profile {
            provider: fields.text("provider")?,
            company: fields.maybe("company")?,
            protocol: fields.one_of(
                "protocol",
                &[("chat", Protocol::Chat), ("messages", Protocol::Messages)],
            )?,
            runs: fields.one_of(
                "runs",
                &[
                    ("ollama", Runs::Ollama),
                    ("outside", Runs::Outside),
                    ("unproven", Runs::Unproven),
                ],
            )?,
            endpoints: each(fields.list("endpoints")?, place)?,
            schema: fields.one_of(
                "schema",
                &[
                    ("both", Schema::Both),
                    ("shown", Schema::Shown),
                    ("strict", Schema::Strict),
                ],
            )?,
            limit: fields.text("limit")?,
            body: fields.members("body")?,
            models: each(fields.list("models")?, offer)?,
            revision: fields.one_of(
                "revision",
                &[
                    ("answer", Revision::Answer),
                    ("digest", Revision::Digest),
                    ("none", Revision::None),
                ],
            )?,
            codes: outcomes(&mut fields, "codes")?,
            statuses: outcomes(&mut fields, "statuses")?,
            messages: outcomes(&mut fields, "messages")?,
            share: fields.number("share")?,
            training: fields.maybe("training")?,
            kept: fields.maybe("kept")?,
            place: fields.maybe("place")?,
            sources: each(fields.list("sources")?, source)?,
            unread: fields.texts("unread")?,
        };
        fields.done()?;
        Ok(profile)
    }

    /// The address of this profile that an endpoint of a binding is. A program
    /// of this computer may listen at any port.
    #[must_use]
    pub fn place(&self, endpoint: &str) -> Option<&Place> {
        let endpoint = endpoint.strip_suffix('/').unwrap_or(endpoint);
        self.endpoints.iter().find(|place| match self.runs {
            Runs::Outside => is_at(&place.url, endpoint),
            Runs::Ollama | Runs::Unproven => is_here(&place.url, endpoint),
        })
    }

    /// The model of this name.
    #[must_use]
    pub fn offer(&self, model: &str) -> Option<&Offer> {
        let mut offers = self.models.iter();
        offers.find(|offer| offer.name == "*" || offer.name == model)
    }
}

fn is_at(url: &str, endpoint: &str) -> bool {
    let Some((before, after)) = url.split_once('*') else {
        return url == endpoint;
    };
    let name = endpoint
        .strip_prefix(before)
        .and_then(|rest| rest.strip_suffix(after));
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    name.is_some_and(|name| !name.is_empty() && name.bytes().all(plain))
}

fn is_here(url: &str, endpoint: &str) -> bool {
    let Some((authority, path)) = parts(endpoint) else {
        return false;
    };
    let names = ["localhost", "127.0.0.1", "[::1]"];
    let mut ports = names.iter().filter_map(|name| authority.strip_prefix(name));
    let is_port = |port: &str| {
        let digits = port.strip_prefix(':');
        port.is_empty()
            || digits.is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    };
    endpoint.starts_with("http://")
        && ports.any(is_port)
        && parts(url).is_some_and(|(_, wanted)| wanted == path)
}

/// The host with its port, and the path without a `/` at its end.
pub(crate) fn parts(url: &str) -> Option<(&str, &str)> {
    let (_, rest) = url.split_once("://")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    match rest.find('/') {
        Some(at) => rest.split_at_checked(at),
        None => Some((rest, "")),
    }
}
