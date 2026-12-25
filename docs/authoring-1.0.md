# Writing a program in mandate @ 1.0

A program is one file. Rules do the exact work; only a row that no rule can read goes to a model, and only a row that stays open goes to a person. What is not on this page does not exist: no loop, assignment, clock, random number, network, shell or deletion. A new line means nothing, `//` starts a comment.

```mandate
mandate @ 1.0
module office.freight @ 1.0
use std.table.{match_exact, select, filter, first, check, ask_each, infer_each}
use adapters.excel.{read_sheet, sheet, write_new_workbook}
use adapters.text.{read_text_folder}

role  logistics "Logistics clerk"
input  shipments: File   "Shipment list"        // no path here: a person names it on their own computer
input  slips:     Folder "Freight slips" class confidential
output reports:   Folder "Results"

type Shipment = { code: Text "Tracking No", agreed: Money<TRY> "Agreed Fee", kg: Dec "Weight" where kg > 0 }
type Slip     = { code: Text, fee: Money<TRY> }
type Line     = { code: Text "Tracking No", fee: Money<TRY> "Fee", how: How "Decided by" }
type How      = enum { rule "Rule", person "Person" }
type Choice   = enum { pay "Pay", dispute "Dispute" }

contract OnSlip(e: Reading<Document, Slip>) {   // does the slip really say what the model read?
  accept code "The number is on the slip" by static mentions(e.row.text, e.value.code)
  accept fee  "The fee is on the slip"    by static mentions(e.row.text, e.value.fee)
}
contract SameFee(s: Shipment, p: Slip) {
  accept fee "The fee is the agreed one" by static s.agreed == p.fee
}
fn line(code: Text, fee: Money<TRY>, how: How) -> Line { Line { code: code, fee: fee, how: how } }

workflow CheckFreight(month: Month) -> Receipt
  owner  logistics
  caps   [fs.read(shipments), fs.read(slips), fs.write_new(reports), model.infer(max_class: confidential)]
  budget { time: 20m, tokens: 200k, spend: 2.00 USD, asks: 20 }
{
  let list  = read_sheet(shipments, "Shipments", as: Shipment)
  let docs  = read_text_folder(slips)
  let read  = infer_each(docs.rows, as: Slip, give: d => d.text, prompt: "Write the tracking number and the total fee of the slip.")
  let ok    = check(read.done, OnSlip)
  let m     = match_exact(list.rows, select(ok.accepted, e => e.value),
                left_key: s => s.code, right_key: p => p.code, accept: SameFee)
  let asked = ask_each(m.ambiguous, role: logistics, answer: Choice, max: 20,
                question: a => "{a.key}: the fee differs or there are several slips. Pay the fee of the first slip?")
  let paid  = select(m.matched, x => line(x.left.code, x.right.fee, How.rule))
            + select(filter(asked, a => a.answer == Choice.pay), a => line(a.row.key, must(first(a.row.right), "no slip").fee, How.person))
  write_new_workbook(reports, "freight-{month}.xlsx", [
    sheet("To pay", paid),
    sheet("Disputed", select(filter(asked, a => a.answer == Choice.dispute), a => { code: a.row.key })),
    sheet("No slip", m.only_left), sheet("Not listed", m.only_right),
    sheet("Slip not read", select(ok.open, o => { slip: o.row.row.name, reason: join(o.unmet, "; ") })
                         + select(read.failed, f => { slip: f.row.name, reason: f.reason })),
    sheet("Unreadable", list.rejected + docs.rejected) ])
}
```

## 1. Definitions and types

Definitions stand in any order. There is exactly one `workflow`, and it must have an `owner`, which is a `role` of the program: that person approves the program before it runs. Names are ASCII; types, contracts, enums and the workflow start with a capital, other names with a small letter (a `const` may be all capitals). No name may be used twice where both are visible, nor be a built-in function, type or currency. `use` names every library function that is called (§3, §5) and nothing else needs it: `ask`, `ignore` and §2 are built in.

