use std::collections::BTreeMap;

use mandate_runtime::Json;

pub(crate) const NULL: Json = Json::Null;

pub(crate) fn word(text: impl Into<String>) -> Json {
    Json::Text(text.into())
}

pub(crate) fn number(n: impl std::fmt::Display) -> Json {
    Json::Number(n.to_string())
}

pub(crate) fn words<'a>(all: impl IntoIterator<Item = &'a str>) -> Json {
    Json::List(all.into_iter().map(word).collect())
}

pub(crate) fn object<const N: usize>(all: [(&str, Json); N]) -> Json {
    Json::Object(all.map(|(name, value)| (name.to_owned(), value)).into())
}

pub(crate) fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(all) => all.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

pub(crate) fn as_text(json: &Json) -> Option<&str> {
    match json {
        Json::Text(text) => Some(text),
        _ => None,
    }
}

pub(crate) fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    as_text(get(json, name)).unwrap_or_default()
}

pub(crate) fn int(json: &Json, name: &str) -> Option<i64> {
    match get(json, name) {
        Json::Number(n) => n.parse().ok(),
        _ => None,
    }
}

pub(crate) fn list<'j>(json: &'j Json, name: &str) -> &'j [Json] {
    match get(json, name) {
        Json::List(all) => all,
        _ => &[],
    }
}

pub(crate) fn members<'j>(json: &'j Json) -> impl Iterator<Item = (&'j str, &'j Json)> + use<'j> {
    let all: Option<&'j BTreeMap<String, Json>> = match json {
        Json::Object(all) => Some(all),
        _ => None,
    };
    all.into_iter()
        .flatten()
        .map(|(name, value)| (name.as_str(), value))
}
