use mandate_testkit::{Value, canonicalize};

fn size(value: &Value, key: &str) -> Option<usize> {
    value
        .get(key)
        .and_then(Value::as_i64)
        .and_then(|n| usize::try_from(n).ok())
}

fn is_type(name: &str, value: &Value) -> bool {
    match value {
        Value::Null => name == "null",
        Value::Bool(_) => name == "boolean",
        Value::Number(_) => name == "integer",
        Value::String(_) => name == "string",
        Value::Array(_) => name == "array",
        Value::Object(_) => name == "object",
    }
}

/// Where `value` does not fit `schema`. A `pattern` is left to
/// `conformance/run/check.mjs`; the other keywords of the case schema are
/// all looked at, and one that is not known is a misfit.
pub(crate) fn misfit(root: &Value, schema: &Value, value: &Value, at: &str) -> Option<String> {
    let rules = schema.as_object()?;
    for (key, rule) in rules.iter() {
        let wrong = match key {
            "$ref" => {
                let name = rule.as_str().and_then(|r| r.strip_prefix("#/$defs/"));
                let target = name.and_then(|n| root.get("$defs").and_then(|d| d.get(n)));
                match target {
                    Some(target) => misfit(root, target, value, at),
                    None => Some(format!("{at}: a reference to nothing")),
                }
            }
            "type" => {
                let fits = rule.as_str().is_some_and(|name| is_type(name, value));
                (!fits).then(|| format!("{at}: another type"))
            }
            "const" => (canonicalize(rule) != canonicalize(value))
                .then(|| format!("{at}: another constant")),
            "enum" => {
                let text = canonicalize(value);
                let known = rule.as_array().unwrap_or_default();
                (!known.iter().any(|one| canonicalize(one) == text))
                    .then(|| format!("{at}: no such value"))
            }
            "oneOf" => {
                let found: Vec<Option<String>> = rule
                    .as_array()
                    .unwrap_or_default()
                    .iter()
                    .map(|one| misfit(root, one, value, at))
                    .collect();
                (found.iter().filter(|one| one.is_none()).count() != 1)
                    .then(|| format!("{at}: fits not exactly one form"))
            }
            "minLength" => value.as_str().and_then(|text| {
                (text.chars().count() < size(schema, key)?).then(|| format!("{at}: too short"))
            }),
            "minimum" => value
                .as_i64()
                .and_then(|n| (n < rule.as_i64()?).then(|| format!("{at}: too small"))),
            "maximum" => value
                .as_i64()
                .and_then(|n| (n > rule.as_i64()?).then(|| format!("{at}: too large"))),
            "minItems" => value.as_array().and_then(|items| {
                (items.len() < size(schema, key)?).then(|| format!("{at}: too few"))
            }),
            "uniqueItems" => value.as_array().and_then(|items| {
                let mut texts: Vec<String> = items.iter().map(canonicalize).collect();
                texts.sort();
                texts.dedup();
                (texts.len() != items.len()).then(|| format!("{at}: twice the same"))
            }),
            "items" => value.as_array().and_then(|items| {
                let mut all = items.iter().enumerate();
                all.find_map(|(n, item)| misfit(root, rule, item, &format!("{at}/{n}")))
            }),
            "minProperties" => value.as_object().and_then(|members| {
                (members.len() < size(schema, key)?).then(|| format!("{at}: too few members"))
            }),
            "required" => value.as_object().and_then(|members| {
                let mut names = rule.as_array().unwrap_or_default().iter();
                names
                    .find(|name| name.as_str().is_some_and(|n| !members.contains_key(n)))
                    .map(|name| format!("{at}: no {}", canonicalize(name)))
            }),
            "properties" => value.as_object().and_then(|members| {
                members.iter().find_map(|(name, member)| {
                    misfit(root, rule.get(name)?, member, &format!("{at}/{name}"))
                })
            }),
            "additionalProperties" => value.as_object().and_then(|members| {
                members
                    .iter()
                    .filter(|(name, _)| {
                        schema.get("properties").and_then(|p| p.get(name)).is_none()
                    })
                    .find_map(|(name, member)| match rule {
                        Value::Bool(false) => Some(format!("{at}: unknown member {name}")),
                        _ => misfit(root, rule, member, &format!("{at}/{name}")),
                    })
            }),
            "propertyNames" => value.as_object().and_then(|members| {
                members
                    .keys()
                    .find_map(|name| misfit(root, rule, &Value::from(name), at))
            }),
            "pattern" | "$schema" | "$id" | "$defs" | "title" => None,
            _ => Some(format!("{at}: the schema uses {key}, which is not read")),
        };
        if wrong.is_some() {
            return wrong;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::misfit;
    use mandate_testkit::parse_json;

    #[test]
    fn a_schema_takes_what_fits_and_nothing_else() {
        let read = |text: &str| parse_json(text.as_bytes()).ok();
        let schema = read(
            r##"{"$defs":{"n":{"type":"integer","minimum":1}},"type":"object","additionalProperties":false,"required":["a"],"properties":{"a":{"$ref":"#/$defs/n"},"b":{"type":"array","items":{"oneOf":[{"type":"string"},{"const":true}]}}}}"##,
        );
        let fits = |text: &str| match (&schema, read(text)) {
            (Some(schema), Some(value)) => misfit(schema, schema, &value, "").is_none(),
            _ => false,
        };
        assert!(fits(r#"{"a":1,"b":["x",true]}"#));
        assert!(!fits(r#"{"a":0}"#));
        assert!(!fits(r#"{"b":[]}"#));
        assert!(!fits(r#"{"a":1,"c":1}"#));
        assert!(!fits(r#"{"a":1,"b":[false]}"#));
    }
}
