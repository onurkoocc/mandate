//! A reader for the XML of workbooks and e-invoices. A DOCTYPE is refused, so
//! no entity can be defined and none can grow.

use std::borrow::Cow;

use crate::FileFault;

#[derive(Debug)]
pub(crate) struct Element<'a> {
    pub name: &'a str,
    pub attrs: Vec<(&'a str, Cow<'a, str>)>,
}

pub(crate) fn local(name: &str) -> &str {
    name.split_once(':').map_or(name, |(_, local)| local)
}

impl Element<'_> {
    pub(crate) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_ref())
    }

    pub(crate) fn attr_with_prefix(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key.split_once(':').is_some_and(|(_, local)| local == name))
            .map(|(_, value)| value.as_ref())
    }
}

#[derive(Debug)]
pub(crate) enum Event<'a> {
    Open(Element<'a>),
    Text(Cow<'a, str>),
    Close,
}

pub(crate) struct Reader<'a> {
    rest: &'a str,
    open: Vec<&'a str>,
    empty: bool,
    done: bool,
    depth: usize,
}

const MOST_ATTRS: usize = 256;

fn broken(what: &str) -> FileFault {
    FileFault::damaged(format!("the XML is not well formed: {what}"))
}

/// The text of an XML file. Only UTF-8 is read.
pub(crate) fn text(bytes: &[u8]) -> Result<&str, FileFault> {
    let rest = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    std::str::from_utf8(rest).map_err(|_| FileFault::new("not_utf8", "the XML is not UTF-8"))
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn is_allowed(c: char) -> bool {
    !matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

fn unescape(raw: &str, in_attribute: bool) -> Result<Cow<'_, str>, FileFault> {
    if !raw.chars().all(is_allowed) {
        return Err(broken("a control character"));
    }
    let plain = |c: char| c != '&' && c != '\r' && !(in_attribute && is_space(c));
    if raw.chars().all(plain) {
        return Ok(Cow::Borrowed(raw));
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '&' => {
                let tail = raw.get(at.saturating_add(1)..).unwrap_or_default();
                let (name, _) = tail.split_once(';').ok_or_else(|| broken("an open &"))?;
                out.push(entity(name)?);
                for _ in 0..=name.chars().count() {
                    chars.next();
                }
            }
            '\r' => {
                if chars.peek().is_some_and(|(_, next)| *next == '\n') {
                    chars.next();
                }
                out.push(if in_attribute { ' ' } else { '\n' });
            }
            '\t' | '\n' if in_attribute => out.push(' '),
            c => out.push(c),
        }
    }
    Ok(Cow::Owned(out))
}

fn entity(name: &str) -> Result<char, FileFault> {
    let known = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    };
    let number = || {
        let digits = name.strip_prefix('#')?;
        let point = match digits.strip_prefix('x') {
            Some(hex) if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                u32::from_str_radix(hex, 16).ok()?
            }
            None if digits.bytes().all(|b| b.is_ascii_digit()) => digits.parse().ok()?,
            _ => return None,
        };
        char::from_u32(point).filter(|c| is_allowed(*c))
    };
    known
        .or_else(number)
        .ok_or_else(|| broken("an unknown entity"))
}

impl<'a> Reader<'a> {
    pub(crate) fn new(text: &'a str, depth: usize) -> Reader<'a> {
        Reader {
            rest: text,
            open: Vec::new(),
            empty: false,
            done: false,
            depth,
        }
    }

    fn until(&mut self, end: &str, what: &str) -> Result<&'a str, FileFault> {
        let (inside, rest) = self.rest.split_once(end).ok_or_else(|| broken(what))?;
        self.rest = rest;
        Ok(inside)
    }

