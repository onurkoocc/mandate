# Canonical values and digests, 1.0

Every 1.0 document (program, lock, decision, journal) is read, written and
hashed by the rules on this page. The other pages add only their own shapes.

Status: draft. The format is permanent once the project owner approves it.

Files: [`canonical.schema.json`](canonical.schema.json),
[`currencies.json`](currencies.json), vectors in `vectors/v1/canonical/`.

## How rules are written

A rule has a number that is never given to another rule. The word after the
number says who proves it:

- `vector`: the stored vectors hold a case for it;
- `case`: a conformance case proves it, because it needs a compiler or a run.

A name in code type after "refused as" is the reason a refusal carries. An
input with several faults may be refused for any one of them; each refused
vector has one fault.

## Reading

- **CAN-1** (vector). The bytes MUST be valid UTF-8 without a byte order mark.
  Anything else is refused as `invalid_utf8` or `byte_order_mark`. A reader
  never repairs a byte.
- **CAN-2** (vector). The bytes MUST hold exactly one JSON value (RFC 8259),
  with only JSON white space around it. Anything else is refused as `syntax`.
- **CAN-3** (vector). An object MUST NOT hold the same name twice. Names are
  compared after their escapes are read. Refused as `duplicate_name`.
- **CAN-4** (vector). A string or a name MUST NOT hold a lone UTF-16
  surrogate. Refused as `lone_surrogate`.
- **CAN-5** (vector). A number MUST be written as an integer: no fraction, no
  exponent, no `-0`. Refused as `number_form`.
- **CAN-6** (vector). A number MUST lie within ±(2^53 − 1). Refused as
  `number_range`.
- **CAN-7** (vector). The outermost value is at depth 1 and a value inside an
  array or an object is one deeper. A value deeper than 64 MUST be refused as
  `depth`. What travels inside other documents (a program, the portable part, a
  payload value) MUST NOT be deeper than 60, counted from itself, so that it
  still fits there.
- **CAN-8** (vector). A document MUST be refused when it holds a member that
  its format does not define, as `unknown_field` with the member's name, and
  when it lacks a member that its format requires, as `missing_field`. Any
  other difference from the shape in the format's schema is `wrong_shape`,
  unless a rule gives it a name of its own; decisions and exports say `shape`
  (DEC-3, JNL-60). No member is optional reading: a reader that does not know
  a member never skips it.
- **CAN-9** (vector). The `format` member MUST be the exact name the reader
  expects. Any other name is refused as `unsupported_format` with the name.

## Writing

- **CAN-10** (vector). Canonical text is the RFC 8785 (JCS) form: no white
  space, members sorted by the UTF-16 code units of their names, integers in
  shortest decimal form.
