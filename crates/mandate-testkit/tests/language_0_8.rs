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
//! exception here, as rows of its own tables (see [`Exception`] and
//! [`Absence`]), applied to both comparisons. A row that hides no difference
//! in a whole run is an error: a stale row is a difference nobody looks at
//! (a row is used when, with every other row applied and this one not, the
//! two texts differ; a row of absence when the outputs it names are absent as
//! 0.8 and present as 0.7).
//!
//! A mask blanks what its function blanks, which can be more than the `place`
//! the row says: nothing here finds that. A row is as narrow as its review
//! finds it, so a row is reviewed for its mask, not for its words.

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
/// program that a slice of 0.8 makes on purpose. A row names the program and
/// the output it is in, the place in that output, and the slice that owns it,
/// and says what to blank there; the comparison applies the mask to both texts
/// (after the version is read as above) and compares what is left, so a row
/// allows a difference in the place its mask blanks and nowhere else.
struct Exception {
    /// The program it is in: a program of the fixtures by its path
    /// (`fixtures/attention/asks.mdt`), a case of the conformance suite as
    /// `conformance/<id>`, or `""` for every program and case.
    program: &'static str,
    /// The output it is in. In the comparison of the fixtures that is the
    /// name of an output of `outputs::outputs_of` (`check`, `ir --canonical`,
    /// a view or a card format, ...); in the comparison of the cases it is the
    /// case's door (`check`, `check_patched`, `check_subprogram`, ...).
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

impl Exception {
    /// Whether the row is for this program and output.
    fn applies(&self, program: &str, output: &str) -> bool {
        self.output == output && (self.program.is_empty() || self.program == program)
    }
}

/// Outputs that a program of the fixtures does not give as 0.8 although it
/// gives them as 0.7, because the slice's rule refuses it (the program gets
/// an error under 0.8, so its views and cards are not made). The row names
/// the program and each output, not "any": an output absent on one side that
/// no row names fails, and so does a row that names an output the 0.8 side
/// has, or the 0.7 side has not. The diagnostics the program gets are an
/// `Exception` on the output `check`, in the same table. Only the
/// comparison of the fixtures has outputs that can be absent.
struct Absence {
    /// The program, by its path in the fixtures.
    program: &'static str,
    /// The outputs absent as 0.8, by their names.
    outputs: &'static [&'static str],
    /// Why they are absent, in words (it is printed when the row is stale).
    place: &'static str,
    /// The slice that owns the row.
    slice: &'static str,
}

/// What one slice has written: its rows of difference and of absence.
struct Table {
    rows: &'static [Exception],
    absent: &'static [Absence],
}

// A row is written as one entry of its slice's table, for example (not a row
// of any slice):
//
//     Exception {
//         program: "fixtures/attention/asks.mdt",
//         output: "check",
//         place: "the diagnostic E0405 the program gets as 0.8",
//         slice: "S3",
//         mask: |text| blank_diagnostic(text, "MDT-E0405"),
//     },
//     Absence {
//         program: "fixtures/attention/asks.mdt",
//         outputs: &["hash", "view --format json", "view --card --format md"],
//         place: "a program with an error has no hash, views or card",
//         slice: "S3",
//     },
//
// where `blank_diagnostic` is a function the slice adds in its own block.
// `output` and `outputs` hold exact names of `outputs::outputs_of`
// (`tests/outputs/mod.rs`). Every output that carries a difference needs a
// row of its own: `check`, `check --module` and `check --lock` each print a
// program's diagnostics. Every absent output is named: `hash`, `sandbox`,
// `view --against itself` and each format of `view`, `view --attention` and
// `view --card`; the example names three of them.
//
// Each slice writes only inside its own block below, between the lines of
// `=====` that no slice edits, so that three slices written in parallel merge
// without a conflict: its helper functions after the first comment line of
// the block, its rows inside the two tables of the block.

// ===== S3 =====
// The helper functions of S3 go on the lines below this one.

