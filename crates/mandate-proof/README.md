# mandate-proof

Proofs that need the whole of Mandate 1.0. The crate holds tests and nothing
else. It is not released.

## Every reader on damaged input: `tests/fuzz/`

Each reader gets right inputs, most of them from `vectors/v1/`, and damaged
ones made from them with a fixed seed. It must neither panic nor take more
than ten seconds for one, and what it accepts must hold: a program printed and
read again is the same program, a changed export is never verified, a changed
decision is never taken, every row of a file is read or rejected with a
reason. `exact.rs` holds the arithmetic of `mandate-runtime` to fractions of
whole numbers without a limit (`rational.rs`), which share no code with it.

With the other tests a target runs for at most five seconds and 20 000 cases.
By hand it runs for as long as it is told, and faster with `--release`:

```sh
MANDATE_FUZZ_SECONDS=600 MANDATE_FUZZ_SEED=7 \
  cargo test --release --locked -p mandate-proof --test fuzz -- --nocapture
```

A finding is made smaller and written to `findings/<target>/`. Commit it with
the fix: every stored finding runs first in every later run. Give the file a
name that says what was wrong. The report of the test holds the finding too, for
a run in a container that is gone.

The damage is blind: it does not follow which code an input reached.

## 300 made-up invoices: `tests/invoices/`

`month.rs` makes a month from a seed: 300 e-invoices and pages, a payment list
and traps in both. `files.rs` writes them as UBL, text and a workbook, and
records what a model would answer about the pages, now and then wrongly, and
about the remarks of the e-invoices.
`program.mdt` compares them. `key.rs` holds the right answer twice, by what
was planted and by the rules on the numbers, without any code of Mandate.

The test runs the program through `mandate-files` and `mandate-engine`,
verifies the export, replays the run and compares the written workbook with
the key. Every document and every row must be in exactly one set, and no wrong
one may be in a set that nobody is asked about. Six programs that leave out
one check must fail that comparison.

`MANDATE_INVOICE_SEEDS=20` runs 20 months.

The program compares the account of a payment with the one that the invoice
names, and only for an invoice without one with the account that the list uses
most for the seller. The remarks of an e-invoice go to the model, which only
says whether they tell their reader what to do; such an invoice goes to a
person. No trap is excepted: a month has no silent error or the test fails.

What this does not show: how often a real model misses such a remark. The
answers are recorded. In one e-invoice and on one page the recorded model does
what it is told and says that nothing is told; the wrong amount beside it still
brings that invoice to a person. When the model misses a remark and all numbers agree,
nobody is asked: one test takes every such answer away and finds exactly those
documents silent.

No person, company, tax number or account in these files exists. The tax
numbers and accounts have wrong check digits on purpose.