The body of a `fn`, workflow or `if` is steps and then one result. A step is `let x = …`, `verify …`, `ignore(…)`, `if … { stop "why" }` or, in the workflow, a write. A workflow that writes two files returns the `Receipt` of the last. `fn`, `const`, `where` and `x => …` are pure: no file, model or person in them. Named arguments come after the others.

| Type | Written |
|---|---|
| `Bool` `Int` `Dec` `Text` | `true`, `12`, `0.20`, `"Total {x}"`. Escapes are `\"`, `\\`, `\{`, `\n`. Quotes inside `{…}` are plain. Texts are joined only by `{…}` or `join`; there is no `+`. `Dec` is exact. |
| `Money<TRY>`, `Money` | `750.00 TRY`. Plain `Money` may change currency from row to row; as a column it is `amount: Money "Amount" currency "Unit"`, two columns. `Currency` is the unit alone, `TRY`. |
| `Date` `Month` | `date("2026-12-31")`, `month("2026-12")`. No clock: today is a parameter of the workflow. |
| `Option<T>` | `Some(x)` or `None`. Open it with `or_else`, `must`, `is_some`, `is_none` or `switch` before you calculate, compare, match or print it. |
| `List<T>` `Table<T>` | `[a, b]`. A table is a list whose rows know their origin, `r.source` of type `SourceRef`; one may stand for the other. |
| record, `enum` | `T { a: 1, ...r }`: `...r` copies the fields that `T` has and you did not write. `{ a: 1 }` needs no type. An enum value is `Choice.pay`. |

A quoted label is the column name in the file or the cell of an enum; without one it is the name of the field. A column that files name differently gets each name, the currency too: `amount: Money "Amount" or "Total" currency "Unit" or "Currency"`. Write only names that you know; the file has exactly one of them. `where` holds for every value of the record, sees its other fields, and skips `None`. A field named `source` must be a `SourceRef`. In a text, money is `1250.5 TRY`, a date `2026-12-31`, an enum its label.

## 2. Calculating: rounding is always written

`+ - *` take `Int` and `Dec`. Money goes with `+ -` in one currency and `*` with an `Int`; for anything else use `portion`. There is no `/`. `== !=` compare two values of one type; `< <= > >=` take numbers, dates, months and money of one currency; also `x in [a, b]`, `not`, `and`, `or`. Overflow, division by zero and mixed currencies stop the run by name.

| Function | Result |
|---|---|
| `portion(m, a, b, mode)` | `m × a ÷ b`, rounded to the smallest unit. `half_up` goes from the middle away from zero, `half_even` to the even digit, and `down` always towards zero, so -2.5 becomes -3, -2 and -2. |
| `ratio(a, b, digits, mode)` `round(d, digits, mode)` | a `Dec`: `a ÷ b` of two amounts or two numbers; `d` rounded |
| `convert(m, rate, TRY, mode)` `currency(m)` `abs(x)` | `m × rate` in the named currency; its currency; the absolute value |
| `div(a, b)` `mod(a, b)` | whole division, rounded towards minus infinity, and the rest: `div(-7, 2)` is -4 |
| `add_days(d, n)` `add_months(d, n)` `days_between(a, b)` | a date; a date, at most the last day of the month; `b − a` |
| `month_of(d)` `first_day(m)` `last_day(m)` `workdays(a, b, holidays)` | both ends count; weekends and the listed dates do not |
| `trim` `upper` `lower` `lower_en` `normalize` `digits` | `upper` and `lower` are Turkish, `lower_en` is for codes and e-mail; `normalize` trims, makes white space single and lowers |
| `slice(t, a, b)` `len(x)` `replace(t, a, b)` `join(list, ", ")` | characters from 0, `b` not included; characters or rows |
| `contains(t, p)` `starts_with(t, p)` `mentions(t, v)` | exact text; `mentions` finds a whole word, also an amount as `1.250,00` and a date as `31.12.2026`. Not `1,250.00`: for such a text swap the signs and look again, `mentions(t, v) or mentions(swapped(t), v)` with `fn swapped(t: Text) -> Text { replace(replace(replace(t, ".", "#"), ",", "."), "#", ",") }` |
| `or_else(o, v)` `must(o, "why")` `is_some(o)` `is_none(o)` | `must` stops the run on `None` |

