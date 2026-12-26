# Invoices against a payment list

`match-invoices.mdt` reads the e-invoices in `invoices/` and the payment list
`payments.xlsx`, and writes a new workbook into `results/`: what is paid, what
was paid with another amount, what is not paid and what has no invoice. No
model is asked. All names and numbers are made up.

Run these in this folder, in an interactive terminal:

    mandate ledger new --plain
    mandate key new me
    mandate bind match-invoices.mdt --role accounting=me --in invoices=invoices --in payments=payments.xlsx --out results=results
    mandate approve match-invoices.mdt --mode supervised
    mandate run match-invoices.mdt --mode supervised --set month=2026-07
    mandate decide RUN

The first line makes a ledger that is not encrypted, for a computer without a key
store: macOS, or Linux without a desktop. Leave it out elsewhere. Where
`mandate` is not found, write its whole path.

The run stops before it writes and shows you the whole file. `decide` takes
the name of the run that the line before printed. After one such run that
succeeded, `approve ... --mode live` and `run ... --mode live` go on without
asking for each file.

To try the program without a key and without writing anything, with the ledger
of the first line above:

    mandate run match-invoices.mdt --set month=2026-07 --in invoices=invoices --in payments=payments.xlsx
