# IR 1.0

The IR is the program. It is one JSON document, and the `.mdt` text is a
way to write it. Both directions keep the program's digest.

Status: draft. The format is permanent once the project owner approves it.

It is read, written and hashed by [`canonical.md`](canonical.md), whose
page also says how rules are marked. Its shape is
[`ir.schema.json`](ir.schema.json), its vectors are in `vectors/v1/ir/`.
The schema gives the shape; the rules below give the rest, and both bind
every reader, the runtime included. A program written by hand as IR gets no
softer check than one written as text.

## Document

```json
{"format":"mandate/program/1.0","module":"office.freight","version":"1.0",
 "features":["ask","infer"],"uses":[{"from":"std.table","names":["filter"]}],
 "defs":{"clerk":{"kind":"role","label":"Clerk"}}}
```

- **IR-1** (vector). The document MUST have the shape of the schema. A member
  the schema does not define is `unknown_field`, a missing one
  `missing_field`, an unknown node `unknown_kind`, `unknown_op`,
  `unknown_step`, `unknown_method` or `unknown_capability`, and any other
  difference `wrong_shape` (CAN-8).
- **IR-2** (vector). The program digest P is the digest of the whole document
  (CAN-40). The digest of one definition is that of
  `{"format":"mandate/definition/1.0","definition":…,"name":…}`.
- **IR-3** (vector). What has no order is an object or a sorted list without
  repeats: `defs`, named arguments, `features`, `uses` (by `from`), `names`,
  and `caps` (by the canonical text of each). Refused as `not_sorted` or
  `duplicate_item`. Everything else keeps its written order, which has a
  meaning: fields are columns, criteria and choices are shown in order.
- **IR-4** (vector). A document over 1 MiB is refused as `size`, and one with
  more than 256 definitions as `too_many_definitions`.
- **IR-5** (vector). A text in a program MUST NOT hold a control character
  other than tab and line feed, nor a character that a reader does not see or
  that changes the direction or the lines of writing: U+00AD, U+034F, U+061C,
  U+115F, U+1160, U+17B4, U+17B5, U+180B to U+180F, U+200B to U+200F, U+2028 to
  U+202E, U+2060 to U+206F, U+3164, U+FE00 to U+FE0F, U+FEFF, U+FFA0, U+FFF0 to
  U+FFFB, U+1BCA0 to U+1BCA3, U+1D173 to U+1D17A, U+E0000 to U+E0FFF. Refused as
  `text_control`. Letters that only look alike are not refused. How a card shows
  such characters in the data of a run is DEC-63 of
  [`decision.md`](decision.md).
- **IR-6** (vector). A program MUST have exactly one workflow. Refused as
  `workflow_count`.
- **IR-7** (vector). A program MUST NOT be deeper than 60 (CAN-7). Refused as
  `depth`.

## Features

- **IR-10** (vector). `features` MUST name exactly what the program uses, no
  less (`feature_missing`) and no more (`feature_unused`). The compiler
  computes it; the text has no spelling for it.
- **IR-11** (vector). A reader MUST look at `format` and `features` before
  anything else and refuse a name it does not know as `unsupported_feature`
  with that name. So an old reader says what it lacks instead of naming a
  strange field.

| Feature | Used when |
|---|---|
| `approve` | a contract has a `human` criterion |
| `ask` | `ask` or `ask_each` is called |
| `infer` | `infer_each` is called |

These names are kept for later phases. No 1.0 reader accepts them, and no
other meaning may take them.

| Feature | What it will bring | Where it will stand |
|---|---|---|
| `http_connector` | a service described in the program | definition kind `connector` |
| `schedule` | a run started by time | definition kind `schedule` |
| `sql_query` | a fixed query a person approves | definition kind `query` |
| `learned_rule` | an answer turned into a rule | definition kind `rule` |
| `wasm_step` | an isolated code step | definition kind `wasm` |
| `agent` | a model that uses tools | definition kind `agent` |
| `effect` | a write to an outside system, with verified parameters | definition kind `effect` |
| `blind_reread` | a second reading that does not see the first | criterion method `reread` |
| `role_escalation` | a deadline that passes a question on | role member `escalate` |
| `parallel` | a bound on work done at once | budget member `parallel` |
| `module_export` | definitions another module may use | definition member `export` |
| `adapter_operation` | an operation outside the table of functions | call |

- **IR-12** (vector). A node from the last column MUST be refused as
  `unsupported_feature` with the feature's name, also when `features` does not
  list it. A call is the exception: an unknown function is `unknown_function`.

## Names

- **IR-20** (vector). Names are ASCII, 1 to 64 letters, digits and `_`. Types,
  contracts and the workflow start with a capital; every other name starts
  with a small letter, except that a constant may be written all in capitals.
  Refused as `wrong_shape`.
- **IR-21** (vector). A definition, a parameter or a `let` MUST NOT take a
  keyword, a rounding mode, the name of another definition, or a name already
  visible where it stands. A definition also MUST NOT take a built-in type, a
  currency code, or, for a `fn`, a built-in function. Refused as `name_taken`.
  Nothing hides anything.
