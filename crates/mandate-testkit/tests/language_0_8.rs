//! Language 0.8 across the compiler (spec/assurance.md "Version gating"):
//! a 0.7 program relabelled `mandate @ 0.8` checks as it did, but for what a
//! slice of 0.8 changes on purpose, which only the rows of the slices' tables
//! ([`EXCEPTIONS`]) allow.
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
//! 0.7. A case whose parent, relabelled 0.8, is refused (a row of
//! [`Refused`]) is left out by name too, once the gate has held what refuses
//! it. Each list is printed and its length held.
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

/// A compile case of 0.7 whose door (`check_subprogram`, `check_amendment`)
/// cannot run as 0.8 because its parent, relabelled 0.8, is refused by a rule
/// of 0.8 (plan of step 12, S3: "the new `E0405` of the programs built from
/// `fixtures/attention/asks.mdt`"). The case is left out by name; the gate
/// holds that its parent as 0.7 checks without errors, and that as 0.8 it
/// gets exactly `diagnostics` besides what it gets as 0.7. An entry whose
/// parent checks clean as 0.8, or is refused for anything else, fails.
struct Refused {
    /// The case, by its directory under `conformance/`.
    case: &'static str,
    /// The parent: the case's program, by its path in the repository.
    parent: &'static str,
    /// What refuses the parent as 0.8, each `code at path`.
    diagnostics: &'static [&'static str],
    /// The slice that owns the entry.
    slice: &'static str,
}

