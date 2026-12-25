use std::collections::BTreeMap;

use mandate_runtime::{Fault, Json};

use crate::ir::At;
use crate::refusal::shown;
use crate::{Refusal, names};

pub(crate) const MAX_BYTES: usize = 1_048_576;
pub(crate) const MAX_DEPTH: u32 = 60;
pub(crate) const MAX_INT: i64 = 9_007_199_254_740_991;

pub(crate) type Result<T> = std::result::Result<T, Refusal>;

#[derive(Debug)]
pub(crate) struct Node {
    pub at: At,
    pub value: Value,
}

#[derive(Debug)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
    List(Vec<Node>),
    Object(BTreeMap<String, Node>),
}

impl Node {
    pub fn new(json: &Json) -> Node {
        Node::numbered(json, &mut 0)
    }

    fn numbered(json: &Json, next: &mut u32) -> Node {
        let at = At(*next);
        *next = next.saturating_add(1);
        let value = match json {
            Json::Null => Value::Null,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => Value::Int(n.parse().unwrap_or(i64::MAX)),
            Json::Text(text) => Value::Text(text.clone()),
            Json::List(items) => {
                Value::List(items.iter().map(|x| Node::numbered(x, next)).collect())
            }
            Json::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|(name, x)| (name.clone(), Node::numbered(x, next)))
                    .collect(),
            ),
        };
        Node { at, value }
    }

    pub fn to_json(&self) -> Json {
        match &self.value {
            Value::Null => Json::Null,
            Value::Bool(b) => Json::Bool(*b),
            Value::Int(n) => Json::Number(n.to_string()),
            Value::Text(text) => Json::Text(text.clone()),
            Value::List(items) => Json::List(items.iter().map(Node::to_json).collect()),
            Value::Object(members) => Json::Object(
                members
                    .iter()
                    .map(|(name, x)| (name.clone(), x.to_json()))
                    .collect(),
            ),
        }
    }

    pub fn wrong(&self, expected: &str) -> Refusal {
        Refusal::new("wrong_shape", self.at, format!("Write {expected} here."))
    }

    pub fn text(&self) -> Result<&str> {
        match &self.value {
            Value::Text(text) => Ok(text),
            _ => Err(self.wrong("a text")),
        }
    }

    pub fn filled(&self) -> Result<&str> {
        match self.text()? {
            "" => Err(self.wrong("a text that is not empty")),
            text => Ok(text),
        }
    }

    pub fn shaped(&self, form: fn(&str) -> bool, expected: &str) -> Result<&str> {
        let text = self.text()?;
        if form(text) {
            Ok(text)
        } else {
            Err(self.wrong(expected).naming(text))
        }
    }

    pub fn name(&self) -> Result<String> {
        self.shaped(names::is_name, names::NAME).map(str::to_owned)
    }

    pub fn type_name(&self) -> Result<String> {
        self.shaped(names::is_type_name, names::TYPE_NAME)
            .map(str::to_owned)
    }

    pub fn int(&self, min: i64, max: i64) -> Result<i64> {
        match self.value {
            Value::Int(n) if (min..=max).contains(&n) => Ok(n),
            _ => Err(self.wrong(&format!("a whole number from {min} to {max}"))),
        }
    }

    pub fn count(&self, min: i64, max: i64) -> Result<u64> {
        self.int(min, max).map(i64::unsigned_abs)
    }

    pub fn list(&self) -> Result<&[Node]> {
        match &self.value {
            Value::List(items) => Ok(items),
            _ => Err(self.wrong("a list")),
        }
    }

    pub fn filled_list(&self) -> Result<&[Node]> {
        match self.list()? {
            [] => Err(self.wrong("a list with at least one item")),
            items => Ok(items),
        }
    }

    pub fn members(&self) -> Result<&BTreeMap<String, Node>> {
        match &self.value {
            Value::Object(members) => Ok(members),
            _ => Err(self.wrong("an object")),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self.value, Value::Null)
    }

    pub fn unless_null<'a, T>(&'a self, read: impl Fn(&'a Node) -> Result<T>) -> Result<Option<T>> {
        if self.is_null() {
            Ok(None)
        } else {
            read(self).map(Some)
        }
    }

    pub fn one_of<T: Copy>(&self, choices: &[(&str, T)]) -> Result<T> {
        let text = self.text()?;
        choices
            .iter()
            .find(|(name, _)| *name == text)
            .map(|(_, value)| *value)
            .ok_or_else(|| {
                let known: Vec<_> = choices.iter().map(|(name, _)| *name).collect();
                self.wrong(&format!("one of {}", known.join(", ")))
                    .naming(text)
            })
    }

    pub fn tag(&self, name: &str) -> Result<&str> {
        self.need(name)?.text()
    }

    pub fn maybe(&self, name: &str) -> Result<Option<&Node>> {
        Ok(self.members()?.get(name))
    }

    pub fn need(&self, name: &str) -> Result<&Node> {
        self.maybe(name)?.ok_or_else(|| {
            Refusal::new(
                "missing_field",
                self.at,
                format!("Add the member `{name}` to this object."),
            )
            .naming(name)
        })
    }

    pub fn only(&self, known: &[&str]) -> Result<()> {
        self.only_or_kept(known, &[])
    }

    pub fn only_or_kept(&self, known: &[&str], kept: &[(&str, &str)]) -> Result<()> {
        let members = self.members()?;
        for (name, node) in members {
            if let Some((_, feature)) = kept.iter().find(|(member, _)| member == name) {
                return Err(unsupported_feature(feature, node.at));
            }
        }
        for (name, node) in members {
            if !known.contains(&name.as_str()) {
                return Err(Refusal::new(
                    "unknown_field",
                    node.at,
                    format!(
                        "Remove the member `{}`; this object does not have it.",
                        shown(name)
                    ),
                )
                .naming(name));
            }
        }
        Ok(())
    }

    pub fn format(&self, expected: &str) -> Result<()> {
        let node = self.need("format")?;
        match &node.value {
            Value::Text(text) if text == expected => Ok(()),
            other => {
                let refusal = Refusal::new(
                    "unsupported_format",
                    node.at,
                    format!("Release 1.0.0 reads only the format `{expected}` here."),
                );
                Err(match other {
                    Value::Text(text) => refusal.naming(text),
                    _ => refusal,
                })
            }
        }
    }
}

