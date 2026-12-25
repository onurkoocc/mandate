use mandate_engine::Asked;
use mandate_net::gate::Request;
use mandate_net::outcome::{Answer, Kind};
use mandate_net::permission::Class;
use mandate_runtime::Json;

use crate::ask::{REDIRECTED, Send};
use crate::fields::{get, text};

const LIST: &str = "/api/tags";
pub(crate) const REMOTE: &str = "model_not_local";

fn refused(name: &str) -> Asked {
    Asked::Refused(name.to_owned())
}

fn unreadable() -> Asked {
    refused("model_unavailable")
}

/// Whether Ollama sends a model to its cloud by the name alone, whatever its
/// list says: the tag is `cloud` or ends in `-cloud`, in any case.
pub(crate) fn is_of_cloud(model: &str) -> bool {
    let Some((_, tag)) = model.rsplit_once(':') else {
        return false;
    };
    let tag = tag.trim().to_ascii_lowercase();
    tag == "cloud" || (tag.ends_with("-cloud") && !tag.contains('/'))
}

/// Asks for the list of Ollama. It is asked of this computer and carries
/// nothing.
fn list(send: Send<'_>) -> Result<Answer, Asked> {
    let request = Request {
        body: None,
        path: LIST,
        headers: &[],
        class: Class::Public,
    };
    send(&request).map_err(|failure| match (failure.kind, failure.name) {
        (Kind::Lost, REDIRECTED) => refused(REDIRECTED),
        (Kind::NotSent | Kind::Lost, name) => Asked::NotSent(name.to_owned()),
        (Kind::Refused, _) => unreadable(),
    })
}

/// Lets a program pass that is not Ollama. An Ollama has to be bound by its
/// own name, because it may hand the question to its cloud.
pub(crate) fn no_ollama(send: Send<'_>) -> Result<(), Asked> {
    let answer = list(send)?;
    if answer.status >= 500 {
        return Err(unreadable());
    }
    match Json::read_outside(&answer.body) {
        Ok(Json::Object(members)) if members.contains_key("models") => Err(refused(REMOTE)),
        _ => Ok(()),
    }
}

/// The digest that the list of Ollama has for a model, or why it must not be
/// asked.
pub(crate) fn digest(send: Send<'_>, model: &str) -> Result<String, Asked> {
    let answer = list(send)?;
    let list = Json::read_outside(&answer.body).map_err(|_| unreadable())?;
    let Json::List(models) = get(&list, "models") else {
        return Err(unreadable());
    };
    if answer.status != 200 {
        return Err(unreadable());
    }
    let latest = format!("{model}:latest");
    let is_it = |one: &&Json| {
        let names = [text(one, "name"), text(one, "model")];
        names
            .iter()
            .flatten()
            .any(|name| *name == model || *name == latest)
    };
    let one = models
        .iter()
        .find(is_it)
        .ok_or_else(|| refused("model_missing"))?;
    let is_empty = |name| match get(one, name) {
        Json::Null => true,
        Json::Text(text) => text.is_empty(),
        _ => false,
    };
    if !is_empty("remote_host") || !is_empty("remote_model") {
        return Err(refused(REMOTE));
    }
    text(one, "digest")
        .filter(|digest| !digest.is_empty())
        .map(str::to_owned)
        .ok_or_else(unreadable)
}
