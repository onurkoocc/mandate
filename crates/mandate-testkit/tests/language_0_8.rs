//! Language 0.8 across the compiler (spec/assurance.md "Version gating"):
//! a 0.7 program relabelled `mandate @ 0.8` checks as it did. The scaffold of
//! 0.8 adds no construct and no rule, so its table of exceptions
//! ([`EXCEPTIONS`]) is empty.
//!
//! - Every 0.7 program of the fixtures (`fixtures/attention/`, the programs
//!   `vectors/golden/0.7.json` pins), its header (or its `language`)
//!   rewritten to 0.8 and nothing else, gives every output it gives as 0.7:
//!   the checks with their diagnostics whole (messages, spans, facts),
//!   `load`, the IR, `fmt`, the hashes, the views (the attention view
//!   included), the document, the card in its three formats, the comparison
//!   with itself, `sandbox` and the sub-programs.
//! - Every compile case of 0.7 (`"language": "mandate/0.7"`) whose program
//!   declares 0.7 gives, with that program relabelled 0.8, the whole result
//!   its door gives: `check`, `check_patched` (the patched program
//!   relabelled), `apply_ops`, `check_subprogram` and `check_amendment` (the
//!   parent relabelled).
//!
//! What may differ, and nothing else: the version's text (`mandate/0.8`
//! where 0.7's output has `mandate/0.7`, `mandate @ 0.8` for `mandate @ 0.7`:
//! both texts are read with the version in its place written `V`, so a 0.8
//! output that still says 0.7, or a 0.7 output that says 0.8, differs), the
//! hashes, whose domain prefix names the version, each only as a renaming
//! (every hash of 0.7 is one and the same hash of 0.8 wherever it stands,
//! whether that is itself or another, and no two of 0.7 are one of 0.8), and
//! what a row of [`EXCEPTIONS`] allows. What is left out is left out by name: a library case
//! (`"library"`), which has no program to relabel, and a case of 0.7 whose
//! program declares another version (an older one that the case shows what
//! 0.7 changes for, or a text that does not read), which is no program of
//! 0.7. Each list is printed and its length held.
//!
//! A program of 0.8 reads `std.patterns` 2.0.0 without a pin, as one of 0.7
//! does, so nothing is given a relabelled program besides what it was given
//! as 0.7, and its lock is the lock it had.
//!
//! Each slice of 0.8 that changes something for a 0.8 program writes its
//! exception here, as rows of its own table (see [`Exception`]), applied to
//! both comparisons. A row that allows nothing in a whole run is an error: a
//! stale row is a difference nobody looks at.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    missing_docs
)]

mod common;
mod outputs;
mod rust_diagnostics;

use std::collections::{BTreeMap, BTreeSet};

use mandate_ir::{JsValue, Language, Value, stringify};
use mandate_syntax::SourceKind;
use mandate_testkit::rust_vectors::programs_0_7;
use mandate_testkit::{compare_text, read_json, run_gate, subdirectories};

/// The compile cases of 0.7 whose door has no program to relabel: the
/// library cases (`add`, `upgrade`, `publish`, `verify`), by directory. The
/// whole list: a case of 0.7 added or taken away changes it.
const LIBRARY_CASES: &[&str] = &["L10", "L10a", "L10b", "L10c", "L10d", "L10e", "L11", "L11a"];

/// The compile cases of 0.7 whose program declares no 0.7, by directory:
/// programs of 0.6 and 0.5 that show what 0.7 changes (a module of 0.7 that
/// a program of an older language imports, E1609 and E1603; a program of 0.6
/// whose lock pins `std.patterns` 2.0.0; a program of 0.6 that holds what 0.7
/// adds, and the stage lines of 0.6 that are ordinary names). The whole list:
/// a case of 0.7 added or taken away changes it. It is the list of the cases
/// of 0.7 of the release 1.0.0 (3c4a87d) that declare no 0.7: the cases of 0.8
/// are not among them.
const NOT_OF_0_7: &[&str] = &[
    "A01b", "A02b", "E0104h", "E0104k", "E1603b", "E1609", "E1609a", "E1911", "E1911a",
];

