use std::collections::BTreeMap;
use std::marker::PhantomData;

use mandate_net::errand::{QuestionWriter, Target, Written};
use mandate_net::permission::Class;
use mandate_runtime::Json;

use crate::ask::{Question, prepare};
use crate::fields::{get, text};

/// A set of made-up questions that is part of the build.
///
/// ```
/// struct Mine;
/// impl mandate_models::QuestionSet for Mine {
///     const TEXT: &'static str = "[]";
/// }
/// ```
///
/// The compiler wants the text, so nothing that a program reads while it runs
/// can be one:
///
/// ```compile_fail
/// struct Mine;
/// impl mandate_models::QuestionSet for Mine {
///     const TEXT: &'static str = std::fs::read_to_string("made-up").unwrap().leak();
/// }
/// ```
pub trait QuestionSet {
    /// A JSON list. Each item has the texts `give`, `prompt` and `schema`, as
    /// the engine asks about a row. The number `most_output` lowers the most
    /// tokens of its answer. What else it has is not sent.
    const TEXT: &'static str;
}

/// The questions of a set in the languages of the services.
#[derive(Debug)]
pub struct Set<S>(PhantomData<fn() -> S>);

fn all<S: QuestionSet>() -> Option<Vec<Json>> {
    match Json::read_outside(S::TEXT.as_bytes()).ok()? {
        Json::List(all) => Some(all),
        _ => None,
    }
}

fn item<S: QuestionSet>(number: usize) -> Option<Json> {
    all::<S>()?.into_iter().nth(number)
}

fn request_of(one: &Json) -> Option<Json> {
    let names = ["give", "prompt", "schema"];
    let texts = names.map(|name| text(one, name).map(|said| (name, said)));
    let texts = texts.into_iter().collect::<Option<Vec<_>>>()?;
    let members = texts
        .into_iter()
        .map(|(name, said)| (name.to_owned(), Json::Text(said.to_owned())));
    Some(Json::Object(members.collect()))
}

/// One question of a set, counted from 0, as the engine would ask it, and the
/// model as a binding would name it for that question.
pub(crate) fn question<S: QuestionSet>(number: usize, target: &Target) -> Option<(Json, Json)> {
    let one = item::<S>(number)?;
    Some((request_of(&one)?, binding_of(&one, target)))
}

/// The model that a binding names, for a set of questions. `None` when a name
/// in it is none.
#[must_use]
pub fn target(model: &Json) -> Option<Target> {
    let Json::Number(most) = get(model, "max_output_tokens") else {
        return None;
    };
    Target::of(
        text(model, "endpoint")?,
        text(model, "provider")?,
        text(model, "model")?,
        text(model, "effort"),
        most.parse().ok()?,
    )
}

fn binding_of(one: &Json, target: &Target) -> Json {
    let word = |said: &str| Json::Text(said.to_owned());
    let own = match get(one, "most_output") {
        Json::Number(most) => most.parse().ok(),
        _ => None,
    };
    let most = own.unwrap_or(u32::MAX).min(target.most_output());
    let members = [
        ("effort", target.effort().map_or(Json::Null, word)),
        ("endpoint", word(target.endpoint())),
        ("max_output_tokens", Json::Number(most.to_string())),
        ("model", word(target.model())),
        ("provider", word(target.provider())),
    ];
    let members = members.map(|(name, value)| (name.to_owned(), value));
    Json::Object(BTreeMap::from(members))
}

fn written(one: &Json, target: &Target, key: Option<&str>) -> Option<Written> {
    let (request, binding) = (request_of(one)?, binding_of(one, target));
    let prepared = prepare(&Question {
        request: &request,
        binding: &binding,
        secret: key,
        class: Class::Public,
    })
    .ok()?;
    let headers = prepared.headers().into_iter();
    Some(Written {
        headers: headers
            .map(|(name, value)| (name, value.to_owned()))
            .collect(),
        path: prepared.path.clone(),
        body: prepared.body.bytes,
    })
}

/// The bodies of all the requests of a set, in its order. No body holds a key.
/// `None` when a question cannot be put to the model.
pub(crate) fn bodies<S: QuestionSet>(target: &Target) -> Option<Vec<Vec<u8>>> {
    let all = all::<S>()?;
    let bodies = all.iter().map(|one| written(one, target, Some("none")));
    bodies.map(|one| one.map(|one| one.body)).collect()
}

impl<S: QuestionSet> QuestionWriter for Set<S> {
    fn write(number: usize, target: &Target, key: Option<&str>) -> Option<Written> {
        written(&item::<S>(number)?, target, key)
    }
}
