//! The families of diagnostic codes: the table the gates name their pending
//! items by (and whether the Rust compiler gives each, which is every one
//! now).
//!
//! An item of a gate that runs the compiler (a conformance case, a stored
//! result, a golden output, a program of the corpus) is named
//! `<door> @ <id> [<codes>]` ([`item_name`]), the codes being the sorted set
//! of the codes its expected result holds (`[]` for none). Its pending list
//! is then a handful of globs by code family, `*MDT-E03*`, each the glob of
//! a row of [`FAMILIES`] that the Rust does not give yet, and of door globs
//! for a front door it does not give (`check_subprogram @ *`), and the few
//! items that still fail although every code they hold is of a row the Rust
//! gives, by name or by a pattern that starts with their door (`check @
//! conformance/S08a [MDT-E0213]`), each with the function that ends it
//! beside it. [`check_pending`] holds a list to that. Every row is given now
//! and every list is empty; the rows stay so that a new family of codes can
//! be added as a row that is not given yet.
//!
//! The rows come from the table of codes (`mandate_ir::codes`, which equals
//! the table of the TypeScript reference compiler (retired at the tag `ts-reference-final`) up to language 0.5; a test below holds every code
//! of it to a row) and from where each code was raised in that compiler
//! (`diag("E…"`). A row is one code or
//! a few that one stage raises, so a family that two stages share is cut
//! into rows (E02, E04, E05, E07, E10, E17). Some codes are raised in
//! several stages: E0105 (the reader and `validateIr`; the static checks'
//! limit of expanded nodes), E0201 (the core of the static checks; `map`,
//! `delegate`, `effectCall`; `changeset`), E0210 and E0213 (the core;
//! `checkEffectDecl`, `checkExtern`, `checkAgent`), E0215 (`prompt`;
//! capability arguments), E0501 (`checkBudget`; `mapBudget`) and E0504
//! (the static checks; the lock). Their row says given once its first stage
//! is, and a gate names each item that still fails for a later one.

use mandate_ir::codes::Reference;

/// One row of the table: a family of codes, and whether the Rust compiler
/// gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    /// The glob an item name is matched by, such as `*MDT-E02*`.
    pub glob: &'static str,
    /// The codes of the family.
    pub codes: &'static str,
    /// Whether the Rust compiler gives them (all of them do). A pending
    /// list may name only a family for which this is false.
    pub ported: bool,
    /// The compiler that is the reference for the codes of the family: the
    /// reference of every row of `mandate_ir::codes` that the family holds.
    pub reference: Reference,
}