`if a { x } else if b { y } else { z }` and `switch o { Some(v) => v, None => 0 }` give a value. A `switch` on an enum names every value (`pay => …`); there is no `_`. `stop "why"` ends the run and no file is written.

## 3. Tables: `std.table`

`r => …` is one expression; put a longer one in a `fn`. **Say what becomes of each set.** `read_…`, `unique`, `match_exact`, `check` and `infer_each` return sets: give the call a name with `let`, then use each set or write `ignore(set, "reason")`. A table made from a set must be used or ignored too.

| Function | Result |
|---|---|
| `filter(t, r => …)` `select(t, r => …)` `a + b` | rows that fit; a row or value for each; one table under the other |
| `sort(t, r => r.a, desc(r => r.b))` | equal rows keep their order; text by the Turkish alphabet; `desc` goes around the whole function, `desc(r => r.b)`, and stands in the `use` line too |
| `group(t, by: r => r.a, as: (k, g) => …)` | one row for each key; `g` is the table of the group |
| `unique(t, by: r => r.a)` | `.kept`, `.repeated` |
| `sum(t, r => …)` `min` `max` `any` `all` `first(t)` | `min`, `max` and `first` give an `Option` |
| `match_exact(l, r, left_key:, right_key:, accept: C, many: left)` | `.matched` `{left, right}`, `.only_left`, `.only_right`, `.ambiguous` `{key, left, right, unmet}` where `left` and `right` are tables. A key that is on both sides and repeats, or a pair that `C` refuses, is ambiguous. A key that the other side lacks is in `.only_left` or `.only_right`, repeated or not. `accept` and `many` may be left out; `many: left` lets many left rows share one right row, as with a price list. |

```mandate
mandate @ 1.0
module office.claims @ 1.0
use std.table.{filter, group, match_exact, select, sort, sum, unique}
use adapters.csv.{read_csv, write_new_csv}
use adapters.excel.{read_sheet, sheet, write_new_workbook}
role clerk "Clerk"
role chief "Head of accounting"
input claims: File "Claims" class internal
input rates: File "Exchange rates" class public
output reports: Folder "Results"
const LIMIT: Money<TRY> = 50000.00 TRY
type Claim = { no: Text "Claim No", day: Date "Day", amount: Money "Amount" currency "Unit", person: Option<Text> "Person" }
type Rate  = { unit: Currency "Unit", rate: Dec "Rate" where rate > 0 }
type Row   = { no: Text "Claim No", person: Text "Person", total: Money<TRY> "Total", vat: Money<TRY> "VAT" }
contract Agreed(rows: Table<Row>) {
  accept limit "The total is under the limit" by static sum(rows, r => r.total) <= LIMIT
  accept seen "The head of accounting agrees" by human.approve(role: chief)
}
fn row(c: Claim, rate: Dec) -> Row {
  let total = convert(c.amount, rate, TRY, half_up)
  Row { no: c.no, person: switch c.person { Some(p) => trim(p), None => "unknown" }, total: total, vat: portion(total, 20, 120, half_up) }
}
workflow Claims(month: Month, late: Bool) -> Receipt
  owner clerk
  caps [fs.read(claims), fs.read(rates), fs.write_new(reports)]
  budget { time: 1d, asks: 2 }
{
  let c = read_csv(claims, as: Claim)
  let r = read_sheet(rates, "Rates", as: Rate)
  let u = unique(filter(c.rows, x => late or month_of(x.day) == month), by: x => x.no)
  if len(u.repeated) > 0 { stop "a claim number is there twice" }
  let m = match_exact(u.kept, r.rows, left_key: x => currency(x.amount), right_key: x => x.unit, many: left)
  if len(m.only_left) + len(m.ambiguous) > 0 { stop "a currency has no single rate" }
  ignore(m.only_right, "rates that no claim needs")
  let rows = sort(select(m.matched, x => row(x.left, x.right.rate)), x => x.person, x => x.no)
  let split = ask(role: clerk, question: "Also write the {len(rows)} claims as CSV?", answer: Bool)
  verify rows against Agreed(rows)
  write_new_csv(reports, "claims-{month}.csv", if split { rows } else { [] })
  write_new_workbook(reports, "claims-{month}.xlsx", [
    sheet("Claims", rows),
    sheet("People", group(rows, by: x => x.person, as: (k, g) => { person: k, count: len(g), total: sum(g, x => x.total) })),
    sheet("Unreadable", c.rejected + r.rejected)])
}
```