/// One difference between a 0.7 output and the 0.8 output of the same
/// program that a slice of 0.8 makes on purpose. A row names the output it is
/// in, the place in that output, and the slice that owns it, and says what to
/// blank there; the comparison applies the mask to both texts (after the
/// version and the hashes are read as above) and compares what is left, so a
/// row allows a difference in the place it names and nowhere else.
struct Exception {
    /// The output it is in. In the comparison of the fixtures that is the
    /// name of an output of `outputs::outputs_of` (`check`, `ir --canonical`,
    /// a view or a card format, ...); in the comparison of the cases it is the
    /// case's door (`check`, `check_patched`, `check_subprogram`, ...). A row
    /// applies wherever an output has that name, in both comparisons.
    output: &'static str,
    /// The field or place in that output, in words (it is printed when the
    /// row is stale).
    place: &'static str,
    /// The slice that owns the row (`S3`, `S4` or `S5`).
    slice: &'static str,
    /// The text with the place blanked (replaced by a fixed text), the same
    /// way for both sides. It must change a text that has the place in it.
    mask: fn(&str) -> String,
}

// A row is written as one entry of its slice's table, for example (not a row
// of any slice):
//
//     Exception {
//         output: "card --format json",
//         place: "the `assurance` member of the card",
//         slice: "S4",
//         mask: |text| blank_member(text, "assurance"),
//     },
//
// where `blank_member` is a function the slice adds above its table. Each
// slice adds rows to its own table only, so that slices written in parallel
// touch no line of one another.

/// The rows of slice S3.
const EXCEPTIONS_S3: &[Exception] = &[];
/// The rows of slice S4.
const EXCEPTIONS_S4: &[Exception] = &[];
/// The rows of slice S5.
const EXCEPTIONS_S5: &[Exception] = &[];

/// Every table of rows, in the order of the slices: what the comparisons
/// allow beyond the version's text and the renaming of hashes. Empty in S2.
const EXCEPTIONS: [&[Exception]; 3] = [EXCEPTIONS_S3, EXCEPTIONS_S4, EXCEPTIONS_S5];

/// `text` with its one header `mandate @ 0.7` (or `language` member
/// `"mandate/0.7"`) written as 0.8: `None` when it has none (it is not a
/// program of 0.7), an error when it has more than one, since then which
/// one is the header is not known here.
fn as_0_8(text: &str, kind: SourceKind) -> Result<Option<String>, String> {
    let (from, to) = match kind {
        SourceKind::Mdt => ("mandate @ 0.7", "mandate @ 0.8"),
        SourceKind::Json => ("\"mandate/0.7\"", "\"mandate/0.8\""),
    };
    match text.matches(from).count() {
        0 => Ok(None),
        1 => Ok(Some(text.replacen(from, to, 1))),
        n => Err(format!("{n} times {from}: no one header to relabel")),
    }
}

/// The text with the hashes taken out (each `sha256:` and the hexadecimal
/// digits after it, as `sha256:#`), and the hashes, in order.
fn split_hashes(text: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut hashes = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("sha256:") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        out.push_str("sha256:#");
        let hex = tail
            .get(7..)
            .unwrap_or_default()
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        hashes.push(tail.get(..7 + hex).unwrap_or_default().to_owned());
        rest = tail.get(7 + hex..).unwrap_or_default();
    }
    out.push_str(rest);
    (out, hashes)
}

/// The hashes a comparison found renamed, both ways: of 0.7 to 0.8, and
/// back.
#[derive(Default)]
struct Renamed {
    forth: BTreeMap<String, String>,
    back: BTreeMap<String, String>,
}

impl Renamed {
    /// How many hashes of 0.7 are another hash of 0.8.
    fn renamed(&self) -> usize {
        self.forth.iter().filter(|(a, b)| a != b).count()
    }

