# A list where a person decides the unusual rows

`question-list.mdt` reads an overtime sheet and a staff list. Entries that keep
the rules pass; each of the others is one question. It writes
`overtime-MONTH.xlsx` into `results/`: **Read first**, **Pay**, **No pay yet**,
**Left out** and **Not read**. No model is asked. All names and numbers here
are made up.

In this folder, in an interactive terminal:

    mandate key new me
    mandate bind question-list.mdt --role payroll=me --in sheets=overtime.xlsx --in staff=staff.xlsx --out results=results
    mandate approve question-list.mdt --mode supervised
    mandate run question-list.mdt --mode supervised --set month=2026-07
    mandate decide RUN
    mandate why RUN --row 2 --sheet Pay

- **Rows that were not read.** One entry of S-03 has the letter O in its date.
  A total without it would look right and be too small. So S-03 gets no pay and
  stands on the sheet No pay yet until the entry is mended. When a row that was
  not read names nobody, you are asked before anything is written.
- **Your rules** stand in `contract Usual`, and the most hours of a day in
  `MOST`. Overtime is paid at one and a half times the hourly pay; the line with
  `portion` says so. After a change run `mandate adapter pin question-list.mdt`
  and approve the program again.
