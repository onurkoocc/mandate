# Two lists against each other

`two-tables.mdt` compares two workbooks by the number in each row and writes
`two-tables-MONTH.xlsx` into `results/`. **Read first** and **Not read** say
which rows could not be read and what that can change. Then come **Differs**,
**Only in the first list**, **Only in the second list**, **Same** and
**Totals**. No model is asked. All names and numbers here are made up.

In this folder, in an interactive terminal:

    mandate ledger new --plain
    mandate key new me
    mandate bind two-tables.mdt --role owner=me --in first_list=first.xlsx --in second_list=second.xlsx --out results=results
    mandate approve two-tables.mdt --mode supervised
    mandate run two-tables.mdt --mode supervised --set month=2026-07
    mandate decide RUN
    mandate why RUN --row 2 --sheet Differs

The first line makes a ledger that is not encrypted, for a computer without a key
store: macOS, or Linux without a desktop. Leave it out elsewhere. Where
`mandate` is not found, write its whole path.

- **Rows that were not read.** Row 5 of `second.xlsx` has the letter O in its
  amount. It holds the number F-102 a second time, so F-102 is not called the
  same although the rows that were read agree. When the number of such a row is
  empty or in none of the rows that were read, you are asked before anything is
  written, and each result has a note that says so.
- **Numbers.** Capitals and spaces make no difference in a number. A number that
  another row writes with other dashes is not called the same.
- **Your rules** stand in `contract Equal`, **your columns** in `type Line`:
  add the names of your columns with `or`, those of the number in
  `type Numbered` too. After a change run `mandate adapter
  pin two-tables.mdt` and approve the program again.