/// The rows of difference of slice S3.
const EXCEPTIONS_S3: &[Exception] = &[];

/// The rows of absence of slice S3.
const ABSENT_S3: &[Absence] = &[];
// ===== end of S3 =====

// ===== S4 =====
// The helper functions of S4 go on the lines below this one.

/// Every code of 0.8 (`CODES_0_8`) has a compile case of 0.8 that expects
/// it (G2, "Yüzeyler"; spec/assurance.md "A model's output and critical
/// effects").
#[test]
fn every_code_of_0_8_has_a_case_of_0_8_that_expects_it() {
    let mut expected: BTreeSet<String> = BTreeSet::new();
    for id in subdirectories("conformance").unwrap() {
        let case = read_json(&format!("conformance/{id}/case.json")).unwrap();
        if case.get("language").and_then(Value::as_str) != Some(Language::V0_8.as_str()) {
            continue;
        }
        let diagnostics = case
            .get("expect")
            .and_then(|e| e.get("diagnostics"))
            .and_then(Value::as_array)
            .unwrap_or_default();
        for d in diagnostics {
            if let Some(code) = d.get("code").and_then(Value::as_str) {
                expected.insert(code.to_owned());
            }
        }
    }
    let missing: Vec<&str> = mandate_ir::codes::CODES_0_8
        .iter()
        .copied()
        .filter(|code| !expected.contains(*code))
        .collect();
    assert!(
        missing.is_empty(),
        "codes of 0.8 no case of 0.8 expects: {missing:?}"
    );
    assert!(!mandate_ir::codes::CODES_0_8.is_empty());
}

/// A check's result (an object with `ok`, `hashes` and `diagnostics`, as
/// `CheckResult::to_js` writes it) with what G2's `waivable_criterion`
/// changes blanked: the first diagnostic `MDT-E0240` whose facts are
/// `reason` `waivable_criterion`, `contract` and `criterion`, and no other
/// (a second one, or one of another reason or criterion, stays), the flag
/// `ok` and the hashes, which a program refused has not. The result is
/// written again in one line; a text that is not such an object is left as
/// it is.
fn blank_waivable(text: &str, contract: &str, criterion: &str) -> String {
    blank_e0240(
        text,
        &[
            ("reason", "waivable_criterion"),
            ("contract", contract),
            ("criterion", criterion),
        ],
    )
}

