//! `adapters.tr_checks`: whether the check digits of a Turkish number are
//! right. The text is taken as it is; a space or a letter too many is wrong.

fn digits(text: &str, count: usize) -> Option<Vec<u32>> {
    let digits: Vec<u32> = text.chars().map_while(|c| c.to_digit(10)).collect();
    (digits.len() == count && text.len() == count).then_some(digits)
}

/// A tax number of ten digits.
#[must_use]
pub fn valid_vkn(text: &str) -> bool {
    let Some(all) = digits(text, 10) else {
        return false;
    };
    let sum: u32 = all
        .iter()
        .take(9)
        .zip((1..=9_u32).rev())
        .map(|(digit, place)| {
            let moved = digit.wrapping_add(place) % 10;
            let value = moved.wrapping_shl(place) % 9;
            if moved != 0 && value == 0 { 9 } else { value }
        })
        .sum();
    let check = 10_u32.wrapping_sub(sum % 10) % 10;
    all.last() == Some(&check)
}

/// An identity number of eleven digits.
#[must_use]
pub fn valid_tckn(text: &str) -> bool {
    let Some(all) = digits(text, 11) else {
        return false;
    };
    let every_other = |from: usize| all.iter().take(9).skip(from).step_by(2).sum::<u32>();
    let (odd, even) = (every_other(0), every_other(1));
    let tenth = odd.wrapping_mul(7).wrapping_add(90).wrapping_sub(even) % 10;
    let eleventh = all.iter().take(10).sum::<u32>() % 10;
    all.first() != Some(&0) && all.get(9) == Some(&tenth) && all.get(10) == Some(&eleventh)
}

/// An IBAN, without spaces or in the printed groups of four. A Turkish one
/// has 24 digits after `TR`.
#[must_use]
pub fn valid_iban(text: &str) -> bool {
    let grouped = text.contains(' ');
    let groups: Vec<&str> = text.split(' ').collect();
    let last = groups.len().saturating_sub(1);
    let well_grouped = groups
        .iter()
        .enumerate()
        .all(|(at, group)| group.len() == 4 || (at == last && (1..4).contains(&group.len())));
    let text = groups.concat();
    let good = text
        .bytes()
        .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    let Some((head, body)) = text.split_at_checked(4).filter(|_| good) else {
        return false;
    };
    let (country, check) = head.split_at_checked(2).unwrap_or_default();
    let known_length = if country == "TR" {
        body.len() == 22 && body.bytes().all(|b| b.is_ascii_digit())
    } else {
        (11..=30).contains(&body.len())
    };
    let shape = country.bytes().all(|b| b.is_ascii_uppercase())
        && check.bytes().all(|b| b.is_ascii_digit())
        && (2..=98).contains(&check.parse().unwrap_or(0));
    let mut rest = 0_u32;
    for digit in body
        .chars()
        .chain(head.chars())
        .filter_map(|c| c.to_digit(36))
    {
        let by = if digit > 9 { 100 } else { 10 };
        rest = rest.wrapping_mul(by).wrapping_add(digit) % 97;
    }
    known_length && shape && rest == 1 && (!grouped || well_grouped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_digits_decide() {
        for text in ["9999936301", "9999262291", "9999493271"] {
            assert!(valid_vkn(text), "{text}");
        }
        for text in [
            "9999936302",
            "999993630",
            "99999363011",
            " 9999936301",
            "999993630a",
            "",
        ] {
            assert!(!valid_vkn(text), "{text}");
        }
        assert!(valid_tckn("10000000146"));
        for text in [
            "10000000147",
            "10000000156",
            "00000000000",
            "1000000014",
            "",
        ] {
            assert!(!valid_tckn(text), "{text}");
        }
        for text in [
            "TR420099906085308077016255",
            "TR42 0099 9060 8530 8077 0162 55",
            "TR820099900286178324508294",
            "DE89370400440532013000",
            "GB82WEST12345698765432",
        ] {
            assert!(valid_iban(text), "{text}");
        }
        for text in [
            "TR420099906085308077016256",
            "TR42009990608530807701625",
            "tr420099906085308077016255",
            "TR4 20099906085308077016255",
            "TR42  0099 9060 8530 8077 0162 55",
            "TR",
            "",
            "ğğğğ",
        ] {
            assert!(!valid_iban(text), "{text}");
        }
    }
}