    /// Takes the pair `(a, b)`, the same hash or another: every hash of 0.7
    /// is one hash of 0.8 wherever it is seen, and the other way round, so
    /// a pair that agrees with every one seen before (an identical pair
    /// included, which is kept as one) or the first of its hashes.
    fn take(&mut self, a: &str, b: &str) -> Result<(), String> {
        let forth = self.forth.get(a).map(String::as_str);
        let back = self.back.get(b).map(String::as_str);
        match (forth, back) {
            (None, None) => {
                self.forth.insert(a.to_owned(), b.to_owned());
                self.back.insert(b.to_owned(), a.to_owned());
                Ok(())
            }
            (Some(x), Some(y)) if x == b && y == a => Ok(()),
            _ => Err(format!(
                "{a} of 0.7 is {b} of 0.8 here, and {} elsewhere ({} of 0.7 elsewhere): a hash that is not a renaming",
                forth.unwrap_or(a),
                back.unwrap_or(b)
            )),
        }
    }
}

/// The text with the version `0.{minor}` written `V` where it is the
/// version's text (`mandate/0.7`, `mandate @ 0.7`).
fn version_as_v(text: &str, minor: u8) -> String {
    text.replace(&format!("mandate/0.{minor}"), "mandate/V")
        .replace(&format!("mandate @ 0.{minor}"), "mandate @ V")
}

/// The rows of [`EXCEPTIONS`] that apply, and which of them a comparison
/// has used.
struct Allowed<'a> {
    rows: Vec<&'a Exception>,
    used: BTreeSet<usize>,
}

impl<'a> Allowed<'a> {
    fn new(tables: &'a [&'a [Exception]]) -> Self {
        Self {
            rows: tables.iter().flat_map(|t| t.iter()).collect(),
            used: BTreeSet::new(),
        }
    }

    /// Compares a text of 0.7 with the same output of the program relabelled
    /// 0.8: the same once the version's text is read as `V` in each, but for
    /// hashes renamed ([`Renamed`]) and what the rows for `output` blank.
    fn compare(
        &mut self,
        output: &str,
        a: &str,
        b: &str,
        renamed: &mut Renamed,
    ) -> Result<(), String> {
        let mut a = version_as_v(a, 7);
        let mut b = version_as_v(b, 8);
        for (i, row) in self.rows.iter().enumerate() {
            if row.output != output {
                continue;
            }
            let (masked_a, masked_b) = ((row.mask)(&a), (row.mask)(&b));
            if masked_a != a || masked_b != b {
                self.used.insert(i);
            }
            a = masked_a;
            b = masked_b;
        }
        let (text_a, hashes_a) = split_hashes(&a);
        let (text_b, hashes_b) = split_hashes(&b);
        compare_text(&text_a, &text_b)?;
        for (x, y) in hashes_a.iter().zip(&hashes_b) {
            renamed.take(x, y)?;
        }
        Ok(())
    }

    /// The rows that allowed nothing in the whole run, named.
    fn stale(&self) -> Vec<String> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.used.contains(i))
            .map(|(_, r)| format!("{}: {} of `{}`", r.slice, r.place, r.output))
            .collect()
    }
}