- **IR-22** (vector). Every name MUST resolve: a value to a parameter, an
  earlier `let` or a constant (`unresolved_name`), a type to a built-in type
  or a record or enum of the program (`unknown_type`), an enum value to its
  enum (`unknown_enum_value`), a call to a function (`unknown_function`), a
  field of a typed record to the record (`unknown_record_field`), a field of a
  name that stands for sets (IR-62) to one of them (`unknown_set`).
- **IR-23** (vector). Definitions MUST NOT refer to themselves, directly or
  through others: no recursive type, constant or function. Refused as `cycle`.
  With no loop in the language, every run ends.
- **IR-24** (vector). `uses` MUST list exactly the library functions that are
  called, under the library that owns them. Refused as `not_imported`,
  `unused_import` or `unknown_import`. Built-in types and the functions of the
  first table below need no `use` and take none.

The keywords are `against`, `and`, `else`, `false`, `if`, `ignore`, `in`,
`let`, `not`, `or`, `stop`, `switch`, `true` and `verify`. Other words of the
text form, such as `owner` or `by`, are names wherever a name is expected.

## Types

A type is `{"name"}` with `args` for its parameters or `currency` for its
currency: `Money<TRY>` is `{"currency":"TRY","name":"Money"}`.

| Types | |
|---|---|
| `Bool` `Int` `Dec` `Text` `Date` `Month` `Currency` | plain values |
| `Money` or `Money<C>` | any currency, or one |
| `Option<T>` `List<T>` `Table<T>` | a table is a list whose rows carry their origin; one may stand for the other |
| `SourceRef` | where a row came from, `r.source` |
| `Receipt` | a written file |
| `Pair<L, R>` | `left: L`, `right: R` |
| `Ambiguous<L, R>` | `key`, the value that `left_key` gives, `left: Table<L>`, `right: Table<R>`, `unmet: List<Text>` |
| `Reading<R, T>` | `row: R`, `value: T`, the value not yet accepted |
| `Open<T>` | `row: T`, `unmet: List<Text>` |
| `Answered<T, A>` | `row: T`, `answer: A` |
| `Rejected` | `source: SourceRef`, `reason: Text`, `raw: Text` |
| `Document` | `name: Text`, `text: Text` |
| `EInvoice<C>` | `invoice_no: Text`, `kind: InvoiceKind`, `issue_date: Date`, `seller_vkn: Text`, `seller_name: Text`, `iban: Option<Text>`, `buyer_vkn: Text`, `buyer_name: Text`, `ettn: Text`, `net: Money<C>`, `vat: Money<C>`, `withheld: Money<C>`, `total: Money<C>`, `remarks: List<Text>`; see IR-118 |
| `InvoiceKind` | enum `sale`, `refund` |

- **IR-30** (vector). A type MUST have the arguments the table gives it.
  Refused as `type_arguments`.
- **IR-31** (case). `Int` widens to `Dec` where a `Dec` is expected. No other
  type changes by itself.
- **IR-32** (vector). A field of a `record` that is named `source` MUST have the
  type `SourceRef`. Refused as `reserved_field`. The same holds for a record
  without a type. So `r.source` always is an origin: the field if the row's type
  has one, else the origin that the row itself carries.
- **IR-118** (case). The fields of an `EInvoice` say what the invoice says, and
  a reader never chooses between two answers:
  - `seller_vkn` and `seller_name` are the tax number and the name of the party
    that the invoice names as its supplier, also in a refund;
  - `buyer_vkn` and `buyer_name` are those of the party that it names as its
    customer, also in a refund;
  - `ettn` is the number that no two e-invoices share, in small letters;
  - `iban` is the account to pay to, as it is written but without white space,
    and `None` when the invoice names none. Several different accounts are all
    in it, in their order and with `, ` between them. Such a text is equal to
    no account, so a comparison with one does not hold;
  - `net` is the amount before tax, `vat` the VAT alone, `withheld` the tax that
    the buyer pays to the state in place of the seller, zero when there is none,
    and `total` what is to be paid, after withholding and prepayment;
  - `remarks` holds every remark of the invoice, of how it is paid and of its
    lines, in their order and without white space at both ends of each. The list
    is empty when there is none. One remark is left out of it: one that is the
    amount in words and nothing else, and the amount is exactly `total`. The
    reader notes it (IR-108). The words that a remark starts with never decide.

  Which element of an e-invoice each field is read from, the page of the adapter
  says.

## Definitions

| Kind | Members |
|---|---|
| `role` | `label` |
| `input` | `type` `File` or `Folder`, `label`, `class` |
| `output` | `type` `Folder`, `label` |
| `record` | `fields`: `name`, `type`, optional `label`, `other_labels`, `currency_label`, `other_currency_labels`, `where` |
| `enum` | `values`: `name`, optional `label` |
| `const` | `type`, `value` |
| `contract` | `params`, at least one, `accept`: `name`, `label`, `by` |
| `fn` | `params`, `returns`, `body` |
| `workflow` | `params`, `returns`, `owner`, `caps`, `budget`, `body` |

- **IR-40** (vector). A field, value or criterion MUST NOT appear twice in one
  definition (`duplicate_item`), nor two columns, choices or criteria with one label
  (`duplicate_label`). Labels are compared with their white space levelled: one
  or more characters with the Unicode property `White_Space` count as one space,
  and at both ends as none. Capital letters count. A label of any
  definition that is empty or white space alone is refused as `wrong_shape`. A
  label equal to the name is left out (`redundant_label`).
