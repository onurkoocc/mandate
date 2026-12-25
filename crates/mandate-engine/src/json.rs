use std::collections::BTreeMap;

use mandate_runtime::Json;

pub(crate) const NULL: Json = Json::Null;

pub(crate) fn word(text: &str) -> Json {
    Json::Text(text.to_owned())
}

pub(crate) fn number(n: i64) -> Json {
    Json::Number(n.to_string())
}

pub(crate) fn optional(text: Option<&str>) -> Json {
    text.map_or(Json::Null, word)
}

pub(crate) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(members.map(|(k, v)| (k.to_owned(), v)).into())
}

pub(crate) fn get<'a>(value: &'a Json, name: &str) -> &'a Json {
    match value {
        Json::Object(members) => members.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

pub(crate) fn as_text(value: &Json) -> Option<&str> {
    match value {
        Json::Text(text) => Some(text),
        _ => None,
    }
}

pub(crate) fn text<'a>(value: &'a Json, name: &str) -> &'a str {
    as_text(get(value, name)).unwrap_or_default()
}

pub(crate) fn as_int(value: &Json) -> Option<i64> {
    match value {
        Json::Number(n) => n.parse().ok(),
        _ => None,
    }
}

pub(crate) fn int(value: &Json, name: &str) -> i64 {
    as_int(get(value, name)).unwrap_or_default()
}

pub(crate) fn list(value: &Json) -> &[Json] {
    match value {
        Json::List(items) => items,
        _ => &[],
    }
}

pub(crate) fn members(value: &Json) -> impl Iterator<Item = (&str, &Json)> {
    static NONE: BTreeMap<String, Json> = BTreeMap::new();
    let members = match value {
        Json::Object(members) => members,
        _ => &NONE,
    };
    members.iter().map(|(name, value)| (name.as_str(), value))
}