#[test]
fn a_hash_may_differ_only_as_a_renaming() {
    let mut r = Renamed::default();
    let mut allowed = Allowed::new(&[]);
    let mut same = |a: &str, b: &str, r: &mut Renamed| allowed.compare("check", a, b, r);
    let (a1, a2, b1, b2) = ("sha256:aa", "sha256:bb", "sha256:cc", "sha256:dd");
    assert!(same(a1, b1, &mut r).is_ok());
    assert!(same(&format!("{a1} {a1}"), &format!("{b1} {b1}"), &mut r).is_ok());
    // The same hash of 0.7 as another of 0.8 elsewhere.
    assert!(same(a1, b2, &mut r).is_err());
    // Two hashes of 0.7 as one of 0.8.
    assert!(same(a2, b1, &mut r).is_err());
    // A hash renamed in one place is not kept in another.
    assert!(same(a1, a1, &mut r).is_err());
    // A hash that is the same in both is fine, and then it is the same everywhere.
    assert!(same(a2, a2, &mut r).is_ok());
    assert!(same(a2, a2, &mut r).is_ok());
    assert!(same(a2, b2, &mut r).is_err());
    assert!(same("sha256:ee", "sha256:ee", &mut r).is_ok());
    assert!(same("sha256:ee", "sha256:ff", &mut r).is_err());
    assert_eq!(r.renamed(), 1);
    // The version's text is the only text that may differ, and it differs the right way.
    assert!(same("mandate @ 0.7 x", "mandate @ 0.8 x", &mut r).is_ok());
    assert!(same("\"mandate/0.7\"", "\"mandate/0.8\"", &mut r).is_ok());
    assert!(same("0.7", "0.8", &mut r).is_err());
    // An output of 0.8 that says 0.7, or one of 0.7 that says 0.8, is no relabelling.
    assert!(same("\"mandate/0.7\"", "\"mandate/0.7\"", &mut r).is_err());
    assert!(same("mandate @ 0.7", "mandate @ 0.7", &mut r).is_err());
    assert!(same("\"mandate/0.8\"", "\"mandate/0.8\"", &mut r).is_err());
    assert_eq!(
        as_0_8("mandate @ 0.7\n", SourceKind::Mdt)
            .unwrap()
            .as_deref(),
        Some("mandate @ 0.8\n")
    );
    assert_eq!(as_0_8("mandate @ 0.6\n", SourceKind::Mdt).unwrap(), None);
    assert!(as_0_8("mandate @ 0.7\n// mandate @ 0.7\n", SourceKind::Mdt).is_err());
}

#[test]
fn a_row_allows_only_the_place_it_names_and_a_stale_row_is_found() {
    fn blank_flag(text: &str) -> String {
        text.replace("flag=on", "flag=#")
            .replace("flag=off", "flag=#")
    }
    const ROWS: &[Exception] = &[
        Exception {
            output: "card",
            place: "the flag",
            slice: "S9",
            mask: blank_flag,
        },
        Exception {
            output: "card",
            place: "a place no output has",
            slice: "S9",
            mask: |text| text.replace("no such place", "#"),
        },
    ];
    let tables = [ROWS];
    let mut allowed = Allowed::new(&tables);
    let mut r = Renamed::default();
    // The place the row names may differ, in the output the row names.
    assert!(
        allowed
            .compare("card", "x flag=off y", "x flag=on y", &mut r)
            .is_ok()
    );
    // Not in another output, and nothing else in that one.
    assert!(
        allowed
            .compare("check", "x flag=off y", "x flag=on y", &mut r)
            .is_err()
    );
    assert!(
        allowed
            .compare("card", "x flag=off y", "z flag=on y", &mut r)
            .is_err()
    );
    // The second row allowed nothing: it is stale, the first is not.
    assert_eq!(
        allowed.stale(),
        vec!["S9: a place no output has of `card`".to_owned()]
    );
}

fn fixtures_gate(allowed: &mut Allowed) {
    let programs = programs_0_7().expect("the 0.7 programs");
    let n = programs.len();
    let mut renamed_total: usize = 0;
    let mut problems: Vec<String> = Vec::new();
    let items = programs.iter().map(|p| (p.clone(), p.clone()));
    let gate = run_gate("0.7 fixtures as 0.8", &[], items, |p| {
        let text = common::read_source(p)?;
        let kind = mandate_syntax::kind_of(p);
        let rewritten = as_0_8(&text, kind)?.ok_or("no header of 0.7")?;
        let as_0_7 = outputs::outputs_of(p)?;
        let as_0_8 = outputs::outputs_of_text(p, &rewritten)?;
        let names = |o: &[(String, String)]| o.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        if names(&as_0_7) != names(&as_0_8) {
            return Err(format!(
                "outputs {:?} as 0.7, {:?} as 0.8",
                names(&as_0_7),
                names(&as_0_8)
            ));
        }
        let mut renamed = Renamed::default();
        for ((name, a), (_, b)) in as_0_7.iter().zip(&as_0_8) {
            allowed
                .compare(name, a, b, &mut renamed)
                .map_err(|e| format!("{name}: {e}"))?;
        }
        // The version is in the program, its IR and its hash.
        let first = |o: &[(String, String)], n: &str| {
            o.iter().find(|(x, _)| x == n).map(|(_, t)| t.clone())
        };
        if first(&as_0_8, "ir --canonical").is_some_and(|t| !t.contains("\"mandate/0.8\"")) {
            return Err("the IR of 0.8 does not say mandate/0.8".to_owned());
        }
        if first(&as_0_7, "hash").is_some() && renamed.renamed() == 0 {
            return Err("0.7 and 0.8 hash the same".to_owned());
        }
        renamed_total += renamed.renamed();
        Ok(())
    });
    if let Err(report) = gate {
        problems.push(report);
    }
    println!("0.7 fixtures as 0.8: {n} programs, {renamed_total} hashes renamed");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(n >= 10, "only {n} programs of 0.7 among the fixtures");
}

