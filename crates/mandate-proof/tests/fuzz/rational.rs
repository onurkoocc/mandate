//! Whole numbers without a limit, by the methods of a school book, and
//! fractions of them. It shares nothing with the arithmetic it judges.

use std::cmp::Ordering;

/// Digits of 32 bits, the lowest first, without zeros at the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole(Vec<u32>);

impl Whole {
    pub fn new(mut n: u128) -> Whole {
        let mut out = Vec::new();
        while n > 0 {
            out.push(n as u32);
            n >>= 32;
        }
        Whole(out)
    }

    fn trimmed(mut self) -> Whole {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
        self
    }

    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    pub fn plus(&self, other: &Whole) -> Whole {
        let mut out = Vec::new();
        let mut carry = 0u64;
        for i in 0..=self.0.len().max(other.0.len()) {
            let digit = |n: &Whole| u64::from(n.0.get(i).copied().unwrap_or(0));
            carry += digit(self) + digit(other);
            out.push(carry as u32);
            carry >>= 32;
        }
        Whole(out).trimmed()
    }

    /// `self - other`, for an `other` that is not greater.
    pub fn minus(&self, other: &Whole) -> Whole {
        let mut out = Vec::new();
        let mut borrow = 0i64;
        for (i, digit) in self.0.iter().enumerate() {
            let taken = i64::from(other.0.get(i).copied().unwrap_or(0)) + borrow;
            let rest = i64::from(*digit) - taken;
            borrow = i64::from(rest < 0);
            out.push((rest + (borrow << 32)) as u32);
        }
        assert_eq!(borrow, 0);
        Whole(out).trimmed()
    }

    pub fn times(&self, other: &Whole) -> Whole {
        let mut out = vec![0u32; self.0.len() + other.0.len()];
        for (i, a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, b) in other.0.iter().enumerate() {
                carry += u64::from(out[i + j]) + u64::from(*a) * u64::from(*b);
                out[i + j] = carry as u32;
                carry >>= 32;
            }
            out[i + other.0.len()] = carry as u32;
        }
        Whole(out).trimmed()
    }

    pub fn ten_to(power: u32) -> Whole {
        (0..power).fold(Whole::new(1), |all, _| all.times(&Whole::new(10)))
    }

    /// A tenth and the last digit.
    fn tenth(&self) -> (Whole, u64) {
        let (mut out, mut rest) = (self.0.clone(), 0u64);
        for digit in out.iter_mut().rev() {
            let all = rest << 32 | u64::from(*digit);
            *digit = (all / 10) as u32;
            rest = all % 10;
        }
        (Whole(out).trimmed(), rest)
    }

    fn doubled(&mut self, mut carry: bool) {
        for digit in &mut self.0 {
            let next = *digit >> 31 == 1;
            *digit = *digit << 1 | u32::from(carry);
            carry = next;
        }
        if carry {
            self.0.push(1);
        }
    }

    /// The quotient and the rest, bit by bit.
    pub fn over(&self, by: &Whole) -> (Whole, Whole) {
        assert!(!by.is_zero());
        let (mut quotient, mut rest) = (vec![0u32; self.0.len()], Whole::new(0));
        for i in (0..self.0.len()).rev() {
            for bit in (0..32).rev() {
                rest.doubled(self.0[i] >> bit & 1 == 1);
                if rest >= *by {
                    rest = rest.minus(by);
                    quotient[i] |= 1 << bit;
                }
            }
        }
        (Whole(quotient).trimmed(), rest)
    }

    pub fn small(&self) -> Option<u128> {
        if self.0.len() > 4 {
            return None;
        }
        Some(
            self.0
                .iter()
                .rev()
                .fold(0, |n, digit| n << 32 | u128::from(*digit)),
        )
    }
}

impl Ord for Whole {
    fn cmp(&self, other: &Whole) -> Ordering {
        let length = self.0.len().cmp(&other.0.len());
        length.then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }
}

impl PartialOrd for Whole {
    fn partial_cmp(&self, other: &Whole) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `over ÷ under`, exactly.
#[derive(Clone, Debug)]
pub struct Ratio {
    pub negative: bool,
    pub over: Whole,
    pub under: Whole,
}

impl Ratio {
    /// The number whose digits are `coefficient`, `scale` of them after the
    /// point.
    pub fn new(coefficient: i128, scale: u32) -> Ratio {
        Ratio {
            negative: coefficient < 0,
            over: Whole::new(coefficient.unsigned_abs()),
            under: Whole::ten_to(scale),
        }
    }

    pub fn plus(&self, other: &Ratio) -> Ratio {
        let (a, b) = (self.over.times(&other.under), other.over.times(&self.under));
        let under = self.under.times(&other.under);
        let (negative, over) = if self.negative == other.negative {
            (self.negative, a.plus(&b))
        } else if a >= b {
            (self.negative, a.minus(&b))
        } else {
            (other.negative, b.minus(&a))
        };
        Ratio {
            negative,
            over,
            under,
        }
    }

    pub fn times(&self, other: &Ratio) -> Ratio {
        Ratio {
            negative: self.negative != other.negative,
            over: self.over.times(&other.over),
            under: self.under.times(&other.under),
        }
    }

    /// `1 ÷ self`, for a number that is not zero.
    pub fn turned(&self) -> Ratio {
        Ratio {
            negative: self.negative,
            over: self.under.clone(),
            under: self.over.clone(),
        }
    }

    pub fn compare(&self, other: &Ratio) -> Ordering {
        let minus = Ratio {
            negative: !other.negative,
            ..other.clone()
        };
        let gap = self.plus(&minus);
        match (gap.over.is_zero(), gap.negative) {
            (true, _) => Ordering::Equal,
            (_, true) => Ordering::Less,
            _ => Ordering::Greater,
        }
    }

    /// The coefficient and the scale of the shortest decimal, when it has at
    /// most `places` digits after the point and at most 2^127 − 1 without it.
    pub fn exact(&self, places: u32) -> Option<(i128, u32)> {
        let (mut digits, rest) = self.over.times(&Whole::ten_to(places)).over(&self.under);
        if !rest.is_zero() {
            return None;
        }
        let mut scale = places;
        while let (shorter, 0) = digits.tenth()
            && scale > 0
        {
            digits = shorter;
            scale -= 1;
        }
        Some((self.signed(&digits)?, scale))
    }

    fn signed(&self, digits: &Whole) -> Option<i128> {
        let digits = i128::try_from(digits.small()?).ok()?;
        Some(if self.negative { -digits } else { digits })
    }

    /// Rounded to `places` digits: to the nearest with a half away from zero
    /// or to the even digit, or towards zero. `None` when it cannot be held.
    pub fn rounded(&self, places: u32, mode: &str) -> Option<(i128, u32)> {
        let (mut digits, rest) = self.over.times(&Whole::ten_to(places)).over(&self.under);
        let twice = rest.plus(&rest).cmp(&self.under);
        let is_odd = digits.0.first().is_some_and(|digit| digit % 2 == 1);
        let up = match mode {
            "half_up" => twice != Ordering::Less,
            "half_even" => twice == Ordering::Greater || twice == Ordering::Equal && is_odd,
            _ => false,
        };
        if up {
            digits = digits.plus(&Whole::new(1));
        }
        let rounded = Ratio {
            negative: self.negative,
            over: digits,
            under: Whole::ten_to(places),
        };
        rounded.exact(places)
    }
}
