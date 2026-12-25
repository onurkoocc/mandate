use std::cmp::Ordering;

const LIMBS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wide([u64; LIMBS]);

impl Wide {
    pub(crate) const ZERO: Wide = Wide([0; LIMBS]);

    pub(crate) fn new(n: u128) -> Wide {
        Wide([n as u64, (n >> 64) as u64, 0, 0, 0, 0, 0, 0])
    }

    pub(crate) fn to_u128(self) -> Option<u128> {
        let [low, high, rest @ ..] = self.0;
        rest.iter()
            .all(|limb| *limb == 0)
            .then(|| u128::from(low) | (u128::from(high) << 64))
    }

    pub(crate) fn is_odd(self) -> bool {
        self.0[0] & 1 == 1
    }

    pub(crate) fn add(self, other: Wide) -> Option<Wide> {
        let mut out = Wide::ZERO;
        let mut carry = false;
        for ((out, a), b) in out.0.iter_mut().zip(self.0).zip(other.0) {
            let (sum, first) = a.overflowing_add(b);
            let (sum, second) = sum.overflowing_add(u64::from(carry));
            *out = sum;
            carry = first || second;
        }
        (!carry).then_some(out)
    }

    pub(crate) fn sub(self, other: Wide) -> Option<Wide> {
        let mut out = Wide::ZERO;
        let mut borrow = false;
        for ((out, a), b) in out.0.iter_mut().zip(self.0).zip(other.0) {
            let (rest, first) = a.overflowing_sub(b);
            let (rest, second) = rest.overflowing_sub(u64::from(borrow));
            *out = rest;
            borrow = first || second;
        }
        (!borrow).then_some(out)
    }

    fn mul_limb(self, by: u64) -> Option<Wide> {
        let mut out = Wide::ZERO;
        let mut carry = 0u64;
        for (out, limb) in out.0.iter_mut().zip(self.0) {
            let product = u128::from(limb)
                .wrapping_mul(u128::from(by))
                .wrapping_add(u128::from(carry));
            *out = product as u64;
            carry = (product >> 64) as u64;
        }
        (carry == 0).then_some(out)
    }

    fn next_limb(self) -> Option<Wide> {
        let [a, b, c, d, e, f, g, top] = self.0;
        (top == 0).then_some(Wide([0, a, b, c, d, e, f, g]))
    }

    pub(crate) fn mul(self, by: u128) -> Option<Wide> {
        let low = self.mul_limb(by as u64)?;
        let high = self.mul_limb((by >> 64) as u64)?.next_limb()?;
        low.add(high)
    }

    pub(crate) fn mul_pow10(self, digits: u32) -> Option<Wide> {
        (0..digits).try_fold(self, |n, _| n.mul_limb(10))
    }

    pub(crate) fn div10(self) -> (Wide, u64) {
        let mut out = Wide::ZERO;
        let mut rest = 0u64;
        for (out, limb) in out.0.iter_mut().zip(self.0).rev() {
            let part = (u128::from(rest) << 64) | u128::from(limb);
            *out = (part / 10) as u64;
            rest = (part % 10) as u64;
        }
        (out, rest)
    }

    pub(crate) fn div_rem(self, by: Wide) -> Option<(Wide, Wide)> {
        if by == Wide::ZERO {
            return None;
        }
        let mut quotient = Wide::ZERO;
        let mut rest = Wide::ZERO;
        for limb in self.0.iter().rev() {
            for bit in (0..u64::BITS).rev() {
                rest = rest.add(rest)?;
                rest.0[0] |= limb.wrapping_shr(bit) & 1;
                quotient = quotient.add(quotient)?;
                if rest >= by {
                    rest = rest.sub(by)?;
                    quotient.0[0] |= 1;
                }
            }
        }
        Some((quotient, rest))
    }
}

impl Ord for Wide {
    fn cmp(&self, other: &Wide) -> Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }
}

impl PartialOrd for Wide {
    fn partial_cmp(&self, other: &Wide) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
