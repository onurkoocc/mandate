use std::collections::{BTreeMap, BTreeSet};

use mandate_runtime::{Int, Json};

/// The part of JSON Schema that a manifest may use. It has integers and no
/// other number (LOCK-46), and a word that is not here is refused rather than
/// left unchecked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schema {
    kind: Option<Kind>,
    properties: BTreeMap<String, Schema>,
    required: BTreeSet<String>,
    closed: bool,
    items: Option<Box<Schema>>,
    choices: Option<Vec<Json>>,
    least: Option<i64>,
    most: Option<i64>,
    lengths: (usize, Option<usize>),
    counts: (usize, Option<usize>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Null,
    Bool,
    Integer,
    Text,
    List,
    Object,
}

fn integer(json: &Json) -> Option<i64> {
    match json {
        Json::Number(digits) => Int::parse(digits).ok().map(Int::get),
        _ => None,
    }
}

fn count(json: &Json) -> Option<usize> {
    integer(json).and_then(|n| usize::try_from(n).ok())
}

impl Schema {
    /// Reads a schema, or gives `None` for one that 1.0 does not take.
    #[must_use]
    pub fn read(json: &Json) -> Option<Schema> {
        let Json::Object(members) = json else {
            return None;
        };
        let mut schema = Schema::default();
        for (word, value) in members {
            match (word.as_str(), value) {
                ("type", Json::Text(kind)) => {
                    schema.kind = Some(match kind.as_str() {
                        "null" => Kind::Null,
                        "boolean" => Kind::Bool,
                        "integer" => Kind::Integer,
                        "string" => Kind::Text,
                        "array" => Kind::List,
                        "object" => Kind::Object,
                        _ => return None,
                    });
                }
                ("properties", Json::Object(all)) => {
                    for (name, one) in all {
                        schema.properties.insert(name.clone(), Schema::read(one)?);
                    }
                }
                ("required", Json::List(names)) => {
                    for name in names {
                        let Json::Text(name) = name else {
                            return None;
                        };
                        schema.required.insert(name.clone());
                    }
                }
                ("additionalProperties", Json::Bool(open)) => schema.closed = !open,
                ("items", items) => schema.items = Some(Box::new(Schema::read(items)?)),
                ("enum", Json::List(choices)) => schema.choices = Some(choices.clone()),
                ("const", choice) => schema.choices = Some(vec![choice.clone()]),
                ("minimum", n) => schema.least = Some(integer(n)?),
                ("maximum", n) => schema.most = Some(integer(n)?),
                ("minLength", n) => schema.lengths.0 = count(n)?,
                ("maxLength", n) => schema.lengths.1 = Some(count(n)?),
                ("minItems", n) => schema.counts.0 = count(n)?,
                ("maxItems", n) => schema.counts.1 = Some(count(n)?),
                ("title" | "description", Json::Text(_)) => {}
                _ => return None,
            }
        }
        if members.contains_key("enum") && members.contains_key("const") {
            return None;
        }
        Some(schema)
    }

    /// Whether a value fits. A number with a fraction or an exponent fits
    /// nowhere.
    #[must_use]
    pub fn accepts(&self, value: &Json) -> bool {
        let within = |(least, most): (usize, Option<usize>), n: usize| {
            n >= least && most.is_none_or(|most| n <= most)
        };
        let fits = match value {
            Json::Null | Json::Bool(_) => true,
            Json::Number(_) => integer(value).is_some_and(|n| {
                self.least.is_none_or(|least| n >= least) && self.most.is_none_or(|most| n <= most)
            }),
            Json::Text(text) => within(self.lengths, text.chars().count()),
            Json::List(items) => {
                let any = Schema::default();
                let each = self.items.as_deref().unwrap_or(&any);
                within(self.counts, items.len()) && items.iter().all(|item| each.accepts(item))
            }
            Json::Object(members) => {
                let any = Schema::default();
                self.required.iter().all(|name| members.contains_key(name))
                    && members
                        .iter()
                        .all(|(name, value)| match self.properties.get(name) {
                            Some(schema) => schema.accepts(value),
                            None => !self.closed && any.accepts(value),
                        })
            }
        };
        let kind = match value {
            Json::Null => Kind::Null,
            Json::Bool(_) => Kind::Bool,
            Json::Number(_) => Kind::Integer,
            Json::Text(_) => Kind::Text,
            Json::List(_) => Kind::List,
            Json::Object(_) => Kind::Object,
        };
        fits && self.kind.is_none_or(|expected| expected == kind)
            && self.choices.as_ref().is_none_or(|all| all.contains(value))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn read(text: &str) -> Option<Schema> {
        Schema::read(&Json::read(text.as_bytes()).unwrap())
    }

    #[test]
    fn a_word_or_a_number_that_1_0_does_not_take_is_refused() {
        for bad in [
            r#"{"type":"number"}"#,
            r#"{"properties":{"a":{"type":"number"}}}"#,
            r#"{"items":{"items":{"type":"number"}}}"#,
            r#"{"pattern":"^a$"}"#,
            r#"{"oneOf":[]}"#,
            r#"{"type":["string","null"]}"#,
            r#"{"additionalProperties":{"type":"number"}}"#,
            r#"{"minLength":-1}"#,
            "[]",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_value_fits_or_does_not() {
        let schema = read(
            r#"{"type":"object","additionalProperties":false,"required":["a"],"properties":{
                "a":{"type":"string","minLength":1,"maxLength":2},"n":{"type":"integer","minimum":0,"maximum":9},
                "l":{"type":"array","maxItems":1,"items":{"enum":["x"]}}}}"#,
        )
        .unwrap();
        let fits = |text: &str| schema.accepts(&Json::read_outside(text.as_bytes()).unwrap());
        for good in [r#"{"a":"ıı"}"#, r#"{"a":"b","n":9,"l":["x"]}"#] {
            assert!(fits(good), "{good}");
        }
        for bad in [
            "{}",
            r#"{"a":""}"#,
            r#"{"a":"abc"}"#,
            r#"{"a":1}"#,
            r#"{"a":"b","z":1}"#,
            r#"{"a":"b","n":1.0}"#,
            r#"{"a":"b","n":10}"#,
            r#"{"a":"b","n":-1}"#,
            r#"{"a":"b","l":["y"]}"#,
            r#"{"a":"b","l":["x","x"]}"#,
            "[]",
            "null",
        ] {
            assert!(!fits(bad), "{bad}");
        }
        let open = read("{}").unwrap();
        assert!(open.accepts(&Json::read_outside(b"[1]").unwrap()));
        assert!(!open.accepts(&Json::read_outside(br#"{"a":[1.5]}"#).unwrap()));
    }
}
