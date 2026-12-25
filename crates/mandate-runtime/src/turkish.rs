//! The check digits of numbers in Turkey. Each says only that the digits fit
//! together, never that the number was given to somebody.

fn digits<const N: usize>(text: &str) -> Option<[u32; N]> {
    let digits: Option<Vec<u32>> = text.chars().map(|c| c.to_digit(10)).collect();
    digits?.try_into().ok()
}

/// A tax number of ten digits.
#[must_use]
pub fn is_vkn(text: &str) -> bool {
    let Some([first @ .., last]) = digits::<10>(text) else {
        return false;
    };
    let sum: u32 = first
        .into_iter()
        .zip((1..=9_u32).rev())
        .map(|(digit, place)| {
            let moved = digit.saturating_add(place) % 10;
            let product = moved.saturating_mul(2_u32.saturating_pow(place)) % 9;
            if moved != 0 && product == 0 {
                9
            } else {
                product
            }
        })
        .sum();
    sum.saturating_add(last) % 10 == 0
}

/// A citizen's number of eleven digits.
#[must_use]
pub fn is_tckn(text: &str) -> bool {
    let Some([a, b, c, d, e, f, g, h, i, tenth, last]) = digits::<11>(text) else {
        return false;
    };
    let odd: u32 = [a, c, e, g, i].iter().sum();
    let even: u32 = [b, d, f, h].iter().sum();
    let all = odd.saturating_add(even).saturating_add(tenth);
    a != 0 && odd.saturating_mul(7) % 10 == even.saturating_add(tenth) % 10 && all % 10 == last
}

/// An account number of ISO 13616, in capitals; spaces between its groups do
/// not count. One of Turkey has 26 characters.
#[must_use]
pub fn is_iban(text: &str) -> bool {
    let text: String = text.chars().filter(|c| *c != ' ').collect();
    let sign = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit();
    let Some((start, rest)) = text.split_at_checked(4) else {
        return false;
    };
    let country = start.chars().take(2).all(|c| c.is_ascii_uppercase());
    let checked = start.chars().skip(2).all(|c| c.is_ascii_digit());
    let length = match start.get(..2) {
        Some("TR") => text.len() == 26 && rest.chars().all(|c| c.is_ascii_digit()),
        _ => (15..=34).contains(&text.len()),
    };
    if !(country && checked && length && text.chars().all(sign)) {
        return false;
    }
    let left = rest.chars().chain(start.chars()).fold(0_u32, |left, c| {
        let value = c.to_digit(36).unwrap_or(0);
        let shift = if value > 9 { 100 } else { 10 };
        left.saturating_mul(shift).saturating_add(value) % 97
    });
    left == 1
}

#[cfg(test)]
mod tests {
    use super::{is_iban, is_tckn, is_vkn};

    #[test]
    fn tax_numbers() {
        assert!(is_vkn("1234567890"));
        for wrong in ["1234567891", "123456789", "12345678900", "", "123456789a"] {
            assert!(!is_vkn(wrong), "{wrong}");
        }
    }

    #[test]
    fn citizen_numbers() {
        assert!(is_tckn("10000000146"));
        for wrong in [
            "10000000147",
            "10000000156",
            "00000000000",
            "1000000014",
            "١٠٠٠٠٠٠٠١٤٦",
        ] {
            assert!(!is_tckn(wrong), "{wrong}");
        }
    }

    #[test]
    fn account_numbers() {
        for right in [
            "TR330006100519786457841326",
            "TR33 0006 1005 1978 6457 8413 26",
            "GB82WEST12345698765432",
        ] {
            assert!(is_iban(right), "{right}");
        }
        for wrong in [
            "TR340006100519786457841326",
            "TR33000610051978645784132",
            "tr330006100519786457841326",
            "TR3300061005197864578413ş6",
            "TR",
            "",
        ] {
            assert!(!is_iban(wrong), "{wrong}");
        }
    }
}
