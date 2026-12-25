# What proves each rule

Written by `node scripts/rules.mjs --write`; do not edit. Each rule of these
pages stands with the vectors, cases and tests that name it, and each reason with
one that expects it. `scripts/faults.mjs` breaks rules one by one and shows, for
the faults in its list, that a test fails.

## canonical.md

| Rule | Mark | Refused as | Named by |
|---|---|---|---|
| CAN-1 | vector | `invalid_utf8`, `byte_order_mark` | `canonical/read.json`: invalid UTF-8, a surrogate written in UTF-8, an overlong form, a byte order mark |
| CAN-2 | vector | `syntax` | `canonical/read.json`: white space and member order go, no value, two values, a trailing comma, a comment, a leading zero, a leading plus, a raw tab in a string, a no-break space outside a string, a text that does not end, an escape that JSON does not know, an escape of three digits, a name without quotes, a name without its first quote, a comma for a colon, another sign between members, another sign between items, a name without its value, two members without a comma, two items without a comma |
| CAN-3 | vector | `duplicate_name` | `canonical/read.json`: one name twice, one name twice, once escaped, __proto__ is a name like any other, __proto__ twice |
| CAN-4 | vector | `lone_surrogate` | `canonical/read.json`: a lone high surrogate, surrogates in the wrong order, a lone surrogate in a name, an escaped pair is one character |
| CAN-5 | vector | `number_form` | `canonical/read.json`: a fraction, a whole number with a point, an exponent, negative zero |
| CAN-6 | vector |  | `canonical/read.json`: the greatest number, the least number, one above the greatest, one below the least |
| CAN-7 | vector |  | `canonical/read.json`: depth 64, depth 65, a number at depth 65 |
| CAN-8 | vector |  | `canonical/commitments.json`: a member the format does not define, a member missing, a document that is a list, a purpose that is no name, a salt of 31 bytes |
| CAN-9 | vector | `unsupported_format` | `canonical/commitments.json`: a document without its format, a later format |
| CAN-10 | vector |  | `canonical/read.json`: white space and member order go, names sort by UTF-16 code units, not by code points |
| CAN-11 | vector |  | `canonical/read.json`: an escaped pair is one character, short escapes, other control characters, and DEL as it is |
| CAN-12 | vector |  | `canonical/read.json`: a letter and its decomposed form stay apart; case D17 |
| CAN-13 | vector |  | `canonical/bytes.json`: canonical, a space, members out of order, an escape that is not needed, an upper case hex digit, a line break at the end |
| CAN-20 | vector |  | `canonical/values.json`: Dec, Currency, an enum value, None, Some and Some(None), a Receipt, an unknown tag, a tag beside a field, two tags that do not belong together, Money without a currency, a Dec as a number, an enum value without its type, a Receipt without its size, a Receipt of less than nothing, a Receipt of an output that is no name, a Receipt without a digest of its file, a Receipt of a file without a name, a Receipt whose size is a text, a Receipt with another member |
| CAN-21 | vector | `field_name` | `canonical/values.json`: a record, a field with a capital, a field outside ASCII, a field of 65 characters |
| CAN-22 | vector |  | `canonical/values.json`: Dec, decimal text "0.50", decimal text "00.5", decimal text ".5", decimal text "5.", decimal text "2.0", decimal text "-0", decimal text "-0.0", decimal text "+1", decimal text "1e3", decimal text "1,5", decimal text " 1", decimal text "", decimal text "١" |
| CAN-23 | vector | `decimal_scale`, `decimal_range` | `canonical/values.json`: Dec with 18 digits after the point, the greatest Dec, the least Dec at scale 18, 19 digits after the point, one above the greatest Dec, one below the least Dec at scale 18 |
| CAN-24 | vector | `money_scale` | `canonical/values.json`: Money in currencies of 2, 0 and 3 digits, half a kuruş, a part of a yen, Money with a zero at the end |
| CAN-25 | vector |  | `canonical/values.json`: Currency, a currency that does not exist, a metal is not a currency, a currency in lower case |
| CAN-26 | vector | `date`, `month` | `canonical/values.json`: Date and Month, date 2026-02-29, date 1900-02-29, date 2026-04-31, date 2028-04-31, date 2026-13-01, date 2026-00-10, date 2026-01-00, date 0000-01-01, date 2026-1-1, date 31.12.2026, date 2026-12-31Z, month 2026-13, month 2026-00, month 2026-1, month 0000-01 |
| CAN-27 | vector | `origin` | `canonical/values.json`: a row with origins, a SourceRef, no origin, one origin twice, row 0, an origin with a path, an input that is no name, a file without a name, a part that is a number |
| CAN-28 | vector | `tag_shape` | `canonical/values.json`: a row with origins, unaccepted model output, a row that is a list, a row that is a tagged value, model output marked twice |
| CAN-29 | vector | `time` | `canonical/times.json`: UTC with milliseconds, the first point in time, the last point in time, 2026-12-25T10:00:00Z, 2026-12-25T10:00:00.000+03:00, 2026-12-25T24:00:00.000Z, 2026-12-31T23:59:60.000Z, 2026-02-30T10:00:00.000Z, 2026-12-25 10:00:00.000Z, 2026-12-25T10:00:00.000z, 0000-01-01T00:00:00.000Z, 0000-12-31T23:59:59.999Z, 10000-01-01T00:00:00.000Z, +010000-01-01T00:00:00.000Z, now |
| CAN-30 | vector |  | `canonical/outside.json`: 1.50 as Dec, 1e3 as Dec, -0.0 as Dec, 0e999999999999 as Dec, 0.1 as Dec, -12.340E1 as Dec, 1.5e-3 as Dec, 100 as Dec, 9007199254740993 as Dec, 1e-18 as Dec, 170141183460469231731687303715884105727.0 as Dec, a digit that a double would lose |
| CAN-31 | vector |  | `canonical/outside.json`: 1e-19 as Dec, 1e39 as Dec, a very large exponent, a very small exponent |
| CAN-32 | vector | `not_whole` | `canonical/outside.json`: 5.0 as Int, 5.5 as Int, a very large exponent as Int, a very small exponent as Int, 2^53 as Int |
| CAN-33 | vector | `reserved_name` | `canonical/outside.json`: an outside object that poses as a tagged value, the same, escaped |
| CAN-40 | vector |  | `canonical/commitments.json`: a commitment; `canonical/digests.json`: a document, the same content under another name |
| CAN-41 | vector |  | `canonical/digests.json`: raw bytes, the FIPS 180-4 example |
| CAN-42 | vector | `digest` | `canonical/digests.json`: the form of a digest, upper case, no prefix, 63 digits; `canonical/values.json`: a Receipt without a digest of its file |
| CAN-43 | vector |  | `canonical/commitments.json`: a commitment, another salt gives another digest, another purpose gives another digest; `canonical/values.json`: Bool, Int, Text |
| CAN-44 | case |  | case CAN-44 |
| CAN-50 | vector |  | `canonical/signatures.json`: a valid signature, one member of the statement changed, the format name changed |
| CAN-51 | vector | `base64url` | `canonical/signatures.json`: a valid signature, padding, the plain base64 alphabet, an unused bit that is set |
| CAN-52 | vector |  | `canonical/signatures.json`: a valid signature |
| CAN-53 | vector |  | `canonical/signatures.json`: a valid signature, one bit of the signature changed, the group order added to S, a key without its SPKI header, a signature of 63 bytes |
| CAN-55 | vector | `signature_invalid` | `canonical/signatures.json`: a public key of small order, which signs everything, a public key whose y is not below the prime, an R of small order, valid only in the form with the cofactor, the same signature without the added point |
| CAN-54 | case |  | case CAN-54 |

## ir.md