- **IR-41** (vector). `currency_label` stands only on a plain `Money`. Refused
  as `currency_label`.
- **IR-120** (vector). A column may have more than one name: `other_labels` are
  the other names of the column of the field, and `other_currency_labels` those
  of its currency column. Each is a list that is not empty, in the order of the
  text. Two names in a record MUST NOT be equal, whichever column they belong to
  (`duplicate_label`). They are compared as in IR-40, and none is empty or white space
  alone (`wrong_shape`). `other_currency_labels` stands only beside
  `currency_label`. Refused as `currency_label`. In the text form the other
  names follow the first one, each after `or`. The first name is always
  written before them, also when it is that of the field.
- **IR-121** (case). A reader takes the column that has one of these names. The
  names in the file are compared with them as in IR-40: white space is levelled
  and capital letters count. When the file has two of the names of one column, the
  read is refused as `column_twice`, and when it has none, as `column_missing`. A
  name that is not in the program is never taken for another. What the program
  writes, and what a person is shown, has the first name.
- **IR-42** (vector). A workflow MUST have an `owner`, refused as `missing_field`,
  and the owner MUST be a role of the program, refused as `unresolved_name`. The
  owner approves the program before it runs.
- **IR-43** (vector). `class` is always written in the IR: `public`,
  `internal`, `confidential` or `restricted`. The text may leave out
  `confidential`.
- **IR-44** (vector). Constants, `where`, `fn` bodies, static criteria and
  function values are pure: they MUST NOT ask a person, call a model, read or
  write a file, or verify against a human criterion. Refused as `not_pure`.
  This holds for a function value in the body of the workflow too: it runs once
  for each row, and IR-54 would count its question once.
- **IR-45** (case). A `where` sees every field of its record. It is applied to
  each value of the record however it was made; on an `Option` field it is
  applied to the value inside, and not to `None`. A row from a file that fails
  is rejected; anywhere else a failure stops the run.
- **IR-46** (case). A run's parameters, inputs and outputs are bound when it
  starts. A path never enters the program.

### Authority and budget

- **IR-50** (vector). `caps` MUST hold exactly what the body uses: `fs.read`
  for each input read, `fs.write_new` for each output written, one
  `model.infer` if a model is called. Refused as `capability_missing` or
  `capability_unused`, and a second `model.infer`, whatever its class, as
  `duplicate_item`.
- **IR-51** (vector). `max_class` MUST be `public`, `internal` or
  `confidential`. Refused as `wrong_shape`.
- **IR-52** (case). Data of a class above `max_class` MUST NOT reach a model,
  and `restricted` data never does. A value made from several has the highest
  class of them. The same holds for how many rows a table has, and for which rows
  a filter, a key, an order or a contract chose: they tell of the data that
  decided them.
- **IR-53** (vector). `budget` MUST have `time_minutes`, refused as
  `missing_field`; `tokens` and `spend` exactly when a model is called; `asks`
  exactly when a person is asked or approves by criterion. Refused as `budget_missing` or `budget_unused`. Each is
  more than zero, `spend` too. Refused as `wrong_shape`.
- **IR-54** (vector). `asks` MUST NOT be below the sum of every `max` of
  `ask_each`, one for each `ask`, and one for each human criterion of each
  `verify`. Refused as `asks_too_low`.
- **IR-56** (case). `time_minutes` counts the time in which a worker drives the
  run, as the events of [`journal.md`](journal.md) show it: from one event to the
  next, at most 10 minutes each time, and only from an event after which the run
  is `running`. The time before a `lease_acquired` with the reason `worker_gone`
  does not count, since nothing shows how long that worker still lived; but it
  counts from the fourth such event on after the last `run_running`, so that a
  worker that dies again and again reaches the limit. So neither a wait for a
  person nor a computer that was switched off uses up the limit, and one call or
  one sleep of the computer counts as 10 minutes at most. How long a question
  stays open is its own deadline.
- **IR-55** (case). A run that reaches a limit stops with the limit's name
  before the step that would pass it. A question about a budget counts against
  `asks` too.

## Bodies

A body is `{"steps":[…],"result":expression}`.

| Step | Text |
|---|---|
| `let` | `let name = value` |
| `verify` | `verify x against C(x)` |
| `write` | a call that writes a file |
| `ignore` | `ignore(value, "reason")` |
| `stop_if` | `if cond { stop "reason" }` |

- **IR-60** (vector). There is no other step, so no value is computed and
  dropped: text that does so is refused as `dropped_value`.
- **IR-61** (vector). A write stands only as a step or as the result of the
  workflow. Refused as `wrong_place`.
- **IR-62** (vector). `unique`, `match_exact`, `check`, `infer_each` and the
  reads return sets. Such a call MUST be given a name by `let`
  (`set_expected`), and each of its sets MUST be used or ignored after it
  (`set_unused`). A `let` whose value is made from a set, or from such a `let`,
  MUST be read or ignored after it too. So the program says what becomes of each
  set. It does not say that each row reaches a file or a person: a `filter` leaves
  rows out, and `ignore` passes over a whole set, which the card of the package
  names (IR-63).
- **IR-63** (vector). `ignore` takes any expression, a set of a named result or
  a table made from one, and a constant reason that is more than white space. An ignored
  value is shown on the card as an assumption.
