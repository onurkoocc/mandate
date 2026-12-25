use crate::fault::{Check, fault, must};
use crate::value::{Members, Value};

const DEPTH: usize = 64;
const LARGEST: i64 = 9_007_199_254_740_991;

pub(crate) fn read(bytes: &[u8]) -> Check<Value> {
    document(bytes, false)
}

pub(crate) fn read_loose(bytes: &[u8]) -> Check<Value> {
    document(bytes, true)
}

fn document(bytes: &[u8], loose: bool) -> Check<Value> {
    must(!bytes.starts_with(b"\xef\xbb\xbf"), "byte_order_mark")?;
    let text = str::from_utf8(bytes).map_err(|_| fault("invalid_utf8"))?;
    let mut reader = Reader { rest: text, loose };
    let value = reader.value(1)?;
    reader.space();
    must(reader.rest.is_empty(), "syntax")?;
    Ok(value)
}

struct Reader<'a> {
    rest: &'a str,
    loose: bool,
}

impl<'a> Reader<'a> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
    }

    fn take(&mut self, wanted: &str) -> bool {
        match self.rest.strip_prefix(wanted) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn next(&mut self) -> Check<char> {
        let mut chars = self.rest.chars();
        let next = chars.next().ok_or(fault("syntax"))?;
        self.rest = chars.as_str();
        Ok(next)
    }

    fn while_in(&mut self, wanted: impl Fn(char) -> bool) -> &'a str {
        let end = self.rest.find(|c| !wanted(c)).unwrap_or(self.rest.len());
        let (taken, rest) = self.rest.split_at(end);
        self.rest = rest;
        taken
    }

    fn value(&mut self, depth: usize) -> Check<Value> {
        self.space();
        must(depth <= DEPTH, "depth")?;
        if self.take("null") {
            return Ok(Value::Null);
        }
        if self.take("true") {
            return Ok(Value::Bool(true));
        }
        if self.take("false") {
            return Ok(Value::Bool(false));
        }
        if self.take("\"") {
            return self.string().map(Value::Text);
        }
        if self.take("[") {
            return self.list(depth.saturating_add(1));
        }
        if self.take("{") {
            return self.object(depth.saturating_add(1));
        }
        self.number()
    }

    fn list(&mut self, depth: usize) -> Check<Value> {
        let mut items = Vec::new();
        self.space();
        if self.take("]") {
            return Ok(Value::List(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.space();
            if self.take("]") {
                return Ok(Value::List(items));
            }
            must(self.take(","), "syntax")?;
        }
    }

    fn object(&mut self, depth: usize) -> Check<Value> {
        let mut members = Vec::new();
        self.space();
        if !self.take("}") {
            loop {
                self.space();
                must(self.take("\""), "syntax")?;
                let name = self.string()?;
                self.space();
                must(self.take(":"), "syntax")?;
                members.push((name, self.value(depth)?));
                self.space();
                if self.take("}") {
                    break;
                }
                must(self.take(","), "syntax")?;
            }
        }
        let members = Members::sorted(members).ok_or(fault("duplicate_name"))?;
        Ok(Value::Object(members))
    }

    fn string(&mut self) -> Check<String> {
        let mut out = String::new();
        loop {
            out.push_str(self.while_in(|c| c >= ' ' && c != '"' && c != '\\'));
            match self.next()? {
                '"' => return Ok(out),
                '\\' => out.push(self.escape()?),
                _ => return Err(fault("syntax")),
            }
        }
    }

    fn escape(&mut self) -> Check<char> {
        Ok(match self.next()? {
            'b' => '\u{8}',
            't' => '\t',
            'n' => '\n',
            'f' => '\u{c}',
            'r' => '\r',
            'u' => return self.unicode(),
            c @ ('"' | '\\' | '/') => c,
            _ => return Err(fault("syntax")),
        })
    }

    fn unicode(&mut self) -> Check<char> {
        let first = self.unit()?;
        if let Some(c) = char::from_u32(first) {
            return Ok(c);
        }
        let before = self.rest;
        if first < 0xDC00 && self.take("\\u") {
            let second = self.unit()?;
            let units = [first, second].map(|unit| u16::try_from(unit).unwrap_or_default());
            if let Some(Ok(c)) = char::decode_utf16(units).next() {
                return Ok(c);
            }
        }
        must(self.loose, "lone_surrogate")?;
        self.rest = before;
        Ok(char::REPLACEMENT_CHARACTER)
    }

    fn unit(&mut self) -> Check<u32> {
        let mut unit = 0_u32;
        for _ in 0..4 {
            let digit = self.next()?.to_digit(16).ok_or(fault("syntax"))?;
            unit = (unit << 4) | digit;
        }
        Ok(unit)
    }

    fn number(&mut self) -> Check<Value> {
        let whole = self.rest;
        let minus = self.take("-");
        let digits = self.while_in(|c| c.is_ascii_digit());
        must(!digits.is_empty(), "syntax")?;
        must(digits == "0" || !digits.starts_with('0'), "syntax")?;
        let mut plain = true;
        if self.take(".") {
            plain = false;
            must(!self.while_in(|c| c.is_ascii_digit()).is_empty(), "syntax")?;
        }
        if self.take("e") || self.take("E") {
            plain = false;
            let _ = self.take("+") || self.take("-");
            must(!self.while_in(|c| c.is_ascii_digit()).is_empty(), "syntax")?;
        }
        must(
            self.loose || plain && !(minus && digits == "0"),
            "number_form",
        )?;
        let length = whole.len().saturating_sub(self.rest.len());
        let number = whole.get(..length).and_then(|n| n.parse::<i64>().ok());
        let number = number.filter(|n| (-LARGEST..=LARGEST).contains(n));
        match number {
            Some(number) => Ok(Value::Int(number)),
            None if self.loose => Ok(Value::Null),
            None => Err(fault("number_range")),
        }
    }
}
