//! Ed25519 in the one strict form of CAN-53 and CAN-55.
//!
//! `ed25519-compact` decides the signature: it refuses `S` that is not below
//! the group order and keys and points that are not canonical or of small
//! order. Its equation has the cofactor, so the equation without it is worked
//! out here as well. This module can only refuse more than that crate does.

use ed25519_compact::{PublicKey, Signature};
use sha2::{Digest as _, Sha512};

const SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Whether `signature` is a signature of `message` with the key whose SPKI
/// bytes are `public_key`.
#[must_use]
pub fn verify(public_key: &[u8], signature: &[u8], message: &[u8]) -> bool {
    let key = public_key
        .strip_prefix(&SPKI)
        .and_then(|raw| <[u8; 32]>::try_from(raw).ok());
    let (Some(key), Ok(signature)) = (key, <[u8; 64]>::try_from(signature)) else {
        return false;
    };
    PublicKey::new(key)
        .verify(message, &Signature::new(signature))
        .is_ok()
        && holds_exactly(&key, &signature, message)
}

fn holds_exactly(key: &[u8; 32], signature: &[u8; 64], message: &[u8]) -> bool {
    let Some((r, s)) = signature.split_first_chunk::<32>() else {
        return false;
    };
    let Ok(s) = <[u8; 32]>::try_from(s) else {
        return false;
    };
    let curve = Curve::new();
    let points = [r, key, &BASE].map(|encoded| curve.decode(encoded));
    let [Some(point), Some(owner), Some(base)] = points else {
        return false;
    };
    let hash = Sha512::new()
        .chain_update(r)
        .chain_update(key)
        .chain_update(message)
        .finalize();
    let left = curve.times(base, &s);
    let right = curve.plus(point, curve.times(owner, &below_order(&hash)));
    left.equals(right)
}

type Limbs = [u64; 4];

const BASE: [u8; 32] = [
    0x58, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
];
const ORDER: Limbs = [0x5812_631a_5cf5_d3ed, 0x14de_f9de_a2f7_9cd6, 0, 1 << 60];
const PRIME: Limbs = [u64::MAX - 18, u64::MAX, u64::MAX, u64::MAX >> 1];

fn is_below(a: &Limbs, b: &Limbs) -> bool {
    a.iter().rev().lt(b.iter().rev())
}

fn minus(mut a: Limbs, b: &Limbs) -> (Limbs, bool) {
    let mut borrow = false;
    for (x, y) in a.iter_mut().zip(b) {
        (*x, borrow) = x.borrowing_sub(*y, borrow);
    }
    (a, borrow)
}

fn plus(mut a: Limbs, b: &Limbs) -> (Limbs, bool) {
    let mut carry = false;
    for (x, y) in a.iter_mut().zip(b) {
        (*x, carry) = x.carrying_add(*y, carry);
    }
    (a, carry)
}

fn bits(bytes: &[u8]) -> impl Iterator<Item = bool> {
    bytes.iter().rev().flat_map(|byte| {
        let byte = *byte;
        (0..8)
            .rev()
            .map(move |i| byte.wrapping_shr(i).trailing_ones() > 0)
    })
}

fn below_order(hash: &[u8]) -> [u8; 32] {
    let mut rest = [0; 4];
    for bit in bits(hash) {
        rest = plus(rest, &rest).0;
        rest = plus(rest, &[u64::from(bit), 0, 0, 0]).0;
        if !is_below(&rest, &ORDER) {
            rest = minus(rest, &ORDER).0;
        }
    }
    to_bytes(&rest)
}

fn to_bytes(limbs: &Limbs) -> [u8; 32] {
    let mut out = [0; 32];
    let bytes = limbs.iter().flat_map(|x| x.to_le_bytes());
    for (to, from) in out.iter_mut().zip(bytes) {
        *to = from;
    }
    out
}

/// A number modulo 2^255 - 19, held as any number below 2^256.
#[derive(Clone, Copy)]
struct Field(Limbs);

impl Field {
    const ZERO: Field = Field([0; 4]);
    const ONE: Field = Field([1, 0, 0, 0]);

    /// `limbs` and `over` times 2^256, which is 38.
    fn folded(limbs: Limbs, over: u64) -> Field {
        let (limbs, carry) = plus(limbs, &[over.wrapping_mul(38), 0, 0, 0]);
        if carry {
            Field::folded(limbs, 1)
        } else {
            Field(limbs)
        }
    }

    fn plus(self, other: Field) -> Field {
        let (sum, carry) = plus(self.0, &other.0);
        Field::folded(sum, u64::from(carry))
    }

    fn minus(self, other: Field) -> Field {
        let (mut rest, mut borrow) = minus(self.0, &other.0);
        while borrow {
            (rest, borrow) = minus(rest, &[38, 0, 0, 0]);
        }
        Field(rest)
    }