/// What one slice has written: its rows of difference, of absence, and of
/// cases whose parent is refused.
struct Table {
    rows: &'static [Exception],
    absent: &'static [Absence],
    refused: &'static [Refused],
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

/// The places where a program built from `fixtures/attention/asks.mdt` gets
/// E0405 as 0.8 (G1, "E0405 in 0.8"): the members of `Landing`'s change set,
/// whose changes are verified against `Listed`, which no person approves, and
/// `Planning`'s `git.merge`, whose verified value is no variable.
const ASKS_E0405: &[&str] = &[
    "/defs/Landing/body/3/value/members/api",
    "/defs/Landing/body/3/value/members/web",
    "/defs/Planning/body/5/value",
];

/// `text`, a check's result as JSON, with one E0405 at each of `paths` taken
/// out (a second one at a path stays, so it is a difference), and with what
/// an error changes besides: `ok` and the hashes, which a program with an
/// error does not have. An item of the list of diagnostics loses its comma,
/// on both sides alike (the side of 0.7 has none to take out). When some of
/// the paths have an E0405 and others have none the result is `text` as it
/// is, which then differs from the program's of 0.7: a row whose place has
/// moved or gone is found, not hidden. When none of the paths has one it
/// still blanks `ok` and the hashes, as it must for the side of 0.7, so a
/// row that uses it relies on the row of the absent outputs (`ABSENT_S3`) to
/// hold the 0.8 side: a future row without one could hide a change of `ok`
/// or of a hash.
fn blank_e0405(text: &str, paths: &[&str]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut left: Vec<&str> = paths.to_vec();
    let mut item: Vec<&str> = Vec::new();
    let mut in_hashes = false;
    let mut in_item = false;
    for line in text.lines() {
        if in_hashes {
            in_hashes = line != "  },";
            continue;
        }
        if line == "  \"hashes\": {" {
            in_hashes = true;
        } else if line.starts_with("  \"ok\": ") {
            out.push("  \"ok\": #,".to_owned());
        } else if line == "    {" {
            in_item = true;
            item.clear();
            item.push(line);
        } else if in_item {
            item.push(line);
            if line == "    }" || line == "    }," {
                in_item = false;
                let whole = item.join("\n");
                let at = left.iter().position(|p| {
                    whole.contains("\"code\": \"MDT-E0405\"")
                        && whole.contains(&format!("\"path\": \"{p}\""))
                });
                if let Some(k) = at {
                    left.remove(k);
                } else {
                    out.push(whole.trim_end_matches(',').to_owned());
                }
            }
        } else if line == "  ]" && out.last().is_some_and(|l| l == "  \"diagnostics\": [") {
            // Every item was taken out: the list is printed empty.
            out.pop();
            out.push("  \"diagnostics\": []".to_owned());
        } else {
            out.push(line.to_owned());
        }
    }
    if !left.is_empty() && left.len() != paths.len() {
        return text.to_owned();
    }
    out.join("\n")
}

/// [`blank_e0405`] at the places of [`ASKS_E0405`].
fn blank_asks_e0405(text: &str) -> String {
    blank_e0405(text, ASKS_E0405)
}

#[test]
fn the_check_mask_takes_out_each_named_e0405_once_and_keeps_the_text_when_one_is_missing() {
    let item = |path: &str, last: bool| {
        format!(
            "    {{\n      \"code\": \"MDT-E0405\",\n      \"path\": \"{path}\"\n    }}{}\n",
            if last { "" } else { "," }
        )
    };
    let result = |paths: &[&str]| {
        let items: String = paths
            .iter()
            .enumerate()
            .map(|(i, p)| item(p, i + 1 == paths.len()))
            .collect();
        format!("{{\n  \"ok\": false,\n  \"diagnostics\": [\n{items}  ]\n}}")
    };
    let both = result(&["/a", "/b"]);
    // Each named place has one: both are taken out, with `ok`.
    assert_eq!(
        blank_e0405(&both, &["/a", "/b"]),
        "{\n  \"ok\": #,\n  \"diagnostics\": []\n}"
    );
    // A named place the result has no E0405 at, beside one it has: the text
    // as it is.
    assert_eq!(blank_e0405(&both, &["/a", "/c"]), both);
    // None of them (the program of 0.7): `ok` and the commas alone are taken
    // out, as on the other side, and a row that then hides nothing is found
    // as a stale row.
    let (a, b) = (item("/a", true), item("/b", true));
    assert_eq!(
        blank_e0405(&both, &["/c", "/d"]),
        format!("{{\n  \"ok\": #,\n  \"diagnostics\": [\n{a}{b}  ]\n}}")
    );
    // One E0405 does not stand for two named places.
    let once = result(&["/a"]);
    assert_eq!(blank_e0405(&once, &["/a", "/a"]), once);
}

/// The places where a case built from `fixtures/attention/asks.mdt` gets
/// E0405 as 0.8: those of [`ASKS_E0405`], and those of a change set or a
/// `git.merge` its patch adds or moves (E1906g adds a second change set to
/// `Landing`, E1906i puts a statement before `Planning`'s `git.merge`).
/// The places where E1906g, as 0.8, gets E0405: those of [`ASKS_E0405`] and
/// the members of the second change set its patch adds to `Landing`.
const E1906G_E0405: &[&str] = &[
    "/defs/Landing/body/3/value/members/api",
    "/defs/Landing/body/3/value/members/web",
    "/defs/Landing/body/4/value/members/api",
    "/defs/Landing/body/4/value/members/web",
    "/defs/Planning/body/5/value",
];

/// The places where E1906i, as 0.8, gets E0405: those of [`ASKS_E0405`], with
/// `Planning`'s `git.merge` one statement later, where its patch moves it.
const E1906I_E0405: &[&str] = &[
    "/defs/Landing/body/3/value/members/api",
    "/defs/Landing/body/3/value/members/web",
    "/defs/Planning/body/6/value",
];

/// `text`, a case's result as compact JSON, with `edit` applied to its list
/// of diagnostics; a text that is not JSON is left as it is.
fn edit_diagnostics(text: &str, edit: impl Fn(&mut JsValue)) -> String {
    let Ok(value) = mandate_testkit::parse_json(text.as_bytes()) else {
        return text.to_owned();
    };
    let mut value = JsValue::from(&value);
    if let JsValue::Object(o) = &mut value
        && let Some(list) = o.get_mut("diagnostics")
    {
        edit(list);
    }
    stringify(&value).unwrap_or_default()
}

/// A case's result with each E0405 at one of `paths` taken out, when it
/// has one at each of them, once; else the result as it is, which then
/// differs from the case's.
fn blank_case_e0405(text: &str, paths: &[&str]) -> String {
    let at = |d: &JsValue| -> Option<String> {
        (d.get("code").and_then(JsValue::as_str) == Some("MDT-E0405"))
            .then(|| d.get("at").and_then(|a| a.get("path")))
            .flatten()
            .and_then(JsValue::as_str)
            .map(str::to_owned)
    };
    let Ok(value) = mandate_testkit::parse_json(text.as_bytes()) else {
        return text.to_owned();
    };
    let value = JsValue::from(&value);
    let found: Vec<String> = value
        .get("diagnostics")
        .and_then(JsValue::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(at)
        .collect();
    let each_once = paths
        .iter()
        .all(|p| found.iter().filter(|f| f == p).count() == 1);
    if !each_once {
        return text.to_owned();
    }
    edit_diagnostics(text, |list| {
        if let JsValue::Array(items) = list {
            items.retain(|d| at(d).is_none_or(|p| !paths.contains(&p.as_str())));
        }
    })
}

/// [`blank_case_e0405`] at the places of [`ASKS_E0405`]: a case built from
/// `fixtures/attention/asks.mdt` whose patch adds or moves no change set and
/// no `git.merge`.
fn blank_asks_case_e0405(text: &str) -> String {
    blank_case_e0405(text, ASKS_E0405)
}

/// [`blank_case_e0405`] at the places of [`E1906G_E0405`].
fn blank_e1906g_e0405(text: &str) -> String {
    blank_case_e0405(text, E1906G_E0405)
}

/// [`blank_case_e0405`] at the places of [`E1906I_E0405`].
fn blank_e1906i_e0405(text: &str) -> String {
    blank_case_e0405(text, E1906I_E0405)
}

/// The note the card of 0.8 gives after its table of connector tools (G1,
/// the card): their classes are declared, not proven.
const CLASSES_NOTE: &str = "The classes in this table are declared by the program, not proven by the server: Mandate does not check that a read-only tool changes nothing or that a server drops a repeated write with the same idempotency key, and a non_retryable write can end with its outcome unknown.";

/// How [`CLASSES_NOTE`] begins: a line or paragraph that has it is that note,
/// or another one like it.
const CLASSES_NOTE_START: &str = "The classes in this table are declared";

/// The heads the table of connector tools begins with, in order (the card's
/// `tool_blocks`); a column `Not known` may follow.
const TOOL_TABLE_HEADS: [&str; 4] = ["Connector", "Data class", "Reads (read-only)", "Writes"];

/// `text`, a card in Markdown, without [`CLASSES_NOTE`] and the empty line
/// after it, when the card has it once, right after the table of connector
/// tools, and no other note like it; else the card as it is.
fn blank_card_note_md(text: &str) -> String {
    let note = format!("> {}\n", mandate_views::md_escape(CLASSES_NOTE));
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let like = lines
        .iter()
        .filter(|l| l.contains(CLASSES_NOTE_START))
        .count();
    let at: Vec<usize> = (0..lines.len())
        .filter(|i| lines.get(*i) == Some(&note.as_str()))
        .collect();
    let [i] = at.as_slice() else {
        return text.to_owned();
    };
    let blank = |j: Option<usize>| {
        j.and_then(|j| lines.get(j))
            .is_some_and(|l| l.trim().is_empty())
    };
    let heads: Vec<String> = TOOL_TABLE_HEADS
        .iter()
        .map(|h| mandate_views::md_escape(h))
        .collect();
    let head_line = format!("| {}", heads.join(" | "));
    // The table the note follows: its lines, back to its first, the heads.
    let mut first = i.checked_sub(2);
    while let Some(j) = first
        && let Some(prev) = j.checked_sub(1)
        && lines.get(prev).is_some_and(|l| l.starts_with('|'))
    {
        first = Some(prev);
    }
    let after_table = blank(i.checked_sub(1))
        && first
            .and_then(|j| lines.get(j))
            .is_some_and(|l| l.starts_with(&head_line));
    if like != 1 || !after_table || !blank(i.checked_add(1)) {
        return text.to_owned();
    }
    lines
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != *i && Some(*j) != i.checked_add(1))
        .map(|(_, l)| *l)
        .collect()
}

/// `text`, a card in HTML, without the paragraph of [`CLASSES_NOTE`], when
/// the card has it once, right after the table of connector tools, and no
/// other note like it; else the card as it is.
fn blank_card_note_html(text: &str) -> String {
    let paragraph = format!("<p class=\"note\">{CLASSES_NOTE}</p>");
    if text.matches(CLASSES_NOTE_START).count() != 1 {
        return text.to_owned();
    }
    let Some((before, after)) = text.split_once(&paragraph) else {
        return text.to_owned();
    };
    let heads: String = TOOL_TABLE_HEADS
        .iter()
        .map(|h| format!("<th>{h}</th>"))
        .collect();
    let head = format!("<table><thead><tr>{heads}");
    let table = before
        .trim_end()
        .strip_suffix("</table>")
        .and_then(|b| b.rfind("<table>").and_then(|k| b.get(k..)));
    if !table.is_some_and(|t| t.starts_with(&head)) {
        return text.to_owned();
    }
    let after = after.strip_prefix('\n').unwrap_or(after);
    format!("{before}{after}")
}

/// A row of S3 for a 0.7 case built from `fixtures/attention/asks.mdt` and
/// checked through `check_patched`: as 0.8 it gets E0405 where the program
/// does, each once ([`ASKS_E0405`], or the places its patch gives them),
/// besides what the case is about.
macro_rules! asks_case {
    ($id:literal) => {
        asks_case!($id, blank_asks_case_e0405)
    };
    ($id:literal, $mask:expr) => {
        Exception {
            program: concat!("conformance/", $id),
            output: "check_patched",
            place: "E0405 at the members of Landing's change sets and at the git.merge of Planning, as 0.8 (G1)",
            slice: "S3",
            mask: $mask,
        }
    };
}

/// The rows of difference of slice S3.
const EXCEPTIONS_S3: &[Exception] = &[
    Exception {
        program: "fixtures/attention/asks.mdt",
        output: "check",
        place: "E0405 at the members of Landing and at the git.merge of Planning, as 0.8 (G1), and ok and the hashes it takes away",
        slice: "S3",
        mask: blank_asks_e0405,
    },
    Exception {
        program: "fixtures/attention/asks.mdt",
        output: "check --module",
        place: "E0405 at the members of Landing and at the git.merge of Planning, as 0.8 (G1), and ok and the hashes it takes away",
        slice: "S3",
        mask: blank_asks_e0405,
    },
    asks_case!("E1501c"),
    asks_case!("E1906"),
    asks_case!("E1906a"),
    asks_case!("E1906b"),
    asks_case!("E1906c"),
    asks_case!("E1906d"),
    asks_case!("E1906e"),
    asks_case!("E1906f"),
    asks_case!("E1906g", blank_e1906g_e0405),
    asks_case!("E1906h"),
    asks_case!("E1906i", blank_e1906i_e0405),
    asks_case!("E1906j"),
    asks_case!("E1906k"),
    asks_case!("E1906l"),
    asks_case!("E1906m"),
    asks_case!("E1906n"),
    asks_case!("E1906o"),
    asks_case!("E1906p"),
    asks_case!("E1907"),
    asks_case!("E1907a"),
    Exception {
        program: "",
        output: "view --card --format md",
        place: "the note after the table of connector tools, that their classes are declared, not proven (G1, the card)",
        slice: "S3",
        mask: blank_card_note_md,
    },
    Exception {
        program: "",
        output: "view --card --format html",
        place: "the note after the table of connector tools, that their classes are declared, not proven (G1, the card)",
        slice: "S3",
        mask: blank_card_note_html,
    },
];

/// The rows of absence of slice S3.
const ABSENT_S3: &[Absence] = &[Absence {
    program: "fixtures/attention/asks.mdt",
    outputs: &[
        "hash",
        "view --format json",
        "view --format md",
        "view --format html",
        "view --attention --format json",
        "view --attention --format md",
        "view --attention --format html",
        "view --against itself",
        "sandbox",
    ],
    place: "as 0.8 the program gets E0405 (G1), so it has no hash, views or sandbox",
    slice: "S3",
}];

/// What refuses `fixtures/attention/asks.mdt` as 0.8: the E0405 of
/// [`ASKS_E0405`], each `code at path`.
const ASKS_REFUSED: &[&str] = &[
    "MDT-E0405 at /defs/Landing/body/3/value/members/api",
    "MDT-E0405 at /defs/Landing/body/3/value/members/web",
    "MDT-E0405 at /defs/Planning/body/5/value",
];

/// A case of S3 whose parent is `fixtures/attention/asks.mdt`.
macro_rules! asks_parent {
    ($id:literal) => {
        Refused {
            case: $id,
            parent: "fixtures/attention/asks.mdt",
            diagnostics: ASKS_REFUSED,
            slice: "S3",
        }
    };
}

/// The cases of slice S3 whose parent is refused as 0.8: the sub-programs
/// and amendments of `asks.mdt`.
const REFUSED_S3: &[Refused] = &[
    asks_parent!("E1706c"),
    asks_parent!("E1706d"),
    asks_parent!("E1706e"),
    asks_parent!("E1709e"),
    asks_parent!("E1709f"),
    asks_parent!("E1709g"),
];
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

/// The programs of 0.7 the gate of the fixtures relabels besides those of
/// `fixtures/attention/`. The three fixtures with a connector's tools
/// (`batch`, `reports`, `stages`) are refused as 0.8 by G2 (`MDT-E0240`,
/// the rows above), so they have no card, and the rows of S3 and S5 on a
/// connector's tools on the card would allow nothing. This one has a read
/// tool and a keyed write committed in a batch commit step and reads no
/// model's output, so 0.8 accepts it and its card shows those rows. It is
/// kept beside this test, not among the fixtures, so that no stored vector of
/// 0.7 changes.
const MORE_PROGRAMS_S4: &[&str] = &["crates/mandate-testkit/tests/language_0_8/connector.mdt"];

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

/// The end of the sentence of a batch commit step, after its key, in a card
/// of 0.7 (`within`) and of 0.8 (`across`): rule G3 changes its scope.
const S5_COMMIT_WITHIN: &str = " within this run. Nobody is asked about one item.";
const S5_COMMIT_ACROSS: &str = " across runs of 0.8. Nobody is asked about one item.";

/// The paragraph a card of 0.8 with a write tool has after its table of
/// connector tools (rule G3, `card_library.rs` `ACROSS_RUNS`).
const S5_ACROSS_RUNS: &str = "Each write called with an idempotency key is idempotent by that key across runs of 0.8 of the same tenant and control plane that call the same tool on the same server with the same credential: a later run reuses the first result when its arguments are the same, and otherwise stops or fails. A run of 0.7 or earlier does not see these keys, and the members of a change set keep their key within their run.";

/// The scope of the batch commit step's sentence, blanked on either side.
fn s5_commit_scope(text: &str) -> String {
    let blank = " <scope of the key>. Nobody is asked about one item.";
    text.replace(S5_COMMIT_WITHIN, blank)
        .replace(S5_COMMIT_ACROSS, blank)
}

/// The scope of the sentence, and the paragraph after the tool table taken
/// out with the empty line that follows it in Markdown.
fn s5_card_md(text: &str) -> String {
    s5_commit_scope(&text.replace(&format!("{S5_ACROSS_RUNS}\n\n"), ""))
}

/// The scope of the sentence, and the paragraph after the tool table taken
/// out with its line in HTML.
fn s5_card_html(text: &str) -> String {
    s5_commit_scope(&text.replace(&format!("<p>{S5_ACROSS_RUNS}</p>\n"), ""))
}

/// The rows of difference of slice S5.
const EXCEPTIONS_S5: &[Exception] = &[
    Exception {
        program: "",
        output: "view --card --format md",
        place: "the scope of a batch commit step's key (across runs of 0.8) and the paragraph after the connector tools",
        slice: "S5",
        mask: s5_card_md,
    },
    Exception {
        program: "",
        output: "view --card --format html",
        place: "the scope of a batch commit step's key (across runs of 0.8) and the paragraph after the connector tools",
        slice: "S5",
        mask: s5_card_html,
    },
    Exception {
        program: "",
        output: "view --card --format json",
        place: "the scope of a batch commit step's key in commits[].text (across runs of 0.8)",
        slice: "S5",
        mask: s5_commit_scope,
    },
];

/// The rows of absence of slice S5.
const ABSENT_S5: &[Absence] = &[];
// ===== end of S5 =====

/// Every table, in the order of the slices: what the comparisons allow beyond
/// the version's text and the renaming of hashes. Empty in S2.
const EXCEPTIONS: [Table; 3] = [
    Table {
        rows: EXCEPTIONS_S3,
        absent: ABSENT_S3,
        refused: REFUSED_S3,
    },
    Table {
        rows: EXCEPTIONS_S4,
        absent: ABSENT_S4,
        refused: &[],
    },
    Table {
        rows: EXCEPTIONS_S5,
        absent: ABSENT_S5,
        refused: &[],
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
        refused: &[],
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
        refused: &[],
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
    let mut programs = programs_0_7().expect("the 0.7 programs");
    programs.extend(MORE_PROGRAMS_S4.iter().map(|p| (*p).to_owned()));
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
    /// Its parent is refused as 0.8 ([`Refused`]).
    ParentRefused,
}

/// Holds an entry of [`Refused`] for the case `id`, checked through `door`:
/// a door that checks a parent first, and the case's program is the entry's
/// parent, which as 0.7 checks without errors and as 0.8 is refused
/// with exactly the entry's diagnostics besides what it gets as 0.7.
fn parent_refused(id: &str, case: &Value, door: &str, entry: &Refused) -> Result<(), String> {
    let at = |what: String| format!("{} (row of {}): {what}", entry.case, entry.slice);
    // Only a case whose door needs its parent checked first: a sub-program
    // or an amendment. A case of its own is compared, never left out.
    if !matches!(door, "check_subprogram" | "check_amendment") {
        return Err(at(format!(
            "the case is checked through {door}, which needs no parent"
        )));
    }
    let file = case
        .get("input")
        .and_then(|i| i.get("file"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if file.strip_prefix("../../") != Some(entry.parent) {
        return Err(at(format!("the parent is {file}, not {}", entry.parent)));
    }
    let as_0_7 = rust_diagnostics::result_of_text(id, case, "check", &rust_diagnostics::as_it_is)?
        .ok_or("no parent as 0.7")?;
    let as_0_8 =
        rust_diagnostics::result_of_text(id, case, "check", &as_0_8)?.ok_or("no parent as 0.8")?;
    if !matches!(as_0_7.get("ok"), Some(JsValue::Bool(true))) {
        return Err(at("the parent as 0.7 is refused".to_owned()));
    }
    if !matches!(as_0_8.get("ok"), Some(JsValue::Bool(false))) {
        return Err(at("the parent as 0.8 checks without errors".to_owned()));
    }
    let list = |v: &JsValue| -> Vec<JsValue> {
        v.get("diagnostics")
            .and_then(JsValue::as_array)
            .unwrap_or_default()
            .to_vec()
    };
    let said = |d: &JsValue| {
        let code = d.get("code").and_then(JsValue::as_str).unwrap_or_default();
        let path = d.get("at").and_then(|a| a.get("path"));
        format!(
            "{code} at {}",
            path.and_then(JsValue::as_str).unwrap_or_default()
        )
    };
    let mut rest = list(&as_0_8);
    for want in entry.diagnostics {
        let Some(i) = rest.iter().position(|d| said(d) == *want) else {
            return Err(at(format!("the parent as 0.8 does not get {want}")));
        };
        rest.remove(i);
    }
    let text = |v: Vec<JsValue>| stringify(&JsValue::Array(v)).unwrap_or_default();
    compare_text(
        &version_as_v(&text(list(&as_0_7)), 7),
        &version_as_v(&text(rest), 8),
    )
    .map_err(|e| {
        at(format!(
            "the parent as 0.8 gets more than the row says: {e}"
        ))
    })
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
    // The cases whose parent is refused as 0.8, by name (plan of step 12, S3:
    // "the new `E0405` of the programs built from fixtures/attention/asks.mdt").
    let refused: Vec<&Refused> = EXCEPTIONS.iter().flat_map(|t| t.refused.iter()).collect();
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
        if let Some(entry) = refused.iter().find(|r| r.case == id.as_str()) {
            parent_refused(id, &case, door, entry)?;
            kinds.insert(id.clone(), Kind::ParentRefused);
            return Ok(());
        }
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
    let parent_refused = named(|k| matches!(k, Kind::ParentRefused));
    println!(
        "0.7 cases as 0.8: {n} cases; {} compared ({by_door:?}); left out, {} library cases with no program: {}; {} whose program declares no 0.7: {}; {} whose parent is refused as 0.8: {}",
        compared.len(),
        library.len(),
        library.join(", "),
        not_of_0_7.len(),
        not_of_0_7.join(", "),
        parent_refused.len(),
        parent_refused.join(", ")
    );
    assert_eq!(
        compared.len() + library.len() + not_of_0_7.len() + parent_refused.len(),
        n,
        "every case is compared or left out by name"
    );
    let mut listed: Vec<&str> = refused.iter().map(|r| r.case).collect();
    listed.sort_unstable();
    assert_eq!(
        parent_refused, listed,
        "the rows of Refused, each a case of 0.7 that ran"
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
