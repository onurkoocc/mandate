//! How numbers and dates are written in files (`docs/adapters-1.0.md`).

use mandate_runtime::{Date, Dec, Fault, Int, Month};

use crate::cell::Mark;

/// The digits that a workbook keeps of a number.
const KEPT: usize = 15;
/// A number of so few digits is not mistaken for one that needs more than 15.
const SHORT: usize = 12;

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn range(fault: Fault) -> &'static str {
    match fault {
        Fault::DecimalForm => "number_form",
        _ => "number_range",
    }
}

/// How many steps of the binary form lie between two numbers above zero.
fn steps(a: &str, b: &str) -> u64 {
    let bits = |text: &str| text.parse::<f64>().map_or(u64::MAX, f64::to_bits);
    bits(a).abs_diff(bits(b))
}

/// The number of a cell of a workbook. A workbook keeps 15 digits. What a file
/// writes after them is dropped only when it is the error of the binary form:
/// far below a thousandth, and the shorter number is stored in the same binary
/// form or, being short, at most two steps beside it.
pub(crate) fn stored(text: &str) -> Result<Dec, &'static str> {
    read_stored(text, |_| false)
}

/// The number of a cell that holds an amount. No currency has a unit so small
/// that a hundred-thousandth could be a part of the amount, so a rest below
/// that is the error of a calculation.
pub(crate) fn stored_amount(text: &str) -> Result<Dec, &'static str> {
    read_stored(text, |below| below <= -5)
}

/// `is_error` gets the power of ten below which the dropped rest lies.
fn read_stored(text: &str, is_error: impl Fn(i64) -> bool) -> Result<Dec, &'static str> {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let exponent: i64 = exponent.parse().map_err(|_| "number_form")?;
    let digits = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    if !is_digits(whole) || !is_digits(fraction) {
        return Err("number_form");
    }
    let mut kept: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes())
        .skip_while(|b| *b == b'0')
        .collect();
    let length = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let mut exponent = exponent.saturating_sub(length(fraction.len()));
    while kept.pop_if(|b| *b == b'0').is_some() {
        exponent = exponent.saturating_add(1);
    }
    if kept.is_empty() {
        return Ok(Dec::ZERO);
    }
    if length(kept.len()).saturating_add(exponent) > length(KEPT) {
        return Err("number_too_long");
    }
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let short = |kept: Vec<u8>, exponent: i64| {
        let digits: String = kept.into_iter().map(char::from).collect();
        format!("{digits}e{exponent}")
    };
    let number = if kept.len() <= KEPT {
        short(kept, exponent)
    } else {
        let rest = kept.split_off(KEPT);
        exponent = exponent.saturating_add(length(rest.len()));
        let up = rest.first().is_some_and(|b| *b >= b'5');
        let edge = if up { b'9' } else { b'0' };
        let near = rest.iter().take_while(|b| **b == edge).count();
        let below = exponent.saturating_sub(length(near));
        while kept.pop_if(|b| *b == edge).is_some() {
            exponent = exponent.saturating_add(1);
        }
        if up {
            match kept.last_mut() {
                Some(last) => *last = last.saturating_add(1),
                None => kept.push(b'1'),
            }
        }
        let is_short = kept.len() <= SHORT;
        let number = short(kept, exponent);
        let apart = steps(text.strip_prefix('-').unwrap_or(text), &number);
        let same = apart == 0 || (is_short && apart <= 2);
        if !(is_error(below) || (same && below <= -3)) {
            return Err("number_too_long");
        }
        number
    };
    Dec::from_outside(&format!("{sign}{number}")).map_err(range)
}

/// What the other cells of a column say about its points and commas.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Style {
    /// A point stands before a fraction somewhere in the column.
    pub point_is_decimal: bool,
}

fn body(text: &str) -> &str {
    let text = unmarked(text.trim()).0;
    text.strip_prefix(['-', '\u{2212}']).unwrap_or(text)
}

