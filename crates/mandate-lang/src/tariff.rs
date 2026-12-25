//! The prices of one model (LOCK-60 to LOCK-62).

use mandate_runtime::{Currency, Dec, Fault, Int, Json};

use crate::Refusal;
use crate::binding::is_provider;
use crate::canonical::{Digest, digest, time_of};
use crate::ir::At;
use crate::node::{Node, Result, fault};
use crate::read::literal;

const TARIFF: &str = "mandate/tariff/1.0";

/// Where the prices were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// The service itself said them.
    Endpoint,
    /// A table that somebody keeps.
    Table,
}

/// A tariff that keeps every rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tariff {
    /// The kind of service.
    pub provider: String,
    /// The model's name.
    pub model: String,
    /// The currency of every price.
    pub currency: Currency,
    /// Where the prices were read.
    pub source: SourceKind,
    /// Which service or table that was.
    pub source_ref: String,
    /// When they were read.
    pub as_of: String,
    /// The bands of the UTC day, in order.
    pub bands: Vec<Band>,
    /// T.
    pub digest: Digest,
}

/// The prices of a million tokens in one part of the UTC day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    /// The minute it starts at.
    pub from: u64,
    /// The minute it ends before.
    pub to: u64,
    /// The price of input.
    pub input: Dec,
    /// The price of output.
    pub output: Dec,
    /// The price of input read from the cache.
    pub cache_read: Dec,
    /// The price of input written to the cache.
    pub cache_write: Dec,
}

impl Tariff {
    /// Reads a tariff.
    ///
    /// # Errors
    ///
    /// Any difference from its shape, a decimal that is not canonical, or
    /// `tariff`.
    pub fn read(json: &Json) -> Result<Tariff> {
        let node = Node::new(json);
        node.format(TARIFF)?;
        node.only(&[
            "as_of", "bands", "currency", "format", "model", "provider", "source",
        ])?;
        let source = node.need("source")?;
        source.only(&["kind", "ref"])?;
        let currency = node.need("currency")?;
        literal(currency.at, currency.text()?, |t| {
            Currency::parse(t).map(|_| ())
        })?;
        Ok(Tariff {
            provider: node
                .need("provider")?
                .shaped(is_provider, "a name of small letters, digits and _")?
                .to_owned(),
            model: node.need("model")?.filled()?.to_owned(),
            currency: Currency::parse(currency.text()?).map_err(|f| fault(f, currency.at))?,
            source: source.need("kind")?.one_of(&[
                ("endpoint", SourceKind::Endpoint),
                ("table", SourceKind::Table),
            ])?,
            source_ref: source.need("ref")?.filled()?.to_owned(),
            as_of: time_of(node.need("as_of")?)?,
            bands: bands(node.need("bands")?)?,
            digest: digest(TARIFF, json),
        })
    }

    /// What a call can cost at most, in millionths of the currency.
    ///
    /// # Errors
    ///
    /// `overflow` when the amount is beyond every price that can be paid.
    pub fn reserve(&self, tokens_in: Int, tokens_out: Int) -> std::result::Result<u64, Fault> {
        let mut input = Dec::ZERO;
        let mut output = Dec::ZERO;
        for band in &self.bands {
            for price in [band.input, band.cache_read, band.cache_write] {
                input = higher(input, price)?;
            }
            output = higher(output, band.output)?;
        }
        rounded_up([(input, tokens_in), (output, tokens_out)])
    }

    /// What a call has cost, in millionths of the currency, at the prices of a
    /// minute of the UTC day. The tokens are those of `input`, `cache_read`,
    /// `cache_write` and `output`.
    ///
    /// # Errors
    ///
    /// `overflow`, as for [`Tariff::reserve`], and for a minute that is in no
    /// day.
    pub fn cost(&self, minute: i64, tokens: [Int; 4]) -> std::result::Result<u64, Fault> {
        let minute = u64::try_from(minute).map_err(|_| Fault::Overflow)?;
        let mut bands = self.bands.iter();
        let band = bands.find(|band| band.from <= minute && minute < band.to);
        let band = band.ok_or(Fault::Overflow)?;
        let prices = [band.input, band.cache_read, band.cache_write, band.output];
        rounded_up(prices.into_iter().zip(tokens))
    }
}

/// The sum of the tokens at their prices, rounded up once.
fn rounded_up(all: impl IntoIterator<Item = (Dec, Int)>) -> std::result::Result<u64, Fault> {
    let mut cost = Dec::ZERO;
    for (price, tokens) in all {
        cost = cost.plus(price.times(Dec::new(i128::from(tokens.get()), 0)?)?)?;
    }
    let unit = 10i128.checked_pow(cost.scale()).ok_or(Fault::Overflow)?;
    let whole = cost.coefficient().checked_add(unit.saturating_sub(1));
    whole
        .and_then(|n| n.checked_div(unit))
        .and_then(|n| u64::try_from(n).ok())
        .ok_or(Fault::Overflow)
}

fn higher(a: Dec, b: Dec) -> std::result::Result<Dec, Fault> {
    Ok(if a.minus(b)?.is_negative() { b } else { a })
}

fn wrong(at: At, message: &str) -> Refusal {
    Refusal::new("tariff", at, message)
}

fn price(node: &Node) -> Result<Dec> {
    let text = node.text()?;
    let price = Dec::parse(text).map_err(|f| fault(f, node.at).naming(text))?;
    if price.is_negative() {
        return Err(wrong(node.at, "Write a price that is not negative."));
    }
    Ok(price)
}

fn bands(node: &Node) -> Result<Vec<Band>> {
    let mut next = 0;
    let mut out = Vec::new();
    for n in node.filled_list()? {
        n.only(&["cache_read", "cache_write", "from", "input", "output", "to"])?;
        let band = Band {
            from: n.need("from")?.count(0, 1440)?,
            to: n.need("to")?.count(0, 1440)?,
            input: price(n.need("input")?)?,
            output: price(n.need("output")?)?,
            cache_read: price(n.need("cache_read")?)?,
            cache_write: price(n.need("cache_write")?)?,
        };
        if band.from != next || band.to <= band.from {
            return Err(wrong(
                n.at,
                "Let each band start where the one before ends, without a gap or an overlap.",
            ));
        }
        next = band.to;
        out.push(band);
    }
    if next != 1440 {
        return Err(wrong(
            node.at,
            "Let the bands cover the day, from 0 to 1440.",
        ));
    }
    Ok(out)
}
