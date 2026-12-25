use std::collections::BTreeMap;
use std::fmt::Write;

use crate::dec::is_json_number;
use crate::{Fault, Int};

const MAX_DEPTH: u32 = 64;

/// A JSON value whose numbers keep their written digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number as it was written.
    Number(String),
    /// A string.
    Text(String),
    /// An array.
    List(Vec<Json>),
    /// An object.
    Object(BTreeMap<String, Json>),
}

impl Json {
    /// Reads a document, whose numbers are integers (CAN-1 to CAN-7).
    ///
    /// # Errors
    ///
    /// The fault the rule names.
    pub fn read(bytes: &[u8]) -> Result<Json, Fault> {
        read(bytes, false).map_err(|(fault, _)| fault)
    }

    /// [`Json::read`], with the byte offset at which a fault was met.
    ///
    /// # Errors
    ///
    /// The fault the rule names, and where.
    pub fn read_located(bytes: &[u8]) -> Result<Json, (Fault, usize)> {
        read(bytes, false)
    }

    /// Reads a document whose bytes must be its canonical text (CAN-13).
    ///
    /// # Errors
    ///
    /// `not_canonical`, or a fault of [`Json::read`].
    pub fn read_canonical(bytes: &[u8]) -> Result<Json, Fault> {
        let json = Json::read(bytes)?;
        if json.to_canonical().as_bytes() != bytes {
            return Err(Fault::NotCanonical);
        }
        Ok(json)
    }

    /// Reads what a model, an adapter or a file sent: a number may have a
    /// fraction, and no name may start with `$` (CAN-30 to CAN-33).
    ///
    /// # Errors
    ///
    /// The fault the rule names.
    pub fn read_outside(bytes: &[u8]) -> Result<Json, Fault> {
        read(bytes, true).map_err(|(fault, _)| fault)
    }

    /// The canonical text (CAN-10, CAN-11), for a value [`Json::read`] gave.
    #[must_use]
    pub fn to_canonical(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Number(n) => out.push_str(n),
            Json::Text(text) => write_text(out, text),
            Json::List(items) => write_list(out, items, |out, item| item.write(out)),
            Json::Object(members) => {
                let mut sorted: Vec<_> = members.iter().collect();
                sorted.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
                let members = sorted
                    .into_iter()
                    .map(|(name, value)| (name.as_str(), value));
                write_object(out, members, |out, value| value.write(out));
            }
        }
    }
}

pub(crate) fn write_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub(crate) fn write_list<T>(out: &mut String, items: &[T], item: impl Fn(&mut String, &T)) {
    out.push('[');
    for (i, one) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        item(out, one);
    }
    out.push(']');
}

pub(crate) fn write_object<'a, T: 'a>(
    out: &mut String,
    members: impl Iterator<Item = (&'a str, &'a T)>,
    member: impl Fn(&mut String, &T),
) {
    out.push('{');
    for (i, (name, value)) in members.enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_text(out, name);
        out.push(':');
        member(out, value);
    }
    out.push('}');
}

fn read(bytes: &[u8], outside: bool) -> Result<Json, (Fault, usize)> {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err((Fault::ByteOrderMark, 0));
    }
    let rest = std::str::from_utf8(bytes).map_err(|e| (Fault::InvalidUtf8, e.valid_up_to()))?;
    let mut reader = Reader { rest, outside };
    let value = reader.value(1).and_then(|value| {
        reader.space();
        if reader.rest.is_empty() {
            Ok(value)
        } else {
            Err(Fault::Syntax)
        }
    });
    value.map_err(|fault| (fault, bytes.len().saturating_sub(reader.rest.len())))
}

struct Reader<'a> {
    rest: &'a str,
    outside: bool,
}