| Rule | Mark | Refused as | Named by |
|---|---|---|---|
| IR-1 | vector |  | `ir/programs.json`: an unknown member, an unknown member deep inside, a missing member, an optional member written as null, an unknown kind, an unknown expression, an unknown step, an unknown method, an unknown capability, a division sign, an unknown member in bool, an unknown member in int, an unknown member in dec, an unknown member in money, an unknown member in text, an unknown member in date, an unknown member in month, an unknown member in currency, an unknown member in none, an unknown member in some, an unknown member in enum, an unknown member in name, an unknown member in template, an unknown member in list, an unknown member in record, an unknown member in field, an unknown member in unary, an unknown member in binary, an unknown member in if, an unknown member in switch, an unknown member in stop, an unknown member in verify, an unknown member in call, an unknown member in the step let, an unknown member in the step verify, an unknown member in the step ignore, an unknown member in the step stop_if, an unknown member in the step write, an unknown member in a use, an unknown member in a type, an unknown member in a parameter, an unknown member in a field, an unknown member in a value of an enum, an unknown member in a criterion, an unknown member in a static test, an unknown member in a body, an unknown member in a capability, an unknown member in a function value, an unknown member in a type given as an argument, an unknown member in an input given as an argument, an unknown member in a human criterion, an unknown member in a model's capability, an unknown member in a rounding mode, an unknown member in a field of a record, an unknown member in a spread, an unknown member in an arm, a program that is a number, features that are no list, a module that is no path, a version of one number, definitions that are a list, uses that are no list, a use from something that is no path, a use of nothing, a use of something that is no name, a type that is a text, a type whose name is no name, arguments of a type that are no list, an expression that is a number, an expression without its op, a Bool that is a number, an Int that is a text, a text that is a number, an enum value that is no name, an enum value whose type is no name, a value whose name is no name, a template without parts, a list whose items are no list, a record without fields, a record whose type is no name, a field of a record that is no name, a field taken by something that is no name, an unknown sign before a value, a switch without arms, a case that is no name, an unknown rounding mode, a call whose function is no name, a call whose arguments are no list, a call with an empty list of named arguments, a stop whose reason is a number, a verify against something that is no name, a verify whose arguments are no list, a step verify that holds another expression, a step write that holds another expression, steps that are no list, a step that is a number, a step without its name, a test that is a text, a capability that is a text, a definition that is a number, a definition without its kind, a record type without fields, a field that is a text, parameters that are no list, a contract without parameters, a parameter that is a text, an empty label of a role, an empty label of a field, an empty label of a criterion, an empty label of a currency column, an input that is a table, an output that is a file, a criterion without its method, a criterion of someone who is no name, an owner who is no name, caps that are no list, a capability without its name, a capability of a place that is no name, a limit of money with another member, an unknown member in a contract given as an argument, a contract given by something that is no name, an unknown member in the list of sheets, an unknown member in the side, another side than left, parameters of a function value that are no list, a step write that holds another call, a type with an empty list of arguments, a function value without a parameter, a verify without a value |
| IR-2 | vector |  | `ir/programs.json`: a small program; `ir/texts.json`: the freight program, a program with every other construct |
| IR-3 | vector | `not_sorted` | `ir/programs.json`: features out of order, a feature twice, uses out of order, names of a use out of order, caps out of order |
| IR-4 | vector | `size` | `ir/programs.json`: a document over 1 MiB, 257 definitions; `ir/texts.json`: a text over 1 MiB |
| IR-5 | vector |  | `ir/programs.json`: a bell in a template, a character that turns the direction of writing, a zero-width space, a mark that turns the writing, a line separator, a character of the tag block, a bell in a literal; `ir/texts.json`: a turned comment, a line end that is half of one |
| IR-6 | vector |  | `ir/programs.json`: a small program, no workflow, two workflows |
| IR-7 | vector |  | `ir/programs.json`: as deep as a program may be, one deeper, deep on the right side, deep on the left side |
| IR-10 | vector |  | `ir/programs.json`: a feature that is not named, a feature that is not used; `ir/texts.json`: the freight program, a program with every other construct |
| IR-11 | vector |  | `ir/programs.json`: a later format, an old program, a kept feature, an unknown feature is named before an unknown member |
| IR-12 | vector |  | `ir/programs.json`: the kept definition connector, the kept definition schedule, the kept definition query, the kept definition rule, the kept definition wasm, the kept definition agent, the kept definition effect, the kept method reread, the kept role member escalate, the kept budget member parallel, the kept definition member export; case D08 |
| IR-20 | vector | `wrong_shape` | `ir/programs.json`: a let whose name is no name, a role and a criterion with a capital inside, a role with a capital, a type with a small letter, a name outside ASCII; `ir/texts.json`: a name of 101 letters |
| IR-21 | vector | `name_taken` | `ir/programs.json`: a parameter by the name of a definition, a case that binds a name already taken, a let by the name of a keyword, a let by the name of a rounding mode, a type named like a place, a role by the name of a rounding mode, a function by the name of a literal, a role by the name of a built-in function, a keyword as a name, a let that takes a function's name, a function parameter that hides a let, a type named like a built-in one, a type named like a currency, a function named like a built-in one; `ir/texts.json`: words that are names; case D08a |
| IR-22 | vector |  | `ir/programs.json`: a call of something that is no function, an enum value of a record, a record value of an enum, a verify against a type, a human criterion of something that is no role, a capability to read an output, a parameter of an unknown type, a fn that returns an unknown type, a workflow that returns an unknown type, a file read as rows of an unknown type, a type where a contract belongs, an unknown value, a let used before it stands, an unknown type, a contract as a type, an unknown enum value, an unknown function, an unknown field of a typed record; `ir/texts.json`: a set that does not exist; case D07 |
| IR-23 | vector | `cycle` | `ir/programs.json`: a constant made from itself, a function that calls itself, a record inside itself, through a list; case D07a; case D09b |
| IR-24 | vector | `not_imported` | `ir/programs.json`: a library function without its use, a use that is not called, a use of the wrong library; `ir/texts.json`: the freight program, a use of a function that does not exist |
| IR-30 | vector | `type_arguments` | `ir/programs.json`: a record type with an argument, an Int with a currency, a record type with a currency, an Option without its argument, an Int with an argument, a List with a currency, an EInvoice without a currency |
| IR-31 | case |  | case IR-31 |
| IR-32 | vector | `reserved_field` | `ir/programs.json`: a field source that is no origin; `ir/texts.json`: a field source that holds the origin |
| IR-118 | case |  | `crates/mandate-files/tests/files.rs`: the_remarks_of_an_invoice_and_its_account_are_fields, only_the_amount_in_words_leaves_the_remarks, a_text_that_would_be_lost_rejects_the_invoice, a_tax_withheld_only_on_the_lines_is_not_read_as_none |
| IR-40 | vector | `wrong_shape` | `ir/programs.json`: a member written twice in a record, a field twice, two columns with one label, two columns whose labels differ in white space, two choices whose labels differ in white space, two criteria with one label, a role whose label is white space alone, a label of white space alone, two columns whose labels differ in capital letters, a label equal to the name |
| IR-41 | vector |  | `ir/programs.json`: a currency column for one currency |
| IR-120 | vector | `currency_label` | `ir/programs.json`: a column with one other name, a column with two other names, a column with its own name as another name, a column whose first name is that of the field, a currency column with another name, no other name in the list, other names that are no list, another name that is empty, another name with a hidden sign, another name of white space alone, another name that differs from the first in white space, two other names that differ in white space, another name that differs from another column in white space, another name that differs from the currency column in white space, another name that differs from the first in capital letters, the first name again, the name of the field again, another name twice, another name that is the name of another column, another name of two columns, another name that is the name of the currency column, other names of no currency column, other names of a currency column for one currency, no other name of the currency column in the list, other names for the values of an enum; `ir/texts.json`: a column with other names, a column whose first name is that of the field, a currency column with another name and a limit, another name without a first one, an or without another name, another name that is no text, a value of an enum with another name |
| IR-121 | case | `column_twice` | case IR-121; `crates/mandate-files/tests/files.rs`: a_column_is_found_by_any_of_its_names_and_by_no_other, one_column_never_fills_two_fields; `crates/mandate-engine/tests/eval_steps.rs`: a_column_has_one_of_its_names_in_an_answer |
| IR-42 | vector | `missing_field`, `unresolved_name` | `ir/programs.json`: a small program, no owner, an owner that is no role; `ir/texts.json`: no owner |
| IR-43 | vector |  | `ir/programs.json`: an input without its class, an unknown class |
| IR-44 | vector | `not_pure` | `ir/programs.json`: a function that reads a file, a function that calls a model, a function that asks; `ir/texts.json`: an ask inside a function value, an ask_each inside a function value, a human criterion inside a function value, a function that verifies against a static contract |
| IR-45 | case |  | case D02; case D02a; case IR-45 |
| IR-46 | case |  | case IR-46 |
| IR-50 | vector | `capability_missing` | `ir/programs.json`: a small program, two capabilities of a model, a read without its capability, a capability that nothing uses |
| IR-51 | vector | `wrong_shape` | `ir/programs.json`: a model for restricted data |
| IR-52 | case |  | case IR-52; case IR-52a; `crates/mandate-engine/tests/eval_steps.rs`: data_above_the_class_of_the_program_reaches_no_model_without_a_check, a_file_has_the_highest_class_of_what_is_in_it |
| IR-53 | vector | `budget_missing`, `budget_unused`, `wrong_shape` | `ir/programs.json`: a limit of no money, a limit of no minutes, no time limit, tokens without a model; `ir/texts.json`: no money allowed, five questions, questions without a limit |
| IR-54 | vector | `asks_too_low` | `ir/texts.json`: a program with every other construct, a limit below the questions, a criterion that asks counts too |
| IR-56 | case |  | case IR-55a; case IR-56; case IR-56a; case IR-56b; case IR-56c; case IR-56d; case IR-56e |
| IR-55 | case |  | case D20; case IR-55; case IR-55a; case IR-55b; case IR-55c; case IR-55d |
| IR-60 | vector | `dropped_value` | `ir/texts.json`: a value that is dropped, a loop |
| IR-61 | vector | `wrong_place` | `ir/programs.json`: a write inside a let |
| IR-62 | vector |  | `ir/programs.json`: a set that nothing uses, a result with sets used whole, a set taken from a call without a name; `ir/texts.json`: a set under another name that nothing reads, a value made from a set that nothing reads, a value made from a set that is ignored |
| IR-63 | vector |  | `ir/programs.json`: an ignore whose reason is white space, an ignore without a reason; `ir/texts.json`: ignore of a table made from a set, an ignore whose reason is computed |
| IR-64 | vector | `wrong_place` | `ir/programs.json`: a stop inside a sum |
| IR-65 | case |  | case IR-65 |
| IR-66 | vector | `file_name` | `ir/texts.json`: a file name: a path to the folder above, a file name: a path from a drive, a file name: a path with a backslash, a file name: no name, a file name: an ending alone, a file name: another ending, a file name: the ending in capitals, a file name: a space at the start, a file name: a device of Windows, a file name: a device of Windows and a space, a file name: a port of Windows and spaces, a file name: 129 characters, a file name: a path before a value, a file name: another ending after a value, a file name: 128 characters, a file name: a value alone, a file name: an ending made in part, a file name: words and points, a file name: a device of Windows before a value |
| IR-67 | vector | `sheet_name` | `ir/texts.json`: a sheet name: one name in two cases, a sheet name: 32 characters, a sheet name: no name, a sheet name: a bracket, a sheet name: a quote at the end, a sheet name: a quote at the start, a sheet name: the name Excel keeps, a sheet name: 31 characters and another |
| IR-70 | vector | `negative_literal` | `ir/programs.json`: an amount in a currency that does not exist, a currency that does not exist, a negative amount, a limit of money in a currency that does not exist, a limit of money below zero, a negative Int, a negative Dec, a Dec with a zero at the end, an amount finer than its currency, a day that does not exist |
| IR-71 | vector | `template_form` | `ir/programs.json`: a template with an empty text, a template of one text, a template with two texts side by side |
| IR-72 | vector | `switch_cases` | `ir/programs.json`: a case Some without a name, a case of an enum with a name, Some without None, a case twice, None beside an enum value |
| IR-73 | case |  | case D24; case IR-73; case IR-73a |
| IR-74 | case |  | case D03; case D03a; case IR-74 |
| IR-75 | case |  | case IR-75; case IR-75a; case IR-75b |
| IR-76 | case |  | case IR-55b; case IR-73a; case IR-76; case IR-76a |
| IR-77 | vector | `type_error` | `ir/templates.json`: a text, a text keeps its spaces, quotes and line ends, an empty text, a letter with a mark stays as it is, a whole number, a negative number, the greatest Int, a Dec, a Dec that is whole, a negative Dec, a Dec with eighteen digits, an amount, an amount is not filled up with zeros, a whole amount, a negative amount, an amount with three digits, an amount without a smaller unit, a currency, a date, a date with zeros, a month, true, false, an enum value with a label, an enum value without a label, None, an Option with a value, a list, an empty list, a record, a row, an origin, a written file, a text that nobody has accepted, a number that nobody has accepted; case D01 |
| IR-80 | case |  | case D01; case D01a; case D23; case IR-80; case IR-80a |
| IR-81 | case |  | case D09a; case D23a; case IR-81 |
| IR-82 | case |  | case D09; case IR-82; case IR-82a |
| IR-83 | case |  | case D04; case D04a; case D04b; case IR-83 |
| IR-84 | case | `type_error`, `not_accepted` | case IR-100; case IR-74; case IR-80; case IR-83 |
| IR-90 | vector |  | `ir/programs.json`: an unknown named argument of a built-in function, a named argument missing, too many arguments of a fn, no argument of a fn, a workbook whose sheet is not named, a sheet without a name and without a type, a sheet with two names, an argument missing, an argument too many, a parameter given twice, a parameter that does not exist; `ir/texts.json`: a workbook whose sheet is not named, arguments of a fn by name, a positional argument that a name gives again; case D05; case D05a; case D05b |
| IR-91 | vector | `wrong_argument` | `ir/programs.json`: a value where a function value belongs, a function value of two parameters, a text where an input belongs, a value where a contract belongs, a value where the sheets belong, a workbook without a sheet, a value among the sheets, a sheet outside a workbook, a value where the side belongs, no question asked at all, another call among the sheets, a rounding mode missing, a function value as a value, an output read as an input, an input as a value |
| IR-122 | case |  | `crates/mandate-files/tests/files.rs`: a_sheet_without_a_name_is_the_only_sheet_of_the_workbook; `crates/mandate-engine/tests/eval_steps.rs`: a_sheet_that_the_program_does_not_name_is_named_by_the_answer |
| IR-108 | case |  | case IR-108; case IR-108a |
| IR-92 | vector |  | `ir/programs.json`: a verify with one value too many; `ir/texts.json`: a program with every other construct, a contract of two in check, a human criterion in check |
| IR-99 | vector | `verify_value` | `ir/texts.json`: the verified value is an argument, the verified value is the second argument, a value that the contract never sees, an equal value that is written in another way |
| IR-107 | vector | `untested_value` | `ir/texts.json`: a contract that tests nothing, in check, a contract that tests nothing, in verify, a contract that tests another parameter, a contract that a person tests |
| IR-93 | vector | `answer_type` | `ir/programs.json`: an amount in one currency as an answer, an amount in any currency as an answer; `ir/texts.json`: a program with every other construct, a record as an answer; case IR-93 |
| IR-109 | vector |  | `ir/functions.json`: 2.5 to no digit, down, 2.5 to no digit, half_even, 2.5 to no digit, half_up, -2.5 to no digit, down, -2.5 to no digit, half_even, -2.5 to no digit, half_up, 3.5 to no digit, down, 3.5 to no digit, half_even, 3.5 to no digit, half_up, -1.5 to no digit, down, -1.5 to no digit, half_even, -1.5 to no digit, half_up, -1.4 to no digit, down, -1.4 to no digit, half_even, -1.4 to no digit, half_up, -1.6 to no digit, down, -1.6 to no digit, half_even, -1.6 to no digit, half_up, -0.4 to no digit, down, -0.4 to no digit, half_even, -0.4 to no digit, half_up, half of a refund, down, a refund in another currency, down, a ratio below zero, down, half of a refund, half_even, a refund in another currency, half_even, a ratio below zero, half_even, half of a refund, half_up, a refund in another currency, half_up, a ratio below zero, half_up, once from the exact result, a division goes down, not to zero, and leaves what the divisor has the sign of, a division by a number below zero, and what it leaves |
| IR-85 | vector |  | `ir/functions.json`: no digit, eighteen digits, round to fewer than no digits, round to nineteen digits, a ratio with fewer than no digits, a ratio with nineteen digits |
| IR-86 | vector |  | `ir/functions.json`: the last day, a day after the last one, the first day, a day before the first one, the last month, a month after the last one, a month before the first one |
| IR-87 | vector |  | `ir/functions.json`: a part, characters are counted, not bytes, equal bounds, an end past the text, a start past the text, an empty text, a negative start, a negative end, a start after the end, a start after the end, both past the text |
| IR-88 | vector |  | `ir/functions.json`: a week, one day, a weekend, an end before the start, a holiday listed twice, a holiday on a Saturday, a holiday outside the days |
| IR-94 | case |  | case IR-94 |
| IR-95 | case |  | case IR-95 |
| IR-105 | vector |  | `ir/functions.json`: "F-1" in "No: F-1", "F-1" not in "No: F-12", "F-1" not in "No: AF-1", "F-1" not in "F-1_2", "Bas" not in "Baş geldi", "Baş" in "Baş geldi", "Baş" not in "Baş geldi", "F-1" not in "şF-1", 12 not in "12⃣", "F-1" not in "X-F-1", "F-1" not in "F-1-A", "F-1" in "F-1 - paid", "F-1" in "F-1-", 10 not in "5-10", 5 not in "-5", 5 not in "−5", 5 in "- 5", 12 not in "12,5", 5 not in "12.5", 12 in "12.", "F-1" in "F-2,F-1", "F-1" not in "f-1", " " not in "a b", {"$date":"2026-12-31"} not in "2026-12-311" |
| IR-106 | vector |  | `ir/functions.json`: {"$currency":"TRY","$money":"1250"} in "1250", {"$currency":"TRY","$money":"1250"} in "1.250", {"$currency":"TRY","$money":"1250"} in "1250,00", {"$currency":"TRY","$money":"1250"} in "1250.00", {"$currency":"TRY","$money":"1250"} in "1.250,00", {"$currency":"TRY","$money":"1250"} not in "1,250.00", {"$currency":"TRY","$money":"1250"} not in "1.250.00", {"$currency":"TRY","$money":"1250"} not in "1250,0", {"$currency":"TRY","$money":"750.5"} in "750,5", {"$currency":"TRY","$money":"750.5"} in "750.50", {"$currency":"TRY","$money":"750.5"} not in "750,500", {"$dec":"0.2"} in "0,20", 12 in "12,00", {"$dec":"1.234"} not in "1.234", 1234 in "1.234", {"$dec":"1.234"} in "1,234", {"$dec":"0.125"} in "0.125", {"$dec":"1234.567"} in "1234.567", {"$currency":"KWD","$money":"1.125"} not in "1.125", {"$currency":"KWD","$money":"1.125"} in "1,125", {"$currency":"JPY","$money":"1200"} in "1.200", {"$currency":"TRY","$money":"-5"} in "-5,00", {"$currency":"TRY","$money":"-5"} not in "5,00", {"$currency":"TRY","$money":"-5"} not in "−5,00", {"$currency":"TRY","$money":"-5"} not in "- 5,00" |
| IR-96 | vector |  | `ir/order.json`: letters, small, capital and hats, signs, digits, letters, the rest |
| IR-97 | case |  | case IR-89; case IR-97 |
| IR-89 | case |  | case IR-89 |
| IR-98 | case |  | case IR-98 |
| IR-100 | case |  | case IR-100; case IR-100a |
| IR-101 | case |  | case IR-101; case IR-101a; case IR-101b; case IR-101c |
| IR-102 | case |  | case D16; case IR-102; case IR-102a |
| IR-103 | case |  | case D19; case D19a; case IR-101b; case IR-103 |
| IR-104 | case |  | case IR-104 |
| IR-110 | vector |  | `ir/texts.json`: no first line, version 0.8, no sign before the version of the language, version 1.1 |
| IR-111 | vector |  | `ir/texts.json`: CRLF line ends, invalid UTF-8, a byte order mark, a turned comment, a line end that is half of one |
| IR-112 | vector | `escape` | `ir/texts.json`: escapes, a text over two lines, an unknown escape, an expression in a text over two lines |
| IR-113 | vector |  | `ir/texts.json`: a program with every other construct, quotes inside an expression inside a text, two expressions in one pair of braces, a brace in a text that stays open to the end |
| IR-114 | vector |  | `ir/texts.json`: the small program, CRLF line ends, on few lines, with comments, definitions in another order, caps in another order, a trailing comma, a label equal to the name, an hour in minutes, the same hour, zeros at the end of a fraction, else if and else with an if, a comma after the last item |
| IR-115 | vector |  | `ir/texts.json`: a use that is never called, a use of a library that is never called, a function that is not listed |
| IR-116 | case |  | case IR-116 |
| IR-117 | vector | `syntax` | `ir/texts.json`: a call goes on over a new line, a constant by the name of a field called const, an if without else that does not stop, without the word module, without the sign before the version, without the point before the names of a use, without the colon of an input, without the sign of a type, without the colon of a constant, without the sign of a constant, without the opening brace of a contract, without the arrow of a fn, without the opening bracket of the parameters, without the colon of a parameter, without the closing sign of a currency, without the opening brace of an enum, without the opening brace of a record, without the colon of a field, without the word accept, without the word by, without the arrow of the workflow, without the word caps, without the opening bracket of the caps, without the opening bracket of a capability, without the closing bracket of a capability, without the word budget, without the opening brace of the budget, without the colon of a limit, without the opening brace of a body, without the sign of a let, without the opening bracket of an ignore, without the comma of an ignore, without the closing bracket of an ignore, without a comma between names, without the result, without the opening bracket of a criterion that a person meets, without the closing bracket of a criterion that a person meets, without the point after human, without the word max_class, without the colon after max_class, a number that starts with a zero, a number with two points, a number that ends in a letter, a record without a colon, a bracket that stays open, an if without else as a value, a switch without its opening brace, a case whose name stays open, a case without its arrow, a verify without against, a verify without its opening bracket, a date that stays open, Some without its opening bracket, Some that stays open, an if without else that does more than stop, a keyword as the name of a let, a number as the name of a field, an if without else as the result, a word that starts no definition, the limits time: 5s, the limits time: 0m, the limits time: 5m, tokens: 5m, the limits time: 5m, asks: 1.5, an unknown limit, a number above the greatest Int, more minutes than a number holds, more tokens than a number holds, a definition twice, a name twice in the use lists, a limit twice, a named argument twice, a division, a comma after the last item, a type with a comma after its argument, a sign on a new line after an if that stops, a stop in parentheses, an if with else that goes on, 60 parentheses, 61 parentheses, parentheses in a text in parentheses, a bracket on a new line after a constant, a record in the head of an if, a record in parentheses in the head of an if, a record of None, a stop whose reason is a name, a comment in a text, a comment between two signs, a letter that is not ASCII outside a text, a name of 101 letters, a module of one part, a version of one number in the text, a version in quotes, a class that does not exist, an input that is a sheet, a contract that asks for nothing, a type without fields, a capability that does not exist, a space before the unit of a limit, no question allowed, a limit in quotes, a chain of comparisons, a positional argument after a named one |
| IR-119 | vector |  | `ir/texts.json`: the kept limit parallel, the kept method reread in the text, the kept word escalate, the kept word pub, the kept word export, a kept definition |

