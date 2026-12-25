//! The values of Mandate 1.0 and the functions on them, by the rules of
//! `spec/v1/canonical.md` and `spec/v1/ir.md`. A result that a type cannot
//! hold is a named [`Fault`]; nothing panics, rounds in silence or passes
//! through a binary floating point number.

mod date;
mod dec;
mod fault;
mod int;
mod json;
mod money;
pub mod ops;
pub mod table;
pub mod text;
pub mod turkish;
mod unicode;
mod value;
mod wide;

pub use date::{Date, Month, days_between, workdays};
pub use dec::{Dec, Rounding};
pub use fault::Fault;
pub use int::Int;
pub use json::Json;
pub use money::{Currency, Money, convert, portion};
pub use value::{Enum, Origin, Receipt, Record, Row, Sources, Value};
