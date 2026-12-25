use mandate_engine::Asked;
use mandate_net::gate::Request;
use mandate_net::outcome::Kind;
use mandate_net::permission::Class;
use mandate_runtime::Json;

use crate::ask::Send;
use crate::fields::{get, text};

const LIST: &str = "/api/tags";

/// The digest that the list of Ollama has for a model, or why it must not be
/// asked. The list is asked of this computer and carries nothing.
pub(crate) fn digest(send: Send<'_>, model: &str) -> Result<String, Asked> {
    let refused = |name: &str| Asked::Refused(name.to_owned());
    let unreadable = || refused("model_unavailable");
    let request = Request {
        body: None,
        path: LIST,
        headers: &[],
        class: Class::Public,
    };
    let answer = send(&request).map_err(|failure| match failure.kind {
        Kind::NotSent | Kind::Lost => Asked::NotSent,
        Kind::Refused => unreadable(),
    })?;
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
        return Err(refused("model_not_local"));
    }
    text(one, "digest")
        .filter(|digest| !digest.is_empty())
        .map(str::to_owned)
        .ok_or_else(unreadable)
}
