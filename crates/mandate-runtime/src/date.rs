use std::collections::BTreeSet;
use std::fmt;

use crate::{Fault, Int};

const LAST_YEAR: i64 = 9999;
const LAST_DAY: i64 = 3_652_059;

/// A month of the proleptic Gregorian calendar, year 1 to 9999.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month {
    year: i64,
    month: i64,
}

/// A day of the proleptic Gregorian calendar, year 1 to 9999.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    month: Month,
    day: i64,
}

fn number(text: &str, width: usize) -> Option<i64> {
    let good = text.len() == width && text.bytes().all(|b| b.is_ascii_digit());
    good.then(|| text.parse().ok()).flatten()
}

fn days_before_year(year: i64) -> i64 {
    let y = year.wrapping_sub(1);
    y.wrapping_mul(365)
        .wrapping_add(y / 4)
        .wrapping_sub(y / 100)
        .wrapping_add(y / 400)
}

impl Month {
    /// The month `month` of `year`.
    ///
    /// # Errors
    ///
    /// `month` when it does not exist.
    pub fn new(year: i64, month: i64) -> Result<Month, Fault> {
        if !(1..=LAST_YEAR).contains(&year) || !(1..=12).contains(&month) {
            return Err(Fault::Month);
        }
        Ok(Month { year, month })
    }

    /// Reads `YYYY-MM` (CAN-26).
    ///
    /// # Errors
    ///
    /// `month`.
    pub fn parse(text: &str) -> Result<Month, Fault> {
        let (year, month) = text.split_once('-').ok_or(Fault::Month)?;
        match (number(year, 4), number(month, 2)) {
            (Some(year), Some(month)) => Month::new(year, month),
            _ => Err(Fault::Month),
        }
    }

    /// The year.
    #[must_use]
    pub fn year(self) -> i64 {
        self.year
    }

    /// The month of the year, from 1.
    #[must_use]
    pub fn month(self) -> i64 {
        self.month
    }

    fn length(self) -> i64 {
        let leap = self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0);
        match self.month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// The first day of the month.
    #[must_use]
    pub fn first_day(self) -> Date {
        Date {
            month: self,
            day: 1,
        }
    }

    /// The last day of the month.
    #[must_use]
    pub fn last_day(self) -> Date {
        Date {
            month: self,
            day: self.length(),
        }
    }

    fn add(self, months: Int) -> Result<Month, Fault> {
        let all = self
            .year
            .wrapping_mul(12)
            .wrapping_add(self.month)
            .wrapping_sub(1)
            .saturating_add(months.get());
        Month::new(all.div_euclid(12), all.rem_euclid(12).wrapping_add(1))
            .map_err(|_| Fault::DateRange)
    }
}

impl Date {
    /// The day `day` of a month.
    ///
    /// # Errors
    ///
    /// `date` when it does not exist.
    pub fn new(month: Month, day: i64) -> Result<Date, Fault> {
        if !(1..=month.length()).contains(&day) {
            return Err(Fault::Date);
        }
        Ok(Date { month, day })
    }

    /// Reads `YYYY-MM-DD` (CAN-26).
    ///
    /// # Errors
    ///
    /// `date`.
    pub fn parse(text: &str) -> Result<Date, Fault> {
        let (month, day) = text.rsplit_once('-').ok_or(Fault::Date)?;
        let month = Month::parse(month).map_err(|_| Fault::Date)?;
        Date::new(month, number(day, 2).ok_or(Fault::Date)?)
    }

    /// The month the day is in.
    #[must_use]
    pub fn month(self) -> Month {
        self.month
    }

    /// The day of the month, from 1.
    #[must_use]
    pub fn day(self) -> i64 {
        self.day
    }

    fn number(self) -> i64 {
        (1..self.month.month)
            .map(|month| {
                Month {
                    month,
                    ..self.month
                }
                .length()
            })
            .fold(days_before_year(self.month.year), i64::wrapping_add)
            .wrapping_add(self.day)
    }

    fn from_number(n: i64) -> Result<Date, Fault> {
        if !(1..=LAST_DAY).contains(&n) {
            return Err(Fault::DateRange);
        }
        let mut year = (n / 366).wrapping_add(1);
        while days_before_year(year.wrapping_add(1)) < n {
            year = year.wrapping_add(1);
        }
        let mut day = n.wrapping_sub(days_before_year(year));
        let mut month = Month { year, month: 1 };
        while day > month.length() {
            day = day.wrapping_sub(month.length());
            month.month = month.month.wrapping_add(1);
        }
        Ok(Date { month, day })
    }

    /// The day `days` later, or earlier when it is negative.
    ///
    /// # Errors
    ///
    /// `date_range`.
    pub fn add_days(self, days: Int) -> Result<Date, Fault> {
        Date::from_number(self.number().saturating_add(days.get()))
    }

    /// The same day `months` later, or the last day of that month when it
    /// has no such day.
    ///
    /// # Errors
    ///
    /// `date_range`.
    pub fn add_months(self, months: Int) -> Result<Date, Fault> {
        let month = self.month.add(months)?;
        Ok(Date {
            month,
            day: self.day.min(month.length()),
        })
    }
}

/// `b − a` in days.
#[must_use]
pub fn days_between(a: Date, b: Date) -> Int {
    Int::new(b.number().wrapping_sub(a.number())).unwrap_or(Int::ZERO)
}

fn is_weekday(n: i64) -> bool {
    (1..=5).contains(&n.rem_euclid(7))
}

fn weekdays_up_to(n: i64) -> i64 {
    (n / 7).wrapping_mul(5).wrapping_add((n % 7).min(5))
}

/// The days from `a` to `b`, both counted, without Saturday, Sunday and the
/// holidays. None when `b` is before `a`.
#[must_use]
pub fn workdays(a: Date, b: Date, holidays: &[Date]) -> Int {
    let (first, last) = (a.number(), b.number());
    if first > last {
        return Int::ZERO;
    }
    let free: BTreeSet<i64> = holidays
        .iter()
        .map(|day| day.number())
        .filter(|n| (first..=last).contains(n) && is_weekday(*n))
        .collect();
    let days = weekdays_up_to(last)
        .wrapping_sub(weekdays_up_to(first.wrapping_sub(1)))
        .saturating_sub_unsigned(free.len() as u64);
    Int::new(days).unwrap_or(Int::ZERO)
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{:02}", self.month, self.day)
    }
}
