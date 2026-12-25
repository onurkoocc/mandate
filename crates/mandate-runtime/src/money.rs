use std::fmt;

use crate::dec::quotient;
use crate::{Dec, Fault, Int, Rounding};

const DIGITS_0: &str = "\
    BIF CLP DJF GNF ISK JPY KMF KRW PYG RWF UGX VND VUV XAF \
    XOF XPF";
const DIGITS_2: &str = "\
    AED AFN ALL AMD AOA ARS AUD AWG AZN BAM BBD BDT BMD BND \
    BOB BRL BSD BTN BWP BYN BZD CAD CDF CHF CNY COP CRC CUP \
    CVE CZK DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS \
    GIP GMD GTQ GYD HKD HNL HTG HUF IDR ILS INR IRR JMD KES \
    KGS KHR KPW KYD KZT LAK LBP LKR LRD LSL MAD MDL MGA MKD \
    MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK \
    NPR NZD PAB PEN PGK PHP PKR PLN QAR RON RSD RUB SAR SBD \
    SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB \
    TJS TMT TOP TRY TTD TWD TZS UAH USD UYU UZS VED VES WST \
    XCD XCG YER ZAR ZMW ZWG";
const DIGITS_3: &str = "\
    BHD IQD JOD KWD LYD OMR TND";

/// A currency of `spec/v1/currencies.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Currency {
    code: &'static str,
    digits: u32,
}

impl Currency {
    /// Every currency of language 1.0.
    pub fn all() -> impl Iterator<Item = Currency> {
        [(DIGITS_0, 0), (DIGITS_2, 2), (DIGITS_3, 3)]
            .into_iter()
            .flat_map(|(codes, digits)| {
                codes
                    .split_whitespace()
                    .map(move |code| Currency { code, digits })
            })
    }

    /// The currency with this code (CAN-25).
    ///
    /// # Errors
    ///
    /// `currency`.
    pub fn parse(code: &str) -> Result<Currency, Fault> {
        Currency::all()
            .find(|c| c.code == code)
            .ok_or(Fault::Currency)
    }

    /// The three letters.
    #[must_use]
    pub fn code(self) -> &'static str {
        self.code
    }

    /// How many digits its smallest unit has after the point.
    #[must_use]
    pub fn digits(self) -> u32 {
        self.digits
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)
    }
}

/// An amount of one currency, never finer than its smallest unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Money {
    amount: Dec,
    currency: Currency,
}

impl Money {
    /// An amount (CAN-24).
    ///
    /// # Errors
    ///
    /// `money_scale` when the amount is finer than the smallest unit.
    pub fn new(amount: Dec, currency: Currency) -> Result<Money, Fault> {
        if amount.scale() > currency.digits {
            return Err(Fault::MoneyScale);
        }
        Ok(Money { amount, currency })
    }

    /// Reads canonical decimal text and a currency code.
    ///
    /// # Errors
    ///
    /// The faults of [`Currency::parse`], [`Dec::parse`] and [`Money::new`].
    pub fn parse(amount: &str, currency: &str) -> Result<Money, Fault> {
        let currency = Currency::parse(currency)?;
        Money::new(Dec::parse(amount)?, currency)
    }

    /// The number.
    #[must_use]
    pub fn amount(self) -> Dec {
        self.amount
    }

    /// The currency.
    #[must_use]
    pub fn currency(self) -> Currency {
        self.currency
    }

    /// The two amounts, when they are of one currency.
    ///
    /// # Errors
    ///
    /// `currency_mismatch`.
    pub fn amounts(self, other: Money) -> Result<(Dec, Dec), Fault> {
        if self.currency != other.currency {
            return Err(Fault::CurrencyMismatch);
        }
        Ok((self.amount, other.amount))
    }

    fn with(self, amount: Dec) -> Money {
        Money { amount, ..self }
    }

    /// `self + other`.
    ///
    /// # Errors
    ///
    /// `currency_mismatch` or `overflow`.
    pub fn plus(self, other: Money) -> Result<Money, Fault> {
        let (a, b) = self.amounts(other)?;
        a.plus(b).map(|sum| self.with(sum))
    }

    /// `self - other`.
    ///
    /// # Errors
    ///
    /// `currency_mismatch` or `overflow`.
    pub fn minus(self, other: Money) -> Result<Money, Fault> {
        self.plus(other.negated())
    }

    /// `self * by`.
    ///
    /// # Errors
    ///
    /// `overflow`.
    pub fn times(self, by: Int) -> Result<Money, Fault> {
        self.amount
            .times(by.into())
            .map(|product| self.with(product))
    }

    /// `-self`.
    #[must_use]
    pub fn negated(self) -> Money {
        self.with(self.amount.negated())
    }

    /// The absolute value.
    #[must_use]
    pub fn abs(self) -> Money {
        self.with(self.amount.abs())
    }
}

/// `m × a ÷ b`, rounded once, to the smallest unit of the currency.
///
/// # Errors
///
/// `division_by_zero` or `overflow`.
pub fn portion(m: Money, a: Dec, b: Dec, mode: Rounding) -> Result<Money, Fault> {
    quotient(&[m.amount, a], Some(b), m.currency.digits, mode).map(|amount| m.with(amount))
}

/// `m × rate` in `to`, rounded once, to its smallest unit.
///
/// # Errors
///
/// `overflow`.
pub fn convert(m: Money, rate: Dec, to: Currency, mode: Rounding) -> Result<Money, Fault> {
    let amount = quotient(&[m.amount, rate], None, to.digits, mode)?;
    Ok(Money {
        amount,
        currency: to,
    })
}
