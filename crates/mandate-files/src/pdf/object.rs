//! The objects of a PDF file and of its drawing steps.

use std::collections::BTreeMap;

pub(crate) type Dict = BTreeMap<String, Obj>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Obj {
    Null,
    Bool(bool),
    Num(f64),
    Name(String),
    Str(Vec<u8>),
    Arr(Vec<Obj>),
    Dict(Dict),
    Ref(u32),
    /// A keyword or a drawing step.
    Op(String),
}

impl Obj {
    pub(crate) fn num(&self) -> Option<f64> {
        match self {
            Obj::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// A whole number that is not negative.
    pub(crate) fn count(&self) -> Option<usize> {
        let n = self.num()?;
        if n.fract() != 0.0 || !(0.0..=4_294_967_295.0).contains(&n) {
            return None;
        }
        format!("{n:.0}").parse().ok()
    }

    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Obj::Name(name) => Some(name),
            _ => None,
        }
    }

    pub(crate) fn is_op(&self, name: &str) -> bool {
        matches!(self, Obj::Op(op) if op == name)
    }
}

pub(crate) struct Lexer<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

fn is_space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_mark(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn hex(b: u8) -> Option<u8> {
    char::from(b)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

const DEPTH: usize = 32;

impl<'a> Lexer<'a> {
    pub(crate) fn new(bytes: &'a [u8], at: usize) -> Lexer<'a> {
        Lexer { bytes, at }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn step(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.at = self.at.saturating_add(1);
        Some(byte)
    }

    pub(crate) fn skip_space(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b'%' {
                while self.peek().is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.step();
                }
            } else if is_space(byte) {
                self.step();
            } else {
                return;
            }
        }
    }

    pub(crate) fn at_end(&mut self) -> bool {
        self.skip_space();
        self.peek().is_none()
    }

    fn word(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.peek().is_some_and(|b| !is_space(b) && !is_mark(b)) {
            self.step();
        }
        self.bytes.get(start..self.at).unwrap_or_default()
    }

    /// The next object; `None` at the end or where there is none.
    pub(crate) fn next(&mut self) -> Option<Obj> {
        self.object(0)
    }

    fn object(&mut self, depth: usize) -> Option<Obj> {
        if depth > DEPTH {
            return None;
        }
        self.skip_space();
        match self.peek()? {
            b'/' => {
                self.step();
                self.name().map(Obj::Name)
            }
            b'(' => {
                self.step();
                self.string().map(Obj::Str)
            }
            b'[' => {
                self.step();
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    if self.peek()? == b']' {
                        self.step();
                        return Some(Obj::Arr(items));
                    }
                    items.push(self.object(depth.saturating_add(1))?);
                }
            }
            b'<' => {
                self.step();
                if self.peek()? != b'<' {
                    return self.hex_string().map(Obj::Str);
                }
                self.step();
                let mut dict = Dict::new();
                loop {
                    self.skip_space();
                    if self.peek()? == b'>' {
                        self.step();
                        return (self.step()? == b'>').then_some(Obj::Dict(dict));
                    }
                    let Obj::Name(key) = self.object(depth.saturating_add(1))? else {
                        return None;
                    };
                    let value = self.object(depth.saturating_add(1))?;
                    dict.insert(key, value);
                }
            }
            b')' | b'>' | b']' | b'{' | b'}' => None,
            _ => {
                let word = self.word();
                Some(self.reference(word).unwrap_or_else(|| plain(word)))
            }
        }
    }

    /// `12 0 R`, of which `word` is the first part.
    fn reference(&mut self, word: &[u8]) -> Option<Obj> {
        let number: u32 = whole(word)?;
        let back = self.at;
        self.skip_space();
        let generation: Option<u32> = whole(self.word());
        self.skip_space();
        if generation.is_some() && self.word() == b"R" {
            return Some(Obj::Ref(number));
        }
        self.at = back;
        None
    }

    fn name(&mut self) -> Option<String> {
        let mut out = Vec::new();
        let mut word = self.word().iter().copied();
        while let Some(byte) = word.next() {
            if byte == b'#' {
                let (high, low) = (hex(word.next()?)?, hex(word.next()?)?);
                out.push(high << 4 | low);
            } else {
                out.push(byte);
            }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    fn hex_string(&mut self) -> Option<Vec<u8>> {
        let mut digits = Vec::new();
        loop {
            match self.step()? {
                b'>' => break,
                b if is_space(b) => {}
                b => digits.push(hex(b)?),
            }
        }
        let pairs = digits.chunks(2);
        Some(
            pairs
                .map(|pair| {
                    let digit = |at: usize| pair.get(at).copied().unwrap_or(0);
                    digit(0) << 4 | digit(1)
                })
                .collect(),
        )
    }

    fn string(&mut self) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut open = 1_usize;
        loop {
            match self.step()? {
                b'(' => {
                    open = open.saturating_add(1);
                    out.push(b'(');
                }
                b')' => {
                    open = open.saturating_sub(1);
                    if open == 0 {
                        return Some(out);
                    }
                    out.push(b')');
                }
                b'\r' => {
                    if self.peek() == Some(b'\n') {
                        self.step();
                    }
                    out.push(b'\n');
                }
                b'\\' => self.escape(&mut out)?,
                byte => out.push(byte),
            }
        }
    }

    fn escape(&mut self, out: &mut Vec<u8>) -> Option<()> {
        match self.step()? {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'\n' => {}
            b'\r' => {
                if self.peek() == Some(b'\n') {
                    self.step();
                }
            }
            first @ b'0'..=b'7' => {
                let mut value = u32::from(first.wrapping_sub(b'0'));
                for _ in 0..2 {
                    match self.peek() {
                        Some(digit @ b'0'..=b'7') => {
                            self.step();
                            value = value << 3 | u32::from(digit.wrapping_sub(b'0'));
                        }
                        _ => break,
                    }
                }
                out.push(value.to_le_bytes().first().copied()?);
            }
            other => out.push(other),
        }
        Some(())
    }
}

fn whole<T: std::str::FromStr>(word: &[u8]) -> Option<T> {
    if word.is_empty() || !word.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(word).ok()?.parse().ok()
}

fn plain(word: &[u8]) -> Obj {
    let text = String::from_utf8_lossy(word);
    let number = !word.is_empty()
        && word
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'));
    if number && let Ok(n) = text.parse::<f64>() {
        return Obj::Num(n);
    }
    match text.as_ref() {
        "null" => Obj::Null,
        "true" => Obj::Bool(true),
        "false" => Obj::Bool(false),
        op => Obj::Op(op.to_owned()),
    }
}
