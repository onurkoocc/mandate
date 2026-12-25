use mandate_engine::{Asked, Tokens};
use mandate_runtime::Json;

use crate::body::VALUE;
use crate::fields::{get, text};
use crate::profile::{Profile, Protocol, Revision};

const CUT_OFF: &str = "model_cut_off";
const CHANGED: &str = "model_changed";
const EMPTY: &str = "model_empty";
const REFUSED: &str = "model_refused";
const SCHEMA: &str = "model_schema";

/// What a service answered with 200, before anybody looks at the value.
struct Said {
    text: String,
    fault: Option<&'static str>,
    tokens: Option<Tokens>,
}

/// The number of tokens under a name: 0 when it is not there, `None` when it
/// is no count.
fn count(usage: &Json, name: &str) -> Option<i64> {
    match get(usage, name) {
        Json::Null => Some(0),
        Json::Number(digits) => digits.parse().ok().filter(|n| *n >= 0),
        _ => None,
    }
}

fn needed(usage: &Json, name: &str) -> Option<i64> {
    match get(usage, name) {
        Json::Null => None,
        _ => count(usage, name),
    }
}

fn messages(answer: &Json) -> Option<Said> {
    let Json::List(blocks) = get(answer, "content") else {
        return None;
    };
    let texts = blocks
        .iter()
        .filter(|block| text(block, "type") == Some("text"));
    let fault = match text(answer, "stop_reason")? {
        "end_turn" => None,
        "refusal" => Some(REFUSED),
        "schema_enforcement_failed" | "tool_use" => Some(SCHEMA),
        _ => Some(CUT_OFF),
    };
    let usage = get(answer, "usage");
    let tokens = || {
        let tokens = Tokens {
            input: needed(usage, "input_tokens")?,
            cache_read: count(usage, "cache_read_input_tokens")?,
            cache_write: count(usage, "cache_creation_input_tokens")?,
            output: needed(usage, "output_tokens")?,
        };
        let is_free = tokens.input == 0 && tokens.cache_read == 0 && tokens.cache_write == 0;
        (!is_free).then_some(tokens)
    };
    Some(Said {
        text: texts.filter_map(|block| text(block, "text")).collect(),
        fault,
        tokens: tokens(),
    })
}

/// The tokens of Chat Completions, where the prompt holds what came from the
/// cache and what went into it. A service that leaves the tokens of its
/// thinking out of `completion_tokens` has them in `total_tokens`.
fn chat_tokens(usage: &Json) -> Option<Tokens> {
    let prompt = needed(usage, "prompt_tokens").filter(|prompt| *prompt > 0)?;
    let written = needed(usage, "completion_tokens")?;
    let details = get(usage, "prompt_tokens_details");
    let cache_read = count(details, "cached_tokens")?;
    let cache_write =
        count(details, "cache_write_tokens")?.max(count(details, "cache_creation_input_tokens")?);
    let rest = count(usage, "total_tokens")?.checked_sub(prompt)?;
    Some(Tokens {
        input: prompt
            .checked_sub(cache_read)?
            .checked_sub(cache_write)
            .filter(|input| *input >= 0)?,
        cache_read,
        cache_write,
        output: written.max(rest),
    })
}

fn chat(answer: &Json) -> Option<Said> {
    let usage = get(answer, "usage");
    let tokens = chat_tokens(usage);
    let Json::List(choices) = get(answer, "choices") else {
        return None;
    };
    let choice = match choices.as_slice() {
        [choice] => choice,
        [] => {
            return tokens.map(|tokens| Said {
                text: String::new(),
                fault: Some(EMPTY),
                tokens: Some(tokens),
            });
        }
        _ => {
            return Some(Said {
                text: String::new(),
                fault: Some(SCHEMA),
                tokens,
            });
        }
    };
    let message = get(choice, "message");
    let is_refused = text(message, "refusal").is_some_and(|said| !said.is_empty());
    let fault = match text(choice, "finish_reason") {
        _ if is_refused => Some(REFUSED),
        Some("stop") => None,
        Some("content_filter") => Some(REFUSED),
        Some("tool_calls" | "function_call") => Some(SCHEMA),
        _ => Some(CUT_OFF),
    };
    Some(Said {
        text: text(message, "content").unwrap_or_default().to_owned(),
        fault,
        tokens,
    })
}

/// The value inside `{"value": …}`.
fn unwrapped(text: &str) -> Option<String> {
    match Json::read_outside(text.as_bytes()) {
        Ok(Json::Object(members)) if members.len() == 1 => {
            members.get(VALUE).map(Json::to_canonical)
        }
        _ => None,
    }
}

/// Whether the name in an answer is that of the model that was asked. A name
/// with the day of its version is the same model where the name is passed on
/// as the revision; elsewhere nobody would learn of the day. The pages of
/// Ollama do not say what its answer names, and its digest shows the model.
fn is_asked(profile: &Profile, model: &str, named: &str) -> bool {
    let is_day = |rest: &str| {
        let form: String = rest
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        form == "00000000" || form == "0000-00-00"
    };
    let day = || {
        let rest = named.strip_prefix(model)?;
        rest.strip_prefix('-')
    };
    match profile.revision {
        Revision::Digest => true,
        Revision::None => named == model,
        Revision::Answer => named == model || day().is_some_and(is_day),
    }
}

/// What a body with the status 200 is. A body that is no answer of the
/// protocol is lost, because it may have cost something.
pub(crate) fn read(profile: &Profile, model: &str, is_wrapped: bool, body: &[u8]) -> Asked {
    let Ok(answer) = Json::read_outside(body) else {
        return Asked::Lost;
    };
    let said = match profile.protocol {
        Protocol::Messages => messages(&answer),
        Protocol::Chat => chat(&answer),
    };
    let Some(said) = said else {
        return Asked::Lost;
    };
    let mut raw = said.text;
    let has_text = !raw.is_empty();
    let mut fault = said.fault;
    if fault.is_none() && raw.trim().is_empty() {
        fault = Some(EMPTY);
    }
    if fault.is_none() && is_wrapped {
        match unwrapped(&raw) {
            Some(value) => raw = value,
            None => fault = Some(SCHEMA),
        }
    }
    let named = text(&answer, "model");
    if named.is_some_and(|named| !is_asked(profile, model, named)) {
        fault = Some(CHANGED);
    }
    let named = named.filter(|_| profile.revision == Revision::Answer);
    let is_paid = |tokens: &Tokens| tokens.output > 0 || !has_text;
    Asked::Text {
        raw: raw.into_bytes(),
        tokens: said.tokens.filter(is_paid),
        revision: named.map(str::to_owned),
        fault: fault.map(str::to_owned),
    }
}
