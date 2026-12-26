# Invoices against a payment list, every month

`invoice-payment.mdt` reads a folder of e-invoices (UBL-TR XML), a payment list
and the remarks that you know, and writes two files into `results/`:

- `invoice-payment-MONTH.xlsx`. **Read first**: what was not read or not asked,
  and what that can change. **Matched**: paid as the invoice says. **To ask**:
  one row for each thing to look at, with every reason and every place. Then
  **Only invoice**, **Only payment** and **Totals** by currency.
- `known-remarks-MONTH.csv`: the remarks of the invoices that you called
  ordinary, for the next month.

No model is asked. All names and numbers here are made up.

## Run it

In this folder, in an interactive terminal:

    mandate ledger new --plain
    mandate key new me
    mandate bind invoice-payment.mdt --role accounting=me --in invoices=invoices --in payments=payments.xlsx --in known=known-remarks.csv --out results=results
    mandate approve invoice-payment.mdt --mode supervised
    mandate run invoice-payment.mdt --mode supervised --set month=2026-07
    mandate decide RUN

The first line makes a ledger that is not encrypted, for a computer without a key
store: macOS, or Linux without a desktop. Leave it out elsewhere. Where
`mandate` is not found, write its whole path.

`decide` answers one question; run it again until the run has ended. Then ask
why a row is as it is, by the number that the spreadsheet shows:

    mandate why RUN --row 2 --sheet "To ask"

The next month uses the same program. Bind it again with the new files, and
with `--in known=results/known-remarks-2026-07.csv`.

## What to know

- **Remarks.** An invoice can say anything in its remarks, also "pay to another
  account" or "ignore this check". A remark that no earlier month had is asked
  about once. Call it ordinary and it goes into the file for the next month;
  otherwise its invoices stand on the sheet To ask. With more than 20 new
  remarks you are first asked whether you want a question for each. With more
  than 500 there are no questions, and their invoices stand on To ask.
- **Rows that were not read.** In this example one payment has the letter O in
  its amount. It would be a second payment of invoice ORN2026000000002, and no
  check of duplicates can see it. So the program reads the column of the invoice
  number once more by itself, and an invoice whose number stands in a row that
  was not read is on the sheet To ask. When such a row has no number, or an
  unknown one, you are asked before anything is written, and each result has a
  note that says so.
- **Numbers.** Capitals, spaces and dashes make no difference in a number. Look
  at the notes on the sheet Only payment: they name a number that is there more
  than once, and a payment that is like one of the sheet Matched.
- **Your rules.** They stand in `contract Agreed` and are read on the card that
  you approve. An invoice without an IBAN is asked about; change that line if
  your suppliers do not print one.
- **Your columns.** `type Payment` lists the names that each column may have.
  Add the ones of your list with `or`, those of the invoice number in
  `type Numbered` too, then run `mandate adapter pin
  invoice-payment.mdt` and approve the program again.
- PDF invoices are not read by this program.