    fn times(self, other: Field) -> Field {
        let mut product = [0u64; 8];
        for (i, a) in self.0.into_iter().enumerate() {
            let mut carry = 0;
            let mut places = product.iter_mut().skip(i);
            for b in other.0 {
                if let Some(place) = places.next() {
                    (*place, carry) = a.carrying_mul_add(b, *place, carry);
                }
            }
            if let Some(place) = places.next() {
                *place = carry;
            }
        }
        let [a, b, c, d, high @ ..] = product;
        let mut low = [a, b, c, d];
        let mut carry = 0;
        for (place, over) in low.iter_mut().zip(high) {
            (*place, carry) = over.carrying_mul_add(38, *place, carry);
        }
        Field::folded(low, carry)
    }

    fn power(self, exponent: &Limbs) -> Field {
        let mut out = Field::ONE;
        for bit in bits(&to_bytes(exponent)) {
            out = out.times(out);
            if bit {
                out = out.times(self);
            }
        }
        out
    }

    fn inverse(self) -> Field {
        self.power(&minus(PRIME, &[2, 0, 0, 0]).0)
    }

    fn least(self) -> Limbs {
        let mut limbs = self.0;
        while !is_below(&limbs, &PRIME) {
            limbs = minus(limbs, &PRIME).0;
        }
        limbs
    }

    fn is_odd(self) -> bool {
        let [low, ..] = self.least();
        low.trailing_ones() > 0
    }

    fn equals(self, other: Field) -> bool {
        self.minus(other).least() == [0; 4]
    }
}

/// (p + 3) / 8, and (p - 1) / 4, whose power of two is a root of -1.
const ROOT: Limbs = [u64::MAX - 1, u64::MAX, u64::MAX, u64::MAX >> 4];
const ROOT_OF_MINUS_ONE: Limbs = [u64::MAX - 4, u64::MAX, u64::MAX, u64::MAX >> 3];

/// x = X / Z, y = Y / Z and T = X Y / Z.
#[derive(Clone, Copy)]
struct Point {
    x: Field,
    y: Field,
    z: Field,
    t: Field,
}

impl Point {
    fn equals(self, other: Point) -> bool {
        self.x.times(other.z).equals(other.x.times(self.z))
            && self.y.times(other.z).equals(other.y.times(self.z))
    }
}

/// The curve -x² + y² = 1 + d x² y².
struct Curve {
    d: Field,
}

impl Curve {
    fn new() -> Curve {
        let part = Field([121_665, 0, 0, 0]).times(Field([121_666, 0, 0, 0]).inverse());
        Curve {
            d: Field::ZERO.minus(part),
        }
    }

    fn decode(&self, encoded: &[u8; 32]) -> Option<Point> {
        let mut limbs = [0; 4];
        let (chunks, _) = encoded.as_chunks::<8>();
        for (limb, bytes) in limbs.iter_mut().zip(chunks) {
            *limb = u64::from_le_bytes(*bytes);
        }
        let [a, b, c, top] = limbs;
        let y = Field([a, b, c, top & (u64::MAX >> 1)]);
        let square = y.times(y);
        let below = Field::ONE.plus(self.d.times(square));
        let square = square.minus(Field::ONE).times(below.inverse());
        let mut x = square.power(&ROOT);
        if !x.times(x).equals(square) {
            x = x.times(Field([2, 0, 0, 0]).power(&ROOT_OF_MINUS_ONE));
        }
        if !x.times(x).equals(square) {
            return None;
        }
        if x.is_odd() != (top >> 63 == 1) {
            x = Field::ZERO.minus(x);
        }
        Some(Point {
            x,
            y,
            z: Field::ONE,
            t: x.times(y),
        })
    }

    fn plus(&self, p: Point, q: Point) -> Point {
        let a = p.y.minus(p.x).times(q.y.minus(q.x));
        let b = p.y.plus(p.x).times(q.y.plus(q.x));
        let c = p.t.times(q.t).times(self.d.plus(self.d));
        let d = p.z.times(q.z.plus(q.z));
        let (e, f, g, h) = (b.minus(a), d.minus(c), d.plus(c), b.plus(a));
        Point {
            x: e.times(f),
            y: g.times(h),
            z: f.times(g),
            t: e.times(h),
        }
    }

    fn times(&self, p: Point, scalar: &[u8; 32]) -> Point {
        let mut out = Point {
            x: Field::ZERO,
            y: Field::ONE,
            z: Field::ONE,
            t: Field::ZERO,
        };
        for bit in bits(scalar) {
            out = self.plus(out, out);
            if bit {
                out = self.plus(out, p);
            }
        }
        out
    }
}
