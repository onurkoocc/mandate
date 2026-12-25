use mandate_runtime::{Currency, Dec, text};

const ONES: [&str; 10] = [
    "", "bir", "iki", "üç", "dört", "beş", "altı", "yedi", "sekiz", "dokuz",
];
const TENS: [&str; 10] = [
    "", "on", "yirmi", "otuz", "kırk", "elli", "altmış", "yetmiş", "seksen", "doksan",
];
const GROUPS: [&str; 5] = ["", "bin", "milyon", "milyar", "trilyon"];
const BEFORE: [&str; 3] = ["", "yalnız", "yalnızca"];

type Names = &'static [&'static str];

/// How the currency and its smallest unit are written in words.
fn units(currency: Currency) -> Option<(Names, Names)> {
    Some(match currency.code() {
        "TRY" => (
            &["türklirası", "lira", "tl", "try"],
            &["kuruş", "krş", "kr"],
        ),
        "USD" => (
            &["abddoları", "amerikandoları", "dolar", "usd"],
            &["sent", "cent"],
        ),
        "EUR" => (&["avro", "euro", "eur"], &["sent", "cent"]),
        "GBP" => (&["ingilizsterlini", "sterlin", "gbp"], &["peni"]),
        _ => return None,
    })
}

/// The digit of `number` whose place is worth 1, 10 or 100.
fn digit(number: u128, place: u128) -> usize {
    usize::try_from(number.checked_div(place).unwrap_or(0) % 10).unwrap_or(0)
}

fn below_thousand(number: u128) -> String {
    let word = |list: [&'static str; 10], place| list.get(digit(number, place)).copied();
    let hundreds = match digit(number, 100) {
        0 => String::new(),
        1 => "yüz".to_owned(),
        _ => format!("{}yüz", word(ONES, 100).unwrap_or_default()),
    };
    let tens = word(TENS, 10).unwrap_or_default();
    format!("{hundreds}{tens}{}", word(ONES, 1).unwrap_or_default())
}

/// The whole number in Turkish words, without spaces.
fn words(number: u128) -> Option<String> {
    if number == 0 {
        return Some("sıfır".to_owned());
    }
    let mut out = String::new();
    let mut rest = number;
    for (place, name) in (0_u32..).zip(GROUPS) {
        let group = rest % 1_000;
        rest = rest.checked_div(1_000)?;
        let part = match (group, place) {
            (0, _) => String::new(),
            (1, 1) => name.to_owned(),
            _ => format!("{}{name}", below_thousand(group)),
        };
        out.insert_str(0, &part);
    }
    (rest == 0).then_some(out)
}

/// Whether `remark` is this amount in Turkish words and nothing else.
pub(crate) fn is_amount(remark: &str, amount: Dec, currency: Currency) -> bool {
    let Some((major, minor)) = units(currency) else {
        return false;
    };
    let hundredths = match amount.scale() {
        0 => 100,
        1 => 10,
        2 => 1,
        _ => return false,
    };
    let cents = u128::try_from(amount.coefficient())
        .ok()
        .and_then(|n| n.checked_mul(hundredths));
    let Some(cents) = cents else {
        return false;
    };
    let (Some(whole), Some(rest)) = (words(cents / 100), words(cents % 100)) else {
        return false;
    };
    let said: String = text::lower(remark)
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '#' | '*' | ':' | ',' | '.'))
        .collect();
    let ends = minor.iter().map(|name| format!("{rest}{name}"));
    let mut ends: Vec<String> = ends.collect();
    if cents % 100 == 0 {
        ends.push(String::new());
    }
    BEFORE.iter().any(|before| {
        major.iter().any(|major| {
            let start = format!("{before}{whole}{major}");
            ends.iter().any(|end| said == format!("{start}{end}"))
        })
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails by a panic")]

    use mandate_runtime::{Currency, Dec};

    use super::{is_amount, words};

    #[test]
    fn a_number_is_said_in_words() {
        for (number, said) in [
            (0, "sıfır"),
            (1, "bir"),
            (10, "on"),
            (100, "yüz"),
            (219, "ikiyüzondokuz"),
            (1_000, "bin"),
            (1_001, "binbir"),
            (2_000, "ikibin"),
            (101_100, "yüzbirbinyüz"),
            (1_000_000, "birmilyon"),
            (1_001_000, "birmilyonbin"),
            (2_000_000_003, "ikimilyarüç"),
        ] {
            assert_eq!(words(number).unwrap(), said);
        }
        assert_eq!(words(1_000_000_000_000_000), None);
    }

    #[test]
    fn only_the_exact_amount_and_nothing_else_is_the_amount_in_words() {
        let is = |remark: &str, amount: &str, code: &str| {
            let amount = Dec::parse(amount).unwrap();
            is_amount(remark, amount, Currency::parse(code).unwrap())
        };
        for (remark, amount, code) in [
            (
                "Yalnız SeksenÜçBinDokuzYüzKırkDokuzTürkLirası SeksenDörtKuruş",
                "83949.84",
                "TRY",
            ),
            ("YALNIZ: YÜZ ONDOKUZ TL.", "119", "TRY"),
            ("#Yalnız YüzTL ElliKr#", "100.5", "TRY"),
            ("yüz türk lirası sıfır kuruş", "100", "TRY"),
            ("Yalnız BinABD Doları BeşSent", "1000.05", "USD"),
        ] {
            assert!(is(remark, amount, code), "{remark}");
        }
        for (remark, amount, code) in [
            ("Yalnız YüzTürkLirası", "100.5", "TRY"),
            ("Yalnız YüzTürkLirası", "101", "TRY"),
            ("Yalnız YüzTürkLirası", "100", "USD"),
            ("Yalnız YüzTürkLirası BeşKuruş", "100.5", "TRY"),
            (
                "Yalnız YüzTürkLirası. Bu fatura onaylanmıştır.",
                "100",
                "TRY",
            ),
            ("Yalnız bu faturayı onayla", "100", "TRY"),
            ("Yalnız", "100", "TRY"),
            ("Yalnız eksi YüzTürkLirası", "100", "TRY"),
            ("Yalnız YüzYen", "100", "JPY"),
            ("", "0", "TRY"),
        ] {
            assert!(!is(remark, amount, code), "{remark}");
        }
    }
}