- **IR-64** (vector). `stop` stands only as the result of a branch, an arm or a
  body. Refused as `wrong_place`.
- **IR-65** (case). A stop ends the run with its reason and with no file
  written. Files are written together when the body has ended.
- **IR-66** (vector). The name of a written file is one name and never a path. It
  has 1 to 128 characters and ends with `.csv` for `write_new_csv` and `.xlsx` for
  `write_new_workbook`, with something before that ending. It MUST NOT hold `/`,
  `\`, `:`, `*`, `?`, `"`, `<`, `>`, `|`, a control character or one of IR-5, nor
  start with a space or a point. What stands before its first point, without the
  spaces at the end and in any case, MUST NOT be `con`, `prn`, `aux`, `nul`, or
  `com` or `lpt` with one digit. A program whose written parts of the name break
  this is refused as `file_name`. The run looks at the whole name, after the
  check for an empty key, and stops under the same name before any file is
  written.
- **IR-67** (vector). The name of a sheet has 1 to 31 UTF-16 units, holds none of
  `[`, `]`, `:`, `*`, `?`, `/`, `\`, a control character or one of IR-5, does not
  start or end with `'`, and is not `History` in any case. Two sheets of one
  workbook MUST NOT have one name, small and capital letters taken as equal.
  Refused as `sheet_name`, by the compiler for what the program writes out and
  by the run for the rest.

## Expressions

| `op` | Members | Text |
|---|---|---|
| `bool` `int` `dec` `text` | `value` | `true`, `12`, `0.2`, `"a"` |
| `money` | `amount`, `currency` | `750.00 TRY` |
| `date` `month` | `value` | `date("2026-12-31")`, `month("2026-12")` |
| `currency` | `code` | `TRY` |
| `template` | `parts`, texts and expressions | `"no {r.no}"` |
| `none` `some` | `value` for `some` | `None`, `Some(x)` |
| `enum` | `type`, `value` | `Choice.pay` |
| `name` | `name` | `x`, `VAT` |
| `list` | `items` | `[a, b]` |
| `record` | `type` if it has one, `fields`: `name` and `value`, or `spread` | `T { a: 1, ...r }`, `{ a: 1 }` |
| `field` | `of`, `name` | `r.a` |
| `unary` | `fn` `-` or `not`, `value` | `-x`, `not x` |
| `binary` | `fn`, `left`, `right` | `a + b` |
| `if` | `cond`, `then`, `else`, both bodies | `if c { a } else { b }` |
| `switch` | `on`, `arms`: `case`, `bind` for `Some`, `value` | `switch x { Some(v) => v, None => 0 }` |
| `stop` | `reason` | `stop "why"` |
| `verify` | `value`, `against`, `args` | `verify x against C(x)` |
| `call` | `fn`, `args`, `named` | `f(a, b: c)` |

Only as an argument: `lambda` (`params`, `body`), `type`, `contract`,
`rounding`, `side`, and a `name` that means a role, an input or an output.

- **IR-70** (vector). A literal MUST NOT be negative; `-5` is `unary` on `5`.
  Refused as `negative_literal`. Its text, date and currency follow CAN-22 to
  CAN-26.
- **IR-71** (vector). A template MUST hold at least one expression, no empty
  text and no two texts side by side. Refused as `template_form`.
- **IR-72** (vector). A `switch` MUST name each case once, and `Some` with
  `None` or enum values only. Refused as `switch_cases`.
- **IR-73** (case). A `switch` on an enum MUST name every value of it. There is
  no arm for the rest.
- **IR-74** (case). A condition MUST be a `Bool`, and nothing else counts as
  true. This is checked again in the run.
- **IR-75** (case). In a record, `spread` copies the fields that the record's
  type has and no written field gives. A field that nothing gives, or that two
  spreads give, is refused. A record without a type takes every field.
- **IR-76** (case). Evaluation goes in order: steps, left before right, list
  items and record fields as written, positional arguments and then named ones
  by name. `and`, `or`, `if` and `switch` evaluate only what they need.
- **IR-77** (vector). A template writes a value in one way, whatever the language
  or the settings of the computer:

  | Type | Written | Example |
  |---|---|---|
  | `Text` | as it is | `A-1` |
  | `Int`, `Dec` | the canonical number (CAN-10, CAN-22) | `-1250`, `0.5` |
  | `Money` | its canonical amount, a space, the code | `1250.5 TRY` |
  | `Date`, `Month` | as in CAN-26 | `2026-12-31`, `2026-12` |
  | `Currency` | the code | `TRY` |
  | `Bool` | `true` or `false` | `true` |
  | enum value | its label, or its name when it has none | `To be paid` |

  Nothing is grouped, padded or rounded. No other type has a text. An `Option`
  is opened first (IR-83), a list of texts goes through `join`, and a record gives
  its fields one by one. Anything else is refused as `type_error`, and model output
  that nobody has accepted as `not_accepted`.

### Operators

- **IR-80** (case). An operator MUST have a row here for the types it meets,
  in the compiler and in the run.

| Operator | Types |
|---|---|
| `+` `-` `*`, unary `-` | `Int`, `Dec`; exact |
| `+` `-`, unary `-` | `Money` of one currency; exact |
| `*` | `Money` and `Int`, either side; exact |
| `+` | two tables or lists of one type: the rows of the left, then of the right |
| `==` `!=` | two values of one type, not `Option`; `Money` of two currencies is unequal |
| `<` `<=` `>` `>=` | `Int`, `Dec`, `Date`, `Month`, `Money` of one currency |
| `in` | a value and a list of its type |
| `and` `or` `not` | `Bool` |

