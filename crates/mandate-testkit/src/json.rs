use std::collections::HashSet;
use std::fmt;
use std::fmt::Write as _;

const DEEPEST: usize = 128;

/// A JSON value whose numbers are whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A whole number.
    Number(Int),
    /// A text.
    String(String),
    /// An array.
    Array(Vec<Value>),
    /// An object.
    Object(Map),
}

impl Value {
    /// The member `key` of an object.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_object()?.get(key)
    }

    /// The text of a string.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    /// The value of a number.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Number(n) => Some(n.get()),
            _ => None,
        }
    }

    /// The elements of an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The members of an object.
    #[must_use]
    pub fn as_object(&self) -> Option<&Map> {
        match self {
            Value::Object(map) => Some(map),
            _ => None,
        }
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<Int> for Value {
    fn from(n: Int) -> Self {
        Value::Number(n)
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::String(text)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::String(text.to_owned())
    }
}

impl From<Vec<Value>> for Value {
    fn from(items: Vec<Value>) -> Self {
        Value::Array(items)
    }
}

impl From<Map> for Value {
    fn from(map: Map) -> Self {
        Value::Object(map)
    }
}

/// A whole number from -(2^53-1) to 2^53-1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Int(i64);

impl Int {
    const MOST: i64 = 9_007_199_254_740_991;

    /// The number `n`, when it is in range.
    #[must_use]
    pub fn new(n: i64) -> Option<Int> {
        (-Self::MOST..=Self::MOST).contains(&n).then_some(Int(n))
    }

    /// The number `n`, or the largest one when it is larger.
    #[must_use]
    pub fn from_usize_saturating(n: usize) -> Int {
        Int(i64::try_from(n).map_or(Self::MOST, |n| n.min(Self::MOST)))
    }

    /// Its value.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// The members of an object, in the order they were read or added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map(Vec<(String, Value)>);

impl Map {
    /// An object without members.
    #[must_use]
    pub const fn new() -> Map {
        Map(Vec::new())
    }

    /// Sets a member; gives the value it had. A name keeps its place.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<Value>) -> Option<Value> {
        let (key, value) = (key.into(), value.into());
        if let Some(old) = self.get_mut(&key) {
            return Some(std::mem::replace(old, value));
        }
        self.0.push((key, value));
        None
    }

    /// Takes a member away; gives the value it had.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let at = self.0.iter().position(|(name, _)| name == key)?;
        Some(self.0.remove(at).1)
    }

    /// The value of a member.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        let mut all = self.0.iter();
        all.find(|(name, _)| name == key).map(|(_, value)| value)
    }

    /// The value of a member, to change it.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        let mut all = self.0.iter_mut();
        all.find(|(name, _)| name == key).map(|(_, value)| value)
    }

    /// Whether there is such a member.
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The members, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// The names, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(name, _)| name.as_str())
    }

    /// The number of members.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no members.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<K: Into<String>, V: Into<Value>> FromIterator<(K, V)> for Map {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(all: I) -> Self {
        let mut map = Map::new();
        for (key, value) in all {
            map.insert(key, value);
        }
        map
    }
}

/// The canonical text of `value`: RFC 8785, with the members in the order of
/// the UTF-16 code units of their names.
#[must_use]
pub fn canonicalize(value: &Value) -> String {
    let mut out = String::new();
    write(&mut out, value);
    out
}

fn write(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        Value::String(text) => write_text(out, text),
        Value::Array(items) => {
            for (at, item) in items.iter().enumerate() {
                out.push(if at == 0 { '[' } else { ',' });
                write(out, item);
            }
            out.push_str(if items.is_empty() { "[]" } else { "]" });
        }
        Value::Object(map) => {
            let mut members: Vec<_> = map.iter().collect();
            members.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            for (at, (name, item)) in members.into_iter().enumerate() {
                out.push(if at == 0 { '{' } else { ',' });
                write_text(out, name);
                out.push(':');
                write(out, item);
            }
            out.push_str(if map.is_empty() { "{}" } else { "}" });
        }
    }
}

fn write_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Reads strict JSON. It refuses what other readers change in silence: a name
/// that is there twice, a number that is not whole or too large, `-0`, half a
/// surrogate pair and bytes that are not UTF-8.
///
/// # Errors
///
/// What was found, and at which byte.
pub fn parse_json(bytes: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    let mut reader = Reader { text, at: 0 };
    let value = reader.value(DEEPEST);
    let value = value.and_then(|value| {
        reader.space();
        if reader.rest().is_empty() {
            return Ok(value);
        }
        Err("something after the value")
    });
    value.map_err(|what| format!("{what} at byte {}", reader.at))
}

struct Reader<'t> {
    text: &'t str,
    at: usize,
}

type Found<T> = Result<T, &'static str>;