    fn skip(&mut self, start: &str) -> bool {
        match self.rest.strip_prefix(start) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    pub(crate) fn next(&mut self) -> Result<Option<Event<'a>>, FileFault> {
        if self.empty {
            self.empty = false;
            self.close();
            return Ok(Some(Event::Close));
        }
        loop {
            if self.rest.is_empty() {
                return if self.done && self.open.is_empty() {
                    Ok(None)
                } else {
                    Err(broken("the end is missing"))
                };
            }
            if self.skip("<!--") {
                self.until("-->", "an open comment")?;
            } else if self.skip("<![CDATA[") {
                let raw = self.until("]]>", "an open CDATA")?;
                if self.open.is_empty() || !raw.chars().all(is_allowed) {
                    return Err(broken("CDATA"));
                }
                return Ok(Some(Event::Text(Cow::Borrowed(raw))));
            } else if self.skip("<?") {
                let inside = self.until("?>", "an open instruction")?;
                declaration(inside)?;
            } else if self.rest.starts_with("<!") {
                return Err(FileFault::new("xml_doctype", "the XML has a DOCTYPE"));
            } else if self.skip("</") {
                let name = self
                    .until(">", "an open end tag")?
                    .trim_end_matches(is_space);
                if self.open.last() != Some(&name) {
                    return Err(broken("an end tag without its start"));
                }
                self.close();
                return Ok(Some(Event::Close));
            } else if self.skip("<") {
                return self.start().map(Some);
            } else {
                let end = self.rest.find('<').unwrap_or(self.rest.len());
                let (raw, rest) = self
                    .rest
                    .split_at_checked(end)
                    .ok_or_else(|| broken("text"))?;
                self.rest = rest;
                if !self.open.is_empty() {
                    return unescape(raw, false).map(|text| Some(Event::Text(text)));
                }
                if !raw.chars().all(is_space) {
                    return Err(broken("text outside the root"));
                }
            }
        }
    }

    fn close(&mut self) {
        self.open.pop();
        self.done = self.open.is_empty();
    }

    fn name(&mut self) -> Result<&'a str, FileFault> {
        let stop = |c: char| is_space(c) || matches!(c, '/' | '>' | '=' | '<' | '&' | '"' | '\'');
        let end = self.rest.find(stop).unwrap_or(self.rest.len());
        let (name, rest) = self
            .rest
            .split_at_checked(end)
            .ok_or_else(|| broken("a name"))?;
        if name.is_empty() || !name.chars().all(is_allowed) {
            return Err(broken("a missing name"));
        }
        self.rest = rest;
        Ok(name)
    }

    fn start(&mut self) -> Result<Event<'a>, FileFault> {
        if self.done {
            return Err(broken("two roots"));
        }
        if self.open.len() >= self.depth {
            return Err(FileFault::too_large("the XML is nested too deeply"));
        }
        let name = self.name()?;
        let mut attrs: Vec<(&'a str, Cow<'a, str>)> = Vec::new();
        loop {
            let trimmed = self.rest.trim_start_matches(is_space);
            let spaced = trimmed.len() < self.rest.len();
            self.rest = trimmed;
            if self.skip("/>") {
                self.empty = true;
                break;
            }
            if self.skip(">") {
                break;
            }
            if !spaced {
                return Err(broken("an attribute without a space"));
            }
            let key = self.name()?;
            self.rest = self.rest.trim_start_matches(is_space);
            if !self.skip("=") {
                return Err(broken("an attribute without a value"));
            }
            self.rest = self.rest.trim_start_matches(is_space);
            let raw = if self.skip("\"") {
                self.until("\"", "an open attribute")?
            } else if self.skip("'") {
                self.until("'", "an open attribute")?
            } else {
                return Err(broken("an attribute without quotes"));
            };
            if raw.contains('<') || attrs.iter().any(|(other, _)| *other == key) {
                return Err(broken("an attribute"));
            }
            if attrs.len() >= MOST_ATTRS {
                return Err(FileFault::too_large("an element has too many attributes"));
            }
            attrs.push((key, unescape(raw, true)?));
        }
        self.open.push(name);
        Ok(Event::Open(Element { name, attrs }))
    }
}

fn declaration(inside: &str) -> Result<(), FileFault> {
    let Some(rest) = inside.strip_prefix("xml") else {
        return Ok(());
    };
    let Some((_, rest)) = rest.split_once("encoding") else {
        return Ok(());
    };
    let value = rest.trim_matches(|c| is_space(c) || matches!(c, '=' | '"' | '\''));
    let name = value.split(['"', '\'']).next().unwrap_or_default();
    if name.eq_ignore_ascii_case("utf-8") || name.eq_ignore_ascii_case("us-ascii") {
        return Ok(());
    }
    Err(FileFault::new(
        "not_utf8",
        format!("the XML says that it is written as {name}, and only UTF-8 is read"),
    ))
}
