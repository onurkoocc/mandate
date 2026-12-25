use std::collections::BTreeMap;

use mandate_runtime::{Dec, Fault, Json};

use crate::bytes::{as_int, as_text, get, members};

const COUNTS: [&str; 4] = ["asks", "seconds", "steps", "tokens"];

/// Tokens, steps, questions, seconds and money of a budget. What is not there
/// is not limited, or not used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Amounts {
    counts: BTreeMap<&'static str, i64>,
    spend: BTreeMap<String, Dec>,
}

impl Amounts {
    /// Reads the member of a document.
    ///
    /// # Errors
    ///
    /// `shape`, or the reason of CAN-22 or CAN-23 for a decimal. No amount is
    /// left out: one that is not read would count as nothing spent.
    pub fn read(json: &Json) -> Result<Amounts, &'static str> {
        let mut amounts = Amounts::default();
        for name in COUNTS {
            let count = get(json, name);
            if count != &Json::Null {
                amounts.counts.insert(name, as_int(count).ok_or("shape")?);
            }
        }
        for (currency, amount) in members(get(json, "spend")) {
            let amount = as_text(amount).ok_or("shape")?;
            let amount = Dec::parse(amount).map_err(Fault::name)?;
            amounts.spend.insert(currency.to_owned(), amount);
        }
        Ok(amounts)
    }

    /// `asks`, `seconds`, `steps` or `tokens`.
    #[must_use]
    pub fn count(&self, name: &str) -> Option<i64> {
        self.counts.get(name).copied()
    }

    /// The money of one currency.
    #[must_use]
    pub fn spend(&self, currency: &str) -> Option<Dec> {
        self.spend.get(currency).copied()
    }

    /// Adds, or `None` when the sum is too large to be written.
    #[must_use]
    pub fn plus(&self, other: &Amounts) -> Option<Amounts> {
        let mut sum = self.clone();
        for (name, n) in &other.counts {
            let old = sum.count(name).unwrap_or_default();
            sum.counts.insert(name, old.checked_add(*n)?);
        }
        for (currency, amount) in &other.spend {
            let new = match sum.spend(currency) {
                Some(old) => old.plus(*amount).ok()?,
                None => *amount,
            };
            sum.spend.insert(currency.clone(), new);
        }
        Some(sum)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.counts.is_empty() && self.spend.is_empty()
    }

    /// The first dimension in which `used` and this together pass `limits`.
    pub(crate) fn passes(&self, used: &Amounts, limits: &Amounts) -> Option<&'static str> {
        let Some(sum) = used.plus(self) else {
            return Some("limits_mismatch");
        };
        for name in self.counts.keys() {
            if let Some(limit) = limits.count(name)
                && sum.count(name).is_some_and(|n| n > limit)
            {
                return Some(name);
            }
        }
        let over = self.spend.keys().any(|currency| {
            let limit = limits.spend(currency);
            limit.is_some_and(|limit| sum.spend(currency).is_some_and(|n| n > limit))
        });
        over.then_some("spend")
    }

    /// Whether these limits have the members of `old` and none is lower.
    pub(crate) fn raises(&self, old: &Amounts) -> bool {
        self.counts.keys().eq(old.counts.keys())
            && self.spend.keys().eq(old.spend.keys())
            && self
                .counts
                .values()
                .zip(old.counts.values())
                .all(|(a, b)| a >= b)
            && self
                .spend
                .values()
                .zip(old.spend.values())
                .all(|(a, b)| a >= b)
    }
}