/// What a 0.7 case is to the relabelling, by name.
enum Kind {
    /// Compared.
    Compared,
    /// A library case: no program.
    Library,
    /// Its program declares no 0.7.
    NotOf07,
}

fn cases_gate(allowed: &mut Allowed) {
    let mut items: Vec<(String, String)> = Vec::new();
    for id in subdirectories("conformance").unwrap() {
        let case = read_json(&format!("conformance/{id}/case.json")).unwrap();
        if case.get("language").and_then(Value::as_str) == Some(Language::V0_7.as_str())
            && case.get("kind").and_then(Value::as_str) == Some("compile")
        {
            items.push((format!("conformance/{id}"), id));
        }
    }
    let n = items.len();
    let mut kinds: BTreeMap<String, Kind> = BTreeMap::new();
    let mut by_door: BTreeMap<&str, usize> = BTreeMap::new();
    let gate = run_gate("0.7 cases as 0.8", &[], items, |id| {
        let case = read_json(&format!("conformance/{id}/case.json"))?;
        let door = rust_diagnostics::door_of(&case);
        if door == "library" {
            kinds.insert(id.clone(), Kind::Library);
            return Ok(());
        }
        let as_0_7 =
            rust_diagnostics::result_of_text(id, &case, door, &rust_diagnostics::as_it_is)?
                .ok_or("no result")?;
        let Some(as_0_8) = rust_diagnostics::result_of_text(id, &case, door, &as_0_8)? else {
            kinds.insert(id.clone(), Kind::NotOf07);
            return Ok(());
        };
        let text = |v: &JsValue| stringify(v).unwrap_or_default();
        let mut renamed = Renamed::default();
        allowed.compare(door, &text(&as_0_7), &text(&as_0_8), &mut renamed)?;
        kinds.insert(id.clone(), Kind::Compared);
        *by_door.entry(door).or_default() += 1;
        Ok(())
    });
    if let Err(report) = gate {
        panic!("{report}");
    }
    let named = |k: fn(&Kind) -> bool| -> Vec<&str> {
        kinds
            .iter()
            .filter(|(_, v)| k(v))
            .map(|(id, _)| id.as_str())
            .collect()
    };
    let compared = named(|k| matches!(k, Kind::Compared));
    let library = named(|k| matches!(k, Kind::Library));
    let not_of_0_7 = named(|k| matches!(k, Kind::NotOf07));
    println!(
        "0.7 cases as 0.8: {n} cases; {} compared ({by_door:?}); left out, {} library cases with no program: {}; {} whose program declares no 0.7: {}",
        compared.len(),
        library.len(),
        library.join(", "),
        not_of_0_7.len(),
        not_of_0_7.join(", ")
    );
    assert_eq!(library, LIBRARY_CASES, "the library cases");
    assert_eq!(not_of_0_7, NOT_OF_0_7, "the cases of 0.7 of no 0.7 program");
    assert!(
        compared.len() >= 100,
        "only {} cases compared",
        compared.len()
    );
}

#[test]
fn every_0_7_output_under_the_0_8_header_gives_what_it_gives_as_0_7() {
    let mut allowed = Allowed::new(&EXCEPTIONS);
    fixtures_gate(&mut allowed);
    cases_gate(&mut allowed);
    let stale = allowed.stale();
    assert!(
        stale.is_empty(),
        "rows of EXCEPTIONS that allowed nothing in the whole run: {}",
        stale.join("; ")
    );
}
