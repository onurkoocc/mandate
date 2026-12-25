use std::cmp::Ordering;
use std::fmt;

use crate::wide::Wide;
use crate::{Fault, Int};

/// How a result is rounded. There is no default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// To the nearest, a half away from zero.
    HalfUp,
    /// To the nearest, a half to the even digit.
    HalfEven,
    /// Towards zero.
    Down,
}

impl Rounding {
    /// The mode a program names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Rounding> {
        match name {
            "half_up" => Some(Rounding::HalfUp),
            "half_even" => Some(Rounding::HalfEven),
            "down" => Some(Rounding::Down),
            _ => None,
        }
    }
}

/// A decimal number: an `i128` coefficient and 0 to 18 digits after the
/// point, always in its shortest form, so equal numbers are the same value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dec {
    coefficient: i128,
    scale: u32,
}

impl Dec {
    /// The most digits after the point.
    pub const MAX_SCALE: u32 = 18;
    /// Zero.
    pub const ZERO: Dec = Dec {
        coefficient: 0,
        scale: 0,
    };

    /// `coefficient` with its last `scale` digits after the point.
    ///
    /// # Errors
    ///
    /// `overflow` when CAN-23 cannot hold the number.
    pub fn new(coefficient: i128, scale: u32) -> Result<Dec, Fault> {
        Dec::from_wide(
            coefficient < 0,
            Wide::new(coefficient.unsigned_abs()),
            scale,
        )
    }

    /// The digits, read without the point.
    #[must_use]
    pub fn coefficient(self) -> i128 {
        self.coefficient
    }

    /// How many digits stand after the point.
    #[must_use]
    pub fn scale(self) -> u32 {
        self.scale
    }

    /// True below zero.
    #[must_use]
    pub fn is_negative(self) -> bool {
        self.coefficient < 0
    }

    fn magnitude(self) -> u128 {
        self.coefficient.unsigned_abs()
    }

    fn from_wide(negative: bool, mut magnitude: Wide, mut scale: u32) -> Result<Dec, Fault> {
        while scale > 0 {
            let (shorter, 0) = magnitude.div10() else {
                break;
            };
            magnitude = shorter;
            scale = scale.saturating_sub(1);
        }
        if scale > Dec::MAX_SCALE {
            return Err(Fault::Overflow);
        }
        let coefficient = magnitude
            .to_u128()
            .and_then(|n| i128::try_from(n).ok())
            .map(|n| if negative { n.wrapping_neg() } else { n })
            .ok_or(Fault::Overflow)?;
        Ok(Dec { coefficient, scale })
    }

    /// Reads canonical decimal text (CAN-22, CAN-23).
    ///
    /// # Errors
    ///
    /// `decimal_form`, `decimal_scale` or `decimal_range`.
    pub fn parse(text: &str) -> Result<Dec, Fault> {
        let digits = text.strip_prefix('-').unwrap_or(text);
        let (whole, fraction) = match digits.split_once('.') {
            Some((_, "")) => return Err(Fault::DecimalForm),
            Some(parts) => parts,
            None => (digits, ""),
        };
        let shortest = (whole == "0" || !whole.starts_with('0')) && !fraction.ends_with('0');
        if !all_digits(whole)
            || !(fraction.is_empty() || all_digits(fraction))
            || !shortest
            || text == "-0"
        {
            return Err(Fault::DecimalForm);
        }
        let scale = short_scale(fraction.len())?;
        let coefficient = read_digits(whole.bytes().chain(fraction.bytes()))?;
        Ok(signed(text.starts_with('-'), coefficient, scale))
    }

    /// Reads a JSON number from outside, from its written digits (CAN-30,
    /// CAN-31).
    ///
    /// # Errors
    ///
    /// `decimal_scale` or `decimal_range`, or `decimal_form` for what is no
    /// JSON number.
    pub fn from_outside(text: &str) -> Result<Dec, Fault> {
        let number = Number::split(text).ok_or(Fault::DecimalForm)?;
        let all: Vec<u8> = number
            .whole
            .bytes()
            .chain(number.fraction.bytes())
            .skip_while(|b| *b == b'0')
            .collect();
        let zeros = all.iter().rev().take_while(|b| **b == b'0').count();
        let kept = all.len().saturating_sub(zeros);
        if kept == 0 {
            return Ok(Dec::ZERO);
        }
        let too_far = if number.exponent_negative {
            Fault::DecimalScale
        } else {
            Fault::DecimalRange
        };
        let exponent = match number.exponent.trim_start_matches('0') {
            "" => 0,
            digits if digits.len() > 9 => return Err(too_far),
            digits => digits.parse::<i64>().map_err(|_| too_far)?,
        };
        let exponent = if number.exponent_negative {
            exponent.wrapping_neg()
        } else {
            exponent
        };
        let exponent = exponent
            .saturating_add(i64::try_from(zeros).map_err(|_| Fault::DecimalRange)?)
            .saturating_sub(i64::try_from(number.fraction.len()).map_err(|_| Fault::DecimalScale)?);
        let up = usize::try_from(exponent).unwrap_or(0);
        let scale = if exponent < 0 {
            short_scale(usize::try_from(exponent.unsigned_abs()).unwrap_or(usize::MAX))?
        } else {
            0
        };
        if kept.saturating_add(up) > 40 {
            return Err(Fault::DecimalRange);
        }
        let digits = all.into_iter().take(kept);
        let coefficient = read_digits(digits.chain(std::iter::repeat_n(b'0', up)))?;
        Ok(signed(number.negative, coefficient, scale))
    }