fn in_groups(whole: &str, by: char) -> bool {
    let mut groups = whole.split(by);
    groups
        .next()
        .is_some_and(|first| is_digits(first) && first.len() <= 3 && !first.starts_with('0'))
        && groups.clone().next().is_some()
        && groups.all(|group| is_digits(group) && group.len() == 3)
}

impl Style {
    /// Looks at one more cell of the column.
    pub(crate) fn see(&mut self, text: &str) {
        let text = body(text);
        self.point_is_decimal |= match text.rsplit_once('.') {
            Some((whole, fraction)) if is_digits(fraction) => {
                (is_digits(whole) && !in_groups(text, '.')) || in_groups(whole, ',')
            }
            _ => false,
        };
    }
}

/// The amount without a currency mark before or after it, and the mark.
fn unmarked(text: &str) -> (&str, Option<Mark>) {
    let is_mark = |c: char| c.is_ascii_uppercase() || matches!(c, '₺' | '€' | '£' | '$');
    let after = text.trim_end_matches(is_mark);
    let before = text.trim_start_matches(is_mark);
    let (left, mark) = if after.len() < text.len() {
        (after.trim_end(), text.get(after.len()..))
    } else {
        (
            before.trim_start(),
            text.get(..text.len().saturating_sub(before.len())),
        )
    };
    match mark.and_then(Mark::of) {
        Some(mark) => (left, Some(mark)),
        None => (text, None),
    }
}

/// A number as text: `1250`, `1.250`, `1250,5`, `1.250,50` or `1250.50`.
pub(crate) fn written(text: &str, style: Style) -> Result<Dec, &'static str> {
    let text = text.trim();
    let (sign, digits) = match text.strip_prefix(['-', '\u{2212}']) {
        Some(digits) => ("-", digits),
        None => ("", text),
    };
    let unclear = style.point_is_decimal && (in_groups(digits, '.') || in_groups(digits, ','));
    if unclear && digits.matches(['.', ',']).count() == 1 {
        return Err("number_unclear");
    }
    let (whole, fraction) = if let Some((whole, fraction)) = digits.split_once(',') {
        (whole, fraction)
    } else if in_groups(digits, '.') {
        (digits, "0")
    } else {
        digits.split_once('.').unwrap_or((digits, "0"))
    };
    if !is_digits(fraction) || !(is_digits(whole) || in_groups(whole, '.')) {
        return Err("number_form");
    }
    let whole = whole.replace('.', "");
    let whole = match whole.trim_start_matches('0') {
        "" => "0",
        whole => whole,
    };
    Dec::from_outside(&format!("{sign}{whole}.{fraction}")).map_err(range)
}

/// An amount as text, with the currency mark that stands beside it.
pub(crate) fn amount(text: &str, style: Style) -> Result<(Dec, Option<Mark>), &'static str> {
    let (digits, mark) = unmarked(text.trim());
    written(digits, style).map(|amount| (amount, mark))
}

/// `31.12.2026`, `1.7.2026` or `2026-12-31`.
pub(crate) fn date(text: &str) -> Result<Date, &'static str> {
    let text = text.trim();
    if let Ok(date) = Date::parse(text) {
        return Ok(date);
    }
    let mut parts = text.split('.');
    let mut number = |most: usize, least: usize| {
        parts
            .next()
            .filter(|part| is_digits(part) && (least..=most).contains(&part.len()))
            .and_then(|part| part.parse::<i64>().ok())
            .ok_or("date_form")
    };
    let (day, month, year) = (number(2, 1)?, number(2, 1)?, number(4, 4)?);
    if parts.next().is_some() {
        return Err("date_form");
    }
    Month::new(year, month)
        .and_then(|month| Date::new(month, day))
        .map_err(|_| "date_form")
}