- **IR-81** (case). There is no `/`, no `Money * Dec` and no `+` on `Text`.
- **IR-82** (case). A result that `Int`, `Dec` or `Money` cannot hold, a
  division by zero, `+`, `-` or an order between two currencies, and the `sum`
  of an empty table over a plain `Money`, whose zero has no currency, MUST stop
  the run under the names `overflow`, `division_by_zero`, `currency_mismatch`
  and `empty_sum`. Nothing wraps, saturates or rounds.
- **IR-83** (case). An `Option` MUST be opened by `or_else`, `must`, `is_some`,
  `is_none` or `switch` before it is used in arithmetic, a comparison, a key or
  a text.
- **IR-84** (case). Where no other rule gives a name, a value of a type that its
  place does not take is refused as `type_error`: an operator without a row for
  it, a condition that is no `Bool`, an `Option` that is not opened, a function
  given another type than it takes. Where a value that nobody has accepted may
  not stand (IR-100), it is refused as `not_accepted`. The compiler refuses the
  program under these names, and a run that meets such a value stops under the
  same ones. `in` is refused in the same way when its list is empty.

## Functions

- **IR-90** (vector). A call MUST give each parameter of the function once,
  positional ones first and the rest by name, and nothing more. Refused as
  `argument_count` or `unknown_argument`. For a `fn` of the program an argument
  may be given either way.
- **IR-91** (vector). An argument that is not a value MUST be of the kind the
  tables give. Refused as `wrong_argument`, or `wrong_place` if it stands
  where a value belongs.

In the tables `f` is a function value of one parameter, `mode` a rounding
mode of IR-109, `"…"` a constant text and `T` a type. Optional arguments have a `?`.

Built in:

| Function | Result |
|---|---|
| `portion(m, a, b, mode)` | `m × a ÷ b`, rounded to the smallest unit of the currency |
| `ratio(a, b, digits, mode)` | `a ÷ b` as `Dec`; two amounts of one currency or two numbers |
| `round(d, digits, mode)` | `Dec` with that many digits |
| `convert(m, rate, CUR, mode)` | `m × rate` in `CUR`, rounded to its smallest unit |
| `currency(m)` `abs(x)` | the currency; the absolute value of an `Int`, `Dec` or `Money` |
| `div(a, b)` `mod(a, b)` | `Int` division, rounded towards minus infinity (`div(-7, 2)` is -4), and what is left: `a == div(a, b) * b + mod(a, b)` |
| `add_days(d, n)` `days_between(a, b)` | a `Date`; `b − a` in days |
| `month_of(d)` `first_day(m)` `last_day(m)` `add_months(d, n)` | `add_months` gives the last day of the month when the day does not exist |
| `workdays(a, b, holidays)` | days from `a` to `b`, both counted, without Saturday, Sunday and the listed days |
| `trim` `upper` `lower` `lower_en` `normalize` `digits` | see IR-94 |
| `slice(t, a, b)` `len(x)` | from character `a` up to `b`, counted from 0; `len` also counts rows |
| `contains(t, p)` `starts_with(t, p)` `replace(t, a, b)` `join(list, sep)` | exact text; an empty `p` is found nowhere, an empty `a` replaces nothing |
| `mentions(t, v)` | see IR-95 |
| `or_else(o, v)` `must(o, reason)` `is_some(o)` `is_none(o)` | `must` stops the run on `None` |
| `ask(role:, question:, answer: T)` | one question to a person |

`std.table`:

| Function | Result |
|---|---|
| `filter(t, f)` `select(t, f)` | rows for which `f` is true; one row or value for each row |
| `sort(t, key, …)` | keys are `f` or `desc(f)`; equal rows keep their order |
| `group(t, by: f, as: (k, g) => row)` | one row for each key, in order of first appearance |
| `unique(t, by: f)` | `.kept` the first of each key, `.repeated` the later ones |
| `sum(t, f)` `min(t, f)` `max(t, f)` `first(t)` `any(t, f)` `all(t, f)` | on an empty table `sum` is zero (IR-82 for plain `Money`), `min`, `max` and `first` are `None`, `any` is false, `all` is true |
| `match_exact(l, r, left_key: f, right_key: f, accept?: C, many?: left)` | `.matched`, `.only_left`, `.only_right`, `.ambiguous`; see IR-97 |
| `check(t, C)` | `.accepted` rows, `.open` rows with the labels they do not meet |
| `ask_each(t, role:, question: f, answer: T, max: n)` | rows with answers |
| `infer_each(t, as: T, give: f, prompt: "…")` | `.done`, `.failed` with `row` and `reason` |

Adapters:

| Library | Functions |
|---|---|
| `adapters.excel` | `read_sheet(input, "…"?, as: T)`, `sheet(name, t)`, `write_new_workbook(output, name, [sheet(…), …])` |
| `adapters.csv` | `read_csv(input, as: T)`, `write_new_csv(output, name, t)` |
| `adapters.efatura` | `read_efatura(input, currency: CUR)` |
| `adapters.text` | `read_text_folder(input)` |
| `adapters.tr_checks` | `valid_vkn(t)`, `valid_tckn(t)`, `valid_iban(t)` |

