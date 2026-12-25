use std::collections::BTreeMap;

use crypto_bigint::U256;

use crate::times::millis;
use crate::value::Value;

pub(crate) const KINDS_OF_TOKENS: [&str; 4] = ["cache_read", "cache_write", "input", "output"];

/// Whether `spend` is what these counts cost by a tariff at this time: the sum of
/// the tokens at the prices of a million, in millionths and rounded up once
/// (LOCK-62). Every number is a multiple of 10^-18 of a millionth here: a
/// count has at most 53 bits and a price 127, so nothing is above 2^242.
pub(crate) fn is_price(tariff: &Value, counts: &[i64; 4], spend: &Value, at: &str) -> bool {
    let currency = tariff.get("currency").str();
    let only = spend.members().map(|(name, _)| name).eq([currency]);
    let minute = millis(at).map(|ms| ms.div_euclid(60_000).rem_euclid(1440));
    let mut bands = tariff.get("bands").items().iter();
    let band = bands.find(|band| {
        minute.is_some_and(|now| band.get("from").num() <= now && now < band.get("to").num())
    });
    let (Some(band), Some(paid)) = (band, scaled(spend.get(currency).str(), 6)) else {
        return false;
    };
    let mut sum = U256::ZERO;
    for (kind, n) in KINDS_OF_TOKENS.iter().zip(counts) {
        let (Some(price), Ok(n)) = (scaled(band.get(kind).str(), 18), u128::try_from(*n)) else {
            return false;
        };
        sum = sum.wrapping_add(&price.wrapping_mul(&U256::from(n)));
    }
    let unit = U256::from(UNIT);
    let paid = paid.wrapping_mul(&unit);
    only && sum <= paid && paid < sum.wrapping_add(&unit)
}

/// What the attempts of a run use of its budget: counts by their name and money
/// by its currency (JNL-97).
#[derive(Default)]
pub(crate) struct Used(BTreeMap<String, U256>);

impl Used {
    pub(crate) fn add(&mut self, amounts: &Value) {
        for (name, n) in units(amounts) {
            let sum = self.0.entry(name.to_owned()).or_default();
            *sum = sum.wrapping_add(&n);
        }
    }

    pub(crate) fn take(&mut self, amounts: &Value) {
        for (name, n) in units(amounts) {
            let sum = self.0.entry(name.to_owned()).or_default();
            *sum = sum.wrapping_sub(&n);
        }
    }

    /// Whether a reservation passes no limit that it names.
    pub(crate) fn leaves(&self, reserved: &Value, limits: &Value) -> bool {
        let limits: BTreeMap<_, _> = units(limits).collect();
        units(reserved).all(|(name, n)| {
            let sum = self.0.get(name).copied().unwrap_or_default();
            let limit = limits.get(name);
            limit.is_none_or(|limit| sum.wrapping_add(&n) <= *limit)
        })
    }
}

fn units(amounts: &Value) -> impl Iterator<Item = (&str, U256)> {
    let counts = ["asks", "seconds", "steps", "tokens"].into_iter();
    let counts = counts.filter_map(|name| {
        let count = u128::try_from(amounts.get(name).int()?).ok()?;
        Some((name, U256::from(count)))
    });
    let money = amounts.get("spend").members();
    counts.chain(money.filter_map(|(currency, n)| Some((currency, scaled(n.str(), 18)?))))
}

const UNIT: u128 = 1_000_000_000_000_000_000;

/// A decimal as a whole number of units with `digits` places, when it has no
/// more places than that.
fn scaled(decimal: &str, digits: usize) -> Option<U256> {
    let (whole, rest) = decimal.split_once('.').unwrap_or((decimal, ""));
    let more = u32::try_from(digits.checked_sub(rest.len())?).ok()?;
    let coefficient: u128 = format!("{whole}{rest}").parse().ok()?;
    let factor = U256::from(10_u128.checked_pow(more)?);
    Some(U256::from(coefficient).wrapping_mul(&factor))
}