/// A check's result with the first diagnostic `MDT-E0240` whose facts hold
/// each of `facts` blanked, and no other, with its flag `ok` and its
/// hashes, as [`blank_waivable`] does.
fn blank_e0240(text: &str, facts: &[(&str, &str)]) -> String {
    let Ok(parsed) = mandate_ir::parse(text) else {
        return text.to_owned();
    };
    let Value::Object(mut result) = parsed.value else {
        return text.to_owned();
    };
    if !result.contains_key("ok") || !result.contains_key("diagnostics") {
        return text.to_owned();
    }
    result.insert("ok", "(blanked)");
    result.remove("hashes");
    if let Some(Value::Array(diagnostics)) = result.get_mut("diagnostics") {
        let fact = |d: &Value, k: &str| {
            d.get("facts")
                .and_then(|f| f.get(k))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let named = diagnostics.iter().position(|d| {
            d.get("code").and_then(Value::as_str) == Some("MDT-E0240")
                && facts.iter().all(|(k, v)| fact(d, k).as_deref() == Some(*v))
        });
        if let Some(i) = named {
            diagnostics.remove(i);
        }
    }
    stringify(&JsValue::from(&Value::Object(result))).unwrap_or_default()
}

/// A row of S4 hides the one diagnostic it names and nothing else: a second
/// E0240 at the same criterion, one at another criterion and one of another
/// reason stay, so the comparison still sees them.
#[test]
fn an_s4_row_hides_one_waivable_criterion_by_its_name() {
    let one = |reason: &str, criterion: &str| {
        format!(
            r#"{{"code":"MDT-E0240","facts":{{"reason":"{reason}","contract":"Matched","criterion":"{criterion}"}}}}"#
        )
    };
    let result = |ds: &[&str]| format!(r#"{{"ok":false,"diagnostics":[{}]}}"#, ds.join(","));
    let vendor = one("waivable_criterion", "vendor");
    let totals = one("waivable_criterion", "totals");
    let branch = one("branch", "vendor");
    let blanked = blank_waivable(
        &result(&[&vendor, &totals, &branch, &vendor]),
        "Matched",
        "vendor",
    );
    assert_eq!(blanked.matches("MDT-E0240").count(), 3, "{blanked}");
    assert_eq!(
        blanked,
        blank_waivable(&result(&[&totals, &branch, &vendor]), "Matched", "none")
    );
    // A text with nothing it names is changed only in its ok.
    let none = blank_waivable(&result(&[&totals]), "Matched", "vendor");
    assert_eq!(none.matches("MDT-E0240").count(), 1, "{none}");
}

/// The row of `ungrounded_verify` hides that one diagnostic of its contract:
/// one of another contract and one of another reason stay.
#[test]
fn an_s4_row_hides_one_ungrounded_verify_by_its_contract() {
    let one = |reason: &str, contract: &str| {
        format!(r#"{{"code":"MDT-E0240","facts":{{"reason":"{reason}","contract":"{contract}"}}}}"#)
    };
    let result = |ds: &[&str]| format!(r#"{{"ok":false,"diagnostics":[{}]}}"#, ds.join(","));
    let moved = one("ungrounded_verify", "Moved");
    let other = one("ungrounded_verify", "Matched");
    let branch = one("branch", "Moved");
    let named = [("reason", "ungrounded_verify"), ("contract", "Moved")];
    let blanked = blank_e0240(&result(&[&branch, &moved, &other]), &named);
    assert_eq!(blanked.matches("MDT-E0240").count(), 2, "{blanked}");
    assert_eq!(
        blanked,
        blank_e0240(&result(&[&branch, &other]), &[("contract", "none")])
    );
}

/// A row of difference of S4 for the output `output` of `program`, which
/// G2 refuses as 0.8 with one `MDT-E0240` (`waivable_criterion`) at the
/// criterion `criterion` of the contract `contract`: it hides that one
/// diagnostic, the program's `ok` and its hashes ([`blank_waivable`]).
macro_rules! g2_row {
    ($program:expr, $output:expr, $contract:literal, $criterion:literal) => {
        Exception {
            program: $program,
            output: $output,
            place: concat!(
                "the one diagnostic E0240 (waivable_criterion, ",
                $contract,
                ".",
                $criterion,
                ") the program gets as 0.8, its ok and its hashes"
            ),
            slice: "S4",
            mask: |text| blank_waivable(text, $contract, $criterion),
        }
    };
}

/// A row of difference of S4 for the output `output` of `program`, which
/// G2 refuses as 0.8 with one `MDT-E0240` (`ungrounded_verify`) at a verify
/// against the contract `contract`: it hides that one diagnostic, the
/// program's `ok` and its hashes ([`blank_e0240`]).
macro_rules! g2_ungrounded_row {
    ($program:expr, $output:expr, $contract:literal) => {
        Exception {
            program: $program,
            output: $output,
            place: concat!(
                "the one diagnostic E0240 (ungrounded_verify, ",
                $contract,
                ") the program gets as 0.8, its ok and its hashes"
            ),
            slice: "S4",
            mask: |text| {
                blank_e0240(
                    text,
                    &[("reason", "ungrounded_verify"), ("contract", $contract)],
                )
            },
        }
    };
}

/// The fixture that applies MakerChecker of std.patterns 2.0.0: every
/// criterion of `Moved` reads what the checking agent gives, and when one is
/// not met a person is asked, so the model decides whether a person is
/// asked and 0.8 refuses it with `MDT-E0240` (`ungrounded_verify`). The
/// plan of step 12, G2, "Yazara bedeli", names `maker-checker`.
const UNGROUNDED_FIXTURE: &str = "fixtures/attention/maker-checker.mdt";

/// The fixtures that apply the invoice pattern of 0.7: a criterion a person
/// may waive compares a model's extraction (`static`), so 0.8 refuses each
/// with `MDT-E0240` (`waivable_criterion`). The plan of step 12, G2, "Yazara
/// bedeli": "0.8'de model çıktısını `static` ile karşılaştıran feragat
/// edilebilir ölçütler reddedilir: fatura, toplu iş ve öz-inceleme
/// biçimleri, `maker-checker`, `BatchWithExceptions`'ı böyle bir ölçütle
/// uygulayan programlar."
const WAIVABLE_FIXTURES: [&str; 5] = [
    "fixtures/attention/batch.mdt",
    "fixtures/attention/invoices.mdt",
    "fixtures/attention/reports.mdt",
    "fixtures/attention/stages.mdt",
    "fixtures/attention/view.mdt",
];

/// The views, the comparison with itself and `sandbox`, which a program
/// refused does not give.
const REFUSED_OUTPUTS: [&str; 8] = [
    "view --format json",
    "view --format md",
    "view --format html",
    "view --attention --format json",
    "view --attention --format md",
    "view --attention --format html",
    "view --against itself",
    "sandbox",
];

/// The rows of difference of slice S4.
const EXCEPTIONS_S4: &[Exception] = &[
    g2_row!(WAIVABLE_FIXTURES[0], "check", "Matched", "vendor"),
    g2_row!(WAIVABLE_FIXTURES[0], "check --module", "Matched", "vendor"),
    g2_row!(WAIVABLE_FIXTURES[0], "check --lock", "Matched", "vendor"),
    g2_row!(WAIVABLE_FIXTURES[1], "check --module", "Matched", "totals"),
    g2_row!(WAIVABLE_FIXTURES[1], "check --lock", "Matched", "totals"),
    g2_row!(WAIVABLE_FIXTURES[2], "check", "Matched", "totals"),
    g2_row!(WAIVABLE_FIXTURES[2], "check --module", "Matched", "totals"),
    g2_row!(WAIVABLE_FIXTURES[3], "check", "Matched", "totals"),
    g2_row!(WAIVABLE_FIXTURES[3], "check --module", "Matched", "totals"),
    g2_row!(WAIVABLE_FIXTURES[4], "check", "Fits", "same"),
    g2_row!(WAIVABLE_FIXTURES[4], "check --module", "Fits", "same"),
    g2_row!(WAIVABLE_FIXTURES[4], "check --lock", "Fits", "same"),
    // The cases of 0.7 whose program is one of those fixtures: A01 is
    // stages.mdt, A02 reports.mdt, E1609c batch.mdt.
    g2_row!("conformance/A01", "check", "Matched", "totals"),
    g2_row!("conformance/A02", "check", "Matched", "totals"),
    g2_row!("conformance/E1609c", "check", "Matched", "vendor"),
    // A criterion `by static true` that a person may waive, at the verify of
    // what an agent gives in a `map`: a constant part is no independent one
    // (G2, "Terimler": "Bağımsız `static` parça: o yerde değeri izsiz olan ve
    // sabit olmayan parça"; checklist: "Sabit ölçüt: izli `verify`'da `by
    // static 1 < 2 waive by r`: `waivable_criterion`").
    g2_row!("conformance/A05", "check", "Fits", "same"),
    g2_ungrounded_row!(UNGROUNDED_FIXTURE, "check", "Moved"),
    g2_ungrounded_row!(UNGROUNDED_FIXTURE, "check --module", "Moved"),
    g2_ungrounded_row!(UNGROUNDED_FIXTURE, "check --lock", "Moved"),
];

/// The rows of absence of slice S4.
const ABSENT_S4: &[Absence] = &[
    Absence {
        program: WAIVABLE_FIXTURES[0],
        outputs: &[
            "hash",
            REFUSED_OUTPUTS[0],
            REFUSED_OUTPUTS[1],
            REFUSED_OUTPUTS[2],
            REFUSED_OUTPUTS[3],
            REFUSED_OUTPUTS[4],
            REFUSED_OUTPUTS[5],
            REFUSED_OUTPUTS[6],
            REFUSED_OUTPUTS[7],
            "view --card --format json",
            "view --card --format md",
            "view --card --format html",
        ],
        place: "a program E0240 refuses has no hash, views, card or sandbox",
        slice: "S4",
    },
    Absence {
        program: WAIVABLE_FIXTURES[1],
        outputs: &[
            REFUSED_OUTPUTS[0],
            REFUSED_OUTPUTS[1],
            REFUSED_OUTPUTS[2],
            REFUSED_OUTPUTS[3],
            REFUSED_OUTPUTS[4],
            REFUSED_OUTPUTS[5],
            REFUSED_OUTPUTS[6],
            REFUSED_OUTPUTS[7],
            "view --card --format json",
            "view --card --format md",
            "view --card --format html",
        ],
        place: "a program E0240 refuses has no views, card or sandbox",
        slice: "S4",
    },
    Absence {
        program: WAIVABLE_FIXTURES[2],
        outputs: &[
            "hash",
            REFUSED_OUTPUTS[0],
            REFUSED_OUTPUTS[1],
            REFUSED_OUTPUTS[2],
            REFUSED_OUTPUTS[3],
            REFUSED_OUTPUTS[4],
            REFUSED_OUTPUTS[5],
            REFUSED_OUTPUTS[6],
            REFUSED_OUTPUTS[7],
        ],
        place: "a program E0240 refuses has no hash, views or sandbox",
        slice: "S4",
    },
    Absence {
        program: WAIVABLE_FIXTURES[3],
        outputs: &[
            "hash",
            REFUSED_OUTPUTS[0],
            REFUSED_OUTPUTS[1],
            REFUSED_OUTPUTS[2],
            REFUSED_OUTPUTS[3],
            REFUSED_OUTPUTS[4],
            REFUSED_OUTPUTS[5],
            REFUSED_OUTPUTS[6],
            REFUSED_OUTPUTS[7],
        ],
        place: "a program E0240 refuses has no hash, views or sandbox",
        slice: "S4",
    },
    Absence {
        program: WAIVABLE_FIXTURES[4],
        outputs: &[
            "hash",
            REFUSED_OUTPUTS[0],
            REFUSED_OUTPUTS[1],
            REFUSED_OUTPUTS[2],
            REFUSED_OUTPUTS[3],
            REFUSED_OUTPUTS[4],
            REFUSED_OUTPUTS[5],
            REFUSED_OUTPUTS[6],
            REFUSED_OUTPUTS[7],
        ],
        place: "a program E0240 refuses has no hash, views or sandbox",
        slice: "S4",
    },
    Absence {
        program: UNGROUNDED_FIXTURE,
        outputs: &[
            "hash",
            REFUSED_OUTPUTS[0],
            REFUSED_OUTPUTS[1],
            REFUSED_OUTPUTS[2],
            REFUSED_OUTPUTS[3],
            REFUSED_OUTPUTS[4],
            REFUSED_OUTPUTS[5],
            REFUSED_OUTPUTS[6],
            REFUSED_OUTPUTS[7],
            "view --card --format json",
            "view --card --format md",
            "view --card --format html",
        ],
        place: "a program E0240 refuses has no hash, views, card or sandbox",
        slice: "S4",
    },
];
// ===== end of S4 =====

// ===== S5 =====
// The helper functions of S5 go on the lines below this one.

/// The rows of difference of slice S5.
const EXCEPTIONS_S5: &[Exception] = &[];

/// The rows of absence of slice S5.
const ABSENT_S5: &[Absence] = &[];
// ===== end of S5 =====

/// Every table, in the order of the slices: what the comparisons allow beyond
/// the version's text and the renaming of hashes. Empty in S2.
const EXCEPTIONS: [Table; 3] = [
    Table {
        rows: EXCEPTIONS_S3,
        absent: ABSENT_S3,
    },
    Table {
        rows: EXCEPTIONS_S4,
        absent: ABSENT_S4,
    },
    Table {
        rows: EXCEPTIONS_S5,
        absent: ABSENT_S5,
    },
];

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

/// The rows of [`EXCEPTIONS`], and which of them a comparison has used.
struct Allowed<'a> {
    rows: Vec<&'a Exception>,
    absent: Vec<&'a Absence>,
    used: BTreeSet<usize>,
    used_absent: BTreeSet<usize>,
}

impl<'a> Allowed<'a> {
    fn new(tables: &'a [Table]) -> Self {
        Self {
            rows: tables.iter().flat_map(|t| t.rows.iter()).collect(),
            absent: tables.iter().flat_map(|t| t.absent.iter()).collect(),
            used: BTreeSet::new(),
            used_absent: BTreeSet::new(),
        }
    }

    /// The two texts as the rows for `program` and `output` leave them,
    /// all of them but the one at `skip`, and the rows that blanked
    /// something in either.
    fn masked(
        &self,
        program: &str,
        output: &str,
        a: &str,
        b: &str,
        skip: Option<usize>,
    ) -> (String, String) {
        let (mut a, mut b) = (a.to_owned(), b.to_owned());
        for (i, row) in self.rows.iter().enumerate() {
            if Some(i) == skip || !row.applies(program, output) {
                continue;
            }
            a = (row.mask)(&a);
            b = (row.mask)(&b);
        }
        (a, b)
    }

    /// Compares a text of 0.7 with the same output of the program relabelled
    /// 0.8: the same once the version's text is read as `V` in each, but for
    /// hashes renamed ([`Renamed`]) and what the rows for the program and
    /// `output` blank. A row is used when, without it and with the other
    /// rows, the two texts (hashes taken out) would differ.
    fn compare(
        &mut self,
        program: &str,
        output: &str,
        a: &str,
        b: &str,
        renamed: &mut Renamed,
    ) -> Result<(), String> {
        let a = version_as_v(a, 7);
        let b = version_as_v(b, 8);
        let (masked_a, masked_b) = self.masked(program, output, &a, &b, None);
        // A comparison that differs anyway uses no row: nothing is hidden.
        let hidden = split_hashes(&masked_a).0 == split_hashes(&masked_b).0;
        let hides: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|_| hidden)
            .filter(|(_, row)| row.applies(program, output))
            .filter(|(i, _)| {
                let (x, y) = self.masked(program, output, &a, &b, Some(*i));
                split_hashes(&x).0 != split_hashes(&y).0
            })
            .map(|(i, _)| i)
            .collect();
        self.used.extend(hides);
        let (text_a, hashes_a) = split_hashes(&masked_a);
        let (text_b, hashes_b) = split_hashes(&masked_b);
        compare_text(&text_a, &text_b)?;
        for (x, y) in hashes_a.iter().zip(&hashes_b) {
            renamed.take(x, y)?;
        }
        Ok(())
    }

    /// The outputs of `program` as 0.7 and as 0.8, paired by name, for the
    /// comparison: the same names in the same order, but for the outputs an
    /// [`Absence`] row for the program names, which the 0.8 side has not.
    /// Anything else missing on a side, an output only the 0.8 side has, and
    /// a row that names an output that is not absent, is an error.
    fn pair<'o>(
        &mut self,
        program: &str,
        a: &'o [(String, String)],
        b: &'o [(String, String)],
    ) -> Result<Vec<(&'o str, &'o str, &'o str)>, String> {
        let has = |o: &[(String, String)], n: &str| o.iter().any(|(x, _)| x == n);
        let only_8: Vec<&str> = b
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| !has(a, n))
            .collect();
        if !only_8.is_empty() {
            return Err(format!("outputs only as 0.8: {only_8:?}"));
        }
        let mut unnamed: Vec<&str> = Vec::new();
        for (name, _) in a {
            if has(b, name) {
                continue;
            }
            let rows: Vec<usize> = self
                .absent
                .iter()
                .enumerate()
                .filter(|(_, r)| r.program == program && r.outputs.contains(&name.as_str()))
                .map(|(i, _)| i)
                .collect();
            if rows.is_empty() {
                unnamed.push(name);
            }
            self.used_absent.extend(rows);
        }
        if !unnamed.is_empty() {
            return Err(format!(
                "outputs as 0.7 that are absent as 0.8 and that no row of absence names for {program}: {unnamed:?}"
            ));
        }
        for row in self.absent.iter().filter(|r| r.program == program) {
            for out in row.outputs {
                if has(b, out) || !has(a, out) {
                    return Err(format!(
                        "{}: a row of absence names {out} for {program}, which is {}",
                        row.slice,
                        if has(b, out) {
                            "an output as 0.8"
                        } else {
                            "no output of the program"
                        }
                    ));
                }
            }
        }
        let names_a: Vec<&str> = a
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| has(b, n))
            .collect();
        let names_b: Vec<&str> = b.iter().map(|(n, _)| n.as_str()).collect();
        if names_a != names_b {
            return Err(format!("outputs {names_a:?} as 0.7, {names_b:?} as 0.8"));
        }
        Ok(a.iter()
            .filter(|(n, _)| has(b, n))
            .zip(b)
            .map(|((n, x), (_, y))| (n.as_str(), x.as_str(), y.as_str()))
            .collect())
    }

    /// The rows that hid nothing in the whole run, named.
    fn stale(&self) -> Vec<String> {
        let rows = self
            .rows
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.used.contains(i))
            .map(|(_, r)| format!("{}: {} of `{}`", r.slice, r.place, r.output));
        let absent = self
            .absent
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.used_absent.contains(i))
            .map(|(_, r)| format!("{}: {} ({})", r.slice, r.outputs.join(", "), r.place));
        rows.chain(absent).collect()
    }
}

