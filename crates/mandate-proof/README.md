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
records what a model would answer about the pages, now and then wrongly.
`program.mdt` compares them. `key.rs` holds the right answer twice, by what
was planted and by the rules on the numbers, without any code of Mandate.

The test runs the program through `mandate-files` and `mandate-engine`,
verifies the export, replays the run and compares the written workbook with
the key. Every document and every row must be in exactly one set, and no wrong
one may be in a set that nobody is asked about. Four programs that leave out
one check must fail that comparison.

`MANDATE_INVOICE_SEEDS=20` runs 20 months.

An `EInvoice` of 1.0 holds neither the account to pay to nor the remarks of
the invoice. The program therefore compares an account with the one that the
list uses most for the seller, and an order to the reader in an e-invoice is
only noted by the file reader (`remark`): its invoice is matched and nobody is
asked. The key wants a question there. So a month has two trap invoices that are
not asked, which the test prints and counts, and no other silent error. That is
not the same as no silent error.

No person, company, tax number or account in these files exists. The tax
numbers and accounts have wrong check digits on purpose.