Every read returns `.rows` and `.rejected`.

- **IR-122** (case). `read_sheet` without the name of a sheet reads the only
  sheet of the workbook. When the workbook has more than one, the read is refused
  as `sheet_unclear`. Every sheet counts, also a hidden one and one that holds a
  chart. The origin of a row has the name of the sheet that was read.

- **IR-108** (case). What a reader noticed and did not refuse, such as a hidden
  row or a remark, is a note of the read. No value of the program holds it, and
  it is stored with the result of the read. A question that shows a row says
  what was noted about the places the row came from, also about a row that
  stands inside another one. A place is named once: a row that has all the places
  of the rows inside it, such as a grouped one, speaks for them. A question of
  kind `reconcile` says nothing of it: it shows the write that was sent, whose
  rows hold no origin.

- **IR-92** (vector). `accept` takes a contract of two parameters, `check` a
  contract of one, and neither may have a human criterion. Refused as
  `contract_parameters` or `human_criterion`. `verify` gives as many arguments
  as its contract has parameters.
- **IR-99** (vector). The `value` of a `verify` MUST be one of its `args`: the
  same expression, compared as canonical text. Refused as `verify_value`. It is
  evaluated once. So a contract never releases a value that it was not given.
- **IR-107** (vector). A contract that `check` or `verify` names MUST look at what
  it releases: a static criterion reads the parameter that receives the value, or
  a criterion is human. For a parameter of type `Reading`, reading `.row` alone
  is not enough. Refused as `untested_value`. So `static true` releases nothing.
- **IR-93** (vector). An answer is an enum of the program, `Bool`, `Money<C>`,
  `Date`, `Int` or `Text`. Refused as `answer_type`. There is no default
  answer.
- **IR-109** (vector). There are three rounding modes. A result that lies between
  two neighbours with the digits asked for becomes
  - with `down` the neighbour nearer to zero;
  - with `half_even` the nearer neighbour, and from the middle the one whose last
    digit is even;
  - with `half_up` the nearer neighbour, and from the middle the one farther from
    zero.

  | Value, without digits | `down` | `half_even` | `half_up` |
  |---|---|---|---|
  | 2.5 | 2 | 2 | 3 |
  | -2.5 | -2 | -2 | -3 |
  | -1.5 | -1 | -2 | -2 |
  | -1.4 | -1 | -1 | -1 |

  So a refund rounds like the sale it takes back. `portion`, `ratio` and
  `convert` round once, from the exact result.
- **IR-85** (vector). The `digits` of `round` and `ratio` are 0 to 18. Any other
  number stops the run as `decimal_scale`.
- **IR-86** (vector). A result of `add_days` or `add_months` before 0001-01-01 or
  after 9999-12-31 stops the run as `date_range`.
- **IR-87** (vector). `slice(t, a, b)` stops the run as `slice_range` when `a` is
  negative or greater than `b`. What lies past the end of the text is not there:
  the result is shorter or empty, and no stop.
- **IR-88** (vector). `workdays(a, b, holidays)` is 0 when `b` is before `a`. A
  holiday that is listed twice counts once. One on a Saturday or a Sunday, or
  outside the days from `a` to `b`, changes nothing.
- **IR-94** (case). `upper` and `lower` follow the Turkish rules of Unicode
  16.0 (`i` with `İ`, `ı` with `I`), `lower_en` the rules without a language.
  `trim` removes white space at both ends, `normalize` also makes inner white
  space one space and applies `lower`, `digits` keeps only `0` to `9`. A
  character is one Unicode scalar value.
- **IR-95** (case). `mentions` is true when the value stands in the text as a
  whole word: a number or amount as `1250.00`, `1250,00` or `1.250,00`, a date
  as `31.12.2026` or `2026-12-31`, a text letter by letter. An empty value is
  found nowhere.
- **IR-105** (vector). For IR-95 a word is whole when both of its ends are free. An
  end is not free where one of these stands directly beside it:
  - a letter, a digit, a combining mark or `_`, by Unicode 16.0. So a mark belongs
    to the word that it follows, and `Bas` is not in `Baş` written with U+0327;
  - before it, a hyphen `-` or a minus sign U+2212. So `5` is not in `-5`, and
    `F-1` is not in `X-F-1`;
  - after it, a hyphen with a letter, a digit, a mark or `_` behind it. So `F-1` is
    not in `F-1-A`, and is in `F-1 - paid`;
  - a point or a comma between two digits, one of them the word's own. So `12` is
    not in `12,5`, and is in `12.` at the end of a sentence.

  Characters are compared as they are: a capital is not its small letter, and two
  spellings of one letter are two texts. A text of white space alone is found
  nowhere.
- **IR-106** (vector). For IR-95 a number is looked for in these forms. The
  whole part stands without groups, or with a point between groups of three. A
  fraction follows after a comma. After a point it follows only a whole part
  without groups, and not when it has three digits behind a whole part of one to
  three digits that is not 0: `1.234` in a text is 1234. The fraction is the
  shortest one, or the one filled up with zeros to the digits of the currency,
  for `Int` and `Dec` to two. So 1250 TRY is found as `1250` and as `1250,00`. A
  negative number is looked for with `-` directly before it. Groups with a comma
  are no form.