#[test]
fn a_hash_may_differ_only_as_a_renaming() {
    let mut r = Renamed::default();
    let mut allowed = Allowed::new(&[]);
    let mut same = |a: &str, b: &str, r: &mut Renamed| allowed.compare("p", "check", a, b, r);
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
            program: "",
            output: "card",
            place: "the flag",
            slice: "S9",
            mask: blank_flag,
        },
        Exception {
            program: "q",
            output: "card",
            place: "a flag of another program",
            slice: "S9",
            mask: blank_flag,
        },
        Exception {
            program: "",
            output: "card",
            place: "a place no output has",
            slice: "S9",
            mask: |text| text.replace("no such place", "#"),
        },
    ];
    let tables = [Table {
        rows: ROWS,
        absent: &[],
    }];
    let mut allowed = Allowed::new(&tables);
    let mut r = Renamed::default();
    // The place the row names may differ, in the output the row names.
    assert!(
        allowed
            .compare("p", "card", "x flag=off y", "x flag=on y", &mut r)
            .is_ok()
    );
    // Not in another output, and nothing else in that one.
    assert!(
        allowed
            .compare("p", "check", "x flag=off y", "x flag=on y", &mut r)
            .is_err()
    );
    assert!(
        allowed
            .compare("p", "card", "x flag=off y", "z flag=on y", &mut r)
            .is_err()
    );
    // A row for a program is no row for another.
    assert!(
        allowed
            .compare("q", "card", "x flag=off y", "x flag=on y", &mut r)
            .is_ok()
    );
    // A text that masks to itself in both, with no difference to hide, uses no row.
    assert!(
        allowed
            .compare(
                "r",
                "card",
                "x no such place y",
                "x no such place y",
                &mut r
            )
            .is_ok()
    );
    // The row for `q` hides nothing the first row does not hide as well, so it is stale (a row is used
    // when, without it and with the others, the texts differ), and so is the third.
    assert_eq!(
        allowed.stale(),
        vec![
            "S9: a flag of another program of `card`".to_owned(),
            "S9: a place no output has of `card`".to_owned()
        ]
    );
}