    fn aligned(self, scale: u32) -> Result<Wide, Fault> {
        Wide::new(self.magnitude())
            .mul_pow10(scale.saturating_sub(self.scale))
            .ok_or(Fault::Overflow)
    }

    /// `self + other`.
    ///
    /// # Errors
    ///
    /// `overflow`.
    pub fn plus(self, other: Dec) -> Result<Dec, Fault> {
        let mut total = Total::default();
        total.add(self)?;
        total.add(other)?;
        total.get()
    }

    /// `self - other`.
    ///
    /// # Errors
    ///
    /// `overflow`.
    pub fn minus(self, other: Dec) -> Result<Dec, Fault> {
        self.plus(other.negated())
    }

    /// `self * other`.
    ///
    /// # Errors
    ///
    /// `overflow`, also for a product with more than 18 digits after the
    /// point.
    pub fn times(self, other: Dec) -> Result<Dec, Fault> {
        let product = Wide::new(self.magnitude())
            .mul(other.magnitude())
            .ok_or(Fault::Overflow)?;
        Dec::from_wide(
            self.is_negative() != other.is_negative(),
            product,
            self.scale.saturating_add(other.scale),
        )
    }

    /// `-self`.
    #[must_use]
    pub fn negated(self) -> Dec {
        Dec {
            coefficient: self.coefficient.wrapping_neg(),
            ..self
        }
    }

    /// The absolute value.
    #[must_use]
    pub fn abs(self) -> Dec {
        Dec {
            coefficient: self.coefficient.wrapping_abs(),
            ..self
        }
    }

    /// Rounds to `digits` digits after the point.
    ///
    /// # Errors
    ///
    /// `decimal_scale` when `digits` is not 0 to 18, or `overflow`.
    pub fn round(self, digits: Int, mode: Rounding) -> Result<Dec, Fault> {
        quotient(&[self], None, places(digits)?, mode)
    }

    /// `self ÷ by`, rounded to `digits` digits after the point.
    ///
    /// # Errors
    ///
    /// `decimal_scale` when `digits` is not 0 to 18, `division_by_zero` or
    /// `overflow`.
    pub fn ratio(self, by: Dec, digits: Int, mode: Rounding) -> Result<Dec, Fault> {
        quotient(&[self], Some(by), places(digits)?, mode)
    }

    /// The number with at least `places` digits after the point, without a
    /// sign: the part before the point and the part after it.
    pub(crate) fn split(self, places: u32) -> (String, String) {
        let scale = usize::try_from(self.scale).unwrap_or(0);
        let digits = format!("{:0>1$}", self.magnitude(), scale.saturating_add(1));
        let point = digits.len().saturating_sub(scale);
        let (whole, fraction) = digits.split_at_checked(point).unwrap_or((&digits, ""));
        let width = usize::try_from(places).unwrap_or(0);
        (whole.to_owned(), format!("{fraction:0<width$}"))
    }
}

/// The product of `factors` over `by`, rounded once.
pub(crate) fn quotient(
    factors: &[Dec],
    by: Option<Dec>,
    digits: u32,
    mode: Rounding,
) -> Result<Dec, Fault> {
    let one = Dec {
        coefficient: 1,
        scale: 0,
    };
    let by = by.unwrap_or(one);
    if by.coefficient == 0 {
        return Err(Fault::DivisionByZero);
    }
    let mut over = Wide::new(1);
    let mut scale = 0u32;
    let mut negative = by.is_negative();
    for factor in factors {
        over = over.mul(factor.magnitude()).ok_or(Fault::Overflow)?;
        scale = scale.saturating_add(factor.scale);
        negative ^= factor.is_negative();
    }
    let over = over
        .mul_pow10(by.scale.saturating_add(digits))
        .ok_or(Fault::Overflow)?;
    let under = Wide::new(by.magnitude())
        .mul_pow10(scale)
        .ok_or(Fault::Overflow)?;
    let (whole, rest) = over.div_rem(under).ok_or(Fault::DivisionByZero)?;
    let half = rest.add(rest).ok_or(Fault::Overflow)?.cmp(&under);
    let away = match (mode, half) {
        (Rounding::Down, _) | (_, Ordering::Less) => false,
        (Rounding::HalfEven, Ordering::Equal) => whole.is_odd(),
        _ => true,
    };
    let whole = if away {
        whole.add(Wide::new(1)).ok_or(Fault::Overflow)?
    } else {
        whole
    };
    Dec::from_wide(negative, whole, digits)
}

