use mandate_runtime::Json;

use crate::json::{as_int, as_text, get, list, members};

fn kind_of(value: &Json) -> &'static str {
    match value {
        Json::Null => "null",
        Json::Bool(_) => "boolean",
        Json::Number(_) => "integer",
        Json::Text(_) => "string",
        Json::List(_) => "array",
        Json::Object(_) => "object",
    }
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Whether a value fits a schema of a manifest, which has only the words of
/// LOCK-46.
pub(crate) fn fits(schema: &Json, value: &Json) -> bool {
    members(schema).all(|(name, rule)| holds(schema, name, rule, value))
}

fn holds(schema: &Json, name: &str, rule: &Json, value: &Json) -> bool {
    let limit = as_int(rule).unwrap_or_default();
    let is_whole = |n: &str| n.parse::<i64>().is_ok();
    match (name, value) {
        ("type", _) => {
            as_text(rule) == Some(kind_of(value))
                && !matches!(value, Json::Number(n) if !is_whole(n))
        }
        ("properties", Json::Object(given)) => {
            members(rule).all(|(name, schema)| given.get(name).is_none_or(|v| fits(schema, v)))
        }
        ("required", Json::Object(given)) => list(rule)
            .iter()
            .filter_map(as_text)
            .all(|name| given.contains_key(name)),
        ("additionalProperties", Json::Object(given)) => {
            let known = get(schema, "properties");
            given
                .iter()
                .filter(|(name, _)| !members(known).any(|(other, _)| other == name.as_str()))
                .all(|_| rule == &Json::Bool(true))
        }
        ("items", Json::List(items)) => items.iter().all(|item| fits(rule, item)),
        ("enum", _) => list(rule).contains(value),
        ("const", _) => rule == value,
        ("minLength", Json::Text(text)) => count(text.chars().count()) >= limit,
        ("maxLength", Json::Text(text)) => count(text.chars().count()) <= limit,
        ("minItems", Json::List(items)) => count(items.len()) >= limit,
        ("maxItems", Json::List(items)) => count(items.len()) <= limit,
        ("minimum", Json::Number(_)) => as_int(value).is_some_and(|n| n >= limit),
        ("maximum", Json::Number(_)) => as_int(value).is_some_and(|n| n <= limit),
        _ => true,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn json(text: &str) -> Json {
        Json::read(text.as_bytes()).unwrap()
    }

    #[test]
    fn a_value_is_held_to_a_schema() {
        let schema = json(
            r#"{"type":"object","properties":{"name":{"type":"string","maxLength":3,"minLength":1},"rows":{"type":"array","maxItems":1,"items":{"type":"integer","minimum":0,"maximum":9}}},"required":["name"],"additionalProperties":false}"#,
        );
        for good in [r#"{"name":"abc"}"#, r#"{"name":"ığü","rows":[9]}"#] {
            assert!(fits(&schema, &json(good)), "{good}");
        }
        for bad in [
            r#"{}"#,
            r#"[]"#,
            r#"{"name":""}"#,
            r#"{"name":"abcd"}"#,
            r#"{"name":"a","rows":[1,2]}"#,
            r#"{"name":"a","rows":[10]}"#,
            r#"{"name":"a","rows":["1"]}"#,
            r#"{"name":"a","more":1}"#,
        ] {
            assert!(!fits(&schema, &json(bad)), "{bad}");
        }
    }
}