impl<'t> Reader<'t> {
    fn rest(&self) -> &'t str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn space(&mut self) {
        let rest = self.rest();
        let left = rest.trim_start_matches([' ', '\t', '\n', '\r']);
        self.skip(rest.len().saturating_sub(left.len()));
    }

    fn skip(&mut self, bytes: usize) {
        self.at = self.at.saturating_add(bytes);
    }

    fn takes(&mut self, word: &str) -> bool {
        let is_there = self.rest().starts_with(word);
        if is_there {
            self.skip(word.len());
        }
        is_there
    }

    fn next(&mut self) -> Found<char> {
        let c = self.rest().chars().next().ok_or("the end")?;
        self.skip(c.len_utf8());
        Ok(c)
    }

    fn value(&mut self, deeper: usize) -> Found<Value> {
        let deeper = deeper.checked_sub(1).ok_or("too deep")?;
        self.space();
        if self.takes("{") {
            self.object(deeper).map(Value::Object)
        } else if self.takes("[") {
            self.array(deeper).map(Value::Array)
        } else if self.takes("\"") {
            self.string().map(Value::String)
        } else if self.takes("null") {
            Ok(Value::Null)
        } else if self.takes("true") {
            Ok(Value::Bool(true))
        } else if self.takes("false") {
            Ok(Value::Bool(false))
        } else {
            self.number().map(Value::Number)
        }
    }

    fn object(&mut self, deeper: usize) -> Found<Map> {
        let mut members = Vec::new();
        let mut names = HashSet::new();
        self.space();
        if self.takes("}") {
            return Ok(Map(members));
        }
        loop {
            self.space();
            if !self.takes("\"") {
                return Err("no name");
            }
            let name = self.string()?;
            if !names.insert(name.clone()) {
                return Err("a name that is there twice");
            }
            self.space();
            if !self.takes(":") {
                return Err("no colon");
            }
            members.push((name, self.value(deeper)?));
            self.space();
            if self.takes("}") {
                return Ok(Map(members));
            }
            if !self.takes(",") {
                return Err("no comma");
            }
        }
    }

    fn array(&mut self, deeper: usize) -> Found<Vec<Value>> {
        let mut items = Vec::new();
        self.space();
        if self.takes("]") {
            return Ok(items);
        }
        loop {
            items.push(self.value(deeper)?);
            self.space();
            if self.takes("]") {
                return Ok(items);
            }
            if !self.takes(",") {
                return Err("no comma");
            }
        }
    }

    fn string(&mut self) -> Found<String> {
        let mut out = String::new();
        loop {
            match self.next()? {
                '"' => return Ok(out),
                '\\' => out.push(self.escape()?),
                c if c < ' ' => return Err("a control character in a text"),
                c => out.push(c),
            }
        }
    }

    fn escape(&mut self) -> Found<char> {
        Ok(match self.next()? {
            c @ ('"' | '\\' | '/') => c,
            'b' => '\u{08}',
            'f' => '\u{0c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let first = self.unit()?;
                let is_high = (0xd800..0xdc00).contains(&first);
                let second = if is_high && self.takes("\\u") {
                    Some(self.unit()?)
                } else {
                    None
                };
                let units = [first].into_iter().chain(second);
                let mut read = char::decode_utf16(units);
                match (read.next(), read.next()) {
                    (Some(Ok(c)), None) => c,
                    _ => return Err("half a surrogate pair"),
                }
            }
            _ => return Err("an unknown escape"),
        })
    }

    fn unit(&mut self) -> Found<u16> {
        let digits = self.rest().get(..4).ok_or("a short escape")?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("an escape that is not hexadecimal");
        }
        self.skip(4);
        u16::from_str_radix(digits, 16).map_err(|_| "an escape that is not hexadecimal")
    }

    fn number(&mut self) -> Found<Int> {
        let rest = self.rest();
        let end = rest.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E'));
        let word = rest.get(..end.unwrap_or(rest.len())).unwrap_or_default();
        let digits = word.strip_prefix('-').unwrap_or(word);
        let is_whole = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        if !is_whole || word == "-0" || digits.len() > 1 && digits.starts_with('0') {
            return Err("no value, or a number that is not whole");
        }
        let number = word.parse().ok().and_then(Int::new);
        let number = number.ok_or("a number that is too large")?;
        self.skip(word.len());
        Ok(number)
    }
}

#[cfg(test)]
mod tests {
    use super::{canonicalize, parse_json};

    #[test]
    fn writes_what_it_reads_in_canonical_order() {
        for (given, wanted) in [
            (
                " { \"b\" : [ 1 , -2 ] , \"a\" : { } } ",
                r#"{"a":{},"b":[1,-2]}"#,
            ),
            (
                r#"["\u0041\ud83d\ude00\n\u0001",[],null]"#,
                "[\"A\u{1f600}\\n\\u0001\",[],null]",
            ),
            (
                "{\"\u{e000}\":true,\"\u{1f600}\":false}",
                "{\"\u{1f600}\":false,\"\u{e000}\":true}",
            ),
            ("9007199254740991", "9007199254740991"),
        ] {
            let value = parse_json(given.as_bytes());
            assert_eq!(value.as_ref().map(canonicalize), Ok(wanted.to_owned()));
        }
    }

    #[test]
    fn refuses_what_is_not_strict_json() {
        for given in [
            "",
            "1 2",
            "{\"a\":1,\"a\":2}",
            "{\"a\":1,}",
            "[1,]",
            "[1",
            "1.0",
            "1e3",
            "01",
            "-0",
            "-",
            "+1",
            "9007199254740992",
            "\"\\ud800\"",
            "\"\\ud800\\u0041\"",
            "\"\\udc00\"",
            "\"\\x\"",
            "\"\\u+123\"",
            "\"\n\"",
            "\"",
            "nul",
            "\u{feff}1",
            "'a'",
        ] {
            assert!(parse_json(given.as_bytes()).is_err(), "{given}");
        }
        assert!(parse_json(b"\"\xff\"").is_err());
        assert!(parse_json("[".repeat(200).as_bytes()).is_err());
    }
}
