use mandate_runtime::Currency;

use super::types::Ty;
use crate::ir::{Program, Type};

/// The type of a value, for whoever evaluates a checked program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    /// The type of what never is there, or one that the program does not
    /// write, such as the key of an `Ambiguous<L, R>`.
    Any,
    /// `Bool`.
    Bool,
    /// `Int`.
    Int,
    /// `Dec`.
    Dec,
    /// `Text`.
    Text,
    /// `Date`.
    Date,
    /// `Month`.
    Month,
    /// `Currency`.
    Currency,
    /// `Money`, of one currency or of any.
    Money(Option<Currency>),
    /// `SourceRef`.
    Source,
    /// `Receipt`.
    Receipt,
    /// The enum of this name.
    Enum(String),
    /// The record of this name.
    Record(String),
    /// A record without a type, or one of the built-in ones, with its fields
    /// in order.
    Fields(Vec<(String, Shape)>),
    /// `Option`.
    Option(Box<Shape>),
    /// `List` and `Table`.
    List(Box<Shape>),
    /// `Reading`: the row and the value that nobody has accepted.
    Reading(Box<(Shape, Shape)>),
}

impl Shape {
    /// The type that a checked program writes.
    #[must_use]
    pub fn of(program: &Program, ty: &Type) -> Shape {
        Ty::of(program, ty).shape(program)
    }

    /// The type of a row, when this is one of a table.
    #[must_use]
    pub fn row(&self) -> &Shape {
        match self {
            Shape::List(row) => row,
            _ => &Shape::Any,
        }
    }
}

impl<'a> Ty<'a> {
    pub fn shape(&self, program: &'a Program) -> Shape {
        match self {
            Ty::Unknown | Ty::Hidden => Shape::Any,
            Ty::Bool => Shape::Bool,
            Ty::Int => Shape::Int,
            Ty::Dec => Shape::Dec,
            Ty::Text => Shape::Text,
            Ty::Date => Shape::Date,
            Ty::Month => Shape::Month,
            Ty::Currency => Shape::Currency,
            Ty::Money(currency) => Shape::Money(*currency),
            Ty::Source => Shape::Source,
            Ty::Receipt => Shape::Receipt,
            Ty::Enum(name) => Shape::Enum((*name).to_owned()),
            Ty::Record(name) => Shape::Record((*name).to_owned()),
            Ty::Option(ty) => Shape::Option(Box::new(ty.shape(program))),
            Ty::List(ty) => Shape::List(Box::new(ty.shape(program))),
            Ty::Reading(p) => {
                Shape::Reading(Box::new((p.0.shape(program), p.1.shape(program))))
            }
            Ty::Rejected
            | Ty::Document
            | Ty::EInvoice(_)
            | Ty::Fields(_)
            | Ty::Pair(_)
            | Ty::Ambiguous(_)
            | Ty::Open(_)
            | Ty::Answered(_) => Shape::Fields(
                self.fields(program)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(name, ty)| (name.to_owned(), ty.shape(program)))
                    .collect(),
            ),
        }
    }
}
