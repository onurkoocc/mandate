use std::collections::BTreeSet;

use crate::Refused;

const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
const MOST_CHARACTERS: usize = 128;
const MOST_VERSIONS: u32 = 999;

pub(crate) fn is_device(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default();
    let base = base.trim_end_matches(' ').to_ascii_lowercase();
    let numbered = ["com", "lpt"].iter().any(|kind| {
        base.strip_prefix(kind).is_some_and(|rest| {
            let mut rest = rest.chars();
            let digit = |c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³');
            rest.next().is_some_and(digit) && rest.next().is_none()
        })
    });
    numbered || DEVICES.contains(&base.as_str())
}

fn is_unseen(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// The name of a written file, by IR-66.
pub(crate) fn check(name: &str) -> Result<(&str, &str), Refused> {
    let forbidden = |c: char| "/\\:*?\"<>|".contains(c) || is_unseen(c);
    let (stem, ending) = [".csv", ".xlsx"]
        .iter()
        .find_map(|ending| Some((name.strip_suffix(ending)?, *ending)))
        .ok_or_else(|| Refused::new("file_name", name))?;
    let fits = !stem.is_empty()
        && name.chars().count() <= MOST_CHARACTERS
        && !name.chars().any(forbidden)
        && !name.starts_with([' ', '.'])
        && !is_device(name);
    if fits {
        Ok((stem, ending))
    } else {
        Err(Refused::new("file_name", name))
    }
}

/// `name`, or the first of `-v2`, `-v3` and so on that is not taken.
pub(crate) fn free(
    name: &str,
    taken: &BTreeSet<String>,
    exists: impl Fn(&str) -> Result<bool, Refused>,
) -> Result<String, Refused> {
    let (stem, ending) = check(name)?;
    let is_free = |one: &str| {
        let same = |other: &String| other.to_lowercase() == one.to_lowercase();
        Ok::<_, Refused>(!taken.iter().any(same) && !exists(one)?)
    };
    if is_free(name)? {
        return Ok(name.to_owned());
    }
    for version in 2..=MOST_VERSIONS {
        let next = format!("{stem}-v{version}{ending}");
        check(&next)?;
        if is_free(&next)? {
            return Ok(next);
        }
    }
    Err(Refused::new("output_exists", name))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_name_is_one_name_that_every_system_takes() {
        for good in [
            "a.csv",
            "kargo-2026-12.xlsx",
            "Ödenecek ı.csv",
            "com10.csv",
            "console.csv",
        ] {
            assert!(check(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            ".csv",
            "a.txt",
            "a",
            "../a.csv",
            "a/b.csv",
            "a\\b.csv",
            "c:a.csv",
            " a.csv",
            ".a.csv",
            "NUL.csv",
            "nul .csv",
            "com1.csv",
            "LPT9.x.csv",
            "com².csv",
            "a\u{202e}b.csv",
            "a\nb.csv",
            "a?.csv",
            "a.CSV",
        ] {
            assert_eq!(check(bad).unwrap_err().reason, "file_name", "{bad}");
        }
        assert!(check(&format!("{}.csv", "ı".repeat(124))).is_ok());
        assert!(check(&format!("{}.csv", "ı".repeat(125))).is_err());
    }

    #[test]
    fn a_taken_name_gets_the_next_version() {
        let on_disk = |name: &str| Ok(["a.csv", "a-v2.csv"].contains(&name));
        let none = BTreeSet::new();
        assert_eq!(free("a.csv", &none, on_disk).unwrap(), "a-v3.csv");
        assert_eq!(free("b.csv", &none, on_disk).unwrap(), "b.csv");
        let planned = BTreeSet::from(["B.csv".to_owned()]);
        assert_eq!(free("b.csv", &planned, on_disk).unwrap(), "b-v2.csv");
        let long = format!("{}.csv", "a".repeat(124));
        let taken = BTreeSet::from([long.clone()]);
        assert_eq!(
            free(&long, &taken, |_| Ok(false)).unwrap_err().reason,
            "file_name"
        );
        let all = |_: &str| Ok(true);
        assert_eq!(
            free("a.csv", &none, all).unwrap_err().reason,
            "output_exists"
        );
    }
}
