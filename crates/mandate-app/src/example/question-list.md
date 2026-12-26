# A list where a person decides the unusual rows

`question-list.mdt` reads an overtime sheet and a staff list. Entries that keep
the rules pass; each of the others is one question. It writes
`overtime-MONTH.xlsx` into `results/`: **Read first**, **Pay**, **No pay yet**,
**Left out** and **Not read**. No model is asked. All names and numbers here
are made up.

In this folder, in an interactive terminal:

    mandate ledger new --plain
    mandate key new me
    mandate bind question-list.mdt --role payroll=me --in sheets=overtime.xlsx --in staff=staff.xlsx --out results=results
    mandate approve question-list.mdt --mode supervised
    mandate run question-list.mdt --mode supervised --set month=2026-07
    mandate decide RUN
    mandate why RUN --row 2 --sheet Pay

The first line makes a ledger that is not encrypted, for a computer without a key
store: macOS, or Linux without a desktop. Leave it out elsewhere. Where
`mandate` is not found, write its whole path.

- **Rows that were not read.** One entry of S-03 has the letter O in its date.
  A total without it would look right and be too small. So S-03 gets no pay and
  stands on the sheet No pay yet until the entry is mended. When the staff
  number of such a row is empty or not on the staff list, you are asked before
  anything is written, and each row of the sheet Pay has a note that says so.
- **Numbers.** Capitals and spaces make no difference in a staff number. If an
  entry says S3 and only S-3 is on the staff list, S-3 gets no pay yet.
- **Many questions.** A run asks about 500 entries at most and ends without a
  file when there are more. Change the rules then, or `max` and `asks`, where
  `asks` is one more than `max`.
- **Your rules** stand in `contract Usual`, and the most hours of a day in
  `MOST`. Overtime is paid at one and a half times the hourly pay; the line with
  `portion` says so. After a change run `mandate adapter pin question-list.mdt`
  and approve the program again.