## lock.md

| Rule | Mark | Refused as | Named by |
|---|---|---|---|
| LOCK-1 | vector |  | `lock/files.json`: a file without signatures, a file with no program |
| LOCK-2 | vector | `not_canonical`, `trailer` | `lock/files.json`: a file without signatures, no line end at the end, CRLF line ends, the line without an object, text after the object, two portable parts, two line ends at the end, an object that is not canonical |
| LOCK-3 | vector | `unsupported_trailer` | `lock/files.json`: a later portable part, a space after the line |
| LOCK-4 | vector |  | `lock/files.json`: no portable part |
| LOCK-5 | vector |  | `lock/files.json`: a portable part over 1 MiB, a file over the limits of both parts; `lock/sources.json`: without signatures, with signatures, without the portable part, a source that is a list, a source with another member, a later format |
| LOCK-6 | vector | `depth` | `lock/files.json`: a portable part that is too deep |
| LOCK-10 | vector | `unsupported_feature` | `lock/bindings.json`: a later format of a binding, a path in a binding; `lock/files.json`: an unknown member, a tariff in the file, a member missing, libraries that are a list, an adapter among the libraries, a library among the adapters, a pin whose name is no path, a pin with another member, a pin without a digest, a pin without a version of numbers, an unknown isolation, an earlier version that is no digest, signatures that are no list, an unknown value of retest, 1001 rows to show, fewer than no supervised runs, a later format of the portable part, a portable part that is a list, a signature with another member, a signature without a time, the kept setting shadow, the kept setting question_rate, the kept value ask of retest |
| LOCK-11 | vector |  | `lock/closure.json`: a required library is pinned too; `lock/files.json`: a file without signatures, a library without its pin, an adapter without its pin, a pin that nothing uses |
| LOCK-12 | vector |  | `lock/adapters.json`: an adapter that needs isolation; `lock/files.json`: isolation that 1.0 cannot give |
| LOCK-13 | vector |  | `lock/files.json`: a file without signatures, a setting missing |
| LOCK-14 | vector |  | `lock/settings.json`: the strictest of each, looser settings change nothing |
| LOCK-16 | case |  | `journal/index.json`: sample-accepted, sample-refused, sample-refused-and-written, sample-refused-and-succeeded, sample-answered-in-words, sample-of-other-role; case LOCK-16 |
| LOCK-17 | case |  | `journal/index.json`: sample-refused, sample-refused-and-written, sample-refused-and-succeeded, asks-used-up; case LOCK-16; case LOCK-17; `crates/mandate-engine/tests/runs.rs`: the_rows_to_check_are_spread_and_a_replay_shows_them_again, a_run_that_writes_no_file_shows_its_rows_to_check_too |
| LOCK-18 | vector |  | `lock/sample.json`: some of many rows, as many rows in another run, one row more in the run, one row more in the setting, one of two rows, one of two rows in another run, as many as there are, fewer than the setting, no row, a setting of none, the most that the setting allows |
| LOCK-15 | case |  | case LOCK-15; case LOCK-15a |
| LOCK-20 | vector |  | `lock/files.json`: a file without signatures, one signature, two signatures and an earlier version; `lock/packages.json`: the package of files.json |
| LOCK-21 | vector |  | `lock/packages.json`: another program, another library, another version of a library, another adapter, another version of an adapter, fewer supervised runs, fewer rows shown, tests run again without asking |
| LOCK-22 | vector |  | `lock/files.json`: a comment in the program, two signatures and an earlier version |
| LOCK-23 | case |  | case JNL-54; case LOCK-23; `crates/mandate-engine/tests/runs.rs`: an_approval_holds_for_the_binding_that_it_names |
| LOCK-25 | case | `egress_not_approved` | case JNL-22; case JNL-22a; `crates/mandate-engine/tests/models.rs`: data_leaves_only_with_an_approval_of_this_package_and_binding, a_model_that_may_hand_the_question_on_needs_the_approval_of_one_elsewhere, an_approval_that_ends_between_two_rows_lets_no_other_row_leave |
| LOCK-24 | case |  | case LOCK-24 |
| LOCK-30 | vector | `library_mismatch` | `lock/closure.json`: a required library pinned under another version, a library that the reader has not loaded; `lock/files.json`: a loaded library that is not the pinned one; `lock/libraries.json`: std.table, a library that requires another, a library that is a list, a library whose name is no path, a library without a version of numbers, modules that are a list, a requirement whose name is no path, functions that are no list, a later format of a library, a library without its format, a library with another member, a requirement without a digest |
| LOCK-31 | vector | `intrinsics` | `lock/libraries.json`: std.table, std.table without one of its functions, another library with functions of the language |
| LOCK-32 | vector | `pin_missing` | `lock/closure.json`: a required library is pinned too, a required library without its pin, a requirement that names another digest than the pin, a required library pinned with another digest |
| LOCK-40 | vector | `missing_field`, `not_sorted` | `lock/adapters.json`: a manifest, an outside party and a secret, no list of destinations, no limit of time, a later format of a manifest, an adapter outside adapters, an adapter whose name is no path, an adapter without a version of numbers, an unknown isolation, destinations that are no list, a destination with another member, a destination without a company, a destination whose country is no code, a destination whose host is an address, a destination twice, destinations out of order, secrets that are no list, a secret whose name is no variable, a secret twice, operations that are a list, no operation, an operation whose name is no name, an input schema that is a list, an output schema that is a text, an output of no bytes, an operation of no time |
| LOCK-41 | vector |  | `lock/adapters.json`: a manifest, a target with another member, a target without a digest, no target, an unknown target, a size of zero |
| LOCK-42 | case | `adapter_mismatch`, `adapter_target` | case LOCK-42; case LOCK-42a |
| LOCK-43 | case | `adapter_tools` | case LOCK-43 |
| LOCK-44 | vector |  | `lock/adapters.json`: an operation with a key and a way to reconcile, an unknown effect, an unknown retry, a key that is no name, a way to reconcile that is no name, a way to reconcile that does not exist, a way to reconcile that nothing uses, a write that says it only reads, idempotent without a key, a key that is no input, reconciled by a write |
| LOCK-45 | vector | `operation` | `lock/adapters.json`: touches that are no list, an unknown kind of place, a kind of place twice, kinds of place out of order, a read that touches an output |
| LOCK-46 | vector | `adapter_schema` | `lock/adapters.json`: every word that a schema may use, a number with a fraction in a schema, an unknown word in a schema, an unknown word deep in a schema, a word that only notes something for others, a schema with several types, a schema with alternatives, a schema that is a truth value, other members under a schema, a length below zero, a required name that is no text, a choice of nothing, a choice and one value together, a loose schema of the input; case LOCK-46 |
| LOCK-50 | vector |  | `lock/bindings.json`: no model, another holder of the role, a model on this computer, another model, other weights under the same name, another model for one step, another model for the other step; `lock/separate.json`: a new model changes only B |
| LOCK-51 | vector | `binding` | `lock/bindings.json`: a model on this computer, another model, other weights under the same name, a model elsewhere, a model missing, a model that does not say its revision, a model that nothing needs, a revision that is empty, a provider that is no name, a model without a name, an effort that is empty, a secret without a name, an answer of no tokens, an address that is a number, an address that is none, a fragment in the address, a password in the address, another protocol, a query in the address, a destination with another member, a destination without a company, a destination whose country is no code, a model with another member, http to another computer, a user name in the address, a model elsewhere that does not say where, a model for a step and none for the rest |
| LOCK-57 | vector | `binding` | `lock/bindings.json`: another model for one step, another model for the other step, other models for two steps of three, a step beside two of one name, no step in models_by_step, models_by_step as null, models_by_step as a list, a step that is no name, a step without a model, a step whose model has another member, a step whose model is elsewhere and does not say where, a step that the program does not have, a step whose name two steps have, no step left for the model of the binding, a model for a step and none for the rest, a model for a step of a program that calls none; `lock/steps.json`: one step, two steps, not in the order of their names, a step inside a branch, one name in two branches |
| LOCK-56 | case |  | case D18b; case LOCK-56; case LOCK-56a |
| LOCK-52 | vector | `binding` | `lock/bindings.json`: no model, a role with a capital inside, roles that are a list, a role that is no name, a role with an empty list of holders, a holder that is no key id, a holder twice, holders out of order, a role without a holder, a role the program does not have |
| LOCK-53 | vector | `binding` | `lock/bindings.json`: the secret of an adapter, secrets that are a list, secrets of something that is no path, an adapter with no secret, a secret whose name is no variable, a secret kept under no name, a secret missing |
| LOCK-54 | case |  | case LOCK-24 |
| LOCK-55 | vector | `binding_package` | `lock/bindings.json`: a binding for another package, a package that is no digest |
| LOCK-60 | vector | `tariff` | `lock/tariffs.json`: two bands, the highest price counts, a later format of a tariff, a tariff with another member, a tariff without a time, a tariff in a currency that does not exist, a tariff without a model, a tariff whose provider is no name, a source with another member, an unknown kind of source, a source that says nothing, no band, a band with another member, a band that starts before the day, a band that ends after the day, a gap between bands, bands that overlap, a band of no time, a day that ends early, a negative price, a price with a zero at the end, a price without its source |
| LOCK-61 | vector |  | `lock/separate.json`: a model and its tariff, a new tariff changes only T |
| LOCK-62 | vector |  | `lock/tariffs.json`: two bands, the highest price counts, rounded up once, after the sum, a sum that a double would round up, writing to the cache costs more than input, the cost of every kind of token in the first band, the last minute of the first band, the first minute of the second band, the last minute of the day, a cost that is rounded up once, after the sum, a cost of nothing, nothing used |
| LOCK-63 | case |  | case IR-55d; case LOCK-63 |
| LOCK-64 | case |  | `crates/mandate-engine/tests/models.rs`: each_step_asks_its_own_model_at_its_own_price |
| LOCK-70 | vector |  | `lock/files.json`: one signature, the program changed after signing, an adapter changed after signing, a protection loosened after signing, the earlier version changed after signing, the time changed after signing, the key changed after signing |
| LOCK-71 | vector |  | `lock/files.json`: a signature of another scheme, the kept scheme webauthn |
| LOCK-72 | vector | `duplicate_item`, `not_sorted` | `lock/files.json`: two signatures and an earlier version, one key twice, signatures out of order |
| LOCK-73 | vector |  | `lock/files.json`: one signature, two signatures and an earlier version |
| LOCK-74 | case |  | case LOCK-74 |
| LOCK-75 | case |  | case LOCK-75 |