## 4. Contracts, the model and people

- **Contract.** A criterion is `accept name "label" by static …` or `by human.approve(role: r)`. `check(t, C)` tests each row and gives `.accepted` rows and `.open` `{row, unmet}`. `verify x against C(x, y)` tests one value, which must be one of the arguments; if it does not hold or the person says no, the run ends without a file. A contract must look at what it lets through. `human.approve` works only with `verify`.
- **Model.** Only `infer_each(t, as: T, give: r => text, prompt: "fixed text")` calls it, once for each row, with no tool and no other row. It gives `.done` `{row, value}` and `.failed` `{row, reason}`. `prompt` takes no `{…}`. Make a field that may be missing an `Option`, and give an enum an `unsure` value. Nothing may use `value` before `check` or `verify` accepts it or a person has answered on its row.
- **Person.** `ask_each(t, role:, question: r => "…", answer: T, max: n)` gives rows `{row, answer}`; `ask(role:, question:, answer: T)` gives one answer. `T` is an enum, `Bool`, `Money<TRY>`, `Date`, `Int` or `Text`. The person sees the whole row. There is no default answer, and more rows than `max` stop the run.
- **Row types for signatures:** `Pair<L, R>`, `Ambiguous<L, R>`, `Reading<R, T>`, `Open<T>`, `Answered<T, A>`, `Rejected`, `Document`, `EInvoice<TRY>`.

## 5. Files, authority and budget

| Function | Rule |
|---|---|
| `read_sheet(input, "Sheet", as: T)`, or `read_sheet(input, as: T)` for a workbook with a single sheet, in `adapters.excel`, `read_csv(input, as: T)` in `adapters.csv` | `.rows` and `.rejected` `{source, reason, raw}`. Reads `1.234,56`, `31.12.2026` and `2026-12`. White space around a text is dropped. A cell that does not fit, is empty without `Option`, or breaks `where` rejects its row. |
| `read_efatura(folder, currency: TRY)` in `adapters.efatura` | rows of `EInvoice`: `invoice_no`, `kind` (`InvoiceKind.sale`, `InvoiceKind.refund`), `issue_date`, `seller_vkn`, `seller_name`, `buyer_vkn`, `buyer_name`, `ettn`, `iban: Option<Text>`, `net`, `vat`, `withheld`, `total` (to be paid, after `withheld`), `remarks: List<Text>`. The amounts of a refund are positive, and its seller is the one who sends the goods back: compare the buyer with the party that you pay. A remark can change what the invoice asks for: use it. |
| `read_text_folder(folder)` in `adapters.text` | rows of `Document`: `name`, `text`, from `.txt` and digital PDF |
| `write_new_workbook(folder, "a.xlsx", [sheet("Name", t)])` in `adapters.excel`, `write_new_csv(folder, "a.csv", t)` in `adapters.csv` | always a new file: a name that is taken stops the run (`output_exists`), so put a parameter in it, as in `"a-{month}.csv"`. The columns are the labels of the row type; a record inside a row cannot be written. All files are written together at the end. |
| `valid_vkn(t)` `valid_tckn(t)` `valid_iban(t)` in `adapters.tr_checks` | are the check digits right? |

`caps` names exactly what the body uses: `fs.read(input)`, `fs.write_new(output)`, `model.infer(max_class: …)`. `budget` always has `time` (`30m`, `2h`, `1d`), has `tokens` and `spend` when a model is called, and `asks` when a person is asked; `asks` is at least the sum of every `max`, one for each `ask` and one for each `human.approve` of a `verify`. Classes are `public < internal < confidential < restricted`; without one an input is `confidential`. Data above `max_class` never reaches the model, and `restricted` never does.

A program cannot approve itself. A person binds the folders, the model and the keys, reads the card and signs it in their own terminal. No tool does that for them.
