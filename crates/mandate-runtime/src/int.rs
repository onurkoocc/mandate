use std::fmt;

use crate::{Dec, Fault};

/// An integer within ±(2^53 − 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Int(i64);

impl Int {
    /// The greatest value.
    pub const MAX: Int = Int(9_007_199_254_740_991);
    /// The least value.
    pub const MIN: Int = Int(-9_007_199_254_740_991);
    /// Zero.
    pub const ZERO: Int = Int(0);

    /// `n` when it lies in the range.
    #[must_use]
    pub fn new(n: i64) -> Option<Int> {
        (Int::MIN.0..=Int::MAX.0).contains(&n).then_some(Int(n))
    }

    /// The number itself.
    #[must_use]
    pub fn get(self) -> i64 {
        self.0
    }

    /// The count of something.
    ///
    /// # Errors
    ///
    /// `overflow` past the greatest value.
    pub fn count(n: usize) -> Result<Int, Fault> {
        Int::exact(i64::try_from(n).ok())
    }

    fn exact(n: Option<i64>) -> Result<Int, Fault> {
        n.and_then(Int::new).ok_or(Fault::Overflow)
    }

    /// Reads a JSON number of a document (CAN-5, CAN-6).
    ///
    /// # Errors
    ///
    /// `number_form` or `number_range`.
    pub fn parse(text: &str) -> Result<Int, Fault> {
        let digits = text.strip_prefix('-').unwrap_or(text);
        let shortest = digits == "0" || !digits.starts_with('0');
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || !shortest
            || text == "-0"
        {
            return Err(Fault::NumberForm);
        }
        text.parse()
            .ok()
            .and_then(Int::new)
            .ok_or(Fault::NumberRange)
    }

    /// Reads a JSON number from outside where an `Int` is expected (CAN-32).
    ///
    /// # Errors
    ///
    /// `not_whole`, `number_range`, or `decimal_form` for what is no JSON
    /// number.
    pub fn from_outside(text: &str) -> Result<Int, Fault> {
        let dec = Dec::from_outside(text).map_err(|fault| match fault {
            Fault::DecimalScale => Fault::NotWhole,
            Fault::DecimalRange => Fault::NumberRange,
            other => other,
        })?;
        if dec.scale() > 0 {
            return Err(Fault::NotWhole);
        }
        i64::try_from(dec.coefficient())
            .ok()
            .and_then(Int::new)
            .ok_or(Fault::NumberRange)
    }

    /// `self + other`.
    ///
    /// # Errors
    ///
    /// `overflow`.
    pub fn plus(self, other: Int) -> Result<Int, Fault> {
        Int::exact(self.0.checked_add(other.0))
    }

    /// `self - other`.
    ///
    /// # Errors
    ///
    /// `overflow`.
    pub fn minus(self, other: Int) -> Result<Int, Fault> {
        Int::exact(self.0.checked_sub(other.0))
    }

    /// `self * other`.
    ///
    /// # Errors
    ///
    /// `overflow`.
    pub fn times(self, other: Int) -> Result<Int, Fault> {
        Int::exact(self.0.checked_mul(other.0))
    }

    /// `-self`.
    #[must_use]
    pub fn negated(self) -> Int {
        Int(self.0.wrapping_neg())
    }

    /// The absolute value.
    #[must_use]
    pub fn abs(self) -> Int {
        Int(self.0.wrapping_abs())
    }

    fn div_mod(self, other: Int) -> Result<(i64, i64), Fault> {
        let quotient = self.0.checked_div(other.0).ok_or(Fault::DivisionByZero)?;
        let rest = self.0.checked_rem(other.0).ok_or(Fault::DivisionByZero)?;
        if rest != 0 && (rest < 0) != (other.0 < 0) {
            return Ok((quotient.wrapping_sub(1), rest.wrapping_add(other.0)));
        }
        Ok((quotient, rest))
    }

    /// The quotient, rounded down.
    ///
    /// # Errors
    ///
    /// `division_by_zero`.
    pub fn div_floor(self, other: Int) -> Result<Int, Fault> {
        self.div_mod(other).map(|(quotient, _)| Int(quotient))
    }

    /// What [`Int::div_floor`] leaves; it has the sign of `other`.
    ///
    /// # Errors
    ///
    /// `division_by_zero`.
    pub fn mod_floor(self, other: Int) -> Result<Int, Fault> {
        self.div_mod(other).map(|(_, rest)| Int(rest))
    }
}

impl From<i32> for Int {
    fn from(n: i32) -> Int {
        Int(i64::from(n))
    }
}

impl fmt::Display for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