/// The families, in the order of the codes.
pub const FAMILIES: &[Family] = &[
    Family {
        glob: "*MDT-E010*",
        codes: "E0101-E0108",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E012*",
        codes: "E0120, E0121",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E013*",
        codes: "E0130, E0131",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E014*",
        codes: "E0140-E0142",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E020*",
        codes: "E0201-E0204",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E021*",
        codes: "E0210-E0215",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E022*",
        codes: "E0220",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E023*",
        codes: "E0230-E0233",
        ported: true,
        reference: Reference::TypeScript,
    },
    // G2 of language 0.8 (spec/assurance.md), which the Rust compiler alone
    // gives.
    Family {
        glob: "*MDT-E024*",
        codes: "E0240",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-W02*",
        codes: "W0207, W0232",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E03*",
        codes: "E0301-E0320",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-W0310*",
        codes: "W0310",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-W0311*",
        codes: "W0311",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0401*",
        codes: "E0401",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0402*",
        codes: "E0402",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0403*",
        codes: "E0403",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0405*",
        codes: "E0405",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0408*",
        codes: "E0408",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0501*",
        codes: "E0501",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0502*",
        codes: "E0502",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0503*",
        codes: "E0503",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0504*",
        codes: "E0504",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-W0504*",
        codes: "W0504",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E06*",
        codes: "E0603",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-W06*",
        codes: "W0601",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E070*",
        codes: "E0701",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0710*",
        codes: "E0710",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0711*",
        codes: "E0711",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0712*",
        codes: "E0712",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0713*",
        codes: "E0713",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0714*",
        codes: "E0714",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E0715*",
        codes: "E0715",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E09*",
        codes: "E0902-E0906",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-W0907*",
        codes: "W0907",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1001*",
        codes: "E1001",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1002*",
        codes: "E1002",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1003*",
        codes: "E1003",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1004*",
        codes: "E1004",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1005*",
        codes: "E1005",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1006*",
        codes: "E1006",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1007*",
        codes: "E1007",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E11*",
        codes: "E1101-E1105",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E12*",
        codes: "E1201",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1301*",
        codes: "E1301",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1302*",
        codes: "E1302",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1303*",
        codes: "E1303",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1304*",
        codes: "E1304",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1305*",
        codes: "E1305",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1306*",
        codes: "E1306",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1307*",
        codes: "E1307",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1401*",
        codes: "E1401",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1402*",
        codes: "E1402",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1403*",
        codes: "E1403",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1404*",
        codes: "E1404",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1405*",
        codes: "E1405",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1406*",
        codes: "E1406",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1407*",
        codes: "E1407",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1408*",
        codes: "E1408",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1501*",
        codes: "E1501",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1502*",
        codes: "E1502",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1503*",
        codes: "E1503",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1504*",
        codes: "E1504",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1505*",
        codes: "E1505",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1506*",
        codes: "E1506",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1507*",
        codes: "E1507",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1508*",
        codes: "E1508",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1509*",
        codes: "E1509",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1602*",
        codes: "E1602",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1603*",
        codes: "E1603",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1604*",
        codes: "E1604",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1601*",
        codes: "E1601",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1605*",
        codes: "E1605",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1606*",
        codes: "E1606",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1607*",
        codes: "E1607",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1608*",
        codes: "E1608",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1609*",
        codes: "E1609",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1701*",
        codes: "E1701",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1702*",
        codes: "E1702",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1703*",
        codes: "E1703",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1704*",
        codes: "E1704",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1705*",
        codes: "E1705",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1706*",
        codes: "E1706",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1707*",
        codes: "E1707",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1708*",
        codes: "E1708",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1709*",
        codes: "E1709",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1710*",
        codes: "E1710",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1711*",
        codes: "E1711",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1801*",
        codes: "E1801",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1802*",
        codes: "E1802",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1803*",
        codes: "E1803",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1804*",
        codes: "E1804",
        ported: true,
        reference: Reference::TypeScript,
    },
    Family {
        glob: "*MDT-E1901*",
        codes: "E1901",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1902*",
        codes: "E1902",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1903*",
        codes: "E1903",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1904*",
        codes: "E1904",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1905*",
        codes: "E1905",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1906*",
        codes: "E1906",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1907*",
        codes: "E1907",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1908*",
        codes: "E1908",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1910*",
        codes: "E1910",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1911*",
        codes: "E1911",
        ported: true,
        reference: Reference::Rust,
    },
    Family {
        glob: "*MDT-E1909*",
        codes: "E1909",
        ported: true,
        reference: Reference::Rust,
    },
];

/// The family of `code` (`MDT-E0120`), when the table has one.
#[must_use]
pub fn family_of(code: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| {
        let prefix = f.glob.trim_matches('*');
        code.starts_with(prefix)
    })
}

/// The sorted set of `codes`, each once.
#[must_use]
pub fn code_set<S: AsRef<str>>(codes: impl IntoIterator<Item = S>) -> Vec<String> {
    let mut out: Vec<String> = codes.into_iter().map(|c| c.as_ref().to_owned()).collect();
    out.sort();
    out.dedup();
    out
}

/// The name of a gate item: `<door> @ <id> [<codes>]`, the codes being the
/// sorted set of those its expected result holds, such as
/// `check @ conformance/S03a [MDT-E0120]` or `check @ fixtures/a.mdt []`.
#[must_use]
pub fn item_name<S: AsRef<str>>(
    door: &str,
    id: &str,
    codes: impl IntoIterator<Item = S>,
) -> String {
    format!("{door} @ {id} [{}]", code_set(codes).join(" "))
}