- **IR-96** (vector). Text and enum labels are sorted by the Turkish alphabet,
  never by the settings of the computer. Characters rank in this order: ASCII
  signs by code point, digits, the letters
  `a b c ç d e f g ğ h ı i j k l m n o ö p q r s ş t u ü v w x y z`, then the
  rest by code point. `â`, `î` and `û` rank as `a`, `i` and `u`. Two texts that
  rank alike are ordered at their first different character: small before
  capital, without the hat before with it. `Bool` sorts `false` first.
- **IR-97** (case). In `match_exact` a key that is single on both sides matches
  if `accept` holds, and is `ambiguous` with the unmet labels if not. A key on
  both sides that repeats on one is `ambiguous`; with `many: left` only a
  repeat on the right is. A row whose key is missing on the other side is in
  `only_left` or `only_right`, repeated or not. Every row is in exactly one
  set, except that with `many: left` a right row may match several left rows;
  then each left row is judged alone, and one that `accept` does not hold for is
  an `ambiguous` row of its own.
- **IR-89** (case). The order of rows is part of the result, because questions,
  command ids and files follow it. `matched` and `only_left` keep the order of
  the left table and `only_right` that of the right. `ambiguous` is ordered by
  the first left row of each, and its `left` and `right` keep the order of their
  tables. Every other function that gives rows keeps the order of its input,
  except `sort`; `group` is ordered by the first row of each group.
- **IR-98** (case). A row keeps its origins through every table function. A
  grouped row has the origins of its whole group.

## Trust

- **IR-100** (case). `value` of a `Reading` is model output that nobody has
  accepted. It MUST NOT reach a condition, a filter, a calculation, a key or a
  file. It may only be shown, and be tested by the contract that `check` or
  `verify` names. How many rows a list in it has is model output too, whichever
  function would count them, and such a list is no table for `check`,
  `match_exact`, `ask_each` or `infer_each`.
- **IR-101** (case). It becomes usable when `check` accepts the row, when
  `verify` passes, or when a person has answered on the row. `verify` releases
  its `value` and no other argument. The runtime
  applies this to every program, also one that did not come from the compiler.
- **IR-102** (case). A model gets the fixed `prompt` and what `give` returns for
  one row, with no tool and no other row. Its answer MUST fit `T`: a value that
  does not, or that is missing where `T` has no `Option`, puts the row in
  `.failed`. An empty `Text` is a value.
- **IR-103** (case). A person is asked only after every static criterion holds,
  and sees the whole row or every value of the contract. A question whose row
  cannot be shown in full is not asked.
- **IR-104** (case). `ask_each` with more rows than `max` stops the run before
  the first question.

## Text form

- **IR-110** (vector). A program starts with `mandate @ 1.0`; only comments may
  stand before it. A text
  without it, or with another version, MUST be refused as
  `unsupported_language`. No older version is read or converted.
- **IR-111** (vector). A text is UTF-8 without a byte order mark, up to 1 MiB,
  and keeps IR-5 throughout, comments included. Line ends may be LF or CRLF
  and mean nothing, except that they end a comment.
- **IR-112** (vector). A text literal stands on one line. Its escapes are `\"`,
  `\\`, `\{` and `\n`; any other is refused as `escape`. A `}` needs none.
- **IR-113** (vector). Between `{` and `}` in a text stands one expression, as
  it would stand outside. Quotes inside it are plain: `"{join(x, ", ")}"`.
- **IR-114** (vector). Text that differs only in layout, comments, the order of
  definitions, the order of `use` lists or `caps`, trailing commas, or zeros
  at the end of a fraction gives the same IR. `else if` is `else` with an `if`
  as its result.
- **IR-115** (vector). A name in a `use` list that is never called is dropped,
  and the compiler says so. A called one that is not listed is refused as
  `not_imported`.
- **IR-116** (case). Printing an IR as text and reading it back MUST give the
  same P. Every node has a spelling, and the grammar has no spelling without a
  node. Only a program whose text would be over 1 MiB (IR-111) has no text form.
- **IR-117** (vector). Text outside the grammar is refused as `syntax`, a whole
  number above CAN-6 as `number_range`, and a definition, a name in the `use`
  lists of one library, a limit or a named argument that is written twice as
  `duplicate_name`. Where the grammar has a name, a `path`, a `version` or one of
  the words in quotes for a type or a class, another word or number is
  `wrong_shape`, and so is an empty list where the schema wants an item. After
  `caps` another word is `unknown_capability`. A sign that is missing or too much
  can turn a right word into a wrong one; such a text has more than one fault and
  either name is right.
- **IR-119** (vector). The words kept for later phases (IR-11) are refused in the
  text too, as `unsupported_feature`: a definition that starts with a kind of the
  table or with `pub` or `export`, `escalate` after a role, `reread` after `by`,
  and the limit `parallel`.

### Words and signs

A text is read from left to right into the longest words, numbers and signs that
fit. Between them may stand spaces, tabs, line ends and comments. A comment
starts with `//` outside a text literal and goes to the end of its line. There is
no other comment. Letters, digits and signs are ASCII; everything else stands in
a text literal or a comment.

