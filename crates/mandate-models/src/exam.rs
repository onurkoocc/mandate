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
    /// the engine asks about a row; what else it has is not sent.
    const TEXT: &'static str;
}

/// The questions of a set in the languages of the services.
#[derive(Debug)]
pub struct Set<S>(PhantomData<fn() -> S>);

/// One question of a set, counted from 0, as the engine would ask it.
pub(crate) fn question<S: QuestionSet>(number: usize) -> Option<Json> {
    let Json::List(all) = Json::read_outside(S::TEXT.as_bytes()).ok()? else {
        return None;
    };
    let one = all.get(number)?;
    let names = ["give", "prompt", "schema"];
    let texts = names.map(|name| text(one, name).map(|said| (name, said)));
    let texts = texts.into_iter().collect::<Option<Vec<_>>>()?;
    let members = texts
        .into_iter()
        .map(|(name, said)| (name.to_owned(), Json::Text(said.to_owned())));
    Some(Json::Object(members.collect()))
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

pub(crate) fn binding_of(target: &Target) -> Json {
    let word = |said: &str| Json::Text(said.to_owned());
    let members = [
        ("effort", target.effort().map_or(Json::Null, word)),
        ("endpoint", word(target.endpoint())),
        (
            "max_output_tokens",
            Json::Number(target.most_output().to_string()),
        ),
        ("model", word(target.model())),
        ("provider", word(target.provider())),
    ];
    let members = members.map(|(name, value)| (name.to_owned(), value));
    Json::Object(BTreeMap::from(members))
}

impl<S: QuestionSet> QuestionWriter for Set<S> {
    fn write(number: usize, target: &Target, key: Option<&str>) -> Option<Written> {
        let (request, binding) = (question::<S>(number)?, binding_of(target));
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
}
