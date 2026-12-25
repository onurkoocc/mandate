use mandate_runtime::Json;

use crate::json::{as_int, as_text, get, list, members};

const NOTES: [&str; 5] = ["$schema", "$id", "title", "description", "format"];
const COUNTS: [&str; 6] = [
    "maxItems",
    "maxLength",
    "maximum",
    "minItems",
    "minLength",
    "minimum",
];

/// Whether a schema of a manifest says only what 1.0 can hold a value to:
/// no number with a fraction (LOCK-46) and no word that is not known here,
/// which would otherwise be passed over in silence.
pub(crate) fn is_known(schema: &Json) -> bool {
    if matches!(schema, Json::Bool(_)) {
        return true;
    }
    matches!(schema, Json::Object(_))
        && members(schema).all(|(name, inner)| match name {
            "type" => match inner {
                Json::List(kinds) => kinds.iter().all(is_kind),
                kind => is_kind(kind),
            },
            "properties" => {
                matches!(inner, Json::Object(_)) && members(inner).all(|(_, one)| is_known(one))
            }
            "items" | "additionalProperties" => is_known(inner),
            "anyOf" => !list(inner).is_empty() && list(inner).iter().all(is_known),
            "required" => list(inner).iter().all(|one| as_text(one).is_some()),
            "enum" => !list(inner).is_empty(),
            "const" => true,
            name if COUNTS.contains(&name) => as_int(inner).is_some(),
            name => NOTES.contains(&name),
        })
}

fn is_kind(kind: &Json) -> bool {
    let known = ["array", "boolean", "integer", "null", "object", "string"];
    as_text(kind).is_some_and(|kind| known.contains(&kind))
}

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

/// Whether a value fits a schema that [`is_known`] took.
pub(crate) fn fits(schema: &Json, value: &Json) -> bool {
    if let Json::Bool(any) = schema {
        return *any;
    }
    members(schema).all(|(name, rule)| holds(schema, name, rule, value))
}

fn holds(schema: &Json, name: &str, rule: &Json, value: &Json) -> bool {
    let limit = as_int(rule).unwrap_or_default();
    let is_whole = |n: &str| n.parse::<i64>().is_ok();
    match (name, value) {
        ("type", _) => {
            let kind = kind_of(value);
            let one = |wanted: &Json| as_text(wanted) == Some(kind);
            let known = match rule {
                Json::List(kinds) => kinds.iter().any(one),
                wanted => one(wanted),
            };
            known && !matches!(value, Json::Number(n) if !is_whole(n))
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
                .all(|(_, value)| fits(rule, value))
        }
        ("items", Json::List(items)) => items.iter().all(|item| fits(rule, item)),
        ("enum", _) => list(rule).contains(value),
        ("const", _) => rule == value,
        ("anyOf", _) => list(rule).iter().any(|one| fits(one, value)),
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
    fn a_schema_holds_only_whole_numbers_and_known_words() {
        for good in [
            r#"{"type":"object"}"#,
            r#"{"type":["string","null"],"maxLength":3}"#,
            r#"{"type":"object","properties":{"type":{"type":"string"}},"required":["type"]}"#,
            r#"{"type":"array","items":{"anyOf":[{"const":1},{"enum":["a"]}]}}"#,
        ] {
            assert!(is_known(&json(good)), "{good}");
        }
        for bad in [
            r#"{"type":"number"}"#,
            r#"{"type":"object","properties":{"amount":{"type":"number"}}}"#,
            r#"{"type":"array","items":{"type":["integer","number"]}}"#,
            r#"{"type":"string","pattern":"a"}"#,
            r#"[]"#,
        ] {
            assert!(!is_known(&json(bad)), "{bad}");
        }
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
