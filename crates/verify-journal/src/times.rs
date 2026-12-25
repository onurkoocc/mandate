use std::cmp::Ordering;

pub(crate) const DAY: i64 = 86_400_000;

fn number(text: &str, from: usize, to: usize) -> Option<i64> {
    let digits = text.get(from..to)?;
    let plain = digits.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| digits.parse().ok()).flatten()
}

pub(crate) fn millis(text: &str) -> Option<i64> {
    let marks = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    let marks = marks.into_iter().chain([(19, b'.'), (23, b'Z')]);
    let bytes = text.as_bytes();
    if bytes.len() != 24
        || !marks
            .into_iter()
            .all(|(at, mark)| bytes.get(at) == Some(&mark))
    {
        return None;
    }
    let [year, month, day] = [(0, 4), (5, 7), (8, 10)].map(|(a, b)| number(text, a, b));
    let [hour, minute, second] = [(11, 13), (14, 16), (17, 19)].map(|(a, b)| number(text, a, b));
    let (year, month, day) = (year?, month?, day?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let before = usize::try_from(month).ok()?.checked_sub(1)?;
    let length = *lengths.get(before)?;
    let (hour, minute, second) = (hour?, minute?, second?);
    if year < 1 || !(1..=length).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let past = year.checked_sub(1)?;
    let days = [
        past.checked_mul(365)?,
        past / 4,
        (past / 100).checked_neg()?,
        past / 400,
        lengths.iter().take(before).sum(),
        day,
    ];
    let hours = days
        .iter()
        .sum::<i64>()
        .checked_mul(24)?
        .checked_add(hour)?;
    let minutes = hours.checked_mul(60)?.checked_add(minute)?;
    let seconds = minutes.checked_mul(60)?.checked_add(second)?;
    seconds
        .checked_mul(1000)?
        .checked_add(number(text, 20, 23)?)
}

pub(crate) fn decimals(a: &str, b: &str) -> Ordering {
    let split = |text: &str| -> (String, String) {
        let (whole, rest) = text.split_once('.').unwrap_or((text, ""));
        (whole.to_owned(), rest.to_owned())
    };
    let ((a, a_rest), (b, b_rest)) = (split(a), split(b));
    let whole = a.len().cmp(&b.len()).then(a.cmp(&b));
    whole.then(a_rest.cmp(&b_rest))
}

pub(crate) fn in_range(decimal: &str) -> bool {
    let digits: String = decimal.chars().filter(|c| *c != '.').collect();
    digits.parse::<i128>().is_ok()
}
