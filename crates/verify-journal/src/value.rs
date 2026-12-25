use std::cmp::Ordering;
use std::fmt;

/// A JSON value as `spec/v1/canonical.md` reads it. `Display` writes its
/// canonical text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// An integer within ±(2^53 − 1)
    Int(i64),
    /// A string
    Text(String),
    /// An array
    List(Vec<Value>),
    /// An object
    Object(Members),
}

/// The members of an object, sorted as canonical text sorts them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Members(Vec<(String, Value)>);

static NULL: Value = Value::Null;

fn order(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

impl Members {
    pub(crate) fn sorted(mut members: Vec<(String, Value)>) -> Option<Self> {
        members.sort_by(|a, b| order(&a.0, &b.0));
        let twice = members
            .iter()
            .zip(members.iter().skip(1))
            .any(|(a, b)| a.0 == b.0);
        (!twice).then_some(Self(members))
    }

    /// The members in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// The member of this name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Value> {
        let at = self.0.binary_search_by(|(other, _)| order(other, name));
        at.ok()
            .and_then(|at| self.0.get(at))
            .map(|(_, value)| value)
    }
}

impl Value {
    /// An object of these members; of two with one name the last one stays.
    #[must_use]
    pub fn object<N: Into<String>>(members: impl IntoIterator<Item = (N, Value)>) -> Self {
        let mut kept: Vec<(String, Value)> = Vec::new();
        for (name, value) in members {
            let name = name.into();
            kept.retain(|(other, _)| *other != name);
            kept.push((name, value));
        }
        Self::Object(Members::sorted(kept).unwrap_or_default())
    }

    /// The member of this name, or `Null` when there is none.
    #[must_use]
    pub fn get(&self, name: &str) -> &Value {
        self.member(name).unwrap_or(&NULL)
    }

    pub(crate) fn member(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Object(members) => members.get(name),
            _ => None,
        }
    }

    pub(crate) fn members(&self) -> impl Iterator<Item = (&str, &Value)> {
        let members = match self {
            Self::Object(members) => Some(members),
            _ => None,
        };
        members.into_iter().flat_map(Members::iter)
    }

    /// The items of an array; none for anything else.
    #[must_use]
    pub fn items(&self) -> &[Value] {
        match self {
            Self::List(items) => items,
            _ => &[],
        }
    }

    /// The text of a string.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub(crate) fn str(&self) -> &str {
        self.text().unwrap_or_default()
    }

    /// The number of an integer.
    #[must_use]
    pub fn int(&self) -> Option<i64> {
        match self {
            Self::Int(number) => Some(*number),
            _ => None,
        }
    }

    pub(crate) fn num(&self) -> i64 {
        self.int().unwrap_or_default()
    }

    pub(crate) fn is_null(&self) -> bool {
        *self == Self::Null
    }

    pub(crate) fn is_true(&self) -> bool {
        *self == Self::Bool(true)
    }

    pub(crate) fn depth(&self) -> usize {
        let inner = match self {
            Self::List(items) => items.iter().map(Self::depth).max(),
            Self::Object(members) => members.iter().map(|(_, value)| value.depth()).max(),
            _ => None,
        };
        inner.unwrap_or(0).saturating_add(1)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<usize> for Value {
    fn from(number: usize) -> Self {
        Self::Int(i64::try_from(number).unwrap_or(i64::MAX))
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Int(number) => write!(f, "{number}"),
            Self::Text(text) => quoted(f, text),
            Self::List(items) => {
                f.write_str("[")?;
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Self::Object(members) => {
                f.write_str("{")?;
                for (at, (name, value)) in members.iter().enumerate() {
                    if at > 0 {
                        f.write_str(",")?;
                    }
                    quoted(f, name)?;
                    write!(f, ":{value}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn quoted(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    f.write_str("\"")?;
    let mut rest = text;
    while let Some(at) = rest.find(|c: char| c < ' ' || c == '"' || c == '\\') {
        let (plain, special) = rest.split_at(at);
        f.write_str(plain)?;
        let mut chars = special.chars();
        match chars.next() {
            Some('\u{8}') => f.write_str("\\b")?,
            Some('\t') => f.write_str("\\t")?,
            Some('\n') => f.write_str("\\n")?,
            Some('\u{c}') => f.write_str("\\f")?,
            Some('\r') => f.write_str("\\r")?,
            Some(c) if c < ' ' => write!(f, "\\u{:04x}", u32::from(c))?,
            Some(c) => write!(f, "\\{c}")?,
            None => {}
        }
        rest = chars.as_str();
    }
    f.write_str(rest)?;
    f.write_str("\"")
}