fn places(digits: Int) -> Result<u32, Fault> {
    u32::try_from(digits.get())
        .ok()
        .filter(|n| *n <= Dec::MAX_SCALE)
        .ok_or(Fault::DecimalScale)
}

fn short_scale(digits: usize) -> Result<u32, Fault> {
    u32::try_from(digits)
        .ok()
        .filter(|n| *n <= Dec::MAX_SCALE)
        .ok_or(Fault::DecimalScale)
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn read_digits(digits: impl Iterator<Item = u8>) -> Result<i128, Fault> {
    digits
        .into_iter()
        .try_fold(0i128, |n, b| {
            n.checked_mul(10)?
                .checked_add(i128::from(b.wrapping_sub(b'0')))
        })
        .ok_or(Fault::DecimalRange)
}

fn signed(negative: bool, coefficient: i128, scale: u32) -> Dec {
    let dec = Dec { coefficient, scale };
    if negative { dec.negated() } else { dec }
}

struct Number<'a> {
    negative: bool,
    whole: &'a str,
    fraction: &'a str,
    exponent_negative: bool,
    exponent: &'a str,
}

impl Number<'_> {
    fn split(text: &str) -> Option<Number<'_>> {
        let digits = text.strip_prefix('-').unwrap_or(text);
        let (mantissa, exponent) = match digits.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => (mantissa, Some(exponent)),
            None => (digits, None),
        };
        let (whole, fraction) = match mantissa.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (mantissa, None),
        };
        let power = exponent.map(|e| e.strip_prefix(['+', '-']).unwrap_or(e));
        let good = all_digits(whole)
            && (whole == "0" || !whole.starts_with('0'))
            && fraction.is_none_or(all_digits)
            && power.is_none_or(all_digits);
        good.then(|| Number {
            negative: text.starts_with('-'),
            whole,
            fraction: fraction.unwrap_or(""),
            exponent_negative: exponent.is_some_and(|e| e.starts_with('-')),
            exponent: power.unwrap_or(""),
        })
    }
}

/// True when `text` is a number of the JSON grammar.
pub(crate) fn is_json_number(text: &str) -> bool {
    Number::split(text).is_some()
}

/// An exact running sum: only the last result must fit a [`Dec`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Total {
    negative: bool,
    magnitude: Wide,
}

impl Default for Total {
    fn default() -> Total {
        Total {
            negative: false,
            magnitude: Wide::ZERO,
        }
    }
}

impl Total {
    pub(crate) fn add(&mut self, dec: Dec) -> Result<(), Fault> {
        let other = dec.aligned(Dec::MAX_SCALE)?;
        let magnitude = if self.negative == dec.is_negative() {
            self.magnitude.add(other)
        } else if self.magnitude >= other {
            self.magnitude.sub(other)
        } else {
            self.negative = dec.is_negative();
            other.sub(self.magnitude)
        };
        self.magnitude = magnitude.ok_or(Fault::Overflow)?;
        Ok(())
    }

    pub(crate) fn get(self) -> Result<Dec, Fault> {
        Dec::from_wide(self.negative, self.magnitude, Dec::MAX_SCALE)
    }
}

impl Ord for Dec {
    fn cmp(&self, other: &Dec) -> Ordering {
        let sign = self.coefficient.signum().cmp(&other.coefficient.signum());
        let scale = self.scale.max(other.scale);
        let size = match (self.aligned(scale), other.aligned(scale)) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            _ => Ordering::Equal,
        };
        sign.then(if self.is_negative() {
            size.reverse()
        } else {
            size
        })
    }
}

impl PartialOrd for Dec {
    fn partial_cmp(&self, other: &Dec) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<Int> for Dec {
    fn from(n: Int) -> Dec {
        Dec {
            coefficient: i128::from(n.get()),
            scale: 0,
        }
    }
}

impl fmt::Display for Dec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (whole, fraction) = self.split(0);
        let sign = if self.is_negative() { "-" } else { "" };
        let point = if fraction.is_empty() { "" } else { "." };
        write!(f, "{sign}{whole}{point}{fraction}")
    }
}
