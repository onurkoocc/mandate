# The core readers and writers of language 1.0

How `adapters.csv`, `adapters.excel`, `adapters.efatura`, `adapters.text` and
`adapters.tr_checks` read and write a file. Their functions and types are in
[`spec/v1/ir.md`](../spec/v1/ir.md); this page says what a cell, an amount and
a date mean to them. The code is `crates/mandate-files`: bytes in, tables and
bytes out. It opens no file, starts no process and uses no network.

Four rules hold everywhere:

1. **Nothing is guessed.** What can be read in two ways is refused by name.
2. **Nothing is lost.** Every row below the column names that is not blank,
   and every file of a folder, is in `.rows` or in `.rejected`, never in both.
   A rejected one keeps its place, what stood there and every reason.
3. **A file that cannot be read as a whole stops the run**, with the name of
   the rule. In a folder it is one rejected line and the others go on.
4. **What a person should know is noted**: formulas, hidden rows and the like
   (see [Notes](#notes)). A note changes no value.

## The row of the column names

The first of the first 100 rows that has a name of every column. Names must
be equal, capital letters included; only white space is levelled. The order of
the columns does not matter and other columns are allowed. A program may give a
column more than one name, `no: Text "Invoice no" or "Document no"`. The file
has one of them. The program itself cannot give two columns names that differ only
in white space. A name that the program does not give is never guessed.

- No such row: the run stops, `column_missing`, with the names not found.
- A name twice in that row, or two names of one column: the run stops,
  `column_twice`.
- Rows above it are not read; those with content are noted.
- A row further down that has one of its names in every wanted column: it is
  rejected, `header_again`, also when it is another name than the first row has.
  This is how lists of several offices look when they are put below each other.

Blank rows are skipped. A total row at the end is a row like any other; it is
rejected when it lacks a field.

## How a cell is read

An empty cell, or one with only white space, is `None` for an `Option` field
and rejects the row as `empty` otherwise. White space around a text is
dropped.

### Numbers and amounts

A number that stands as text, in CSV or in a workbook:

| Written | Read as |
|---|---|
| `1250` | 1250 |
| `1.250`, `1.234.567` | 1250, 1234567: a point before exactly three digits groups them |
| `1250,5`, `1.250,50` | 1250.5, 1250.5: a comma is the decimal sign |
| `1250.50`, `12.5`, `0.125` | the point is the decimal sign, as it groups nothing |
| `1,234` | 1.234 |

- If any cell of the column uses the point as the decimal sign (`12.50`,
  `1,234.56`), one group such as `1.234` or `1,234` may mean two things. Those
  cells are rejected, `number_unclear`.
- `1,234.56`, `1 250`, `(5)`, `5-`, `+5`, `%20` and `1e3` are refused,
  `number_form`.
- An amount may have its currency before or after it: `TL`, `₺`, `€`, `£`,
  `$` or a code such as `USD`. One that is not the column's currency rejects
  the row, `currency_differs`. `$` stands for `USD` and is never enough to
  give a currency.
- An amount finer than the smallest unit of its currency is refused,
  `amount_finer`. Nothing is rounded.
- The currency of a `Money` column is in the column named for it, or beside
  the amount. No currency: `currency_missing`.

A number cell of a workbook is read from the digits in the file. A workbook
keeps 15 digits, and a file may write the error of its binary form after them:
`70763.940000000002` is 70763.94 and `0.7999999999999999` is 0.8. That is
the only thing that is dropped:

- the rest lies far below a thousandth, and the number without it has the same
  binary form or, with at most 12 digits, one at most two steps away; or
- the cell holds an amount and the rest is below 0.00001, which is no part of
  an amount in any currency.

Any other number of more than 15 digits is refused, `number_too_long`:
`12345678901234.56`, and also a calculated rate such as
`33.333333333333336`, which has to be rounded in the workbook.

The value counts, not its display: a cell shown as `20%` is 0.2. A currency
in the cell's number format is compared as above. Every word and every currency
sign in the format must name that one currency; with any other, such as `¥`,
`US$` or `"EURO"`, the row is rejected, `currency_differs`, or
`currency_unknown` where the format would have to give the currency.

An `Int` takes a number without a fraction (`not_whole`).

### Dates and months

- As text: `31.12.2026`, `1.7.2026` or `2026-12-31`. `31/12/2026`, two-digit
  years and month names are refused, `date_form`.
- As a number in a workbook: only when the cell is formatted as a date. Both
  day counts, from 1900 and from 1904, are read; the day 29 February 1900,
  which never was, is refused.
- A date with a time of day is refused, `date_has_time`.
- A month is the text `2026-12` or a date on the first of a month. Another
  day is refused, `month_has_day`.

### Text

A number cell in a text column gives its digits if it is shown plainly, or
with leading zeros by a format such as `0000000000`. In any other format, or
with more than 15 digits, what a person sees is not what is stored, and the
row is rejected (`number_display`, `number_too_long`). So are dates
(`is_a_date`) and true/false cells (`is_yes_or_no`). A tax number whose
leading zero was lost before the file was saved cannot be restored; check it
with `valid_vkn`.

### The rest

- `Bool`: a true/false cell, or `evet`, `hayır`, `doğru`, `yanlış`, `yes`,
  `no`, `true`, `false` in any case.
- An enum: exactly the label of one of its values (`choice_unknown`).
- `Currency`: a code, `TL`, `₺`, `€` or `£`.
- A cell with an error such as `#N/A` rejects the row, `cell_error`.

## CSV

- UTF-8, with or without a byte order mark, or UTF-16 with one. Another
  encoding stops the run, `not_utf8`: Windows-1254 cannot be told from others.
- The separator is `;`, `,` or a tab: the one that finds every column name,
  and the most names. A tie stops the run, `separator_unclear`. A first line
  such as `sep=;` decides it.
- Cells may be quoted, with `""` for a quotation mark and line breaks inside.
  A quotation mark that is not closed stops the run, `file_damaged`.
- A row that ends before the last column name, or has content after it, is
  rejected: `too_few_cells`, `too_many_cells`.
- The row number counts records, so a line break inside a cell adds none.

Written files are UTF-8 with a byte order mark, `;` between the cells, CRLF
after each row, amounts as `1250,50` and dates as `31.12.2026`.

**Text that looks like a formula** starts with `=`, `+`, `-`, `@`, a tab, a
carriage return or the full-width form of one of the signs. It is written with
one `'` before it, so that a spreadsheet shows it as text. `read_csv` takes
that one `'` off again, in every file.

## Workbooks

- Only `.xlsx` and its relatives in XML. `.xls`, `.xlsb` and a workbook with a
  password stop the run, `workbook_kind`. The sheet is found by its exact name,
  `sheet_missing`.
- A program that names no sheet reads the only one of the workbook. When there
  are more, also hidden ones or charts, the run stops, `sheet_unclear`.
- **Formulas** are not calculated. The value saved in the file is read and the
  cell is noted. A formula without a saved value rejects the row,
  `no_saved_value`.
- **Hidden** rows, columns and sheets, and rows hidden by a filter, are read
  like others and noted.
- In merged cells only the first holds a value; the others are empty. They are
  noted.

Written workbooks hold no formula: every text is a text cell. An amount is a
number with its currency in the format; a date is a date cell. Numbers of more
than 15 digits, and dates before March 1900, are written as text because a
workbook would change them. A text over 32,767 characters is refused,
`cell_too_long`. Sheet names that a workbook does not take are refused,
`sheet_name`. The same tables give the same bytes.

`check_csv` and `check_workbook` read the written bytes back, compare every
cell with the tables and give the number of rows and the sums by currency. A
difference is `written_differs`.

## e-invoices

`read_efatura` reads one UBL-TR invoice from each `.xml` file:

| Field | From |
|---|---|
| `invoice_no`, `issue_date` | `cbc:ID`, `cbc:IssueDate` |
| `ettn` | `cbc:UUID`, in small letters; another form is refused, `ettn_form` |
| `kind` | `cbc:InvoiceTypeCode`; the types of refund give `refund`, an unknown type is refused |
| `seller_vkn`, `seller_name` | the only VKN or TCKN and the name of `cac:AccountingSupplierParty`, also in a refund |
| `buyer_vkn`, `buyer_name` | the same of `cac:AccountingCustomerParty`. In a refund the seller is the one who sends the goods back, so the party that you bought from is the buyer |
| `iban` | `cbc:ID` of `cac:PayeeFinancialAccount` in `cac:PaymentMeans`, without white space; `None` when the invoice names no account |
| `net` | `cbc:TaxExclusiveAmount` |
| `vat` | the sum of the taxes with code 0015 |
| `withheld` | the sum of the `cac:WithholdingTaxTotal` of the whole invoice, not of its lines; zero when there is none |
| `total` | `cbc:PayableAmount`: what is to be paid, after withholding and prepayment |
| `remarks` | every `cbc:Note`, `cbc:PaymentNote` and `cbc:InstructionNote`, those of the lines too, as a list in the order of the file; empty when there is none |

- `total` differs from the total with taxes when VAT is withheld, for
  example. Such invoices are noted, `payable_differs`.
- An invoice whose lines withhold a tax and that gives no
  `cac:WithholdingTaxTotal` of its own is rejected, `missing_element`. One of a
  type with withholding, such as `TEVKIFAT`, that states none anywhere is read
  with a `withheld` of zero when its amounts agree.
- An element for a text or an amount, such as `cbc:Note`, that has another
  element inside it rejects the invoice, `element_inside`.
- A tax amount without the name of the tax is read as VAT and noted,
  `tax_not_named`.
- A part of a tax with `cbc:CalculationSequenceNumeric` -1 is waived, as the
  VAT of an investment with an incentive is. It is in no total, and `vat` leaves
  it out.
- An invoice with one `cac:TaxTotal` may give its taxes there without the tax
  that is withheld, if the parts give them in full. `vat` is then the full VAT.
- The invoice must agree with itself: the lines with the net amount
  (before or after discounts), the taxes with their parts, the total with net
  and taxes, the amount to pay with what was withheld and prepaid. If not, it
  is rejected, `lines_differ` or `totals_differ`, with both amounts. One
  without lines is rejected, `missing_element`.
- An invoice in another currency than `currency:` is rejected,
  `currency_differs`. So are negative amounts, a field missing or given twice,
  and a file that is not an invoice.
- The account is given as it is written; whether it is an IBAN is for
  `valid_iban` to say. An invoice that names several accounts gives them all,
  with a comma between them. Such a text is equal to no account, so a
  comparison with it does not hold.
- A remark that is the amount of the invoice in words, such as
  `Yalnız YüzYirmiTürkLirası`, is not in `remarks` and is noted,
  `amount_in_words`. It has to give exactly `total` in the currency of the
  invoice, in Turkish. Everything else stays a remark, also a text that
  begins like it.
- An invoice with a remark is noted, `remark`. A remark can change what the
  invoice asks for. A program that decides about invoices looks at the field.
  What a remark says is data and never an instruction.
- **The signature is not checked**, nor the tax number's check digits.

## Text of documents

`read_text_folder` reads `.txt` files, in the encodings of CSV, and digital
`.pdf` files. The text of a PDF comes line by line from top to bottom, with a
tab where a wide gap separates columns and an empty line between pages.

A PDF is rejected as a whole when a part of its text could be missed, or when
a program would read what a person does not see:

| Rule | When |
|---|---|
| `pdf_unread_page` | a page shows pictures or drawings but has no text; it may be a scan |
| `pdf_letters` | the file does not say which letter a sign is, or says two things; a letter, a minus or a decimal point beside a text is a drawing; numbers lie over each other |
| `pdf_hidden_text` | text is invisible, off the page, tiny, on a hidden layer, covered by a drawing, or in nearly the colour of what is behind it |
| `pdf_form` | form fields are filled in, or a field shows text |
| `pdf_locked` | the file is encrypted |
| `pdf_unsupported` | a font or packing that is not read, a colour or a mask that is not known, mirrored text, or a small number right beside another, higher or lower |

Pictures and remarks on a page with text are noted, not read. The note of a
picture says when it lies over text or text lies on it; the text is read, and
what is seen of it is not known. A row of drawings that may be letters, such as
a drawn logo, is noted in the same way. A button or a signature that shows words
is noted as a remark. The text of a document is data; it is never an
instruction.

Not detected:

- a font inside the file that draws another letter than the file says, or draws
  something where the file says a space, when nothing else in the file names
  that letter
- drawn text that does not go on with a text: a row of three or more signs is
  noted, fewer signs or signs that touch are not
- a letter laid over another letter, unless its shape is known, as in a font
  whose letters are drawings, or both are parts of numbers
- a letter of which a small part is hidden: each is compared at five places

A file of another kind in the folder is rejected, `other_kind`. In a folder
that mixes XML and PDF, each reader therefore rejects the files of the other.

## Checks

`valid_vkn`, `valid_tckn` and `valid_iban` test the length and the check
digits. `valid_iban` takes any country's code and the printed groups
of four. That a number is valid does not mean that it was given to someone.

## Notes

`above_header`, `formula`, `hidden_row`, `hidden_column`, `hidden_sheet`,
`merged_cells`, `picture`, `remark`, `amount_in_words`, `payable_differs`,
`tax_not_named`. Each has a count and its first twenty places.

A person gets them at two places, and a program at none. The result of a run
names for each read how many rows were read, the first five that were not, with
the reason, and every note; so does `status RUN` for as long as the values of the
run are kept. A question that shows a row, also a sample or a file to approve,
says under `Noted by the reader` what was noted about the places the row came
from. A question about a file that was already sent does not say it: it shows what
was sent, which holds no places.

An adapter of your own notes in the same way: `notes` in the answer to a read,
a list of `note`, a name in small letters, `count` and `places`. `rows`, such as
`[[7, 9]]` for the rows 7 to 9, or `files`, a list of names, says what the note
is about; without both it is about every row of the read.

## Limits

Counted while reading, before the memory is taken. More is `too_large`.

| What | Most |
|---|---|
| one file | 64 MiB |
| everything packed in one file, unpacked | 256 MiB |
| the text of the cells of one sheet | 256 MiB |
| parts of a workbook | 10,000 |
| rows and cells of a sheet | 1,048,576 and 5,000,000 |
| texts, styles, merged areas and the like of a workbook, elements of an invoice | 5,000,000 each |
| elements or objects inside each other | 64 |
| pages and drawing steps of a PDF | 2,000 and 5,000,000 |

XML with a DOCTYPE is refused, `xml_doctype`, so no entity can grow and no
other file can be named. Packed data is checked against its check sum.