/// An ISO date with a time of day, which must be midnight.
pub(crate) fn iso(text: &str) -> Result<Date, &'static str> {
    let (day, time) = text.split_once('T').unwrap_or((text, ""));
    let date = Date::parse(day).map_err(|_| "date_form")?;
    if time.contains(|c: char| c.is_ascii_digit() && c != '0') {
        return Err("date_has_time");
    }
    Ok(date)
}

/// The day that a workbook stores as a number.
pub(crate) fn serial(text: &str, from_1904: bool) -> Result<Date, &'static str> {
    let number = stored(text)?;
    if number.scale() > 0 {
        return Err("date_has_time");
    }
    let days = i64::try_from(number.coefficient()).map_err(|_| "date_form")?;
    let first = match (from_1904, days) {
        (true, 0..) => "1904-01-01",
        (false, 61..) => "1899-12-30",
        (false, 1..=59) => "1899-12-31",
        _ => return Err("date_form"),
    };
    let days = Int::new(days).ok_or("date_form")?;
    Date::parse(first)
        .and_then(|first| first.add_days(days))
        .map_err(|_| "date_form")
}

/// The month that a date in a column of months stands for.
pub(crate) fn month_of(date: Date) -> Result<Month, &'static str> {
    if date.day() == 1 {
        Ok(date.month())
    } else {
        Err("month_has_day")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn read(text: &str) -> Result<String, &'static str> {
        written(text, Style::default()).map(|n| n.to_string())
    }

    #[test]
    fn a_written_number_is_read_by_the_turkish_rule() {
        for (text, number) in [
            ("1250", "1250"),
            (" -1.234,56 ", "-1234.56"),
            ("\u{2212}5", "-5"),
            ("1.234", "1234"),
            ("1.234.567", "1234567"),
            ("1250.50", "1250.5"),
            ("12.5", "12.5"),
            ("0.125", "0.125"),
            ("1,234", "1.234"),
            ("0,20", "0.2"),
            ("007", "7"),
        ] {
            assert_eq!(read(text).as_deref(), Ok(number), "{text}");
        }
        for text in [
            "", "-", "1,234.56", "1.23,4", "1.2345,6", "12.34.56", "1 250", "(5)", "5-", "1e3",
            "%20", "1,2,3", ",5", "5,", "+5", "--5", "1.250,", "١٢",
        ] {
            assert_eq!(read(text), Err("number_form"), "{text}");
        }
        assert_eq!(read(&"9".repeat(50)), Err("number_range"));
        assert_eq!(read("0,1234567890123456789"), Err("number_range"));
    }

    #[test]
    fn a_column_that_uses_the_point_for_fractions_makes_one_group_unclear() {
        let mut style = Style::default();
        style.see("1.234");
        style.see("1.234,56");
        assert!(!style.point_is_decimal);
        style.see("12.50");
        assert!(style.point_is_decimal);
        assert_eq!(written("1.234", style), Err("number_unclear"));
        assert_eq!(written("1,234", style), Err("number_unclear"));
        assert_eq!(written("1.234.567", style).unwrap().to_string(), "1234567");
        assert_eq!(written("1.234,56", style).unwrap().to_string(), "1234.56");
        let mut english = Style::default();
        english.see("1,234.56 TL");
        assert!(english.point_is_decimal);
    }

    #[test]
    fn a_stored_number_keeps_fifteen_digits_and_loses_only_the_error_of_its_form() {
        for (text, number) in [
            ("70763.94", "70763.94"),
            ("70763.940000000002", "70763.94"),
            ("1234.5599999999999", "1234.56"),
            ("0.30000000000000004", "0.3"),
            ("9.9999999999999996", "10"),
            ("0.7999999999999999", "0.8"),
            ("8.5200000000000014", "8.52"),
            ("8234567890123.4502", "8234567890123.45"),
            ("12345678901234.500", "12345678901234.5"),
            ("-1.5E-3", "-0.0015"),
            ("1E+3", "1000"),
            ("46204", "46204"),
            ("0", "0"),
            ("-0.0", "0"),
            ("123456789012345", "123456789012345"),
        ] {
            assert_eq!(stored(text).unwrap().to_string(), number, "{text}");
        }
        for text in [
            "1234567890123456",
            "1.2345678901234501E+17",
            "12345678901234.56",
            "12345678901234.01",
            "-12345678901234.01",
            "10000000000000.01",
            "90071992547409.91",
            "90071992547400.02",
            "123456789012345.02",
            "500000000000000.01",
            "99999999999999.96",
            "99999999999999.99",
            "999999999999999.5",
            "1234567890.123456",
            "1234567890.000001",
            "33.333333333333336",
            "1234.5600000000013",
        ] {
            assert_eq!(stored(text), Err("number_too_long"), "{text}");
        }
        let amount = |text| stored_amount(text).map(|n| n.to_string());
        for (text, number) in [
            ("1234.5600000000013", "1234.56"),
            ("12345678901.230002", "12345678901.23"),
            ("33.333333333333336", "33.3333333333333"),
        ] {
            assert_eq!(amount(text).as_deref(), Ok(number), "{text}");
        }
        for text in [
            "12345678901234.56",
            "12345678901234.01",
            "90071992547400.02",
            "123456789012345.02",
            "12345678901.23004",
            "999999999999999.5",
        ] {
            assert_eq!(amount(text), Err("number_too_long"), "{text}");
        }
        for text in ["", "abc", "1,5", ".5", "NaN", "1e", "+1"] {
            assert_eq!(stored(text), Err("number_form"), "{text}");
        }
    }

    #[test]
    fn an_amount_may_carry_its_currency() {
        for (text, code) in [
            ("1.250,00 TL", "TRY"),
            ("₺1.250", "TRY"),
            ("1250 TRY", "TRY"),
            ("€ 1250,00", "EUR"),
            ("USD 1250", "USD"),
        ] {
            let (amount, mark) = amount(text, Style::default()).unwrap();
            assert_eq!(amount.to_string(), "1250", "{text}");
            assert!(
                matches!(mark, Some(Mark::One(currency)) if currency.code() == code),
                "{text}"
            );
        }
        assert_eq!(amount("5 ADET", Style::default()), Err("number_form"));
        assert_eq!(amount("TL 5 TL", Style::default()), Err("number_form"));
    }

    #[test]
    fn a_date_has_its_day_first() {
        for (text, day) in [
            ("31.12.2026", "2026-12-31"),
            (" 1.7.2026 ", "2026-07-01"),
            ("2026-12-31", "2026-12-31"),
        ] {
            assert_eq!(date(text).unwrap().to_string(), day);
        }
        for text in [
            "31/12/2026",
            "12.31.2026",
            "31.12.26",
            "29.02.2026",
            "1.7.2026.",
            "",
        ] {
            assert_eq!(date(text), Err("date_form"), "{text}");
        }
        assert_eq!(
            iso("2026-12-31T00:00:00").unwrap().to_string(),
            "2026-12-31"
        );
        assert_eq!(iso("2026-12-31T08:00:00"), Err("date_has_time"));
    }

    #[test]
    fn a_stored_day_is_counted_as_a_workbook_counts() {
        for (text, from_1904, day) in [
            ("46204", false, "2026-07-01"),
            ("61", false, "1900-03-01"),
            ("59", false, "1900-02-28"),
            ("1", false, "1900-01-01"),
            ("0", true, "1904-01-01"),
            ("44742", true, "2026-07-01"),
        ] {
            assert_eq!(serial(text, from_1904).unwrap().to_string(), day, "{text}");
        }
        assert_eq!(serial("46204.5", false), Err("date_has_time"));
        for text in ["60", "0", "-1", "99999999"] {
            assert_eq!(serial(text, false), Err("date_form"), "{text}");
        }
    }
}