#[test]
fn an_output_missing_on_one_side_needs_a_row_that_names_the_program_and_the_output() {
    let out = |names: &[&str]| -> Vec<(String, String)> {
        names
            .iter()
            .map(|n| ((*n).to_owned(), format!("text of {n}")))
            .collect()
    };
    const ABSENT: &[Absence] = &[Absence {
        program: "p",
        outputs: &["view", "card"],
        place: "the program has an error as 0.8",
        slice: "S9",
    }];
    let tables = [Table {
        rows: &[],
        absent: ABSENT,
    }];
    let names = |v: Vec<(&str, &str, &str)>| -> Vec<String> {
        v.into_iter().map(|(n, _, _)| n.to_owned()).collect()
    };
    let as_0_7 = out(&["check", "view", "card", "hash"]);

    // The row names the program and both outputs: the others are paired.
    let mut allowed = Allowed::new(&tables);
    let as_0_8 = out(&["check", "hash"]);
    let paired = allowed.pair("p", &as_0_7, &as_0_8).unwrap();
    assert_eq!(names(paired), ["check", "hash"]);
    assert!(allowed.stale().is_empty());

    // Another program has no such row.
    let mut allowed = Allowed::new(&tables);
    assert!(
        allowed
            .pair("other", &as_0_7, &out(&["check", "hash"]))
            .is_err()
    );
    // An output the row does not name is not covered.
    let mut allowed = Allowed::new(&tables);
    assert!(allowed.pair("p", &as_0_7, &out(&["check"])).is_err());
    // A row that names an output the 0.8 side has says what is not so.
    let mut allowed = Allowed::new(&tables);
    assert!(
        allowed
            .pair("p", &as_0_7, &out(&["check", "view", "hash"]))
            .is_err()
    );
    // An output only the 0.8 side has is never allowed.
    let mut allowed = Allowed::new(&tables);
    assert!(
        allowed
            .pair("p", &as_0_7, &out(&["check", "extra", "hash"]))
            .is_err()
    );
    // Without a row, any absence fails; with every output there, the pairs are all of them.
    let mut allowed = Allowed::new(&[]);
    assert!(
        allowed
            .pair("p", &as_0_7, &out(&["check", "hash"]))
            .is_err()
    );
    assert_eq!(
        names(allowed.pair("p", &as_0_7, &as_0_7).unwrap()),
        ["check", "view", "card", "hash"]
    );
    // A different order of the outputs that are there is a difference.
    assert!(
        allowed
            .pair("p", &as_0_7, &out(&["hash", "check", "view", "card"]))
            .is_err()
    );
    // A row nothing is absent for is stale.
    let mut allowed = Allowed::new(&tables);
    assert!(allowed.pair("q", &as_0_7, &as_0_7).is_ok());
    assert_eq!(allowed.stale().len(), 1);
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
        let mut renamed = Renamed::default();
        for (name, a, b) in allowed.pair(p, &as_0_7, &as_0_8)? {
            allowed
                .compare(p, name, a, b, &mut renamed)
                .map_err(|e| format!("{name}: {e}"))?;
        }
        // The version is in the program, its IR and its hash.
        let first = |o: &[(String, String)], n: &str| {
            o.iter().find(|(x, _)| x == n).map(|(_, t)| t.clone())
        };
        if first(&as_0_8, "ir --canonical").is_some_and(|t| !t.contains("\"mandate/0.8\"")) {
            return Err("the IR of 0.8 does not say mandate/0.8".to_owned());
        }
        // A program that gets an error only as 0.8 has no hash on that side (a
        // row of absence names it), and then nothing is renamed.
        if first(&as_0_7, "hash").is_some()
            && first(&as_0_8, "hash").is_some()
            && renamed.renamed() == 0
        {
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
        allowed.compare(
            &format!("conformance/{id}"),
            door,
            &text(&as_0_7),
            &text(&as_0_8),
            &mut renamed,
        )?;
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
