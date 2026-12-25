//! The pattern `invoice-payment` with one more input: invoices on paper, as
//! text, which a model reads. A contract holds each answer to its page.

const STEPS: &str = r#"  let pages = read_text_folder(papers)
  let answers = infer_each(pages.rows, as: Page, give: d => d.text, prompt: "Write what stands on the invoice.")
  let seen = check(answers.done, OnPage)
  let dim = select(seen.open, o => Dim { text: o.row.row.text, name: o.row.row.name, why: join(o.unmet, "; "), place: o.row.row.source })
    + select(answers.failed, f => Dim { text: f.row.text, name: f.row.name, why: f.reason, place: f.row.source })
"#;

const TYPES: &str = r#"type Page = {
  no: Text "Invoice number", vkn: Text "Tax number of the seller", seller: Text "Name of the seller", day: Date "Date of the invoice",
  net: Money<TRY> "Net amount", vat: Money<TRY> "VAT", total: Money<TRY> "Total to be paid", iban: Option<Text> "IBAN",
}
type Dim = { text: Text, name: Text, why: Text, place: SourceRef }

contract OnPage(r: Reading<Document, Page>) {
  accept no "The number is on the page" by static mentions(r.row.text, r.value.no)
  accept vkn "The tax number is on the page" by static mentions(r.row.text, r.value.vkn)
  accept day "The date is on the page" by static mentions(r.row.text, r.value.day)
  accept total "The total is on the page" by static mentions(r.row.text, r.value.total)
  accept sums "Net and VAT give the total" by static r.value.net + r.value.vat == r.value.total
  accept iban "The IBAN is on the page" by static is_none(r.value.iban) or contains(squeezed(r.row.text), squeezed(or_else(r.value.iban, "")))
}

"#;

const READ: &str = r#"
    + select(seen.accepted, r => Invoice {
      no: squeezed(r.value.no), vkn: r.value.vkn, party: r.value.seller, refund: false, day: r.value.day, due: r.value.total, iban: r.value.iban, fresh: [] })
"#;

const ASKED: &str = r#"
    + select(filter(m.only_right, p => any(dim, d => mentions(d.text, p.no))), p => Asked { no: p.no, party: p.seller, why: "Its page was not read", due: "", paid: "{p.paid}", place: p.source })
    + select(dim, d => Asked { no: "", party: d.name, why: "Page not read: {d.why}", due: "", paid: "", place: d.place })
    + select(pages.rejected, r => Asked { no: "", party: "", why: "Page not read: {r.reason}", due: "", paid: "", place: r.source })
"#;

/// A place of the pattern, and what goes in front of it.
const BEFORE: [(&str, &str); 7] = [
    ("use std.table.{", "use adapters.text.{read_text_folder}\n"),
    (
        "input known: File",
        "input papers: Folder \"Invoices on paper\"\n",
    ),
    ("contract Agreed(", TYPES),
    ("  let read = select(tl.rows", STEPS),
    ("\n  let sets = unique(", READ),
    (
        "), p => Alone { no: p.no, party: p.seller",
        " and not any(dim, d => mentions(d.text, p.no))",
    ),
    ("\n\n  write_new_csv(", ASKED),
];

/// A text of the pattern, and what stands there instead.
const INSTEAD: [(&str, &str); 3] = [
    (
        "ask_each, filter, first, group, match_exact",
        "ask_each, check, filter, first, group, infer_each, match_exact",
    ),
    (
        "fs.write_new(results)]",
        "fs.write_new(results), fs.read(papers), model.infer(max_class: confidential)]",
    ),
    (
        "budget { time: 30m,",
        "budget { time: 2h, tokens: 900k, spend: 1.00 USD,",
    ),
];

pub fn with_paper(pattern: &str) -> String {
    let mut program = pattern.to_owned();
    let before = BEFORE.map(|(at, new)| (at, format!("{new}{at}")));
    let instead = INSTEAD.map(|(at, new)| (at, new.to_owned()));
    for (at, new) in before.into_iter().chain(instead) {
        assert_eq!(program.matches(at).count(), 1, "{at:?} in the pattern");
        program = program.replace(at, &new);
    }
    program
}
