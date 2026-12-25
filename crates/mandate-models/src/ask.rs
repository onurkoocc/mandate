use mandate_engine::{Asked, Sent};
use mandate_lang::canonical::raw_digest;
use mandate_net::gate::Request;
use mandate_net::outcome::{Answer, Failure, Kind, Route, Trace, Trust};
use mandate_net::permission::Class;
use mandate_runtime::Json;

use crate::body::{Body, body};
use crate::fields::text;
use crate::profile::{Profile, Protocol, Runs, parts};
use crate::{answer, local, status};

pub(crate) type Send<'a> = &'a dyn Fn(&Request<'_>) -> Result<Answer, Failure>;

pub(crate) struct Question<'a> {
    pub(crate) request: &'a Json,
    pub(crate) binding: &'a Json,
    pub(crate) secret: Option<&'a str>,
    pub(crate) class: Class,
}

/// The version of Messages that this crate speaks.
const VERSION: &str = "2026-10-21";

/// The gate says that the address answered with another one. Nobody follows it,
/// and asking again would send the document there once more.
pub(crate) const REDIRECTED: &str = "model_redirected";

fn refused(name: &str) -> Asked {
    Asked::Refused(name.to_owned())
}

/// The names of the gate in those of the engine.
fn failed(failure: &Failure) -> Asked {
    match (failure.kind, failure.name) {
        (Kind::NotSent, _) => Asked::NotSent,
        (Kind::Lost, REDIRECTED) => refused(REDIRECTED),
        (Kind::Lost, _) => Asked::Lost,
        (Kind::Refused, "egress_class" | "egress_path") => refused("egress_not_approved"),
        (Kind::Refused, "request_too_large") => refused("model_request"),
        (Kind::Refused, name @ ("model_request" | "proxy_unsupported" | "tls_private_root")) => {
            refused(name)
        }
        (Kind::Refused, _) => refused("model_unavailable"),
    }
}

fn left_of(body: &[u8], trace: &Trace) -> Option<Sent> {
    let count = |bytes| i64::try_from(bytes).unwrap_or(i64::MAX);
    trace.sent.then(|| Sent {
        body: raw_digest(body).to_string(),
        address: trace.address.clone().unwrap_or_default(),
        bytes_out: count(trace.bytes_out),
        bytes_in: count(trace.bytes_in),
        proxy: trace.route == Route::Proxy,
        private_root: trace.trust == Some(Trust::Private),
    })
}

struct Prepared<'a> {
    profile: Profile,
    model: &'a str,
    path: String,
    key: Option<String>,
    body: Body,
}

/// Everything that can be refused before a byte leaves.
fn prepare<'a>(question: &Question<'a>) -> Result<Prepared<'a>, &'static str> {
    let binding = question.binding;
    let of = |name| text(binding, name).ok_or("model_missing");
    let (endpoint, model) = (of("endpoint")?, of("model")?);
    let profile = Profile::named(of("provider")?).ok_or("model_missing")?;
    profile.place(endpoint).ok_or("model_missing")?;
    let (_, base) = parts(endpoint).ok_or("model_missing")?;
    if profile.runs != Runs::Outside && local::is_of_cloud(model) {
        return Err(local::REMOTE);
    }
    let offer = profile.offer(model).ok_or("model_missing")?;
    let effort = match text(binding, "effort") {
        Some(effort) if !offer.effort.iter().any(|known| known == effort) => {
            return Err("model_request");
        }
        Some(effort) => Some(effort),
        None => offer.default.as_deref(),
    };
    let key = match question.secret {
        Some(key) if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) => {
            return Err("model_key");
        }
        None if profile.runs == Runs::Outside => return Err("missing_secret"),
        key => key,
    };
    let body = body(&profile, model, effort, question.request, binding).ok_or("model_request")?;
    let (end, key) = match profile.protocol {
        Protocol::Messages => ("/messages", key.map(str::to_owned)),
        Protocol::Chat => ("/chat/completions", key.map(|key| format!("Bearer {key}"))),
    };
    Ok(Prepared {
        path: format!("{base}{end}"),
        profile,
        model,
        key,
        body,
    })
}

/// Asks one question once. `send` is the only way out.
pub(crate) fn ask(send: Send<'_>, question: &Question<'_>, left: &mut Option<Sent>) -> Asked {
    let prepared = match prepare(question) {
        Ok(prepared) => prepared,
        Err(name) => return refused(name),
    };
    let profile = &prepared.profile;
    let before = match profile.runs {
        Runs::Outside => Ok(None),
        Runs::Ollama => local::digest(send, prepared.model).map(Some),
        Runs::Unproven => local::no_ollama(send).map(|()| None),
    };
    let before = match before {
        Ok(before) => before,
        Err(asked) => return asked,
    };
    let mut headers = vec![("content-type", "application/json")];
    let name = match profile.protocol {
        Protocol::Messages => {
            headers.push(("anthropic-version", VERSION));
            "x-api-key"
        }
        Protocol::Chat => "authorization",
    };
    if let Some(key) = &prepared.key {
        headers.push((name, key));
    }
    let bytes = &prepared.body.bytes;
    let answer = send(&Request {
        body: Some(bytes),
        path: &prepared.path,
        headers: &headers,
        class: question.class,
    });
    let answer = match answer {
        Ok(answer) => answer,
        Err(failure) => {
            *left = left_of(bytes, &failure.trace);
            return failed(&failure);
        }
    };
    *left = left_of(bytes, &answer.trace);
    if answer.status != 200 {
        return status::read(profile, &answer);
    }
    let mut asked = answer::read(
        profile,
        prepared.model,
        prepared.body.is_wrapped,
        &answer.body,
    );
    if let (
        Asked::Text {
            revision, fault, ..
        },
        Some(before),
    ) = (&mut asked, before)
    {
        let after = local::digest(send, prepared.model);
        if after == Err(refused(local::REMOTE)) {
            *fault = Some(local::REMOTE.to_owned());
        }
        *revision = proven(before, after.ok());
    }
    asked
}

/// The revision that surely answered. When the model was changed during the
/// call, both digests are named, which is no revision that anybody approved.
fn proven(before: String, after: Option<String>) -> Option<String> {
    let after = after?;
    if before == after {
        Some(before)
    } else {
        Some(format!("{before} or {after}"))
    }
}
