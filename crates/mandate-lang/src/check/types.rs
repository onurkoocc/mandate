//! The types of values, and which one may stand for another.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::rc::Rc;

use mandate_runtime::Currency;

use crate::ir::{DefinitionKind, Program, Type};
use crate::refusal::cut;

pub const INVOICE_KINDS: [&str; 2] = ["sale", "refund"];

/// A type larger or deeper than this needs a name of its own.
const MAX_PARTS: usize = 2048;
const MAX_DEPTH: usize = 60;

/// A message shows so much of a type.
const MAX_SHOWN: usize = 160;

type Two<'a> = (Ty<'a>, Ty<'a>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty<'a> {
    /// The type of what never is there: the inside of `None`, a row of `[]`,
    /// what follows `stop`, or a value that was refused. It fits everywhere.
    Unknown,
    /// The key of an `Ambiguous<L, R>` that was written as a type.
    Hidden,
    Bool,
    Int,
    Dec,
    Text,
    Date,
    Month,
    Currency,
    Money(Option<Currency>),
    Source,
    Receipt,
    Rejected,
    Document,
    EInvoice(Currency),
    Enum(&'a str),
    Record(&'a str),
    /// A record without a type.
    Fields(Rc<Vec<(&'a str, Ty<'a>)>>),
    Option(Rc<Ty<'a>>),
    /// `List` and `Table`.
    List(Rc<Ty<'a>>),
    Pair(Rc<Two<'a>>),
    /// The two rows and the key.
    Ambiguous(Rc<(Ty<'a>, Ty<'a>, Ty<'a>)>),
    Reading(Rc<Two<'a>>),
    Open(Rc<Ty<'a>>),
    Answered(Rc<Two<'a>>),
}

impl fmt::Display for Ty<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        self.show(&mut out, 4)?;
        f.write_str(&cut(&out, MAX_SHOWN))
    }
}

impl<'a> Ty<'a> {
    fn show(&self, f: &mut String, depth: usize) -> fmt::Result {
        let Some(depth) = depth.checked_sub(1) else {
            return f.write_str("…");
        };
        let one = |f: &mut String, name: &str, ty: &Ty<'_>| {
            write!(f, "{name}<")?;
            ty.show(f, depth)?;
            f.write_str(">")
        };
        let two = |f: &mut String, name: &str, a: &Ty<'_>, b: &Ty<'_>| {
            write!(f, "{name}<")?;
            a.show(f, depth)?;
            f.write_str(", ")?;
            b.show(f, depth)?;
            f.write_str(">")
        };
        match self {
            Ty::Unknown => f.write_str("nothing"),
            Ty::Hidden => f.write_str("a key of unknown type"),
            Ty::Bool => f.write_str("Bool"),
            Ty::Int => f.write_str("Int"),
            Ty::Dec => f.write_str("Dec"),
            Ty::Text => f.write_str("Text"),
            Ty::Date => f.write_str("Date"),
            Ty::Month => f.write_str("Month"),
            Ty::Currency => f.write_str("Currency"),
            Ty::Money(None) => f.write_str("Money"),
            Ty::Money(Some(c)) => write!(f, "Money<{}>", c.code()),
            Ty::Source => f.write_str("SourceRef"),
            Ty::Receipt => f.write_str("Receipt"),
            Ty::Rejected => f.write_str("Rejected"),
            Ty::Document => f.write_str("Document"),
            Ty::EInvoice(c) => write!(f, "EInvoice<{}>", c.code()),
            Ty::Enum(name) | Ty::Record(name) => f.write_str(name),
            Ty::Fields(fields) => {
                f.write_str("{ ")?;
                for (i, (name, ty)) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    if i == 8 {
                        f.write_str("…")?;
                        break;
                    }
                    write!(f, "{name}: ")?;
                    ty.show(f, depth)?;
                }
                f.write_str(" }")
            }
            Ty::Option(ty) => one(f, "Option", ty),
            Ty::List(ty) => one(f, "List", ty),
            Ty::Open(ty) => one(f, "Open", ty),
            Ty::Pair(p) => two(f, "Pair", &p.0, &p.1),
            Ty::Ambiguous(p) => two(f, "Ambiguous", &p.0, &p.1),
            Ty::Reading(p) => two(f, "Reading", &p.0, &p.1),
            Ty::Answered(p) => two(f, "Answered", &p.0, &p.1),
        }
    }

    pub fn list(self) -> Ty<'a> {
        Ty::List(Rc::new(self))
    }

    pub fn option(self) -> Ty<'a> {
        Ty::Option(Rc::new(self))
    }

    /// The type that `ty` writes. The names of `ty` resolve.
    pub fn of(program: &'a Program, ty: &'a Type) -> Ty<'a> {
        let currency = ty.currency.as_deref().and_then(|c| Currency::parse(c).ok());
        let mut args = ty.args.iter().map(|arg| Ty::of(program, arg));
        let mut next = || args.next().unwrap_or(Ty::Unknown);
        match ty.name.as_str() {
            "Bool" => Ty::Bool,
            "Int" => Ty::Int,
            "Dec" => Ty::Dec,
            "Text" => Ty::Text,
            "Date" => Ty::Date,
            "Month" => Ty::Month,
            "Currency" => Ty::Currency,
            "Money" => Ty::Money(currency),
            "SourceRef" => Ty::Source,
            "Receipt" => Ty::Receipt,
            "Rejected" => Ty::Rejected,
            "Document" => Ty::Document,
            "InvoiceKind" => Ty::Enum("InvoiceKind"),
            "EInvoice" => currency.map_or(Ty::Unknown, Ty::EInvoice),
            "Option" => next().option(),
            "List" | "Table" => next().list(),
            "Open" => Ty::Open(Rc::new(next())),
            "Pair" => Ty::Pair(Rc::new((next(), next()))),
            "Ambiguous" => Ty::Ambiguous(Rc::new((next(), next(), Ty::Hidden))),
            "Reading" => Ty::Reading(Rc::new((next(), next()))),
            "Answered" => Ty::Answered(Rc::new((next(), next()))),
            name => match program.defs.get(name).map(|d| &d.kind) {
                Some(DefinitionKind::Record { .. }) => Ty::Record(name),
                Some(DefinitionKind::Enum { .. }) => Ty::Enum(name),
                _ => Ty::Unknown,
            },
        }
    }

    /// The fields of a record type in their order, or `None` for any other.
    pub fn fields(&self, program: &'a Program) -> Option<Vec<(&'a str, Ty<'a>)>> {
        Some(match self {
            Ty::Record(name) => match program.defs.get(*name).map(|d| &d.kind) {
                Some(DefinitionKind::Record { fields }) => fields
                    .iter()
                    .map(|f| (f.name.as_str(), Ty::of(program, &f.ty)))
                    .collect(),
                _ => return None,
            },
            Ty::Fields(fields) => fields.to_vec(),
            Ty::Pair(p) => vec![("left", p.0.clone()), ("right", p.1.clone())],
            Ty::Ambiguous(p) => vec![
                ("key", p.2.clone()),
                ("left", p.0.clone().list()),
                ("right", p.1.clone().list()),
                ("unmet", Ty::Text.list()),
            ],
            Ty::Reading(p) => vec![("row", p.0.clone()), ("value", p.1.clone())],
            Ty::Open(row) => vec![("row", (**row).clone()), ("unmet", Ty::Text.list())],
            Ty::Answered(p) => vec![("row", p.0.clone()), ("answer", p.1.clone())],
            Ty::Rejected => vec![
                ("source", Ty::Source),
                ("reason", Ty::Text),
                ("raw", Ty::Text),
            ],
            Ty::Document => vec![("name", Ty::Text), ("text", Ty::Text)],
            Ty::EInvoice(c) => vec![
                ("invoice_no", Ty::Text),
                ("kind", Ty::Enum("InvoiceKind")),
                ("issue_date", Ty::Date),
                ("seller_vkn", Ty::Text),
                ("seller_name", Ty::Text),
                ("iban", Ty::Text.option()),
                ("buyer_vkn", Ty::Text),
                ("buyer_name", Ty::Text),
                ("ettn", Ty::Text),
                ("net", Ty::Money(Some(*c))),
                ("vat", Ty::Money(Some(*c))),
                ("withheld", Ty::Money(Some(*c))),
                ("total", Ty::Money(Some(*c))),
                ("remarks", Ty::Text.list()),
            ],
            _ => return None,
        })
    }

    fn parts(&self) -> Vec<&Ty<'a>> {
        match self {
            Ty::Fields(fields) => fields.iter().map(|(_, ty)| ty).collect(),
            Ty::Option(ty) | Ty::List(ty) | Ty::Open(ty) => vec![ty],
            Ty::Pair(p) | Ty::Reading(p) | Ty::Answered(p) => vec![&p.0, &p.1],
            Ty::Ambiguous(p) => vec![&p.0, &p.1, &p.2],
            _ => Vec::new(),
        }
    }

    /// Whether the type is small enough to be worked with.
    pub fn fits_limits(&self) -> bool {
        let mut open = vec![(self, 0_usize)];
        let mut count = 0_usize;
        while let Some((ty, depth)) = open.pop() {
            count = count.saturating_add(1);
            if count > MAX_PARTS || depth > MAX_DEPTH {
                return false;
            }
            let depth = depth.saturating_add(1);
            open.extend(ty.parts().into_iter().map(|part| (part, depth)));
        }
        true
    }

    /// Whether `test` holds for the type or for one that it holds, also
    /// inside the records it names.
    pub fn holds(&self, program: &'a Program, test: impl Fn(&Ty<'a>) -> bool) -> bool {
        let mut seen = BTreeSet::new();
        let mut open = vec![self.clone()];
        while let Some(ty) = open.pop() {
            if test(&ty) {
                return true;
            }
            if let Ty::Record(name) = ty {
                if seen.insert(name) {
                    open.extend(ty.fields(program).into_iter().flatten().map(|(_, ty)| ty));
                }
            } else {
                open.extend(ty.parts().into_iter().cloned());
            }
        }
        false
    }

    /// Whether a value of this type may stand where `to` is expected, with
    /// nothing changed. A `Money<C>` is a `Money` of any currency.
    pub fn fits(&self, to: &Ty<'a>) -> bool {
        match (self, to) {
            (Ty::Unknown, _) => true,
            (Ty::Money(_), Ty::Money(None)) => true,
            (Ty::Option(a), Ty::Option(b)) | (Ty::List(a), Ty::List(b)) => a.fits(b),
            (Ty::Open(a), Ty::Open(b)) => a.fits(b),
            (Ty::Pair(a), Ty::Pair(b))
            | (Ty::Reading(a), Ty::Reading(b))
            | (Ty::Answered(a), Ty::Answered(b)) => a.0.fits(&b.0) && a.1.fits(&b.1),
            (Ty::Ambiguous(a), Ty::Ambiguous(b)) => {
                a.0.fits(&b.0) && a.1.fits(&b.1) && (b.2 == Ty::Hidden || a.2.fits(&b.2))
            }
            (Ty::Fields(a), Ty::Fields(b)) => {
                a.len() == b.len()
                    && a.iter().all(|(name, ty)| {
                        b.iter()
                            .find(|(other, _)| other == name)
                            .is_some_and(|(_, other)| ty.fits(other))
                    })
            }
            (a, b) => a == b,
        }
    }

    /// The type that stands for both, if they are one type.
    pub fn join(&self, other: &Ty<'a>) -> Option<Ty<'a>> {
        let both = |a: &Two<'a>, b: &Two<'a>| Some(Rc::new((a.0.join(&b.0)?, a.1.join(&b.1)?)));
        Some(match (self, other) {
            (Ty::Unknown, ty) | (ty, Ty::Unknown) => ty.clone(),
            (Ty::Option(a), Ty::Option(b)) => a.join(b)?.option(),
            (Ty::List(a), Ty::List(b)) => a.join(b)?.list(),
            (Ty::Open(a), Ty::Open(b)) => Ty::Open(Rc::new(a.join(b)?)),
            (Ty::Pair(a), Ty::Pair(b)) => Ty::Pair(both(a, b)?),
            (Ty::Reading(a), Ty::Reading(b)) => Ty::Reading(both(a, b)?),
            (Ty::Answered(a), Ty::Answered(b)) => Ty::Answered(both(a, b)?),
            (Ty::Ambiguous(a), Ty::Ambiguous(b)) => Ty::Ambiguous(Rc::new((
                a.0.join(&b.0)?,
                a.1.join(&b.1)?,
                a.2.join(&b.2).unwrap_or(Ty::Hidden),
            ))),
            (Ty::Fields(a), Ty::Fields(b)) if a.len() == b.len() => Ty::Fields(Rc::new(
                a.iter()
                    .map(|(name, ty)| {
                        let (_, other) = b.iter().find(|(other, _)| other == name)?;
                        Some((*name, ty.join(other)?))
                    })
                    .collect::<Option<_>>()?,
            )),
            (a, b) if a.fits(b) => b.clone(),
            (a, b) if b.fits(a) => a.clone(),
            _ => return None,
        })
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Ty::Int | Ty::Dec)
    }

    /// Whether `<` takes two values of this type (IR-80).
    pub fn has_order(&self) -> bool {
        matches!(
            self,
            Ty::Unknown | Ty::Int | Ty::Dec | Ty::Date | Ty::Month | Ty::Money(_)
        )
    }

    /// Whether a value is written as one text or one cell.
    pub fn is_plain(&self) -> bool {
        matches!(
            self,
            Ty::Unknown
                | Ty::Bool
                | Ty::Int
                | Ty::Dec
                | Ty::Text
                | Ty::Date
                | Ty::Month
                | Ty::Currency
                | Ty::Money(_)
                | Ty::Enum(_)
        )
    }

    /// Whether `==` takes these two (IR-80).
    pub fn compares(&self, other: &Ty<'a>) -> bool {
        match (self, other) {
            (Ty::Option(_) | Ty::Hidden, _) | (_, Ty::Option(_) | Ty::Hidden) => false,
            (Ty::Money(_), Ty::Money(_)) => true,
            (a, b) if a.is_number() && b.is_number() => true,
            (a, b) => a.join(b).is_some(),
        }
    }
}