- **CAN-11** (vector). In a string only these are escaped: `"` and `\` with a
  backslash; U+0008, U+0009, U+000A, U+000C and U+000D as `\b`, `\t`, `\n`,
  `\f`, `\r`; every other character below U+0020 as `\u00xx` in lower case.
- **CAN-12** (vector). Text is kept as it was given. No Unicode normalization
  is applied.
- **CAN-13** (vector). Where a format says that its bytes are canonical, a
  reader MUST refuse bytes that differ from the canonical text of the value
  they hold, as `not_canonical`.

## Values

A value of the language is written in one way only. An object with a member
name that starts with `$` is a tagged value; every other object is a record.

| Type | Written as |
|---|---|
| `Bool` | `true`, `false` |
| `Int` | a JSON number |
| `Text` | a JSON string |
| `Dec` | `{"$dec":"0.5"}` |
| `Money` | `{"$currency":"TRY","$money":"750.5"}` |
| `Currency` | `{"$currency":"TRY"}` |
| `Date` | `{"$date":"2026-12-31"}` |
| `Month` | `{"$month":"2026-12"}` |
| enum value | `{"$enum":"Choice.pay"}` |
| `Option` | `null` for `None`, `{"$some":v}` for `Some(v)` |
| `List`, `Table` | a JSON array |
| record | a JSON object with every field |
| row with an origin | `{"$row":{…},"$source":[origin, …]}` |
| `SourceRef` | `{"$source":[origin, …]}` |
| model output not yet accepted | `{"$inferred":v}` |
| `Receipt` | `{"$receipt":{"bytes":n,"digest":"sha256:…","file":"…","output":"…"}}` |

- **CAN-20** (vector). A tagged value MUST have exactly the members of one row
  of the table. An unknown name that starts with `$` is refused as
  `unknown_tag`; a known one in a wrong shape as `tag_shape`.
- **CAN-21** (vector). A field name of a record MUST match
  `[a-z][A-Za-z0-9_]{0,63}`. Refused as `field_name`.
- **CAN-22** (vector). Decimal text MUST be the shortest form: an optional
  `-`, digits without a leading zero, and a fraction only if it does not end
  in `0`. There is no exponent, no `+` and no negative zero. So `0.5`, `-12`
  and `0` are canonical; `0.50`, `00.5`, `.5`, `2.0` and `-0` are refused as
  `decimal_form`.
- **CAN-23** (vector). A `Dec` MUST have at most 18 digits after the point,
  refused as `decimal_scale`, and its digits read without the point MUST NOT
  exceed 2^127 − 1, refused as `decimal_range`.
- **CAN-24** (vector). The amount of a `Money` is decimal text under CAN-22 and
  CAN-23, and MUST NOT have more digits after the point than
  `currencies.json` gives its currency. Refused as `money_scale`.
- **CAN-25** (vector). A currency MUST be a code of `currencies.json`. Refused
  as `currency`. The table is part of language 1.0 and never changes.
- **CAN-26** (vector). A date is `YYYY-MM-DD` in the proleptic Gregorian
  calendar, from year 0001 to 9999, and MUST exist. A month is `YYYY-MM`.
  Refused as `date` or `month`.
- **CAN-27** (vector). An origin is `{"input","name"}` with optional `part`
  and `row`: the program's input, the file's name inside it, the sheet or
  other part, and the row counted from 1 as the file shows it. A list of
  origins MUST NOT be empty and MUST NOT hold one origin twice; its order is
  that of first use. Refused as `origin`.
- **CAN-28** (vector). `$row` MUST hold a record, and `$inferred` MUST NOT hold
  another `$inferred`. Refused as `tag_shape`.
- **CAN-29** (vector). A point in time in a document is the text
  `YYYY-MM-DDTHH:MM:SS.mmmZ`, always UTC, always three digits of
  milliseconds, without leap seconds. Its date is one of CAN-26, so its year is
  0001 to 9999. Refused as `time`. It is not a value of the language.

Two values of one type are equal when their canonical texts are equal, after
the origins of rows are left out. An `Int` that meets a `Dec` is widened first.

These rules hold for values of the language. A member that a format defines
itself, such as limits by currency code, has the shape of that format's schema.

## Numbers from outside

A model, an adapter or a file may send a JSON number with a fraction.

- **CAN-30** (vector). The gate MUST turn such a number into a `Dec` from its
  written digits. It never passes through a binary floating point number.
  `1.50` gives `1.5`, `1e3` gives `1000`, `-0.0` gives `0`.
- **CAN-31** (vector). A number that CAN-23 cannot hold MUST be refused as
  `decimal_scale` or `decimal_range`, never rounded, and without work that
  grows with the size of its exponent.
- **CAN-32** (vector). Where an `Int` is expected, the number MUST be whole,
  or it is refused as `not_whole`, and within CAN-6.
- **CAN-33** (vector). An object from outside MUST NOT hold a name that starts
  with `$`. Refused as `reserved_name`. So outside data can never pose as a
  tagged value.

## Digests

- **CAN-40** (vector). The digest of a document is
  `"sha256:" + hex(SHA-256(format + "\n" + JCS(document)))`, where `format` is
  the document's own `format` member and `hex` is lower case. The name is
  hashed twice on purpose: no other kind of document can have the same bytes.
- **CAN-41** (vector). The digest of raw bytes (a file, an adapter's binary, a
  key) is `"sha256:" + hex(SHA-256(bytes))`. The page of each format says
  which members are raw digests.
- **CAN-42** (vector). A digest MUST be `sha256:` and 64 lower case hex
  digits. Refused as `digest`.
- **CAN-43** (vector). A salted commitment to a value is the digest of
  `{"format":"mandate/commitment/1.0","of":purpose,"salt":salt,"value":value}`.
  `purpose` matches `[a-z][a-z0-9_]*`. `salt` is 64 lower case hex digits
  from 32 bytes of the system's secure random source, new for each
  commitment.
- **CAN-44** (case). A value that may be personal MUST enter a journal or a
  decision only as a salted commitment, never as a plain digest. The one
  exception is the key of an operation (JNL-13), whose limit is stated there.

A format name is `mandate/<name>/1.0`. One name has one meaning. These pages
give them out:

| Name | Page |
|---|---|
| `program`, `definition` | [`ir.md`](ir.md) |
| `portable`, `package`, `library`, `adapter`, `binding`, `tariff`, `preparer`, `source`, `sample` | [`lock.md`](lock.md) |
| `commitment`, `currencies` | this page |
| `revocation` | reserved, no reader yet |

The decision and journal pages list their own names.

## Signatures

- **CAN-50** (vector). What a signature covers is a document called its
  statement. The signed bytes are `format + "\n" + JCS(statement)`, the bytes
  that CAN-40 hashes.
- **CAN-51** (vector). Binary data in a document is base64url without padding
  (RFC 4648), and unused bits MUST be zero. Refused as `base64url`.
- **CAN-52** (vector). A public key travels as its SPKI DER bytes. Its key id
  is their raw digest.
- **CAN-53** (vector). `ed25519` is RFC 8032 Ed25519 over the signed bytes,
  with a 44 byte SPKI key and a 64 byte signature. A verifier MUST refuse a
  signature whose `S` is not below the group order. A failure is
  `signature_invalid`.
- **CAN-55** (vector). Two correct verifiers MUST agree on every Ed25519
  signature, so the strict form is the only one. The public key and `R` MUST be
  canonical encodings of points (`y` below 2^255 − 19, no sign on `x` = 0) that
  are not of small order. The equation is `[S]B = R + [k]A`, without the
  cofactor. Refused as `signature_invalid`. This holds for every signature with
  an Ed25519 key, WebAuthn included.
- **CAN-54** (case). A signature's bytes MUST NOT serve as an identity or as a
  key of uniqueness, because one statement can have several valid signatures.