/// Holds a pending list to the rule of the gates: each entry that names a
/// family of codes (`*MDT-…*`) is the glob of a row of [`FAMILIES`] that is
/// not ported; each other entry names a door (`<door> @ *`) or items of one
/// door, by name or by a pattern after its door and ` @ ` that is not `*`
/// alone (`check @ conformance/S08a [MDT-E0213]`, `check @ check-1f* [*`).
///
/// # Errors
///
/// Each entry that is none of these, one a line.
pub fn check_pending(pending: &[&str]) -> Result<(), String> {
    let mut problems = Vec::new();
    for entry in pending {
        if entry.starts_with("*MDT-") {
            match FAMILIES.iter().find(|f| f.glob == *entry) {
                Some(f) if !f.ported => {}
                Some(f) => problems.push(format!(
                    "{entry:?} is the family {}, which the Rust compiler gives",
                    f.codes
                )),
                None => problems.push(format!("{entry:?} is no family of the table")),
            }
            continue;
        }
        let door_ok = |door: &str| !door.is_empty() && !door.contains('*');
        match entry.split_once(" @ ") {
            Some((door, rest)) if door_ok(door) && !rest.is_empty() => {}
            _ => problems.push(format!(
                "{entry:?} names neither a family of codes, nor a door, nor items of one door"
            )),
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::{FAMILIES, check_pending, family_of, item_name};

    #[test]
    fn names_and_families() {
        assert_eq!(
            item_name(
                "check",
                "conformance/V02",
                ["MDT-W0504", "MDT-E0301", "MDT-W0504"]
            ),
            "check @ conformance/V02 [MDT-E0301 MDT-W0504]"
        );
        assert_eq!(
            item_name::<&str>("load", "fixtures/a.mdt", []),
            "load @ fixtures/a.mdt []"
        );
        assert_eq!(family_of("MDT-E0120").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-W0601").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-E0220").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-E0213").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-E1708").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-E1706").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-E1705").map(|f| f.ported), Some(true));
        assert_eq!(family_of("MDT-E1502").map(|f| f.ported), Some(true));
        assert!(family_of("MDT-X0000").is_none());
        // Every code of the table of codes has a row, and the row names the
        // same compiler as the reference as the code's own does.
        for row in mandate_ir::codes::iter() {
            let family = family_of(row.code);
            assert!(family.is_some(), "{} belongs to no family", row.code);
            assert_eq!(
                family.map(|f| f.reference),
                Some(row.reference),
                "{}",
                row.code
            );
        }
        // No two rows claim one code.
        for f in FAMILIES {
            let prefix = f.glob.trim_matches('*');
            let claimed = FAMILIES
                .iter()
                .filter(|g| {
                    let p = g.glob.trim_matches('*');
                    p.starts_with(prefix) || prefix.starts_with(p)
                })
                .count();
            assert_eq!(claimed, 1, "{}", f.glob);
        }
        // Every family is ported, so none is a family a list may name.
        assert!(FAMILIES.iter().all(|f| f.ported));
        assert!(check_pending(&["apply_ops @ *"]).is_ok());
        assert!(check_pending(&["*MDT-E1001*"]).is_err());
        assert!(check_pending(&["*MDT-E022*"]).is_err());
        assert!(check_pending(&["*MDT-E10*"]).is_err());
        assert!(
            check_pending(&[
                "check @ conformance/S08a [MDT-E0213]",
                "check @ check-1f* [*"
            ])
            .is_ok()
        );
        assert!(check_pending(&["*MDT-E012*"]).is_err());
        assert!(check_pending(&["*MDT-E021*"]).is_err());
        assert!(check_pending(&["*MDT-E2*"]).is_err());
        assert!(check_pending(&["something"]).is_err());
        assert!(check_pending(&["* @ x"]).is_err());
        assert!(check_pending(&["check @ "]).is_err());
    }
}