## decision.md

| Rule | Mark | Refused as | Named by |
|---|---|---|---|
| DEC-1 | vector |  | `decision/cases.json`: ed25519, webauthn-es256 |
| DEC-2 | vector | `unsupported_feature` | `decision/cases.json`: unknown-feature |
| DEC-3 | vector | `shape`, `unknown_field` | `decision/cases.json`: unknown-member, missing-member, bad-time, answer-without-payload |
| DEC-4 | case |  | case DEC-4 |
| DEC-5 | case |  | case CAN-44 |
| DEC-65 | vector |  | `decision/cases.json`: raised-limits, reconciled, terms-missing, terms-as-payload, terms-on-approval, terms-of-other-kind |
| DEC-6 | case |  | case DEC-4 |
| DEC-7 | vector |  | `journal/index.json`: erased, erased-more |
| DEC-10 | vector |  | `decision/cases.json`: changed-card, changed-kind, changed-challenge |
| DEC-11 | vector |  | `decision/cases.json`: changed-counter, rewritten-client-data |
| DEC-12 | vector |  | `decision/cases.json`: webauthn-es256-high-s |
| DEC-13 | vector |  | `decision/cases.json`: browser-extra-member |
| DEC-20 | vector | `alg_mismatch` | `decision/cases.json`: key-of-other-type, changed-key-record, key-with-more-bytes, key-with-short-point, key-on-other-curve, key-of-1024-bits, key-with-exponent-3 |
| DEC-21 | vector | `bad_key` | `decision/cases.json`: plain-key-as-authenticator, plain-key-with-page |
| DEC-61 | vector | `key_ended` | `decision/cases.json`: key-ended, key-before-its-end |
| DEC-22 | case |  | case D21; case DEC-22 |
| DEC-23 | case |  | case DEC-23 |
| DEC-24 | case |  | case DEC-23 |
| DEC-30 | vector |  | `decision/cases.json`: decline, padded-base64, unknown-feature, unknown-member |
| DEC-31 | vector | `unknown_key` | `decision/cases.json`: unknown-key |
| DEC-32 | vector | `wrong_member` | `decision/cases.json`: borrowed-name |
| DEC-33 | vector | `role_not_held` | `decision/cases.json`: role-not-held, capital-inside |
| DEC-64 | vector | `key_not_bound` | `decision/cases.json`: bound-key, key-not-bound; `decision/bindings.json`: erase-after-new-binding, erase-under-old-binding, erase-of-dry-run, reconcile-after-new-binding, approve-after-new-binding, package-under-new-binding |
| DEC-34 | vector | `alg_mismatch`, `bad_key` | `decision/cases.json`: algorithm-swap, changed-key-record |
| DEC-35 | vector | `bad_client_data` | `decision/cases.json`: repeated-client-member |
| DEC-36 | vector | `wrong_ceremony` | `decision/cases.json`: registration |
| DEC-37 | vector | `challenge_mismatch` | `decision/cases.json`: changed-card, changed-kind |
| DEC-38 | vector | `origin_mismatch` | `decision/cases.json`: wrong-port, wrong-host, page-for-plain-key |
| DEC-39 | vector | `cross_origin` | `decision/cases.json`: cross-origin |
| DEC-40 | vector | `bad_authenticator_data` | `decision/cases.json`: extension-data, short-authenticator-data |
| DEC-41 | vector | `rp_mismatch` | `decision/cases.json`: wrong-rp |
| DEC-42 | vector | `user_not_present` | `decision/cases.json`: up-missing |
| DEC-43 | vector | `user_not_verified` | `decision/cases.json`: backed-up-key, uv-missing |
| DEC-44 | vector | `signature_invalid` | `decision/cases.json`: webauthn-rs256, webauthn-ed25519, changed-record-plain, changed-challenge, changed-counter, changed-signature, rewritten-client-data, uv-bit-set-later, small-order-r |
| DEC-45 | vector | `foreign_ledger` | `decision/cases.json`: foreign-ledger |
| DEC-46 | vector | `wrong_kind` | `decision/cases.json`: wrong-kind |
| DEC-47 | vector | `wrong_role` | `decision/cases.json`: other-role |
| DEC-48 | vector | `wrong_package`, `wrong_binding`, `wrong_run`, `wrong_command` | `decision/cases.json`: wrong-package, wrong-binding, wrong-run, wrong-command |
| DEC-49 | vector | `stale_revision` | `decision/cases.json`: stale-revision |
| DEC-50 | vector | `wrong_subject` | `decision/cases.json`: wrong-subject |
| DEC-51 | vector | `payload_mismatch` | `decision/cases.json`: payload-mismatch |
| DEC-52 | vector | `wrong_deadline` | `decision/cases.json`: wrong-deadline |
| DEC-53 | vector | `shown_mismatch` | `decision/cases.json`: wrong-card |
| DEC-54 | vector | `not_visible_to_role` | `decision/cases.json`: hidden-field; case D19a |
| DEC-55 | vector | `expired` | `decision/cases.json`: expired, at-deadline |
| DEC-56 | vector |  | `decision/cases.json`: loose-base64 |
| DEC-57 | case |  | case CAN-54; case DEC-57; case JNL-7a |
| DEC-58 | case |  | case D13a; case DEC-58 |
| DEC-59 | case |  | `decision/cases.json`: counter-zero; case DEC-22; case DEC-59 |
| DEC-62 | case |  | case D19; case DEC-62 |
| DEC-63 | case |  | case DEC-63 |
| DEC-66 | case |  | case D01; case IR-103 |
| DEC-67 | case |  | `crates/mandate-card/tests/cards.rs`: no_member_of_a_package_or_a_binding_changes_behind_the_card, a_card_tells_two_roles_of_one_label_apart, what_no_card_can_show_gets_no_card |
| DEC-60 | case |  | case D19a |

