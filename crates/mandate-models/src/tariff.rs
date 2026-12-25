//! The prices of a model, as a tariff of the language: from the table of this
//! package, which has the day it was read on, and for a limit in lira with a
//! rate that a person gives.

use std::collections::BTreeSet;

use mandate_runtime::{Currency, Date, Dec, Json, days_between};

use crate::fields::{Fields, text};
use crate::profile::{Profile, Runs};

const TABLE: &str = include_str!("../profiles/prices.json");

/// The days after which a table is old.
const OLD: i64 = 45;
/// The days after which a rate is not used.
const RATE_OLD: i64 = 7;
/// What a price in lira is multiplied by, for the rate of the day and that of
/// the bank. The 5% are an assumption.
const MARGIN: &str = "1.05";
const PRICES: [&str; 4] = ["cache_read", "cache_write", "input", "output"];

/// Why there is no tariff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The table has no price for the model at this address on this day.
    Price,
    /// A price in lira needs a rate.
    Rate,
    /// The rate is more than seven days old, or of a later day.
    RateOld,
    /// The table has prices in dollars, and only lira are worked out.
    Currency,
}

/// The lira for one dollar on a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rate {
    lira: Dec,
    day: Date,
    from: String,
}

impl Rate {
    /// The rate that a person gives, with where it is from, such as the number
    /// of a bulletin. `None` when it is not above 0 or nothing says where it
    /// is from.
    #[must_use]
    pub fn by_hand(lira: Dec, day: Date, from: &str) -> Option<Rate> {
        let fits = !lira.is_negative() && lira != Dec::ZERO && !from.is_empty();
        fits.then(|| Rate {
            lira,
            day,
            from: from.to_owned(),
        })
    }

    /// The selling rate in a bulletin of the Turkish central bank, the file
    /// `today.xml` that a person saved. Nothing here connects to the bank.
    #[must_use]
    pub fn from_bulletin(file: &[u8]) -> Option<Rate> {
        let file = std::str::from_utf8(file).ok()?;
        let (_, root) = file.split_once("<Tarih_Date ")?;
        let (root, rest) = root.split_once('>')?;
        let day = between(root, "Tarih=\"", "\"")?;
        let number = between(root, "Bulten_No=\"", "\"")?;
        let mut all = rest.split("<Currency ").skip(1);
        let dollar = all.find(|one| {
            let head = one.split_once('>').map_or("", |(head, _)| head);
            head.contains(" CurrencyCode=\"USD\"")
        })?;
        let (dollar, _) = dollar.split_once("</Currency>")?;
        if between(dollar, "<Unit>", "</Unit>")? != "1" {
            return None;
        }
        let lira = between(dollar, "<ForexSelling>", "</ForexSelling>")?;
        let mut parts = day.split('.');
        let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
        let day = Date::parse(&format!("{year}-{month}-{day}")).ok()?;
        Rate::by_hand(
            Dec::from_outside(lira).ok()?,
            day,
            &format!("TCMB {number}"),
        )
    }

    /// The lira for one dollar.
    #[must_use]
    pub fn lira(&self) -> Dec {
        self.lira
    }

    /// The day of the rate.
    #[must_use]
    pub fn day(&self) -> Date {
        self.day
    }

    /// Where it is from.
    #[must_use]
    pub fn from(&self) -> &str {
        &self.from
    }
}