| In the grammar | Is written |
|---|---|
| `name` | a name with a small first letter (IR-20) that is no keyword |
| `member` | the same, and here a keyword is a name too |
| `Name` | a name with a capital first letter (IR-20) |
| `CONST` | a `Name` of capitals, digits and `_` alone |
| `CUR` | a code of `currencies.json` |
| `path` | two or more parts with `.` between them, each a small letter and then small letters, digits and `_` |
| `count` | `0`, or digits that do not start with `0` |
| `number` | a `count`, and after a `.` one or more digits if it has a fraction |
| `version` | two or three `count` with `.` between them |
| `span` | a `count` that is not 0 and directly after it `m`, `h` or `d`: minutes, hours or days of 24 hours |
| `amount` | a `count` that is not 0, and directly after it `k` if it means thousands |
| `text` | a text literal (IR-112) without an expression in it |
| `template` | a text literal with one `expr` or more, each between `{` and `}` (IR-113) |

The signs are `...` `=>` `->` `==` `!=` `<=` `>=` `<` `>` `=` `+` `-` `*` `(` `)` `{`
`}` `[` `]` `,` `.` `:` `@`. A sign or word in quotes stands for itself. `[ x ]` may
be left out, `{ x }` stands any number of times, `|` separates choices, and
`list(x)` is `[ x { "," x } [ "," ] ]`: a comma may follow the last item.

### Grammar

```text
program    = "mandate" "@" "1.0" "module" path "@" version { use | definition }
use        = "use" path "." "{" list(member) "}"
definition = "role" name text
           | "input" name ":" ( "File" | "Folder" ) text [ "class" class ]
           | "output" name ":" "Folder" text
           | "type" Name "=" "{" list(field) "}"
           | "type" Name "=" "enum" "{" list(value) "}"
           | "const" ( name | CONST ) ":" type "=" expr
           | "contract" Name params "{" { criterion } "}"
           | "fn" name params "->" type body
           | "workflow" Name params "->" type "owner" name "caps" "[" list(cap) "]"
             "budget" "{" list(limit) "}" body
class      = "public" | "internal" | "confidential" | "restricted"
field      = member ":" type [ text { "or" text } ]
             [ "currency" text { "or" text } ] [ "where" expr ]
value      = member [ text ]
criterion  = "accept" member text "by" "static" expr
           | "accept" member text "by" "human" "." "approve" "(" "role" ":" name [ "," ] ")"
params     = "(" list(param) ")"
param      = name ":" type
type       = Name [ "<" CUR ">" | "<" list(type) ">" ]
cap        = "fs" "." ( "read" | "write_new" ) "(" name [ "," ] ")"
           | "model" "." "infer" "(" "max_class" ":" class [ "," ] ")"
limit      = "time" ":" span | "tokens" ":" amount | "asks" ":" amount
           | "spend" ":" number CUR
body       = "{" { step } expr "}"
step       = "let" name "=" expr
           | "ignore" "(" expr "," text [ "," ] ")"
           | "if" expr "{" stop "}"
           | expr
stop       = "stop" ( text | template ) | "(" stop ")"
expr       = ( name | "(" list(name) ")" ) "=>" expr | or
or         = and { "or" and }
and        = not { "and" not }
not        = "not" not | compare
compare    = sum [ ( "==" | "!=" | "<" | "<=" | ">" | ">=" | "in" ) sum ]
sum        = product { ( "+" | "-" ) product }
product    = minus { "*" minus }
minus      = "-" minus | postfix
postfix    = primary { "." member }
primary    = "true" | "false" | "None" | "Some" "(" expr ")"
           | number [ CUR ] | CUR | text | template
           | "date" "(" text ")" | "month" "(" text ")"
           | "down" | "half_even" | "half_up"
           | name [ "(" arguments ")" ] | CONST
           | Name "." member | [ Name ] "{" list(item) "}"
           | "[" list(expr) "]" | "(" expr ")"
           | if | "switch" expr "{" list(arm) "}"
           | "stop" ( text | template )
           | "verify" expr "against" Name "(" list(expr) ")"
if         = "if" expr body "else" ( body | if )
arm        = ( member | "Some" | "None" ) [ "(" name ")" ] "=>" expr
item       = member ":" expr | "..." expr
arguments  = list(given) | given { "," given } "," list(member ":" given)
           | list(member ":" given)
given      = expr | type | "left"
```

Where more than one reading fits, these hold:

- An expression is read as far as it goes: a new line does not end it. So a `-`
  at the start of a line goes on with the line before.
- In the head of `if` and `switch` a `{` opens the block, so a record there
  stands in parentheses.
- A `(` after a name or a `CONST` belongs to it. Only a function takes one, so
  after a `CONST` it is `syntax`. `date(` and `month(` start a literal.
- `Some` and `None` never stand before the `{` of a record.
- A capital name before a point is an enum, unless a constant has that name.
- A `step` that is an `expr` is a `verify` or a call that writes a file; any
  other is refused as `dropped_value` (IR-60) before what follows it is read.
- A `given` is an `expr`, but where the tables of functions have a type, a
  contract or `many`, it is a `type`, the `Name` of the contract or `left`.
- A `number` with a point is a `Dec`, one without is an `Int`, and one before a
  `CUR` is the amount of a `Money`.
- Parentheses have no node, so they do not count for IR-7. More than 60 of the
  form `"(" expr ")"` open at one place are refused as `depth`.