impl Reader<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn take(&mut self, word: &str) -> bool {
        self.rest
            .strip_prefix(word)
            .map(|rest| self.rest = rest)
            .is_some()
    }

    fn take_after_space(&mut self, word: &str) -> bool {
        self.space();
        self.take(word)
    }

    fn next(&mut self) -> Result<char, Fault> {
        let mut chars = self.rest.chars();
        let c = chars.next().ok_or(Fault::Syntax)?;
        self.rest = chars.as_str();
        Ok(c)
    }

    fn value(&mut self, depth: u32) -> Result<Json, Fault> {
        if depth > MAX_DEPTH {
            return Err(Fault::Depth);
        }
        self.space();
        if self.take("{") {
            return self.object(depth);
        }
        if self.take("[") {
            return self.list(depth);
        }
        if self.take("\"") {
            return self.text().map(Json::Text);
        }
        for (word, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if self.take(word) {
                return Ok(value);
            }
        }
        self.number()
    }

    fn number(&mut self) -> Result<Json, Fault> {
        let end = self
            .rest
            .find(|c: char| !(c.is_ascii_digit() || "+-.eE".contains(c)))
            .unwrap_or(self.rest.len());
        let (written, rest) = self.rest.split_at_checked(end).ok_or(Fault::Syntax)?;
        if !is_json_number(written) {
            return Err(Fault::Syntax);
        }
        if !self.outside {
            Int::parse(written)?;
        }
        self.rest = rest;
        Ok(Json::Number(written.to_owned()))
    }

    fn list(&mut self, depth: u32) -> Result<Json, Fault> {
        let mut items = Vec::new();
        if self.take_after_space("]") {
            return Ok(Json::List(items));
        }
        loop {
            items.push(self.value(depth.saturating_add(1))?);
            if self.take_after_space("]") {
                return Ok(Json::List(items));
            }
            if !self.take(",") {
                return Err(Fault::Syntax);
            }
        }
    }

    fn object(&mut self, depth: u32) -> Result<Json, Fault> {
        let mut members = BTreeMap::new();
        if self.take_after_space("}") {
            return Ok(Json::Object(members));
        }
        loop {
            if !self.take_after_space("\"") {
                return Err(Fault::Syntax);
            }
            let name = self.text()?;
            if self.outside && name.starts_with('$') {
                return Err(Fault::ReservedName);
            }
            if members.contains_key(&name) {
                return Err(Fault::DuplicateName);
            }
            if !self.take_after_space(":") {
                return Err(Fault::Syntax);
            }
            let value = self.value(depth.saturating_add(1))?;
            members.insert(name, value);
            if self.take_after_space("}") {
                return Ok(Json::Object(members));
            }
            if !self.take(",") {
                return Err(Fault::Syntax);
            }
        }
    }

    fn text(&mut self) -> Result<String, Fault> {
        let mut out = String::new();
        loop {
            match self.next()? {
                '"' => return Ok(out),
                '\\' => out.push(self.escape()?),
                c if c < ' ' => return Err(Fault::Syntax),
                c => out.push(c),
            }
        }
    }

    fn escape(&mut self) -> Result<char, Fault> {
        Ok(match self.next()? {
            c @ ('"' | '\\' | '/') => c,
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let first = self.unit()?;
                let mut units = vec![first];
                if (0xd800..0xdc00).contains(&first) {
                    if !self.take("\\u") {
                        return Err(Fault::LoneSurrogate);
                    }
                    units.push(self.unit()?);
                }
                match char::decode_utf16(units).next() {
                    Some(Ok(c)) => c,
                    _ => return Err(Fault::LoneSurrogate),
                }
            }
            _ => return Err(Fault::Syntax),
        })
    }

    fn unit(&mut self) -> Result<u16, Fault> {
        let mut unit = 0u16;
        for _ in 0..4 {
            let digit = self.next()?.to_digit(16).ok_or(Fault::Syntax)?;
            unit = unit.wrapping_shl(4) | u16::try_from(digit).map_err(|_| Fault::Syntax)?;
        }
        Ok(unit)
    }
}