pub(crate) fn unsupported_feature(feature: &str, at: At) -> Refusal {
    Refusal::new(
        "unsupported_feature",
        at,
        format!("Remove this: it needs `{feature}`, which release 1.0.0 does not have."),
    )
    .naming(feature)
}

pub(crate) fn depth(json: &Json) -> u32 {
    let inside = match json {
        Json::List(items) => items.iter().map(depth).max(),
        Json::Object(members) => members.values().map(depth).max(),
        _ => None,
    };
    inside.unwrap_or(0).saturating_add(1)
}

pub(crate) fn too_deep(at: At) -> Refusal {
    Refusal::new(
        "depth",
        at,
        "This is nested more than 60 levels deep; give inner parts a name of their own.",
    )
}

pub(crate) fn too_large(what: &str) -> Refusal {
    Refusal::new("size", At(0), format!("{what} must not be over 1 MiB."))
}

pub(crate) fn sorted<'a>(items: impl IntoIterator<Item = (&'a str, At)>) -> Result<()> {
    let mut last: Option<&str> = None;
    for (item, at) in items {
        if last == Some(item) {
            return Err(Refusal::new(
                "duplicate_item",
                at,
                format!("Write `{}` only once.", shown(item)),
            )
            .naming(item));
        }
        if last.is_some_and(|last| last.encode_utf16().gt(item.encode_utf16())) {
            return Err(Refusal::new(
                "not_sorted",
                at,
                format!("Sort this list; `{}` stands too late.", shown(item)),
            )
            .naming(item));
        }
        last = Some(item);
    }
    Ok(())
}

pub(crate) fn fault(fault: Fault, at: At) -> Refusal {
    let message = match fault {
        Fault::InvalidUtf8 => "Save the file as UTF-8; this byte is not valid UTF-8.",
        Fault::ByteOrderMark => "Save the file as UTF-8 without a byte order mark.",
        Fault::Syntax => "This is not one valid JSON value.",
        Fault::DuplicateName => "An object must not hold the same name twice.",
        Fault::LoneSurrogate => "This escape is half of a character; write both halves.",
        Fault::NumberForm => "Write the number as an integer, without a fraction or an exponent.",
        Fault::NumberRange => "Write an integer between -9007199254740991 and 9007199254740991.",
        Fault::Depth => "This is nested too deep.",
        Fault::NotCanonical => {
            "Write the object in canonical form: members sorted, no spaces, no needless escapes."
        }
        Fault::DecimalForm => {
            "Write the number in its shortest form, such as 0.5 or 12, without zeros at its ends."
        }
        Fault::DecimalScale => "Write at most 18 digits after the point.",
        Fault::DecimalRange => "This number has too many digits.",
        Fault::MoneyScale => "The amount is finer than the smallest unit of its currency.",
        Fault::Currency => "Use a currency code of ISO 4217 that language 1.0 knows, such as TRY.",
        Fault::Date => "Write a day that exists, as YYYY-MM-DD.",
        Fault::Month => "Write a month as YYYY-MM.",
        Fault::Digest => "Write a digest as sha256: and 64 lower case hex digits.",
        _ => "This value is not accepted.",
    };
    Refusal::new(fault.name(), at, message)
}
