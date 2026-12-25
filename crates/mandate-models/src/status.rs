use mandate_engine::Asked;
use mandate_net::outcome::Answer;
use mandate_runtime::Json;

use crate::fields::{get, text};
use crate::profile::{Outcome, Profile};

fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    let mut headers = answer.headers.iter();
    let found = headers.find(|(known, _)| known == name);
    found.map(|(_, value)| value.trim())
}

/// Seconds or milliseconds in digits, perhaps with a part, as whole
/// milliseconds that are never too few. A date is not read: this crate has no
/// clock.
fn millis(text: &str, of_one: i64) -> Option<i64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !is_digits(whole) || !is_digits(part) {
        return None;
    }
    let whole = whole.parse::<i64>().unwrap_or(i64::MAX);
    let thousandths: String = part.chars().chain("000".chars()).take(3).collect();
    let rest = part.bytes().skip(3).any(|b| b != b'0');
    let thousandths = thousandths
        .parse::<i64>()
        .ok()?
        .saturating_add(i64::from(rest));
    let part = thousandths.saturating_mul(of_one).saturating_add(999) / 1000;
    Some(whole.saturating_mul(of_one).saturating_add(part))
}

fn after(answer: &Answer) -> Option<i64> {
    header(answer, "retry-after-ms")
        .and_then(|ms| millis(ms, 1))
        .or_else(|| header(answer, "retry-after").and_then(|seconds| millis(seconds, 1000)))
}

/// What an error means: by its codes, the most exact first, then by the start
/// of its message, then by its status.
fn outcome(profile: &Profile, answer: &Answer) -> Outcome {
    let body = Json::read_outside(&answer.body).unwrap_or(Json::Null);
    let body = match &body {
        Json::List(items) => items.first().unwrap_or(&Json::Null),
        one => one,
    };
    let error = get(body, "error");
    let codes = [
        text(get(error, "details"), "error_code"),
        text(error, "code"),
        text(error, "type"),
        text(error, "status"),
        text(body, "code"),
    ];
    let mut known = codes
        .iter()
        .flatten()
        .filter_map(|code| profile.codes.get(*code));
    if let Some(outcome) = known.next() {
        return *outcome;
    }
    let message = text(error, "message").unwrap_or_default();
    let mut starts = profile.messages.iter();
    if let Some((_, outcome)) = starts.find(|(start, _)| message.starts_with(start.as_str())) {
        return *outcome;
    }
    if let Some(outcome) = profile.statuses.get(&answer.status.to_string()) {
        return *outcome;
    }
    match answer.status {
        401 | 403 => Outcome::Key,
        402 => Outcome::Credit,
        404 => Outcome::Missing,
        429 => Outcome::Busy,
        408 | 499 => Outcome::Lost,
        400..=498 => Outcome::Request,
        _ => Outcome::Lost,
    }
}

/// What came of a request whose status is not 200. Nothing that the service
/// said is passed on.
pub(crate) fn read(profile: &Profile, answer: &Answer) -> Asked {
    let refused = |name: &str| Asked::Refused(name.to_owned());
    let is_last = header(answer, "x-should-retry") == Some("false");
    match outcome(profile, answer) {
        Outcome::Busy if is_last => refused("model_unavailable"),
        Outcome::Busy => Asked::Throttled(after(answer)),
        Outcome::Credit => refused("model_credit"),
        Outcome::Key => refused("model_key"),
        Outcome::Lost if is_last => Asked::Held("model_failed".to_owned()),
        Outcome::Lost => Asked::Lost,
        Outcome::Missing => refused("model_missing"),
        Outcome::Request => refused("model_request"),
        Outcome::Refused => Asked::Text {
            raw: Vec::new(),
            tokens: None,
            revision: None,
            fault: Some("model_refused".to_owned()),
        },
    }
}
