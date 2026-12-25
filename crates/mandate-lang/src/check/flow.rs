//! What a value is made of: model output that nobody accepted (IR-100), and
//! the class of the data (IR-52).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::ir::Class;

/// Stands for every row of a list and for the value in an `Option`.
pub const INSIDE: &str = "*";
const MAX_PARTS: usize = 1024;
const MAX_DEPTH: usize = 60;

/// `raw` and `class` hold for the whole value; `parts` are the fields that
/// hold more than that.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Flow<'a> {
    pub raw: bool,
    pub class: Class,
    parts: Option<Rc<BTreeMap<&'a str, Flow<'a>>>>,
}

impl<'a> Flow<'a> {
    pub fn new(raw: bool, class: Class) -> Flow<'a> {
        Flow {
            raw,
            class,
            parts: None,
        }
    }

    pub fn plain() -> Flow<'a> {
        Flow::new(false, Class::Public)
    }

    fn with(self, parts: impl IntoIterator<Item = (&'a str, Flow<'a>)>) -> Flow<'a> {
        let parts: BTreeMap<_, _> = parts
            .into_iter()
            .map(|(name, part)| (name, part.under(self.raw, self.class)))
            .filter(|(_, part)| *part != Flow::new(self.raw, self.class))
            .collect();
        Flow {
            parts: (!parts.is_empty()).then(|| Rc::new(parts)),
            ..self
        }
    }

    /// A record of these fields.
    pub fn record(parts: impl IntoIterator<Item = (&'a str, Flow<'a>)>) -> Flow<'a> {
        Flow::plain().with(parts)
    }

    /// A list of such rows, or an option of such a value.
    pub fn around(self) -> Flow<'a> {
        Flow::record([(INSIDE, self)])
    }

    /// The value with this added to all of it.
    pub fn under(self, raw: bool, class: Class) -> Flow<'a> {
        if (raw <= self.raw) && class <= self.class {
            return self;
        }
        let own = Flow::new(self.raw || raw, self.class.max(class));
        match self.parts {
            None => own,
            Some(parts) => own.with(parts.iter().map(|(name, part)| (*name, part.clone()))),
        }
    }

    /// A record made of a row, whose origin has at least this class.
    pub fn with_source(self, class: Class) -> Flow<'a> {
        let own = Flow::new(self.raw, self.class);
        let source = self.part("source").under(false, class);
        let parts = self.parts.unwrap_or_default();
        let others = parts.iter().filter(|(name, _)| **name != "source");
        let others = others.map(|(name, part)| (*name, part.clone()));
        own.with(others.chain([("source", source)]))
    }

    pub fn part(&self, name: &str) -> Flow<'a> {
        self.parts
            .as_ref()
            .and_then(|parts| parts.get(name))
            .cloned()
            .unwrap_or(Flow::new(self.raw, self.class))
    }

    /// Everything the value holds, as one.
    pub fn all(&self) -> Flow<'a> {
        let mut out = Flow::new(self.raw, self.class);
        for part in self.parts.iter().flat_map(|parts| parts.values()) {
            let part = part.all();
            out = Flow::new(out.raw || part.raw, out.class.max(part.class));
        }
        out
    }

    /// The value after it was accepted.
    pub fn released(&self) -> Flow<'a> {
        let own = Flow::new(false, self.class);
        match &self.parts {
            None => own,
            Some(parts) => own.with(parts.iter().map(|(name, part)| (*name, part.released()))),
        }
    }

    pub fn join(&self, other: &Flow<'a>) -> Flow<'a> {
        let own = Flow::new(self.raw || other.raw, self.class.max(other.class));
        let names: BTreeSet<&'a str> = self
            .parts
            .iter()
            .chain(&other.parts)
            .flat_map(|parts| parts.keys().copied())
            .collect();
        own.with(
            names
                .into_iter()
                .map(|name| (name, self.part(name).join(&other.part(name)))),
        )
    }

    /// The same, or all of it as one when it has too many parts to follow.
    pub fn bounded(self) -> Flow<'a> {
        let mut open = vec![(&self, 0_usize)];
        let mut count = 0_usize;
        let mut large = false;
        while let Some((flow, depth)) = open.pop() {
            count = count.saturating_add(1);
            large = count > MAX_PARTS || depth > MAX_DEPTH;
            if large {
                break;
            }
            let parts = flow.parts.iter().flat_map(|parts| parts.values());
            open.extend(parts.map(|part| (part, depth.saturating_add(1))));
        }
        if large { self.all() } else { self }
    }
}