## journal.md

| Rule | Mark | Refused as | Named by |
|---|---|---|---|
| JNL-1 | vector |  | `journal/index.json`: changed-hash, changed-and-chained |
| JNL-2 | vector | `seq_gap`, `prev_mismatch` | `journal/index.json`: changed-hash, reordered, reordered-and-numbered, dropped-event, dropped-evidence-and-event |
| JNL-3 | vector | `ledger_mismatch`, `run_mismatch` | `journal/index.json`: foreign-ledger, foreign-event, event-of-other-ledger |
| JNL-4 | vector | `revision_mismatch` | `journal/index.json`: wrong-revision |
| JNL-5 | vector | `shape` | `journal/index.json`: dry-run, note-with-odd-slot, note-payload-missing, unknown-event |
| JNL-6 | vector |  | `journal/index.json`: unknown-feature, unknown-export-feature |
| JNL-7 | case |  | case D13b; case D15; case D15a; case JNL-24; case JNL-24d; case JNL-7; case JNL-7a; case JNL-7b |
| JNL-8 | case |  | case CAN-44; case JNL-8 |
| JNL-10 | vector | `payload_mismatch` | `journal/index.json`: changed-payload, changed-salt, changed-file, card-not-text, tariff-of-other-form, tariff-with-gap, tariff-with-overlap, tariff-out-of-range, manifest-of-other-form, manifest-without-a-name, manifest-with-more, manifest-names-a-role, tariff-of-no-day, tariff-of-year-zero, withheld-as-other-purpose |
| JNL-15 | vector | `depth`, `payload_mismatch` | `journal/index.json`: deepest, too-deep-payload, one-commitment-two-classes |
| JNL-11 | case |  | case JNL-7; `crates/mandate-ledger/tests/ledger.rs`: an_erasure_leaves_no_old_byte_in_the_files |
| JNL-12 | case |  | case D17; case D17a |
| JNL-13 | vector |  | `journal/keyed.json`: mandate/operation/1.0; case JNL-13; case JNL-14; case JNL-53 |
| JNL-16 | case |  | case JNL-16 |
| JNL-14 | case |  | `journal/keyed.json`: mandate/idempotency/1.0; case JNL-14 |
| JNL-95 | case |  | `crates/mandate-card/tests/cards.rs`: what_a_person_is_asked_is_stored_in_the_form_of_the_page, an_enum_value_is_stored_by_its_label_and_none_as_null |
| JNL-20 | vector | `run_order` | `journal/index.json`: stopped, wrong-state-order, accepted-twice, begins-running |
| JNL-21 | vector | `run_order` | `journal/index.json`: event-after-end, work-while-waiting, erased-before-end; case D18 |
| JNL-22 | vector | `terms_mismatch` | `journal/index.json`: package-not-approved, other-mode, approved-twice, live-covers-supervised |
| JNL-93 | vector | `terms_mismatch` | `journal/index.json`: egress-approved, egress-on-used-approval, egress-before-start, egress-by-supervised-approval, egress-below-mode, egress-for-other-mode, egress-for-other-binding, egress-after-approval-ended, egress-on-hidden-card, egress-is-no-package-approval, egress-while-waiting, egress-decision-missing |
| JNL-23 | vector | `lease_order` | `journal/index.json`: old-fence, no-worker, fence-again, revoked-twice, revoked-other-lease, sent-without-lease; case D14a; case D14c; case D15b; case JNL-23; case JNL-23a |
| JNL-24 | vector | `command_order` | `journal/index.json`: lost-charge, answer-after-possible-charge, attempt-skipped, called-after-answer, read-again, answer-of-other-attempt, success-without-result, success-with-fault, failure-without-fault, throttled-twice, throttled-other-attempt, charge-after-answer, charge-of-other-attempt, charge-of-other-amount, settled-twice, map-started-twice, map-ended-unstarted, map-ended-twice, map-of-too-many |
| JNL-94 | vector | `cost_mismatch` | `journal/index.json`: full, hard, cost-in-other-band, cost-over-two-bands, late-cost-in-band-of-call, cost-of-every-kind, cost-of-withheld-request, cost-without-kinds, cost-of-other-sum, cost-without-sum, cost-of-other-amount, cost-of-other-band, cost-finer-than-millionths, cost-without-spend, cost-in-other-currency, cost-in-two-currencies, cost-of-other-model, cost-of-other-provider, cost-by-two-tariffs, cost-without-tariff, cost-by-late-tariff, cost-in-currency-of-no-limit, cost-withheld-without-spend, cost-withheld-without-tariff, request-without-model, request-of-nothing, request-with-more, request-of-empty-model, spend-of-a-read, tokens-of-a-read, cost-of-a-read-by-kind, late-cost-of-other-amount |
| JNL-97 | vector | `limits_mismatch` | `journal/index.json`: asks-used-up, asks-over-limit, asks-over-limit-by-criterion, asks-over-limit-by-budget, asks-withheld, reserved-up-to-limit, reserved-over-limit, reserved-tokens-over-limit, reserved-over-rest, reserved-after-possible-charge, reserved-beside-open-call, called-before-time-used-up, called-after-time-used-up, prepared-after-time-used-up; `crates/mandate-ledger/tests/ledger.rs`: no_step_begins_when_the_time_is_used_up |
| JNL-96 | vector | `wait_order`, `sample_refused` | `journal/index.json`: sample-accepted, sample-refused, sample-refused-and-written, sample-refused-and-succeeded, sample-answer-withheld, sample-request-withheld, sample-answered-in-words, sample-open-and-written, sample-expired-and-succeeded, sample-of-other-role, sample-asked-twice, question-answered-no |
| JNL-25 | vector | `wait_order`, `wait_left_open` | `journal/index.json`: question-left-open, expired-early, budget-asked-of-other-role, role-not-in-program, waits-for-other, asked-twice, reconcile-of-nothing, answer-about-action, approval-of-nothing, card-after-answer, answer-after-close, expired-after-close, expired-without-deadline, closed-twice; case D18 |
| JNL-26 | vector | `decision_reused` | `journal/index.json`: no-user-verification, wrong-origin, unknown-member-key, other-revision, foreign-decision, unseen, hidden-field, late-decision, decision-reused, ended-key, approval-used-twice, reconcile-used-twice, card-of-earlier-state, erased-twice-by-one-decision |
| JNL-27 | vector |  | `journal/index.json`: reconcile-of-earlier-send, reconcile-after-unsent-visit, allowed-by-other-decision, found-with-decision |
| JNL-28 | vector | `terms_mismatch` | `journal/index.json`: other-mode, limits-beyond-decision, contradicted-person |
| JNL-29 | vector | `limits_mismatch` | `journal/index.json`: hard, limits-from-other, limit-dropped, limits-from-lower |
| JNL-91 | vector | `limits_mismatch` | `journal/index.json`: time-used-up, time-not-used-up, asleep-counts-once, asleep-counted-whole, dead-worker-counted, silent-worker-counts, fourth-death-counts, three-deaths-counted, deaths-before-a-wait, wait-counted |
| JNL-30 | vector |  | `journal/index.json`: approval-for-other-criterion, approval-for-other-subject, declined-criterion-and-sent, declined-criterion-and-success, static-with-decision; case IR-101b |
| JNL-31 | vector | `evidence_missing` | `journal/index.json`: unproved-action, evidence-after-send |
| JNL-32 | vector | `authorization_missing` | `journal/index.json`: late-send, irreversible-by-policy, policy-with-decision, policy-without-end, sent-unauthorized; case D13; case JNL-32 |
| JNL-80 | vector | `action_declined` | `journal/index.json`: declined-and-sent, declined-sent-by-policy, sent-against-answer, declined-after-policy; case JNL-80; case JNL-87 |
| JNL-81 | vector | `authorization_missing` | `journal/index.json`: supervised, supervised-by-policy; case D13a |
| JNL-84 | vector |  | `journal/index.json`: approval-covers-resend, earlier-authorization-holds; case D10a; case D13; case D25 |
| JNL-33 | vector | `action_order` | `journal/index.json`: blind-resend, same-key-resend, confirmed-twice, late-answer, sent-unprepared, sent-after-receipt, visit-skipped, receipt-of-other-visit, unsent-other-visit, refused-other-visit, unknown-other-visit; case JNL-7b |
| JNL-34 | vector | `action_order` | `journal/index.json`: refused-after-unknown, not-sent-keeps-unknown, unknown-then-not-sent; case D11; case D25a |
| JNL-92 | vector | `action_order` | `journal/index.json`: confirmed-twice, prepared-twice, allowed-unprepared, allowed-after-cancel, sent-unprepared, sent-after-receipt, found-without-visit, cancelled-unprepared, cancelled-twice, cancelled-after-send, would-apply-unprepared, would-apply-twice, would-apply-declined, would-apply-live, prepared-after-cancel, allowed-after-receipt, sent-after-cancel, sent-after-refusal, cancelled-after-receipt, cancelled-after-refusal, receipt-unprepared, receipt-after-unsent, found-after-receipt, would-apply-after-cancel, cancelled-after-would-apply, cancelled-after-unsent, sent-after-unsent |
| JNL-83 | vector | `action_order` | `journal/index.json`: hard, receipt-of-a-person, outcome-never-known, adapter-says-applied, applied-without-receipt, found-without-visit; case D10; case D10a; case D13b |
| JNL-35 | case |  | case D09c; case D12; case D25; case D25b; case D25c; case JNL-32; case JNL-35; case JNL-36c; `crates/mandate-host/tests/adapter.rs`: only_the_typed_answer_proves_that_nothing_was_done |
| JNL-36 | vector |  | `journal/index.json`: dry-run-sends, send-after-stop, infer-after-stop, dry-run-calls-model; case D11a; case D14; case D14b; case D18a; case JNL-36; case JNL-36a; case JNL-36b; case JNL-36c |
| JNL-37 | vector | `action_order`, `open_action_at_end` | `journal/index.json`: open-action-at-end, unknown-as-success, prepared-at-end, attention-for-other; case D11a; case JNL-36 |
| JNL-82 | vector | `open_command_at_end` | `journal/index.json`: lost-charge-at-end, possible-charge-at-end, open-read-at-end, open-read-at-success, open-map-at-success; case D18a; case D18b |
| JNL-38 | vector | `claim_missing`, `claim_order` | `journal/index.json`: claim-missing, claimed-twice, other-claim, claimed-after-reuse, taken-over-after-conflict, sent-after-reuse, conflict-with-own-run, claimed-after-held, reused-without-receipt, held-by-itself |
| JNL-39 | case |  | case JNL-39 |
| JNL-85 | case |  | case D06 |
| JNL-86 | case |  | case D11; case IR-55a |
| JNL-87 | case |  | case D12a; case JNL-87 |
| JNL-88 | case |  | case D12 |
| JNL-89 | case |  | case D11; case D11a; case D13; case D25a; case JNL-23a; case JNL-36; case JNL-80; case JNL-89 |
| JNL-90 | case |  | case D14; case JNL-36; case JNL-36a; case JNL-36b; case JNL-36c |
| JNL-40 | vector |  | `journal/index.json`: changed-and-chained, no-anchor, forged-anchor, anchor-of-other-event, anchor-of-no-event, anchor-under-other-key, anchor-of-other-ledger, anchor-of-other-run, anchor-of-other-time |
| JNL-45 | vector |  | `journal/index.json`: changed-evidence, forged-evidence |
| JNL-46 | vector | `evidence_missing`, `evidence_mismatch` | `journal/index.json`: dropped-evidence, extra-evidence, evidence-line-twice, evidence-named-twice, evidence-of-other-ledger, evidence-of-other-run, evidence-of-other-package, evidence-of-later, evidence-of-other-command; case D14a |
| JNL-48 | vector | `contract_mismatch` | `journal/index.json`: capital-inside, other-contract, question-for-other-role |
| JNL-47 | case |  | case IR-101; case IR-103 |
| JNL-50 | case |  | case JNL-50; `crates/mandate-ledger/tests/ledger.rs`: an_erasure_leaves_no_old_byte_in_the_files; `crates/mandate-engine/tests/runs.rs`: a_value_that_two_runs_cite_is_kept_until_it_is_due_in_both, a_value_that_an_open_run_cites_waits_for_its_end |
| JNL-54 | case |  | case JNL-54 |
| JNL-51 | vector | `run_order` | `journal/index.json`: erased-in-no-order, erased-before-end, erased-of-another, erased-own-card |
| JNL-52 | vector | `erasure_unauthorized` | `journal/index.json`: erased, erased-by-retention, erased-more, retention-early, erased-without-decision, erased-without-card, retention-with-decision, retention-with-card, retention-with-origin, retention-without-days |
| JNL-53 | case |  | case JNL-50; case JNL-53 |
| JNL-60 | vector | `not_canonical`, `syntax`, `shape` | `journal/index.json`: white-space, repeated-name, no-last-line-end, broken-utf8, unknown-member, missing-member, bad-time, not-json, too-deep, number-with-fraction, half-character, value-with-bytes; `crates/verify-journal/tests/journal.rs`: a_line_over_16_mib_is_unreadable |
| JNL-61 | vector | `line_order`, `count_mismatch` | `journal/index.json`: wrong-count, wrong-line-order, no-header, two-headers, no-package, anchors-out-of-order, decisions-out-of-order, evidence-out-of-order, payloads-out-of-order, decision-line-twice |
| JNL-62 | vector | `seal_missing`, `seal_invalid`, `unknown_key` | `journal/index.json`: changed-byte, cut-tail, foreign-seal, seal-of-other-length, seal-of-other-ledger, seal-of-other-run; case D22 |
| JNL-63 | vector | `shape` | `journal/index.json`: withheld, payload-back, withheld-with-value, withheld-with-bytes, value-with-bytes |
| JNL-64 | vector | `payload_missing`, `payload_unreferenced`, `erasure_unrecorded` | `journal/index.json`: missing-payload, extra-payload, quiet-erasure, note-payload-missing; case D22 |
| JNL-65 | vector |  | `journal/index.json`: other-package, other-package-shape, other-binding, other-program |
| JNL-68 | vector | `workflow_mismatch`, `assurance_loosened` | `journal/index.json`: other-owner, assurance-loosened, assurance-stricter, limits-over-budget, limit-left-out, old-name-inside, two-workflows, other-workflow |
| JNL-66 | vector | `decision_missing`, `decision_unreferenced` | `journal/index.json`: dropped-decision, extra-decision, changed-decision-id; case D22 |
| JNL-67 | case |  | case JNL-67 |
| JNL-70 | case |  | case JNL-70 |
| JNL-71 | vector |  | `journal/index.json`: changed-byte, changed-hash, changed-and-chained, odd-request-and-forged-evidence |
| JNL-72 | vector |  | `journal/index.json`: full, changed-byte, not-json, unknown-feature |
| JNL-73 | vector |  | `journal/index.json`: full, hard, dry-run, unfinished, erased, withheld, outcome-never-known, possible-charge-at-end, unused-decision, cost-of-withheld-request; case D21 |
| JNL-74 | vector |  | `journal/index.json`: other-export-format, old-export |
| JNL-75 | case |  | `crates/verify-journal/tests/journal.rs`: the_verifier_shares_no_code_with_the_compiler_or_the_runtime |