fn between<'t>(text: &'t str, before: &str, after: &str) -> Option<&'t str> {
    let (_, rest) = text.split_once(before)?;
    rest.split_once(after).map(|(found, _)| found)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Band {
    from: u64,
    to: u64,
    prices: [Dec; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Price {
    provider: String,
    model: String,
    from: Option<Date>,
    until: Option<Date>,
    source: String,
    bands: Vec<Band>,
}

/// Prices in dollars for a million tokens, with the day they were read on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    read: Date,
    prices: Vec<Price>,
}

type Result<T> = std::result::Result<T, String>;

fn day(name: &str, text: &str) -> Result<Date> {
    Date::parse(text).map_err(|_| format!("{name} is no day"))
}

fn band(json: Json) -> Result<Band> {
    let mut fields = Fields::of(json, "bands")?;
    let mut prices = [Dec::ZERO; 4];
    for (price, name) in prices.iter_mut().zip(PRICES) {
        *price = Dec::parse(&fields.text(name)?)
            .ok()
            .filter(|price| !price.is_negative())
            .ok_or_else(|| format!("{name} is no price"))?;
    }
    let band = Band {
        from: fields.number("from")?,
        to: fields.number("to")?,
        prices,
    };
    fields.done()?;
    Ok(band)
}

/// The bands of all the prices together, with the highest of them in each.
fn highest(prices: &[&Price]) -> Vec<Band> {
    let bands = || prices.iter().flat_map(|price| &price.bands);
    let ends: BTreeSet<u64> = bands().map(|band| band.to).collect();
    let mut from = 0;
    let mut out = Vec::new();
    for to in ends {
        let mut most = [Dec::ZERO; 4];
        for band in bands().filter(|band| band.from <= from && to <= band.to) {
            for (most, price) in most.iter_mut().zip(band.prices) {
                *most = price.max(*most);
            }
        }
        out.push(Band {
            from,
            to,
            prices: most,
        });
        from = to;
    }
    out
}

fn price(json: Json) -> Result<Price> {
    let mut fields = Fields::of(json, "prices")?;
    let mut limit = |name| {
        let text = fields.maybe(name)?;
        text.map(|text| day(name, &text)).transpose()
    };
    let (from, until) = (limit("from")?, limit("until")?);
    let bands = fields.list("bands")?.into_iter().map(band);
    let price = Price {
        provider: fields.text("provider")?,
        model: fields.text("model")?,
        from,
        until,
        source: fields.text("source")?,
        bands: bands.collect::<Result<_>>()?,
    };
    fields.done()?;
    let mut next = 0;
    for band in &price.bands {
        if band.from != next || band.to <= band.from {
            return Err(format!("from of a band of {} is wrong", price.model));
        }
        next = band.to;
    }
    if next != 1440 {
        return Err(format!("to of the last band of {} is wrong", price.model));
    }
    Ok(price)
}

impl Table {
    /// The table of this package.
    ///
    /// # Errors
    ///
    /// Those of [`Table::read`].
    pub fn of_package() -> Result<Table> {
        Table::read(TABLE.as_bytes())
    }

    /// Reads a table.
    ///
    /// # Errors
    ///
    /// The name of a field that is missing, unknown or wrong.
    pub fn read(bytes: &[u8]) -> Result<Table> {
        let json = Json::read(bytes).map_err(|fault| fault.name().to_owned())?;
        let mut fields = Fields::of(json, "the table")?;
        let read = day("read", &fields.text("read")?)?;
        fields.one_of("currency", &[("USD", ())])?;
        let prices = fields.list("prices")?.into_iter().map(price);
        let prices = prices.collect::<Result<_>>()?;
        fields.done()?;
        Ok(Table { read, prices })
    }

    /// The day on which the prices were read.
    #[must_use]
    pub fn read_on(&self) -> Date {
        self.read
    }

    /// Whether a person should be told that the prices may have changed: they
    /// were read more than 45 days before.
    #[must_use]
    pub fn is_old(&self, today: Date) -> bool {
        days_between(self.read, today).get() > OLD
    }

    /// The tariff of a model, given as `model` or an entry of `models_by_step`
    /// of a binding, as a `mandate/tariff/1.0`. A model of this computer costs
    /// nothing. The factor of the address and the rate are in the prices. When
    /// the table knows a later price, the higher one of each counts already
    /// today, because a run keeps the tariff that it began with.
    ///
    /// # Errors
    ///
    /// What is [`Missing`].
    pub fn tariff(
        &self,
        binding: &Json,
        currency: Currency,
        today: Date,
        rate: Option<&Rate>,
    ) -> std::result::Result<Json, Missing> {
        let of = |name| text(binding, name).ok_or(Missing::Price);
        let (provider, model) = (of("provider")?, of("model")?);
        let profile = Profile::named(provider).ok_or(Missing::Price)?;
        let place = profile.place(of("endpoint")?).ok_or(Missing::Price)?;
        if profile.runs != Runs::Outside {
            let free = Band {
                from: 0,
                to: 1440,
                prices: [Dec::ZERO; 4],
            };
            let said = match profile.runs {
                Runs::Ollama => "It runs on this computer.",
                _ => "It has no price. It may run on another computer.",
            };
            return Ok(self.document(provider, model, currency, said, &[free]));
        }
        let is_ahead = |price: &&Price| {
            price.provider == provider
                && price.model == model
                && price.until.is_none_or(|until| today <= until)
        };
        let ahead: Vec<&Price> = self.prices.iter().filter(is_ahead).collect();
        let is_on = |price: &&&Price| price.from.is_none_or(|from| from <= today);
        let price = ahead.iter().find(is_on).ok_or(Missing::Price)?;
        let factor = Dec::parse(&place.factor).map_err(|_| Missing::Price)?;
        let mut said = format!("{}, times {}", price.source, place.factor);
        let changes = ahead.iter().filter_map(|price| price.from);
        if let Some(day) = changes.filter(|from| *from > today).min() {
            said = format!("{said}; the price changes on {day}, and the higher one counts");
        }
        let factor = match currency.code() {
            "USD" => factor,
            "TRY" => {
                let rate = rate.ok_or(Missing::Rate)?;
                let age = days_between(rate.day, today);
                if !(0..=RATE_OLD).contains(&age.get()) {
                    return Err(Missing::RateOld);
                }
                said = format!(
                    "{said}; 1 USD = {} TRY, {} of {}, and 5% more",
                    rate.lira, rate.from, rate.day
                );
                let margin = Dec::parse(MARGIN).map_err(|_| Missing::Rate)?;
                let whole = factor.times(rate.lira).and_then(|f| f.times(margin));
                whole.map_err(|_| Missing::Rate)?
            }
            _ => return Err(Missing::Currency),
        };
        let mut bands = highest(&ahead);
        for price in bands.iter_mut().flat_map(|band| band.prices.iter_mut()) {
            *price = price.times(factor).map_err(|_| Missing::Rate)?;
        }
        Ok(self.document(provider, model, currency, &said, &bands))
    }

    fn document(
        &self,
        provider: &str,
        model: &str,
        currency: Currency,
        said: &str,
        bands: &[Band],
    ) -> Json {
        let text = |text: &str| Json::Text(text.to_owned());
        let bands = bands.iter().map(|band| {
            let prices = PRICES.iter().zip(band.prices);
            let prices = prices.map(|(name, price)| (*name, Json::Text(price.to_string())));
            let ends = [("from", band.from), ("to", band.to)];
            object(prices.chain(ends.map(|(name, at)| (name, Json::Number(at.to_string())))))
        });
        let bands = bands.collect();
        object([
            ("format", text("mandate/tariff/1.0")),
            ("provider", text(provider)),
            ("model", text(model)),
            ("currency", text(currency.code())),
            (
                "source",
                object([("kind", text("table")), ("ref", text(said))]),
            ),
            ("as_of", Json::Text(format!("{}T00:00:00.000Z", self.read))),
            ("bands", Json::List(bands)),
        ])
    }
}

fn object<'n>(members: impl IntoIterator<Item = (&'n str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}
