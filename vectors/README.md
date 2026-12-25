# Vectors

What the retired TypeScript reference compiler's strict reader, canonical text
and hashes gave, for another implementation to match byte for byte. They were
written by its `test/vectors.test.ts`, are frozen, and are read by the Rust
tests in `crates/mandate-ir/tests/vectors.rs`.

The other directories here (`schema/`, `diagnostics/`, `diff/`, `corpus/`,
`syntax.json`, `spans/`, `programs/`, `codes.json` and `authority/`) and the
golden file (`vectors/golden/outputs.json`) are read in the same way, each by
the Rust test that its section names. Together they define what "the same
diagnostics" means for the Rust compiler, and the last section, "Where the
Rust compiler is not held to the TypeScript", lists what they do not reach.

Other things here were never the TypeScript's: `golden/0.6.json` and
`diagnostics-0.6/`, which the Rust compiler writes about language 0.6, which
only it reads ("The gates of 0.6" below), and `golden/0.7.json`,
`diagnostics-0.7/` and `attention-0.7/`, the same for language 0.7 ("The gates of 0.7"), and
`golden/0.8.json` and `diagnostics-0.8/`, the same for language 0.8 ("The gates of 0.8").

This is stored test data. What the TypeScript reference compiler wrote is
frozen: nothing writes it again, and the Rust tests named in each section read
it. The Rust compiler's own files are written again only on purpose, with
`MANDATE_UPDATE_0_6=1` or `MANDATE_UPDATE_0_7=1`.

They are not conformance cases (`conformance/`): a case states a rule and
is checked against the spec; a vector records what the reference
implementation does, down to the message text and the column.

`v1/` holds the vectors of language and formats 1.0. They have nothing to do with
the TypeScript compiler, and their rules are the pages of `spec/v1/` ("v1/" below).

## Frozen at the tag ts-reference-final

The TypeScript reference compiler (`compiler/`, the package
`@mandate/compiler`) was retired at the tag `ts-reference-final`, the last
commit that holds it. Everything here that it wrote is frozen since: the files
are what it gave at that tag, and nothing writes them again. The Rust compiler
is held to them as before. That is `reader.json`, `jcs.json`, `hash.json`,
`codes.json`, `authority/`, `mcp/`, `programs/`, `schema/`, `diagnostics/`,
`syntax.json`, `spans/`, `diff/`, `corpus/` and `golden/outputs.json`, and,
outside this directory, the `expected.json` of the Rust crates' test data
(`crates/*/tests/*/`). The scripts that wrote some of them from the built reference
(`scripts/{acs,authority,caps,codes,doors,front,json-doors,lock,mcp,static,views}-vectors.mjs`)
went with it, and so did the checks that compared a committed file with what the
reference gave now: the reference's own tests, the step of CI that ran those
scripts again, and the `parity` job, which compared the golden output texts of
the two compilers. The check that `corpus/` holds exactly the calls of the
reference's test suite ends with the tag too; what stays checked of the corpus
is in "corpus/" below. Where a section below names a file under `compiler/`,
`MANDATE_UPDATE_VECTORS=1 npm test` or a generator script of that list, it
names it as it was at the tag.

Still written now, each by the command its section names, and checked fresh:

- by the Rust compiler: `golden/0.6.json`, `diagnostics-0.6/` and the other
  files of language 0.6 (`MANDATE_UPDATE_0_6=1`, "The gates of 0.6"), and
  `golden/0.7.json`, `diagnostics-0.7/`, `attention-0.7/` and the other files
  of 0.7 (`MANDATE_UPDATE_0_7=1`, "The gates of 0.7"), and `golden/0.8.json` and
  `diagnostics-0.8/` (`MANDATE_UPDATE_0_8=1`, "The gates of 0.8");
- from the built runtime: the digests of connector tools
  (`node scripts/tool-digest-vectors.mjs`), the one `scripts/*-vectors.mjs`
  there is; CI runs it and fails when the tree changes. `mcp/` is not
  among them: the TypeScript MCP server that wrote it was removed in release
  1.0, and its conversations are frozen.

Every file is ASCII strict JSON within the reader's limits, so any
implementation's reader can read it: characters from U+007F up are written
as `\u` escapes. An input that needs a carriage return, a control
character or a byte order mark carries it in a JSON string, never as a raw
byte in the file.

## reader.json

`{ "format": "mandate/vectors/reader/0.1", "vectors": [ … ] }`. Each vector
has a `name` and exactly one input:

- `input`: the text;
- `input_parts`: `[[text, count], …]`, each text repeated `count` times and
  joined, for inputs too large to write out;
- `input_bytes`: `[[hex, count], …]`, bytes in the same way. They are
  decoded as `readFileSync(file, "utf8")` decodes a file: a byte order mark
  is kept, and each ill-formed UTF-8 sequence becomes U+FFFD.

Then `"ok": true` with the value's `canonical` text (or, when it is longer
than 4096 characters, `canonical_sha256`, the hex SHA-256 of its UTF-8) and
`spans`, each value's `[startLine, startCol, endLine, endCol]` by JSON
Pointer; or `"ok": false` with `diagnostics`, as the compiler writes them
(`code`, `severity`, `message`, `at`, `docs`, `facts`). Columns count UTF-16
code units. Compare spans and diagnostics as values, not by member order.

The TypeScript reader quotes the character it found as one UTF-16 code
unit. Where that is half of a surrogate pair (an unexpected character
outside the Basic Multilingual Plane), its message holds a lone surrogate,
which no vector can carry; there is no such vector. The Rust reader writes
U+FFFD there.

## jcs.json

`{ "format": "mandate/vectors/jcs/0.1", "vectors": [ { "name", "input",
"canonical" } ] }`. `input` is read by the strict reader; `canonical` is its
canonical text.

## hash.json

`{ "format": "mandate/vectors/hash/0.1", "domain", "program", "package" }`:

- `domain`: `{ domain, version, input, hash }`, the domain hash of the value
  `input` reads to;
- `program`: `{ name, input, program, defs }`, the program's hashes, `defs`
  as `[[name, hash], …]` in the order they are computed (UTF-16 order of the
  names);
- `package`: `{ name, program_hash, lock, hash }`, `lock` being the lock as a
  package carries it, as text.

## codes.json

`{ "format": "mandate/vectors/codes/0.1", "codes": [ { "code", "title",
"explain" } ] }`: the table of diagnostic codes of the TypeScript compiler
(`CODES` in `compiler/src/codes.ts`, what `mandate explain` prints), in the
table's order, with the code as diagnostics carry it (`MDT-E0103`). It was
written from the reference compiler and is frozen ("Frozen at the tag
ts-reference-final"), and read by the test `codes` in
`crates/mandate-ir/tests/vectors.rs`.

The table of the Rust compiler is `crates/mandate-ir/src/codes.rs`, a constant
with one row for each code and the compiler that is the reference for it. The
test holds the rows whose reference is the TypeScript to this file: the same
codes, in the same order, with the same texts. A row whose reference is Rust (a
code added in language 0.6 or later, which the TypeScript compiler, frozen at
0.5, does not have) is not compared, and is not in this file; the test fails if
it is. There are 23 such rows, E1602, E1603 and E1604 (spec/library.md "The
0.6 surface"), E1401 to E1408 ("Connectors"), E1504 to E1508 ("`human.review`
and waivers") and E1301 to E1307 ("Patterns"), after every row of the TypeScript's (a unit test of `codes.rs`
holds that order, so the TypeScript's rows stay a prefix of the table). Each is
held instead by a conformance case of 0.6 that expects it, by its row in
`spec/diagnostics.md`, and by `crates/mandate-check/tests/language_0_6.rs`,
which holds what the `explain` door answers for it. The `codes` door gives the
whole table, so its stored call is compared without these rows (`rust_only`,
"What they do not reach" below).

## mcp/

What the TypeScript MCP server (`serveStdio` of `bridge/src/mcp.ts`, the
server of the Node command line's `mandate mcp` until it was removed in
release 1.0) wrote on its standard output for each of a set of recorded
conversations, byte for byte, so that the Rust server (`mandate mcp` of
`crates/mandate-cli`, spec/attention.md "The MCP server"), natively and
through the Node command, is held to it. Each file is one conversation, `{ "format":
"mandate/vectors/mcp/0.1", name, about, args, input, output, tools_list }`:

- `args`: the arguments after `mandate`, the modules the server is started
  with among them (`--module <file>`, a path from the repository root);
- `input`: the bytes of standard input as parts, each `{ line }` (a text and a
  line feed), `{ text }`, `{ hex }` (bytes, for those that are not UTF-8) or `{
  repeat, count }` (a text that many times, for a line too long to write out);
- `output`: what the server wrote, one element a line without its line feed;
  a line longer than 64 KiB is `{ sha256, bytes }`, `sha256:` and the hex
  SHA-256 of its UTF-8, and its length;
- `tools_list`: the index of each output line that answers `tools/list`.

They were written by `node scripts/mcp-vectors.mjs` from the built bridge
while the TypeScript server existed; they are frozen, and are read by
`crates/mandate-cli/tests/mcp.rs` (in memory, whole and in reads of one byte
or 4093), `crates/mandate-cli/tests/mcp_process.rs` (through the executable)
and `bridge/test/mcp-replay.test.ts` (through the Node command). The conversations cover
both protocol eras, every tool with a
passing and a failing program of 0.5, 0.6 and 0.7, each view of 0.6, each
message limit, how lines are split and skipped, what `JSON.parse` and
`JSON.stringify` do to numbers, names given twice, array-index names and lone
surrogates, `String` of an object with its own `toString` (which throws), lines
of long names above many values (`long-names`, answered in time proportional
to the line), a call's module of a server module's name, and the failures of a
door in the bridge's words.

The files of `mcp/` come in two kinds. Those without a `language` member (every
conversation of 0.1 to 0.6) were recorded from the TypeScript server serving the frozen tool
list, which the Rust server, that serves 0.7 alone, does not: for the lines of
`tools_list` the Rust line must be the recorded line with the list of 0.7 (the door's
`tools` for `mandate/0.7`, as it writes them) in the place of the frozen list (the door's
for `mandate/0.6`), which is so because the TypeScript server's list for those languages was
the door's frozen list (a test of the TypeScript server held it, byte for byte, for each
of `mandate/0.1` to `mandate/0.6`; the door still holds the frozen list,
`crates/mandate-check/tests/mcp_tools.rs`). The files whose `language` is `mandate/0.7` (`tools-0.7`, `check-libraries-0.7`, `project-views-0.7`, `project-card-0.7`,
`project-attention-0.7`, `pinned-patterns-0.7`, `spec-0.7`, `caps-and-patch-0.7` and the
authoring session `authoring-0.7`) were recorded from the TypeScript server serving `mandate/0.7`,
whose `tools/list` is the door's list, and the Rust server answers every line of them as
it is, `tools_list` among them. They hold what 0.7 adds to the tools: the `libraries` of
`check`, `project`, `caps_of` and `apply_patch`, the `lock` of `caps_of` and `apply_patch`,
the card, the attention view (of one workflow and of every workflow), the sections
`patterns` and `attention`, the message for a view that is not one, which names the views
of 0.7, and the version of `std.patterns` the lock pins (`pinned-patterns-0.7`: 1.0.0's
expansion with the lock, 2.0.0's without it). `authoring-0.7` is the session an agent has:
a draft with `asks: 1` is checked (E1906), the code is explained, the budget is patched,
the result is checked, and the card and the attention view are read; no tool signs, approves
or promotes (`tools-0.7` calls `sign`, `approve`, `approve_envelope`, `decide`, `promote`
and `run`: each is an unknown tool). `tests/mcp.rs` holds the Rust server's own tests of
the same.

The `section` of `mandate.spec` is found as the text it is: the Rust server
compares it with each heading, and makes no regular expression of it. The
TypeScript reference compiler's server made one and escaped only `.`, so that
there `(` was an Internal error, `\d` or `4+` another section, and a section of
more than 32 765 UTF-16 code units an expression too large; the conversations
hold the text rule only.

What the server does differently natively and through the Node command, stated:

- Through the Node command the server runs in a WebAssembly module with a ceiling of
  256 MiB of memory: a call that needs more is the Internal error
  `the Rust compiler failed on <door> (out_of_memory): …`. The native server
  has no such ceiling, and answers the call. A check of a 1 MB JSON source of
  500 000 numbers nested 60 deep is one (its table of spans, a pointer for each
  number, passes the ceiling). It is not among the conversations.
- The host also stops an answer of more than 64 MiB
  (`output_too_large`); the native server counts the answer the module would
  write and fails the same way (`tools.rs`, `answer_cap`), but no call is known
  that reaches 64 MiB of answer before 256 MiB of memory.
- A native stack overflow or allocation failure ends the process, where the
  module's is the Internal error `stack_exhausted` or `out_of_memory`; a panic
  of a door is caught and answered as the module's trap, and says nothing on
  standard error (a panic of the server's own code is not caught, and says
  where it is).
- No conversation holds a real panic of a door or an answer of more than 64
  MiB: no call is known that makes either. Their answers are held by the unit
  tests of `crates/mandate-cli/src/mcp/` alone.

## authority/

`authority/cases.json` is `{ "format": "mandate/vectors/authority/0.1",
"generator", "seed", "counts", "cases": [ { "fn", "input", "output" } ] }`, one
case a line (in a directory of its own, because the reference's test held the files
at the top of `vectors/` to the ones it wrote): generated cases of
the four run-time authority decisions of `bridge/src/authority.ts` as it was at the
tag (`grant`, `narrow`, `mapScopes`, `inFlightOverlap`), each an input of the function and
the output the built TypeScript gave for it (read back from its JSON text).
`counts` is how many cases of each function end in each kind of result: the
member names of the result object (`available`, `granted`, `refused`; `caps`,
`partial`, `notText`, `refused`; `items,writes`, `partial`, `refused`), and for
`inFlightOverlap` `clear` or `refused`. It was written by `node
scripts/authority-vectors.mjs` from the built bridge while its authority decisions
were TypeScript (`bridge/src/authority.ts`, retired with the reference compiler)
and is frozen ("Frozen at the tag ts-reference-final"), and read by
`crates/mandate-check/tests/authority.rs`, which gives each input to the JSON
door of its function (`grant`, `narrow`, `map_scopes`, `in_flight_overlap`, as
`{ input }`), twice, and holds its output to the recorded one, as a JSON value
and as text, and the counts to the cases. The same test holds the doors to the
recorded cases of `bridge/test/authority-cases.json`, read where they are (the
retired TypeScript was held to the same file).

The cases came from a generator in that script, seeded with the `seed` written
here, which read no clock and no `Math.random`, so the file was the same each
time. It was aimed at where a port goes wrong: scopes made of a small alphabet of
path segments (`.`, `..`, empty segments, trailing slashes, relative paths,
non-ASCII and astral characters, `\`, `:` and NUL), so that containment and
overlap happen; every kind of capability, with and without each member, unknown
members, member orders of their own, and `write`, `maxClass`, `name` and `tier`
given values that are falsy, empty or not booleans; capabilities derived from
what the context holds, so that a fair share lie inside it; layered `given` and
`handed`; remote and local agents; granted lists long enough to exercise the
stable sort with equal keys (three of 64 members or more), with keys that differ
only by an escape, by UTF-16 code unit against code point, or by an empty scope;
narrowing arguments of every JSON type at every position; maps with `par` 1 and
above; and sub-programs whose command the map's path starts with (left out),
equals, or extends without a `/`. The script failed when a kind of result was
under 5% of its function's cases, when no granted list had 64 members, or when
the file passed 1,000,000 bytes; it printed the counts, and finer ones (which
refusal, how long a granted list).

Every input is inside the contract that `bridge/src/authority.ts` stated and its
code read (at the tag `ts-reference-final`): a `write` that is not a boolean is read by truthiness there, so the
cases have some (never `null`, which the doors refuse). What the doors answer
outside the contract (`bad_input`: a member left out, `null` where a member is
absent or has a type, a member of another JSON type) is held by
`crates/mandate-check/tests/json_doors.rs`, not here.

## programs/

One file per program the golden file (`vectors/golden/outputs.json`)
pins, named after its path with `/` as `.`:
`{ format: "mandate/vectors/program/0.1", source, kind, language,
canonical, hashes: { program, defs }, lock?, package?, ir }`. `ir` is the
program's IR in the compiler's member order; `canonical` is its canonical
text. Where the program has a lock, `lock` is that lock as a package
carries it (without its `lock` field) and `package` the package hash. A
program's lock is `<name>.lock.json` beside it when that exists
(`reach.mdt` has `reach.lock.json`), else `mandate.lock.json` beside it.

## schema/

What the schema validation of the compiler gives for invalid input, for a
validator that does not use Ajv to give the same raw errors in the same order
and then the same diagnostics. They were written by
`compiler/test/schema-vectors.test.ts` (with `schema-vector-*.ts` beside it)
until the tag `ts-reference-final`, and are frozen since. The test also failed when a keyword of
`spec/ir.schema.json` or `spec/lock.schema.json` has fewer than two cases with a
raw error of that keyword, when an entry of `$defs` has none raised in it, when
a row of the `SINCE` tables of `compiler/src/ir/validate.ts` has no gate case,
and when a behaviour of `schemaDiagnostics` listed below has fewer than three
cases that show it. The files are within the limits of the reader (under 900
KB, integers only, no lone surrogate); a case carries its input as text, since
spans depend on the text.

**Raw error** (`raw_errors`): Ajv's error object as `{ instancePath,
schemaPath, keyword, params, message }` and, where Ajv sets it, `propertyName`
(see below). `params` are Ajv's, whose numbers are all integers.

### ir-invalid-N.json

`{ "format": "mandate/vectors/schema/ir-invalid/0.1", "part": N, "parts": M,
"cases": [ … ] }`. The cases are in one order across the parts (a file stays
under 800 KB, so there may be more than one). A case:

- `name`: unique;
- `base`: which program it was made from (see below);
- `pretty`: the `input` is `JSON.stringify(v, null, 2)` (spans over several
  lines) or compact (one line);
- `input`: the text given to `load(text, "json")`;
- `schema_consulted`: whether `validateIr` runs the schema on it at all. It does
  not for a document that is not a JSON object (E0104 at `""`) or whose
  `language` is missing or not one of the five versions (E0103 at `/language`,
  with `facts: { expected, found }`). For such a case `raw_errors` is what the
  schema validator says if it is run on the value anyway, and `diagnostics` does
  not use it;
- `raw_errors`: the errors of the validator of `validateIr` for the value that
  `input` reads to, in Ajv's order, before anything is dropped;
- `shows`: which of the behaviours below the case shows (empty when it does
  not consult the schema), found by `behavioursOf` in
  `schema-vector-support.ts`;
- `diagnostics`: all of what `load(input, "json").diagnostics` returns, in
  order: `code`, `severity`, `message`, `at` (`path` and `span`, `[startLine,
  startCol, endLine, endCol]`, 1-based, columns in UTF-16 code units, end
  exclusive), `docs` and `facts`. A schema diagnostic is E0104 with `facts: {
  keyword, schema_path }`; a case may also hold E0104 of the version gates when
  its edit made one.

The bases are definitions of the programs the golden file pins (taken from
their source and wrapped as `{ language, module: "vectors.base", version:
"0.1", defs }`, in the language of the program they come from) and a few
written for the forms no golden program uses (`set`, `spawn`, `await`, `try`,
`block`, `run`, `generics`, `pub`, agent `remote`, `loop`, `progress`, `model`,
workflow `ensures`). Each case is a base with one or more edits at JSON
Pointers: remove a member, add an unknown member, put a value of another type,
break an `enum`, `const`, `pattern`, `minimum`, `maximum`, `minLength`,
`minItems`, `uniqueItems`, `minProperties` or `propertyNames`, give an unknown or
missing `op`, `kind`, `p` or `by`. The name of a case says the edit. The test
asserts that the bases hold every definition kind, expression, statement, type
form, pattern, verifier, tier and read source of the schema.

Cases that exist to show one thing carry its name:

- the order of the raw errors: "properties are checked in the order of the
  schema, not of the document", "the items of an array are checked by index",
  "the values of a map are checked in the order of the document", and the three
  cases of names that are array indices (below) or `__proto__`;
- `drops_shallower`, `keeps_at_max_depth`, `additional_depth`,
  `removes_duplicates`, `same_path_order`, `sort_not_code_point`,
  `sort_not_locale`: the behaviours of `schemaDiagnostics`. The test lists, in
  `BEHAVIOUR_CASES`, three or four cases for each, and checks that each shows
  it; many other cases do, and say so in `shows`.

### How the diagnostics follow from the raw errors (`schemaDiagnostics`)

1. Drop the errors with keyword `oneOf` or `if`.
2. `depth(e)` is the number of parts of `instancePath` split at `/` (so `""` is
   1 and `"/a"` is 2), plus 1 for an `additionalProperties` error.
3. Visit the errors in order of falling depth (a stable sort, so equal depths keep
   Ajv's order). An error is dropped when some other error has an
   `instancePath` that starts with its own `instancePath` followed by `/` and its
   depth is less than the greatest depth of all. (The root path `""` has every
   other path below it.) That is `drops_shallower`; an error that has one below
   it and is as deep as the deepest is kept (`keeps_at_max_depth`), which is
   what the extra level of `additionalProperties` (`additional_depth`) decides
   in the cases that show it.
4. The message and path: `additionalProperties` writes the path
   `instancePath + "/" + token(additionalProperty)` (`~` is `~0`, `/` is `~1`) and
   `Unknown field "<name>". The IR schema is closed; unknown fields are
   rejected, not ignored.`; `required`, `Missing required field "<name>".`;
   `const` and `enum`, `Value must be one of <JSON of each allowed value,
   joined by ", ">.`; `pattern`, `Value does not match <pattern> (names are
   ASCII identifiers).`; `discriminator`, `Unknown or missing tag: <Ajv's
   message>.`; every other keyword, `Schema violation: <Ajv's message>.`.
5. An error whose `path|message` was already given is dropped
   (`removes_duplicates`), the first in the visiting order staying.
6. The diagnostics are sorted by `at.path`, by UTF-16 code units, stably
   (`same_path_order`: equal paths keep the order of step 3; the cases
   `sort_not_code_point` and `sort_not_locale` are those in which that order
   differs from a code point order and from a case-insensitive one).
   `at.span` is the span of the nearest path that has one (the path itself for
   an unknown member is that of its value).
7. Each is E0104 with `facts: { keyword, schema_path: e.schemaPath }`.

Version gates (below) add their E0104 after these, and E0105 for the number of
definitions; the schema is not consulted (and these are all the diagnostics)
for a document that is not an object or has no known language.

### What Ajv does that a port must copy

The validator is `new Ajv2020({ allErrors: true, discriminator: true, strict:
true, strictRequired: false })` (Ajv 8.20.0; draft 2020-12; no formats; no
coercion, defaults or `verbose`) compiled from `spec/ir.schema.json`; the one
of the lock is `new Ajv2020({ allErrors: true, strict: true })` from
`spec/lock.schema.json`. `irSchemaErrors` (`compiler/src/ir/validate.ts`) and
`lockSchemaErrors` (`compiler/src/lock.ts`) return the errors of those same
instances, and exist for these vectors. The value is the one the strict reader
builds: a JS object with no prototype, so a member named `__proto__` is a name
like any other, and the names that are array indices (`"2"`, `"10"`) are visited
first in numeric order, then the others in the order written.

- **Order of evaluation of one schema**, from `ajv.RULES`: (1) `type`, when it is
  `integer`, `boolean` or `null`, at once; (2) `const`, `enum`, `not`, `anyOf`,
  `oneOf`, `allOf`, `if`; (3) for a number `maximum`, `minimum`; (4) for a
  string `maxLength`, `minLength`, `pattern`; (5) for an array `maxItems`,
  `minItems`, `items` (index order), then `uniqueItems`; (6) for an object
  `maxProperties`, `minProperties`, `required` (one error for each missing
  name, in the order of the `required` list), `propertyNames` (for each name in
  the visiting order of the document, the errors of its subschema, then one
  `propertyNames` error), `additionalProperties` (one error for each name
  that is not in `properties`, in the visiting order of the document),
  `properties` (in the order of the schema's `properties`), `discriminator`.
  A keyword of a group is skipped when the value is not of the group's type,
  and then the `type` error of a schema of one type is given at the end of
  that group (`string`, `array`, `object`, `number`). (This is from Ajv's
  code: no schema here has a keyword of group (2) beside a `type` of a group,
  so no vector shows where that `type` error falls among them.)
- **`oneOf` without a discriminator** (`TypeExpr`, `TemplatePart`, `Verifier`,
  `ReadSource.query`): the errors of branch 0, 1, … in order (their
  `schemaPath` is `#/oneOf/<i>/…`), then one `oneOf` error with `params:
  { passingSchemas: null }`. The branches are closed and tell themselves
  apart by a required member, so no value passes two.
- **A discriminator** (`Def` by `kind`, `Expr` and `Stmt` by `op`, `Pattern` by
  `p`, `Tier` by `by`): the `oneOf` keyword is not run. The branch whose tag
  member is the value is run and its errors are written `#/oneOf/<i>/…`. When the
  tag is not a string the error has `params: { error: "tag", tag: "<name>",
  tagValue: <the value> }` (`tagValue` is left out when the member is missing,
  so a missing tag gives a `required` error and then a `discriminator` error);
  when no branch has the value, `params: { error: "mapping", tag, tagValue }`.
  Messages: `tag "<name>" must be string`, `value of tag "<name>" must be in
  oneOf`. A value that is not an object gives only the `type` error.
- **`schemaPath`**: Ajv inlines a `$ref` whose target has no `$ref` in it (here
  `Name`, `QName`, `Money`, `Command`, `Tier` in the IR schema; `Version`,
  `Level`, `DataClass` in the lock schema) and then writes `#/$defs/<Name>/…`
  for its keywords. For any other `$ref` the path starts again at `#` at the
  root of the target, so it never names the definition (`#/oneOf/3/required`, `#/type`,
  `#/required`). A property is `…/properties/<name>/…`, a map's values
  `…/additionalProperties/…`, array items `…/items/…`.
- **`params` and `message`** (the `message` is Ajv's own): `type`: `{ type }`,
  `must be <type>`; `required`: `{ missingProperty }`, `must have required
  property '<name>'`; `additionalProperties`: `{ additionalProperty }`, `must
  NOT have additional properties`; `enum`: `{ allowedValues }`, `must be equal
  to one of the allowed values`; `const`: `{ allowedValue }`, `must be equal to
  constant`; `pattern`: `{ pattern }`, `must match pattern "<pattern>"`;
  `minimum`, `maximum`: `{ comparison: ">=" or "<=", limit }`, `must be >= <n>`,
  `must be <= <n>`; `minLength`, `maxLength`: `{ limit }`, `must NOT have fewer
  than <n> characters`, `must NOT have more than <n> characters`; `minItems`:
  `{ limit }`, `must NOT have fewer than <n> items`; `uniqueItems`: `{ i, j }`,
  `must NOT have duplicate items (items ## <j> and <i> are identical)`, where `i` and `j` are the
  indexes of two equal items and which is the earlier depends on the `items` schema (below); `minProperties`: `{ limit }`, `must NOT have fewer than
  <n> properties`; `propertyNames`: `{ propertyName }`, `property name must be
  valid`; `oneOf`: `{ passingSchemas: null }`, `must match exactly one schema in
  oneOf`; `discriminator`: as above. The errors raised inside a `propertyNames`
  subschema carry `propertyName` too (the name that failed).
- **`uniqueItems`, which index is which.** The params are `{ i, j }` and the message
  names `j` first, whichever is the earlier. When the `items` schema has a scalar
  `type` of its own (`{ "type": "string", … }`, as the lock's `members.*.keys`), Ajv
  walks from the end with an object keyed by the item's text: `i` is the earlier index
  and `j` the later (`[K, K]` gives `{ i: 0, j: 1 }`, "items ## 1 and 0"), and an item
  `"__proto__"` is never found again, since assigning to `__proto__` of `{}` sets no
  member. Otherwise (an `items` that is a `$ref`, such as `Name`) it compares the items
  deeply: `i` is the later index and `j` the largest earlier index of an equal item
  (`uses/0/names` `[a, b, b]` gives `{ i: 2, j: 1 }`, "items ## 1 and 2"). Both stop at
  the first pair. The raw errors in `schema/ir-invalid-1.json` and `schema/lock-invalid.json`
  show both; `crates/mandate-ir/tests/schema.rs` shows the `"__proto__"` case, which no
  vector reaches.
- **A keyword that applies to one kind of value is not run on another**: a
  `pattern` on a number, a `minimum` on a string, an `items` on an object. The
  `type` error alone is given.

### ir-gates.json

`{ "format": "mandate/vectors/schema/ir-gates/0.1", "cases": [ … ] }`: the
checks of `validateIr` that are not the schema. A case: `name`, `rule` (`<table>.<key>`
for a row of the `SINCE` tables of `compiler/src/ir/validate.ts`, else the name
of the rule), `since` (the language that introduced the construct, else
`null`), `language`, `verdict` (`accepted`: `diagnostics` is empty; `refused`: all
E0104), `input` (a small program, pretty-printed) and `diagnostics`. For each row
of each table the program is accepted in the newest language and in `since`,
and refused in each language before `since`; the test derives the cases from
the tables themselves, so a new row without a program fails it. Also the five
places a budget is written (`budget.agents` under a workflow, an agent, a skill, a
delegation and an envelope), `progress.repeats` over `progress.window`, and the
negative `int`, `dec` (also `-0.0`) and `money` literal, refused only from 0.5
and found anywhere in an expression.

### lock-invalid.json

`{ "format": "mandate/vectors/schema/lock-invalid/0.1", "cases": [ … ] }`. The entry point
is `validateLock(value)`, where `value` is what the strict reader reads `input`
to: the same call that `check` makes (after the program checks) and the CLI
makes of a lock file. A lock gives no spans: `at` is `{ path }`. A case:
`name`, `base` (a lock of the repository: `fixtures/boundary/reach.lock.json`,
`conformance/E1802c/mandate.lock.json`, `conformance/E1502/mandate.lock.json`,
`fixtures/fixbug/mandate.lock.json`), `pretty`, `input`, `raw_errors` (empty for
a lock the schema accepts) and `diagnostics`. For a raw error the diagnostic is
E0140 `The lock file does not match spec/lock.schema.json: <instancePath or "/"> <Ajv's message>`
(no sorting, no dropping, no deduplication; `at.path` is the `instancePath`,
`facts: { keyword, params }`). For a lock the schema accepts, the last
cases give E0140 for the format a field needs (`bindings` 0.3, `members` and
`roles` 0.4, `host`, `isolation` and `egress` 0.5), a key under two members, a
role that lists a member that is not in `members`, and a tier whose model has
no tariff, in that order.

## The golden output texts (`MANDATE_GOLDEN_OUT`)

The golden file (`vectors/golden/outputs.json`) pins the output texts of
21 programs by digest. When the environment variable `MANDATE_GOLDEN_OUT`
names a directory, the Rust's golden gate (and, until the tag
`ts-reference-final`, the reference compiler's `test/golden.test.ts`) also
writes every text to `<dir>/<program path>/<output file name>`, to compare with
another compiler's texts by `diff -ru`: `<program path>` is the repository path of the
program (`fixtures/fixbug/fixbug.mdt`, a directory for each program), and the
output file name is the output's name with each space replaced by `_`:
`check`, `check_--module`, `check_--lock`, `load`, `ir_--canonical`, `fmt`,
`hash`, `view_--format_json`, `view_--format_md`, `view_--format_html`,
`view_--against_itself`, `sandbox`, and `view_--card_--format_json`, `view_--card_--format_md` and `view_--card_--format_html` (234 files; a program has only the outputs
the golden file pins for it). The bytes are exactly those that are hashed (UTF-8,
no newline added), and the directory is created. Nothing is written when the
variable is not set, and nothing of these texts is committed. This is the one
place that says the layout; the Rust side (`write_text` in
`crates/mandate-testkit/tests/golden.rs`, run by the golden gate) refers here
and writes the same one. The texts came from
`compiler/test/golden-outputs.ts` of the reference compiler.

Until the tag `ts-reference-final`, the `parity` job of `.github/workflows/ci.yml`
wrote both directories (the TypeScript with `npx vitest run test/golden.test.ts`
in `compiler`, the Rust with `cargo test -p mandate-testkit --test golden`, each
with `MANDATE_GOLDEN_OUT` set), checked that each held as many files as the
golden file pins outputs (234), and ran `diff -ru` on them; the job went with the
reference compiler, and the golden gate holds the Rust's texts to the digests. Under `scripts/wasi-test.mjs` the variable must name a
directory inside the repository (for example `target/parity/rust`, which git
ignores), since that is the only directory the WebAssembly test can write to;
the script passes it on as the path inside the guest. A relative directory is
taken by the Rust test from the repository root.

## diagnostics/

The whole result of the compiler for the inputs the repository already has: every
conformance case that runs a compiler, and the checks of every golden program. A
conformance case today states only codes and paths; these files state the rest
(`ok`, `hashes`, and for each diagnostic its `severity`, `message`, `at` with
`span`, `docs`, `facts` and `repair`, every member in the compiler's order, the
diagnostics in the compiler's order). They were written by
`compiler/test/diagnostic-vectors.test.ts` until the tag `ts-reference-final`, and
are frozen since. The files are within the limits of the reader (ASCII,
each under 900 KB and split into numbered parts when a file would pass 800 KB,
nesting up to 64, integers only, no duplicate key, no lone surrogate); the test
asserts all of it. The inputs are not copied: a vector names them, and the Rust
gate (`crates/mandate-testkit/tests/diagnostics.rs`) reads the same files of
`conformance/` and `fixtures/`, and compares what `mandate_check::check` gives
with the stored result whole.

A result is a value in the compiler's member order, not text. The exception is a
result that holds a number that is not an integer (a cost, a ratio), which JSON
integers cannot carry: it is stored as its exact text under `text` (a vector) or
in `texts` (a program) instead. No result today holds such a number, so no vector
uses `text`; the members stay in the format for a compiler that gives one.

### conformance-N.json

`{ "format": "mandate/vectors/diagnostics/conformance/0.1", "part": N, "parts":
M, "cases": [ … ] }`. The cases are in one order across the parts, by `name` in
UTF-16 order. There is one vector for every `compile` case of `conformance/`
(125; the 16 `journal` cases are about the runtime's verifier and have none).
A case:

- `name`: the case's `id`, which is its directory `conformance/<name>/`;
- `kind`: `"compile"`;
- `door`: which function of the compiler the case goes through (below);
- `input`: `{ "file", "kind" }`, the case's own `input` (a path relative to the
  case directory, `kind` `mdt` or `json`), or `{ "inline": true, "kind" }` when the
  source is the `input.text` of `case.json`;
- `modules`: the case's `modules`, paths relative to the case directory, in order
  (empty when it has none);
- `lock`: the case's `lock` path, or `null`;
- `uses`: which of `patch`, `base`, `subprogram` and `amendment` of `case.json`
  feed the door, in that order (the vector does not copy them);
- `result`: what the door returns, as below. Or `text` in its place (above).

The doors, with what they are called with and what each result holds:

- `check`: `check(input, kind, { modules, lock })`. `modules` are loaded together
  with `loadModules` (each against the others; they must load), `lock` is the
  parsed lock file. Result `{ ok, hashes?, diagnostics }`: `hashes` (`{ program,
  defs }`) only when `ok`. (The IR and the spans a check also returns are not
  stored.)
- `check_patched` (`uses: ["patch"]`): the input is loaded and must load without
  errors; the case's RFC 6902 `patch` (`add`, `replace`, `remove`) is applied to its
  IR and the patched IR, as JSON text, is checked as `check` with `kind` `json`
  (so spans are those of that text). Result as `check`.
- `apply_ops` (`uses: ["patch", "base"]`): the input is loaded as above;
  `applyOps(program, base, patch)` is called. If it gives no program the result is
  `{ ok: false, diagnostics }` with one diagnostic (E0130 for a stale `base`,
  E0131 for an operation that cannot be applied); otherwise the program is
  written as JSON text and checked as `check_patched`. Result as `check` where
  the patched program was checked.
- `check_subprogram` (`uses: ["subprogram"]`): the input (with `modules`) is the
  parent, which must check without errors. `checkSubprogram` is given the parent,
  the modules, `workflow`, `number` (1 if not given), `base` (the program hash of the
  skeleton `<parent module>.plan_<number>`), `ops` (one `add` at `/defs/<name>`
  for each definition of the `defs` module, in order, then the case's `patch`),
  `lead` (`public` if not given) and `room` (`left`, `time_left_ms`, `writes`, each
  write with its capability constructor's effect). Result `{ ok, diagnostics,
  program?, hash?, workflow? }`: the last three only when `ok`.
- `check_amendment` (`uses: ["amendment"]`): the input is the run's program, which
  must check without errors; the new envelope is the envelope of the case's
  workflow with the case's patch applied. `checkAmendment` returns `{ ok,
  diagnostics, program?, hash? }`; `program` and `hash` only when `ok`. The case's
  `hashes.program` is `hash`.

`kind` is `compile` for all: a `run` case would fail the compiler's test run, and
there is none today.

The test asserts, for every case, that the stored result satisfies the case's own
`expect` under the rule of `conformance/README.md` (`ok`; the diagnostics one to
one by code and path, facts as a subset; `hashes`), and that the files and paths a
vector names exist.

### golden-N.json

`{ "format": "mandate/vectors/diagnostics/golden/0.1", "part": N, "parts": M,
"programs": [ … ] }`, one vector for each program of `vectors/golden/outputs.json`
(21), by `program` in UTF-16 order. A program:

- `program`: its repository path;
- `modules`: the module files it is given (repository paths, in the order they are
  loaded together with `loadModules`): `fixtures/system/acme.system.mdt` and
  `fixtures/system/repos.mdt`, except `fixtures/envelope/migrate-all.mdt`, which is
  given `fixtures/envelope/domain.mdt` only;
- `lock`: the lock it is checked with (repository path), or `null`: `<name>.lock.json`
  beside the program when that exists, else `mandate.lock.json` beside it;
- `results`: members `check` (`check(program, kind)`, no modules, no lock),
  `check_module` (`{ modules }`), `check_lock` (`{ modules, lock }`, only where `lock`
  is not `null`) and `load` (`load(program, kind)`). Each of the first three is `{
  ok, hashes?, diagnostics }`, the value of the golden output of the same name
  (`check`, `check --module`, `check --lock`); `load` is the array of diagnostics
  alone (output `load`). The kind is `json` for a file ending `.json`, else `mdt`;
- `texts`: `{}`, or, for a result with a number that is not an integer, that
  result's name with its exact text. A name is then in `texts` and not in `results`.

The text the golden test hashes for each of the four outputs is exactly the
pretty form of the stored value (`JSON.stringify(value, null, 2)` and a newline),
so its sha256 is the digest in the golden file; the test asserts it.

### summary.json

`{ format, conformance_cases, conformance_by_door, golden_results, diagnostics,
by_code, codes_in_no_result }`: the counts the test asserts. `conformance_by_door`
counts the cases by door; `golden_results` the stored results of the golden
programs; `diagnostics` every diagnostic of every stored result (a diagnostic
that a `check` and a `check_module` both give is counted twice); `by_code` the
diagnostics by code, for the codes that occur; `codes_in_no_result` the codes of
`compiler/src/codes.ts` that occur in no stored result.

## Reading Mandate text: syntax.json and spans/

These pin what the lexer and the parser (`compiler/src/parse/`) give, for
the Rust compiler to match (`crates/mandate-syntax/tests/syntax.rs` and `spans.rs`): the IR with its member order, the table that maps
each JSON Pointer of the IR to the span of text it came from, every
diagnostic in full, and the text `fmt` prints. They were written by
`compiler/test/syntax-vectors.test.ts` (the inputs are in
`compiler/test/syntax-cases/`) until the tag `ts-reference-final`, and are frozen
since; that test also asserted what they cover: every
message the lexer and the parser can give, every construct of the IR and
each optional part of it (read from `spec/ir.schema.json`), every literal
and token form. A message that no input can reach is listed in the test with
the reason; there are five, each a check that cannot fail because the parser
has already seen what it asks for.

### syntax.json

`{ "format": "mandate/vectors/syntax/0.1", "vectors": [ … ] }`. Each vector
is what `load(text, "mdt")` (`compiler/src/check.ts`) gives for one text: the
parser, then the validation of the IR it builds against the schema. Fields,
in the order the file lists them:

- `name`: starts with the section the input belongs to; unique.
- the input, exactly one of `input` (the text; line breaks and carriage
  returns are in the JSON string as escapes, so what the file holds is what
  the reader is given) or `input_parts` (`[[text, count], …]`, each text
  repeated `count` times and joined, as in `reader.json`, for the few inputs
  too large to write out; the size limit counts the UTF-8 bytes of the joined
  text).
- `ok`: true when `load` gave a program and no diagnostic has severity
  `error`.
- `diagnostics`: every diagnostic `load` gave, in order, each with all its
  fields (`code`, `severity`, `message`, `at` with `span` and/or `path`,
  `docs`, `facts`, `repair`; only those the compiler sets). In order: first
  what the parser pushed while it read on (`MDT-E0103`, `MDT-E0121`, in the
  order they were found, then `MDT-E0120` for each handler without a
  workflow), then those of the schema validation. When the parser stops, the
  only diagnostic is the one that stopped it (see below). Spans are
  `[startLine, startCol, endLine, endCol]`, 1-based, end exclusive.
- when `load` gave a program (a vector can be `ok: false` and have one: the
  parser's own diagnostics and the schema's do not take the program away):
  - `canonical`: the canonical text of the IR, or, when it is longer than
    1500 characters, `canonical_sha256`, the hex SHA-256 of its UTF-8;
  - `ir`: the IR in the parser's member order, as `load` gives it (a
    JSON round trip of what the parser built, so no null-prototype objects).
    Left out when the canonical text is given by its digest or the IR is
    nested more than 61 deep (the reader refuses nesting over 64 and the IR
    sits three levels down in this file); then `ir_depth` is its depth, the
    way the strict reader counts it (the root is 1);
  - `spans`: the pointer-to-span table as `[pointer, startLine, startCol,
    endLine, endCol]` rows, one per entry, by pointer in UTF-16 code-unit
    order; or, when the rows written as compact JSON, one per line, come to
    more than 1500 characters, `spans_count` and `spans_sha256`: the hex
    SHA-256 of those rows written as `["/p",1,2,3,4]` (no spaces), joined
    with a line feed, no final one;
- when also `ok`: `fmt`, what `printProgram` prints for the IR (`mandate
  fmt`), and `fmt_roundtrip`: `true` when that text reads back with no error,
  to the same canonical IR, and printing that IR gives the same text again;
  otherwise `{ reads, same_ir, stable }` (three booleans) with `diagnostics`
  of the reading when it failed. If printing throws: `fmt_error`, the
  message. Four vectors do not round trip (a comparison in parentheses on
  the left of a comparison: the printer writes it without them); no vector
  has `fmt_error`. They record what the reference does; nothing was fixed.

A vector with no `canonical` and no `canonical_sha256` is one the parser
refused: `load` gave no program and an empty span table.

The TypeScript lexer quotes the character it did not expect as one UTF-16
code unit. For a character outside the Basic Multilingual Plane in code, that
is half of a pair, so its message holds a lone surrogate, which no vector can
carry. There is no such vector. The Rust lexer writes U+FFFD there.

### spans/

One file per program in `programs/`, named like it (the JSON program, `fixbug.ir.json`,
has one too, from the strict JSON reader): `{ format:
"mandate/vectors/spans/0.1", source, kind, count, spans }`, `spans` being
the rows described above, `count` their number. Every table is in full (the
largest, `fixbug.ir.json`, is 64 KB; the files come to 194 KB). Nothing reads
the table in insertion order: every phase looks a pointer up, and
`nearestSpan` goes up to the parent pointer when there is no entry, so the
order of rows is only sorted for the file.

### What an implementation has to copy

Spans.

- A span runs from the first character of the node's first token to just
  after the last character of the last token the parser consumed for it.
  Lines break at line feed only; a carriage return, a tab and every UTF-16
  code unit are one column each (a character outside the BMP is two). The end
  of input is a token of no width, at the position after the last character.
- Only the objects the parser builds have an entry; arrays and maps (`defs`,
  `tests`, `params`, `args`, `body`, `caps`, `effects`, `items`, `parts`,
  `cases`, `fields`, `branches`, `members`, `skills`, `reads`, `authorize`,
  `approve`, `handlers`, `order`, `changes`, `uses`) and scalars have none,
  nor do the wrappers `{ "text" }` and `{ "expr" }` of a template part (the
  `expr` inside has one), `progress`, `spawn`, a `command`, a tier, and the
  `all` of a verifier. Diagnostics later look a pointer up and take the
  nearest entry above it.
- The program starts at its first token (the `mandate` of a language line, or
  `module`; comments before it do not count) and ends at the last token of the
  file. A definition starts at its first token (`pub`, `role`, `agent`, `test`,
  …) and ends at its last. A handler (`on e in W => x`) is `/defs/W/on/N`
  and starts at `on`.
- Where a node starts is not always its first keyword: a parameter, a skill,
  a read, a changeset member, a type's variant and a named argument start at
  their name; a criterion at `accept` or `invariant`; a `budget`, `envelope`
  and `on unmet` at their word; a remote binding at the expression it binds.
- A parenthesised expression has the span of what is inside, without the
  parentheses; the operation or call it is part of starts at the parenthesis.
  A chain `a + b + c`, `a.b(c)?` is left associative and every node of it
  starts at the first token of the whole chain. A prefix operator
  (`not`, `-`) starts at itself.
- A node marked twice keeps the last span. Arrays that are sorted (`caps`,
  `effects`, `requires_caps`, `uses`, `names`, `provides`, `consumes`,
  `governance`) are sorted before the table is made: an entry's pointer
  carries the index the node has in the sorted array.
- Inside an interpolation, positions are real positions in the file: the
  nested lexer starts at the character after `{`, columns go on, and a line
  break inside (which a single-line string allows there) counts.

Member order.

- The IR is built in the order the code assigns, not always in source order.
  `program`: `language`, `module`, `version`, `defs`, then `uses`, then
  `tests`. `const`: `kind`, `value`, then `type`. `type`: `kind`, `type`,
  `generics`, `class`. `fn`: `kind`, `params`, `returns`, `body`, then `pub`,
  `effects`, `budget`. `extern`: `kind`, `lang`, `file`, `symbol`, `params`,
  `returns`, `effects`, `idempotent_by`. `effect`: `kind`, `params`,
  `returns`, then its options in source order (`requires_caps` at the first
  one). `agent`: `kind`, `caps`, `skills`, then `role`, `model`, `budget`,
  `loop`, `progress` in source order, or `remote` for a remote agent (its
  keys: `bind`, then `version`, `require`, `trust` in source order). `skill`: `params`, `returns`, `effects`,
  `budget`, `body`. `workflow`: `kind`, `params`, `returns`, `caps`, `body`,
  then `budget`, `envelope`, `ensures`, and last `on`. `contract`: `kind`,
  `params`, `accept`, then `require` and `invariant` where first seen.
  `component`: the four required fields first, then the others in source
  order; `environment`: `kind`, `class`, then `reads` and `authorize` where
  first seen. `test`: `body` first, then `handlers`, though `handlers` come
  first in the text. `par`: `branches`, then `supervise`, though `supervise`
  comes first. `let`: `name`, `value`, then `type`. `loop`: `body`, then
  `max_iter` or `until`. `delegate`: `agent`, `skill`, `args`, then its
  options in source order; `map`: `bind`, `over`, `body`, then options in
  source order; `changeset`: `plan`, `members`, `order`, `approver`, then
  `changes` where first seen and `idempotent_by`; `infer`: `type`, `from`,
  `using`; `verify`: `value`, `contract`, `args`, `on_unmet`; `effect`:
  `name`, `args`, `idempotent_by`, `compensate`. A `budget`, `envelope`,
  `spawn` or `progress` has its keys in source order.
- A map (`defs`, `fields`, `branches`, `tests`, …) lists its keys in order of
  first appearance; a repeated key keeps its first place and takes the last
  value. A JavaScript object lists integer-like keys first, ascending: the
  one map whose keys are free text, `tests`, shows it (`"9"`, `"10"`, then
  the rest), and so does `fmt`, which follows it.

Numbers and strings.

- Digits may have `_` between them (not in a fraction). A `.` belongs to a
  number only when a digit follows it. An integer or the whole part is read
  as a base-10 number and must be at most 2^53-1. A suffix is the run of
  letters after the number: `k`, `M` give an integer; `ms`, `s`, `m`, `h`,
  `d` a duration in milliseconds; a fraction is allowed when the result is a
  whole number of base units (exact arithmetic); any other run of letters is
  an unknown suffix (`20USD`, `1e3`, `0x10`). A decimal keeps its text
  (leading and trailing zeros), without `_`.
- `-1` is `unary neg` of `1`; there are no negative literals.
- An integer or decimal followed by an identifier of exactly three capital
  letters, on any line, is money: micro-units are the whole part times a
  million (or the digits with the fraction padded to six places); more than
  six places, or past 2^53-1, is an error at the number.
- The escapes are `\n \t \r \" \\ \{ \}`; anything else is an error at the
  character after it. A string with no interpolation is `text` (an empty one
  too); otherwise `template` with `parts` (text pieces joined, empty ones
  left out); `prompt"…"` is always `prompt`. A single-line string may not
  hold a line feed, a `"""` string may.
- An interpolation is the raw text between `{` and the matching `}` (braces
  counted, a `"` inside is an error), read by a new lexer and parser: their
  nesting count starts at 0, and `budget` messages name the 0.1 fields
  whatever the file's version. Words inside it that follow the expression are
  an error ("Unexpected … in interpolation").

Errors and limits.

- The parser stops at the first error it cannot read past, and the diagnostics
  it had pushed (`E0103`, `E0121`, `E0120`) are lost with it. The lexer runs
  over the whole file before the parser starts, so a lexical error anywhere
  is the one reported, even when a syntax error comes before it. A string's
  interpolation is read only when the parser reaches the string.
- A lexical error spans one column at the offending character (a number or
  string error at its first character; an invalid escape after the escape
  letter; an unterminated interpolation just after `{`). A syntax error
  spans the token the parser is at, or an earlier token the message names.
- Input over 1048576 UTF-8 bytes: `MDT-E0105`, no `at`. Text nested 64 deep
  (parentheses, blocks, types, patterns, operands of `not` and `-`): `MDT-E0105`
  at the token. After parsing, the first value in canonical order nested more
  than 64 deep in the IR: `MDT-E0105` with its `path` and the nearest span.

Printing: `fmt` sorts definitions by kind and name, writes two-space
indents, and drops comments; the vectors give the text, and the four that do
not read back.

## diff/

What the views that compare two things give, when something did change. The golden
file pins only `view --against` a program with itself, which shows no change; these
files hold, for 183 pairs of programs (and of locks), the result of every comparing
function the CLI or the runtime reaches, which the Rust compiler matches (`crates/mandate-testkit/tests/diff_vectors.rs`)
member for member and, for the documents, character for character. They are written
by `compiler/test/diff-vectors.test.ts` (the written pairs are in
`compiler/test/diff-pairs.ts`) until the tag `ts-reference-final`, and are frozen since. The files are ASCII, each
under 900 KB (split into numbered parts of at most about 700 KB), nesting up to 64,
integers only, no duplicate key, no lone surrogate, and about 1.1 MB in all; the test
asserts it. The inputs that exist are not copied: a vector names them, and the Rust
test reads the same files of `conformance/` and `fixtures/` (`fixtures/syntax/` was
`compiler/test/fixtures/syntax/` until the tag `ts-reference-final`).
Only the written pairs carry program text.

### The comparing functions

All are in `compiler/src/views/views.ts` (the HTML and the Markdown in `views/doc.ts`).
Programs are the checked IR (`Program`); a `Lock` is the parsed lock file.

- `semanticDiff(before, after, locks?)` returns the `DiffView` `{ format, kind: "diff",
  from, to, governance, behavior, unchanged }`: `from` and `to` are `{ module, version,
  language, hash }` (`programRef`), `governance` and `behavior` are lists of `{ path,
  text }`, `unchanged` a list of strings. `locks` is `{ before?, after? }`. It takes no
  modules: it compares the programs as they are. Reached by `mandate view <file>
  --against <old file>` (`--format json` prints `JSON.stringify(view, null, 2)` and a
  newline; the locks are the lock files next to the two files, as `readLock` finds them;
  both programs are checked, the new one with its lock, with the `--module` files);
  by the MCP tool `mandate.project` with `view: "diff"` (no locks); by the runtime in
  `runtime/src/package.ts` (`checkAmended`: `diff` of an amendment) and in
  `runtime/src/views.ts` (the authority of a change set: the `text` of each governance
  change of a Mandate file the set lands).
- `diffDoc(before, after, locks?)` returns the `Doc` of that view: title, three meta
  lines and `diffBlocks(view)`. `toMarkdown(doc)` and `toHtml(doc)` (`doc.ts`) render it.
  Reached by `mandate view <file> --against <old file>` with `--format md` (the default)
  or `--format html`.
- `lockDiff(before?, after?)` returns a list of `{ path, text }`: the members and the
  role holders two locks bind. `lockLimitsDiff(before?, after?)` returns `{ governance,
  behavior }`, two such lists: what two locks of format 0.5 ask of the host and of the
  sandboxes. Both are only called by `semanticDiff` (when `locks` is given); they are
  exported, and the runtime does not call them.
- `governanceChanges(before, after, modules)` returns a list of `{ kind, path, text }`:
  the governance changes of the program, each with its kind (`capability_added`,
  `budget_increased`, `criterion_removed`, `criterion_changed`, `require_changed`,
  `irreversible_added`, `system_model_changed`, `envelope_changed`,
  `remote_agent_added`, `remote_binding_changed`, `kind_changed`). It is what
  `semanticDiff` shows as `governance`, less the locks', but it is given `modules`
  and opens a capability over a component or an environment into what it stands for.
  Reached by `mandate patch <file> <patch>` and the MCP tool `mandate.apply_patch`
  (`applyPatch`, after the patch is applied to the program as loaded, with the
  `--module` files), and by the runtime in `runtime/src/plan.ts` (the kinds of a
  sub-program).
- `envelopeChanges(before, after, workflow, modules)` returns a list of `{ path, text }`:
  what changed in one workflow's envelope, line by line. Reached only by the runtime
  (`runtime/src/package.ts`, `checkAmended`, for the amendment of an envelope); the CLI
  does not call it. Nothing, when the workflow has no envelope on one side.

There is no other function that takes two of something. (`checkAmendment` compares an
envelope with its amendment but returns diagnostics, in `diagnostics/`;
`governanceFiles` takes the files of one change and is not a comparison.) Every function
above is exercised by the vectors; `lockDiff` and `lockLimitsDiff` only in the cases that
give a lock.

### cases-N.json

`{ "format": "mandate/vectors/diff/cases/0.1", "part": N, "parts": M, "cases": [ … ] }`.
The cases are in one order across the parts: the conformance patches, the conformance
amendments, the repository pairs, the lock pairs and the written pairs, each group in
the order the test builds it (by `name` in UTF-16 order for the conformance cases; the
order of `compiler/test/diff-pairs.ts` for the written ones). A case:

- `name`: unique. A conformance case's id; a repository pair's name; for a lock pair
  `<before lock path> -> <after lock path>`; a written pair's name.
- `source`: `conformance_patch`, `conformance_amendment`, `repository`, `lock`
  or `written`.
- `note`: one sentence about the pair.
- `before`, `after`: where each program is (below).
- `modules`: repository paths of the modules (`loadModules`, all together, each
  checked against the others) the programs are checked with, `[]` for none. They are
  also what `governanceChanges` and `envelopeChanges` are given as `modules`;
  `semanticDiff` is given none.
- `locks`: `{ "before", "after" }`, each `null` or `{ "file" }` (a repository path) or
  `{ "text" }` (the text of a lock file). If both are `null`, `semanticDiff` and
  `diffDoc` are called without `locks`, and the case has no `lock_diff` and no
  `lock_limits_diff`. Otherwise `locks` is `{ before?, after? }` with the parsed lock
  of each side that has one (a missing member is a missing lock).
- `results`, `texts`: the value of each result, as the compiler gives it (below);
  `texts` holds a result with a number that is not an integer as its exact text
  (`JSON.stringify(value, null, 2)` and a newline) under the same name, and the name is
  then not in `results`. This is the exception that `diagnostics/` has; no case uses it
  today (`cases_with_other_numbers` in `summary.json` is empty): a change shows an amount
  as text (`0.5 USD`, `20m`), never as a number.
- `markdown`: `toMarkdown(diffDoc(before, after, locks))`, whole.
- `html_sha256`, `html_length`: the lowercase hex SHA-256 of the UTF-8 of
  `toHtml(diffDoc(before, after, locks))`, and its length in UTF-16 code units.
- `html`: that text, whole, only for the cases of `conformance_patch`,
  `conformance_amendment` and `repository`, and for 14 written pairs (`spares-added`,
  `spares-removed`, `kind-changed`, `cap-host-and-methods-widened`,
  `agent-budget-raised`, `contract-criterion-removed`, `envelope-all-at-once`,
  `envelope-added`, `system-component-fields-changed`, `linked-capabilities-widened`,
  `lock-member-added`, `lock-limits-all-at-once`, `lock-absent-before`,
  `special-characters`). Every other case has only the digest: the page around the
  table is the same, and the pairs above show every kind of block and every escape.

A side is one of:

- `{ "file", "kind" }`: the program in that repository file, `kind` `mdt` or `json`.
- `{ "text", "kind" }`: the program in that text (the written pairs).
- `{ "file", "kind", "patch_of": "<id>" }` (only `after`, of `conformance_patch`): the
  program of `file` after the patch of `conformance/<id>/case.json` is applied, as the
  case's front door does (the case's `base` makes it `applyOps`; without one, an RFC
  6902 patch of the loaded IR) and the patched IR is checked. `before` of the case is
  the same `file` as loaded: it need not check (a patch may be what makes it check),
  and the Rust side loads it as it loads the base of the case in `diagnostics/`.
- `{ "file", "kind", "amend_of": "<id>" }` (only `after`, of `conformance_amendment`):
  the program of `file` (which checks, with `modules`) with the envelope of the case's
  `amendment.workflow` replaced by the case's envelope (that workflow's envelope with the
  case's `amendment.patch` applied), the whole checked as JSON text. The amended program
  checks in all five cases, though the amendment of `E1709*` narrows an envelope and is
  refused by `checkAmendment`; the vectors still compare the two programs.

The programs are checked with `check(text, kind, { modules })` and must have no error
(the base of a `conformance_patch` only loads). No lock is given to `check`: the locks
are inputs of the comparing functions only.

`results` has these members, in this order:

- `diff`: `semanticDiff(before, after, locks)`, the `DiffView`.
- `governance_changes`: `governanceChanges(before, after, modules)`.
- `envelope_changes`: a list `{ "workflow", "changes" }`, one for every workflow that
  both programs define, by name in UTF-16 order, `changes` being `envelopeChanges(before,
  after, workflow, modules)` (empty when a workflow has no envelope on one side, or no
  change).
- `lock_diff`, `lock_limits_diff`: `lockDiff(locks.before, locks.after)` and
  `lockLimitsDiff(locks.before, locks.after)`, only where a lock is given.

Every result is a value in the compiler's member order (`DiffView`: `format`, `kind`,
`from`, `to`, `governance`, `behavior`, `unchanged`; `from` and `to`: `module`, `version`,
`language`, `hash`; a change: `path`, `text`; a kinded change: `kind`, `path`, `text`).
Lists are in the order the compiler gives them, which the port must copy (below).

### The pairs, by source

- `conformance_patch` (7): the cases that patch a program and whose patched program
  checks: `E1801d`, `E1801e`, `E1804a`, `S12b`, `V02b`, `V03c`, `V04b`. The other 33
  patch cases (of 40: 36 `check_patched`, 4 `apply_ops`) refuse the patched program on
  purpose and are left out (`conformance_cases_left_out` in `summary.json`).
- `conformance_amendment` (5): `E1709`, `E1709a`, `E1709b`, `E1709c`, `N04`, the
  program of `conformance/N01/parent.mdt` and the same with the amended envelope.
- `repository` (5): `fixtures/fixbug/fixbug.mdt` and `fixtures/fixbug-target/fixbug.mdt`
  (versions of one program: both ways); the `.mdt` and the `.ir.json` of the first (the
  same program: no change); `fixtures/system/land.mdt` and `loosen-ci.mdt` (the second
  is the variant of the first that loosens a component's CI: both ways, with the
  system model as `modules`). The locks next to the files are given. The other programs
  of `fixtures/` are not versions of one another.
- `lock` (19): each lock file of the repository against itself (the program it goes
  with is both sides: `fetch.mdt` for `fixtures/boundary/mandate.lock.json` and the
  `E1802*` and `E1803` locks, `reach.mdt`, the two `fixbug` programs and `migrate-all.mdt`
  with `fixtures/envelope/domain.mdt` for `E1502`), and the fixture's own lock of
  `fetch.mdt` against each other lock of the same program that differs (both ways).
- `written` (147): pairs for what those do not reach, from `compiler/test/diff-pairs.ts`:
  small programs and their changed versions, and locks with them. A written pair stores
  its texts; `kind` is `mdt`; locks are `{ "text" }`. No lock holds a value that looks
  like a key: credentials are named `MADE_UP…`.

### summary.json

`{ format, cases, by_source, cases_with_other_numbers, conformance_cases_left_out,
coverage }`. `coverage` lists, for each kind of change the code can report, `{ kind,
section, cases, first_case }` (plus `unreachable` and a reason for the kinds no input
reaches). `section` is where the change is read: `G` the `diff`'s `governance` (and
`governance_changes`), `B` its `behavior`, `E` `envelope_changes`, `K` the kinds in
`governance_changes`, `U` the `unchanged` lines. The test fails when a kind that is not
marked `unreachable` has no case, when one marked `unreachable` has one, and when a
change in the stored outputs belongs to no kind. The kinds are made from the code's own
lists where it has them (the definition kinds, the budget dimensions, the data classes
and `GovernanceChangeKind`, which the test reads from the source) and written by hand
for each text the code builds.

### What a port must copy

The order of a list is part of the result.

- `semanticDiff`: the definitions of both programs by name in UTF-16 order (uppercase
  before lowercase, `PR` before `Patch`), and for each its changes in the order of the
  code: the definition's kind, then by kind. A capability: the scopes (paired by
  constructor, and for `exec` by its command list), then added, other, removed; added
  and other are governance, removed is behavior (`… (narrowed)`); a capability whose
  scopes show nothing but whose definition changed is `~ capability N changed`. An agent
  or a workflow: capabilities added (by position in the new list, `+ N: <cap>`),
  narrowed, budgets (raised: governance; lowered: behavior), then for an agent its
  skills by name and `role, loop strategy or progress thresholds changed` (one text for
  the role, the model, the loop and the progress together) and the remote binding; for
  a workflow the steps (`+ step:` for each label of the new list that the old list does
  not have, then `- step:`; labels, not positions), the body changed with the same steps,
  the envelope, `ensures`, the handlers. Locks come last: `lockDiff` (members by name,
  then role holders by role then member), then `lockLimitsDiff`'s governance, then its
  behavior after the program's.
- A budget is shown dimension by dimension in the order spend, tokens, steps, time,
  agents. Amounts: tokens, steps and agents as integers; time as the view's own
  `duration` (whole hours `2h`, else whole minutes `20m`, else whole seconds `90s`,
  else `1500ms`; there are no days, and zero is `0h`); spend as `micros / 1_000_000` in JavaScript's
  number printing followed by the currency (`0.5 USD`, `1.25 USD`, `35.5 USD`); a
  dimension without a limit as `no limit`. Two currencies are not compared: a change
  of currency is a governance change. In `envelopeChanges` all the raised lines come
  before all the lowered ones.
- Paths are JSON Pointers with `~` as `~0` and `/` as `~1` in a name (`ptrToken`); a
  changed capability of a workflow's envelope is at `…/envelope/caps/<i>` when added and
  at `…/envelope/caps` (no index) when removed.
- What counts as changed: two definitions are the same if their canonical text is the
  same, whatever the order of members in the source; a capability's fs path inside an
  old path adds nothing, and an old path inside a new one is not taken away; methods
  widen if some method is new or none was named; versions compare segment by segment
  with a missing segment as 0 (`22.23` is `22.23.0`); an isolation floor and co-tenancy
  are compared as each data class has them in effect (a floor for `public` holds for all
  four classes), so a floor change on one class shows as several lines.
- `unchanged` has up to four lines, in this order: `external effects unchanged: <names>`
  or `no external effects, before or after` (when the sorted external effects of the
  workflows are equal), `contracts and their criteria unchanged`, `no authority added`
  (when no governance text starts with `+` or has `tier`, `data class` or `: methods `
  in it), `no budget raised` (when no governance text has `.budget.`).
- Markdown (`mdEscape`): in a heading, a paragraph or a plain list item, each of
  `\ ` * _ [ ] < > | ~` gets a backslash and a line break becomes a space; a change and
  the meta values are inline code spans with a space inside each fence, the fence
  one backtick longer than any run inside, and a `|` inside changed to `¦` (U+00A6) and
  a line break to a space; so `A|B` is `A¦B`, and a backtick in a name makes a
  two-backtick fence. The title is `<to.module>: <from.version> → <to.version>` (U+2192),
  the meta lines are `From`, `To` and `View` (`mandate/view/0.1, generated from the two
  programs`), the paragraph is `From <hash> to <hash>.`, an empty list is `none`
  (changes) or `—` (U+2014, unchanged). HTML (`htmlEscape`): `& < > " '` become
  `&amp; &lt; &gt; &quot; &#39;`; a change is `<li><span class="mono">…</span></li>`.
  The page and its style are in `doc.ts` and are the same for every case.

### Oddities pinned, not fixed

The port carries these over as they are. All are cases of the written pairs.

- `no authority added` and `no budget raised` look at the governance texts only. A
  changed envelope is the one line `~ W: envelope changed`, so a diff that raises an
  envelope's budget or adds a capability to it (`envelope-budget-raised`,
  `envelope-cap-added`) says `no authority added` and `no budget raised`; the same for
  `~ capability N changed` (`cap-spend-raised`) and `argument prefixes` (`cap-exec-args-prefix-added`).
- Steps are compared as a set of labels: a second `delegate` to the same skill, or
  reordered steps, is `the body changed, with the same steps` (`workflow-step-repeated`).
- A lock's `models`, `tariffs`, `modules` and `bindings` are not compared at all
  (`lock-models-and-tariffs-not-compared`: no change at all).
- `semanticDiff` does not open a capability over a component or an environment (it is
  given no modules): `~ capability Repos changed`; `governanceChanges` with the modules
  says which repository, path or command (`linked-capabilities-widened`).
- Narrowing an `exec` capability's command list, or changing any argument prefix, is a
  governance change (`capability_added`) both ways.
- Two kinds of text are never produced although the code has a branch for them: the
  `command` label of a scope (an `exec` capability is paired by its command list) and
  `s without a static scope (unbounded)` (a scope that was static and is not).

## corpus/

The compiled corpus: every call that the reference compiler's own tests (`compiler/test/*.test.ts`)
made to a front door of the compiler at the tag `ts-reference-final`, with its input and its whole result, for
another compiler to make again and match. The tests build their inputs in code, so,
unlike `diagnostics/`, an entry carries its inputs: an entry and the shared items it
names are enough to make the call again.

### How it was made

This is how the reference compiler wrote and checked the corpus until the tag
`ts-reference-final`; the corpus is frozen since ("Frozen at the tag ts-reference-final"),
and the check that it holds exactly the calls of the reference's test suite (completeness,
below) ended with the tag. What stays checked is said after the list.

`compiler/vitest.config.ts` has a collecting mode, on when `MANDATE_CORPUS=1` or
`MANDATE_UPDATE_VECTORS=1`. In it, every test file but `corpus.test.ts` runs first,
with `compiler/test/corpus-record.ts` as a setup file: it replaces the modules that
export a front door with the same modules whose door functions note each call (its
arguments as they come in, its return value as it goes out) and return what the door
returned, unchanged. A call that a door makes of another door, through another module,
is part of the outer call and is not noted again. Each test file writes what it noted
to a temporary directory. Then `compiler/test/corpus.test.ts` runs alone, merges the
notes and writes (with `MANDATE_UPDATE_VECTORS=1`) or compares (with `MANDATE_CORPUS=1`)
the files below. Without the mode the suite runs as it always has, and `corpus.test.ts`
checks the stored entries alone. How each door's arguments and return value are stored
is in `compiler/test/corpus-doors.ts`.

The corpus was written again after a change to the compiler or to a test with
`MANDATE_UPDATE_VECTORS=1 npm test` (or `npm test -w compiler`), the same command as
for every other vector file of the reference; nothing writes it since the tag
("Frozen at the tag ts-reference-final"). Running it twice gave the same files: the entries are
sorted by `id`, the shared items by key, the notes by test file, and nothing depends on
the order in which vitest ran the files.

`corpus.test.ts` asserted:

- in every run, that every entry, made again from its stored input, gives exactly its
  stored result, compared as text (staleness; the test names each entry that does not;
  about 2 s);
- in every run, the limits below, that every shared item an entry names exists and
  every shared item is named, and that `summary.json` counts what the entries hold;
- in every run, that every code of `compiler/src/codes.ts` occurs in a stored result of
  the corpus or of `diagnostics/`, except the codes no input of a front door can give
  (`NOT_REACHABLE` in the test, with the reason for each, and only `MDT-E0902` today: the
  runtime raises it when a sandbox host cannot enforce an agent's requirement, and
  nothing in `compiler/src` gives it);
- in the collecting mode, that every test file wrote its notes and that the files are
  exactly what the suite calls now (completeness): a test that makes a new call fails it
  until the corpus is written again.

Since the tag, the Rust compiler makes every entry again (`crates/mandate-testkit/tests/corpus.rs`),
and `bridge/test/corpus.test.ts` checks, as the reference's test did, the limits below
(with no credential-shaped string in any file) and that every code of the reference's
table (`codes.json`) but `MDT-E0902` occurs in a stored result of the corpus or of
`diagnostics/`.

Every file is ASCII strict JSON within the Rust reader's limits: under 900 KB (a list is
split into numbered parts when a part would pass 800 KB), nesting up to 64, integers
only, no duplicate key, no lone surrogate (a character outside the BMP is its
surrogate pair of `\u` escapes). The corpus is at most 3 MiB in all; `bridge/test/corpus.test.ts`
asserts all of it.

### The front doors

A front door is a function of `compiler/src` that a user of the compiler calls (a CLI
command, a tool of the MCP server, the runtime) with what it was given (a text, a lock,
a patch, a program, a report) and that returns diagnostics. The doors, by the name an
entry carries:

| Door | Function | Called by |
|---|---|---|
| `load` | `load(text, kind)` | `mandate load`, `ir`, `fmt`, `mandate.apply_patch` |
| `check` | `check(text, kind, { modules, lock, claim })` | `mandate check`, `hash`, `view`, `sandbox`, `target`, `mandate.check`, the runtime |
| `load_modules` | `loadModules(sources)` | `--module`, the runtime's CLI |
| `check_patch` | `checkPatch(program, base, ops, modules, opts)` | `mandate.apply_patch` |
| `apply_patch` | `applyPatch(program, base, ops, modules)` | `mandate patch` |
| `check_subprogram` | `checkSubprogram(input)` | the runtime's `check_program` and `submit_program` |
| `check_amendment` | `checkAmendment(input)` | the runtime's `request_amendment` |
| `validate_lock` | `validateLock(value)` | the runtime, on a package's lock (and `check`, given a lock) |
| `acs_target` | `acsTarget(program, modules, lock)` | `mandate target acs` |
| `denial_diagnostics` | `denialDiagnostics(program, report)` | `mandate check --denials` |

The other exported functions that return diagnostics are inner phases of a door, and
the door reaches all they can say, so they are not recorded even where a test calls them
directly: `parseStrictJson` (`load` of JSON returns its diagnostics as they are;
`reader.json` has its vectors), `parseMdt` and `validateIr` (`load`), `link`,
`resolveNames`, `roleChecks`, `importedMethods` and `staticCheck` (`check`),
`lockChecks`, `roleLockChecks`, `moduleLockChecks`, `sandboxLockChecks` and
`bindingChecks` (`check` with a lock; the runtime also calls the last two on a package
it has checked), `applyOps` (`apply_patch` and `check_subprogram`), `subprogramShape`
and `containment` (`check_subprogram`), `narrowings` (`check_amendment`). The MCP
server (`McpServer`, `callTool`) is a transport: its tools call `check`, `load`,
`loadModules` and `checkPatch`, and those calls are recorded as theirs.

The calls of the five test files that write vectors of their own
(`diagnostic-vectors.test.ts`, `diff-vectors.test.ts`, `schema-vectors.test.ts`,
`syntax-vectors.test.ts`, `vectors.test.ts`) are left out: what they call is in those
vectors already.

### entries-N.json

`{ "format": "mandate/vectors/corpus/entries/0.1", "part": N, "parts": M, "entries": [
… ] }`, one entry on each line, the entries in one order across the parts (by `id`, in
UTF-16 order). An entry:

- `id`: `<door>-<16 hex digits>`, the first 16 hex digits of the SHA-256 of the door,
  a line feed and the compact JSON text of `input`. Unique; the staleness test names an
  entry by it;
- `door`: one of the doors above;
- `files`: the test files that made the call (repository paths, in UTF-16 order). The
  same call made by several tests is one entry;
- `input`: the arguments, by name (below). A member that is not there is an argument
  that was not given (or `undefined`): the door takes its default;
- then exactly one of `result` (the return value, below), `result_text` (for a return
  value that holds a number that is not an integer: its exact text, `JSON.stringify` of
  the value as `result` would hold it; no entry has one today) and `throws` (the message
  of the error the door threw: `checkAmendment` and `checkSubprogram` throw for a
  `workflow` that is not a workflow with an envelope).

The inputs, by door. **T** is the key of a shared text, **V** the key of a shared JSON
value, and `modules` is `{ <module name>: V, … }` in the order the call gave them (the
loaded modules, `Record<name, Program>`, each module's IR):

- `load`: `source` (T), `kind` (`"mdt"` or `"json"`);
- `check`: `source` (T), `kind`, `modules`, `lock` (V, the lock as a value), `claim` (the
  option `checkSubprogram` passes, inline; no entry has one today);
- `load_modules`: `sources`, `[{ file, kind, text (T) }, …]`, in order; `file` is the
  name given for messages;
- `check_patch` and `apply_patch`: `program` (V, the IR the patch applies to), `base`,
  `ops` (the RFC 6902 operations, inline), `modules`; `check_patch` also takes `opts`
  (0.7, the Rust's alone, as the door `check` reads it: `{ lock?, libraries?, config? }`);
- `check_subprogram`: `parent` (V), `modules`, `workflow`, `number`, `base`, `ops`,
  `lead`, `room` (inline, as `SubprogramInput` has them);
- `check_amendment`: `parent` (V), `modules`, `workflow`, `envelope` (inline, any JSON
  value: it is a lead's writing);
- `validate_lock`: `value` (inline, any JSON value);
- `acs_target`: `program` (V), `modules`, `lock` (V);
- `denial_diagnostics`: `program` (V), `report` (inline).

A result is the return value as plain JSON (what `JSON.stringify` keeps of it), every
member in the compiler's order, with three exceptions: a program's IR is not stored but
its digest, and so is a span table and each module that `loadModules` returns. A digest
is `sha256:` and the hex SHA-256 of a compact JSON text as `JSON.stringify` writes it
(no space; in strings `\"`, `\\`, `\b`, `\f`, `\n`, `\r`, `\t`, `\u00xx` in lower case for
the other characters below U+0020, every other character as itself, hashed as UTF-8):
of the IR in the member order the compiler built it (as in JavaScript, member names
that are array indices come first, in numeric order), and of a span table as `[[pointer,
[startLine, startCol, endLine, endCol]], …]` sorted by pointer in UTF-16 order. The
IR is left out because it is the size of the input and is pinned elsewhere (`hashes`,
and `programs/` for the golden programs); the diagnostics, `ok` and the hashes are
always stored whole. The results, by door:

- `load`: `{ program?, spans, diagnostics }` (`program` when the input was read);
- `check`: `{ program?, spans, diagnostics, ok, hashes? }` (`hashes`, `{ program, defs }`,
  when `ok`);
- `load_modules`: `{ modules: { <name>: digest, … }, problems: [{ file, diagnostics },
  …] }`;
- `check_patch`: `{ ok, hash?, diagnostics, governance, requires_approval, program? }`;
- `apply_patch`: `{ ok, diagnostics, governance, program?, hash? }`;
- `check_subprogram`: `{ ok, diagnostics, program?, hash?, workflow? }`;
- `check_amendment`: `{ ok, diagnostics, program?, hash? }`;
- `validate_lock` and `denial_diagnostics`: the array of diagnostics;
- `acs_target`: the whole target, `{ format, acs_version, program, binding, agents,
  profile, diagnostics }` (`program` and `binding` are hashes; `agents` holds each
  manifest and Rego text).

A diagnostic is as in `diagnostics/`: `code`, `severity`, `message`, `at` (`path`,
`span`), `docs`, and `facts` and `repair` where it has them, in that order as the
compiler builds it.

### shared-N.json

`{ "format": "mandate/vectors/corpus/shared/0.1", "part": N, "parts": M, "items": { …
} }`, one item on each line, by key in UTF-16 order across the parts. The texts and
the values that entries name, each stored once however many entries name it. The key
is the first 16 hex digits of the SHA-256 of the item's compact JSON text (of the text
as a JSON string, with its quotes, or of the value). An item is one of:

- `{ "text": "…" }`: a text;
- `{ "parts": [[piece, count], …] }`: a text over 4096 code units that repeats, as
  pieces: each piece repeated `count` times, all joined (the 1 MiB inputs of the tests
  of the limits);
- `{ "value": … }`: a JSON value: a program's or a module's IR, or a lock.

### summary.json

`{ format, calls, distinct_calls, entries, shared, by_door, by_file, by_code, left_out,
not_recorded }`: `calls`, the calls the suite made to a door (each test's, as often as it
made them); `distinct_calls`, how many distinct ones; `entries` and `shared`, how many
of each are stored; `by_door`, entries by door (every door, in the order above);
`by_file`, entries by test file; `by_code`, diagnostics in stored results by code;
`left_out`, `[{ id, door, files, reason }]`, the distinct calls not stored, with why;
`not_recorded`, calls whose arguments could not be noted at all, by reason. A call is
left out when the same input gave two results, when its input or result holds a lone
surrogate or a credential-shaped string (which the repository's secret scanner would
refuse), when its input holds a number that is not an integer (which the Rust reader
refuses: one call of `lock.test.ts` today), or when, made again from what would be
stored, it gives another result.

## The gates of 0.6

Language 0.6 (spec/library.md) is implemented in the Rust compiler alone; the
TypeScript reference compiler stayed at 0.5 until it was retired at the tag
`ts-reference-final`. Nothing the TypeScript wrote can hold 0.6, so it is
held by what a person writes and by what the Rust writes:

- **Conformance cases of 0.6**, `"language": "mandate/0.6"` in their `case.json`,
  with the expectation written by hand (codes, paths, facts), never generated. The
  Rust conformance gate runs them with the others and compares them whole, with no
  rule of `rust_only`. The TypeScript reference compiler's runners
  (`compiler/test/cases.test.ts`, `diagnostic-vectors.test.ts`, `diff-vectors.test.ts`,
  until the tag `ts-reference-final`) skipped them. The cases today: `S02f` (a 0.6 program
  checks), `S02g` (an unknown field of a 0.6 program, E0104), `S02h` (an unknown
  version, `mandate/0.9`, E0103, whose list has 0.6, 0.7 and 0.8), `E0140` (a 0.5 lock that carries `libraries`),
  `E0140a` and `E0140b` (a 0.6 lock with a malformed library and connector), and the
  25 of the 0.6 surface (`pub`, doc lines, closed imports: `P01`, `P01a`, `P01b`,
  `E0101` to `E0101g`, `E0104d`, `E1602` to `E1602c`, `E1603`, `E1603a`, `E1604` to
  `E1604c`, `E0120`, `E0120a`, `E0120b`), the 47 of the connectors (`T01`, `T01a`,
  `T01b`, `T02`, `T06`, `T06a`, `E1401` to `E1408` with their variants, `E0121` to
  `E0121b`, `E0120c`, `E0120d`, `E0140c`, `E0210a`, `E0220c` to `E0220e`, `E0301a` to
  `E0301c`, `E0320b`, `E0403a`, `E0408a`, `E1708m`), and the 55 of reviews, waivers and
  the batch commit step (`H06`, `H07`, `E1504` to `E1508` with their variants, `E1708b`
  to `E1708l`, `E0121c` to `E0121f`, `E0213a` to `E0213f`), and the 22 of the typing of
  0.6, each form as the runtime evaluates it (`E1505h` to `E1505l`, `E0210b` to
  `E0210e`, `E0220f`, `E0120e` to `E0120g`, `E0711`, `E0212`, `E0201a` to `E0201e`,
  `H08`, `E1506i`), `E0408b` (an effect in a workflow's `ensures`), and the 78 of
  patterns (`P02` to `P06b`, `E1301` to `E1307` with their variants, `E1602d`, `E1602e`,
  `E0104e`, `E0104f`, and the rules of earlier versions held in an expansion: `E1708n`,
  `E1708o`, `E1505m`, `E1506j`, `E1501a`, `E0301d`, `E0220g`, `E0210`), and the 13 of
  shapes (`N11` to `N11e`, `E1710` to `E1710b`, `E1711`, `E1711a`, `E1709d`, `E0104g`), and the
  2 of the class of a function's result (`E0220i`, `E1706f`), listed in
  `conformance/README.md`.
- **`golden/0.6.json`**: for every 0.6 program of the repository (each `.mdt` and
  `.ir.json` file of `fixtures/library/`, 10 today, 114 outputs), the digest of each
  output text, in the shape of `vectors/golden/outputs.json`
  (`crates/mandate-testkit/tests/golden_0_6.rs`). The texts are made by the code of
  `crates/mandate-testkit/tests/outputs/`, which the same test holds to every digest
  of the TypeScript's golden file. A program is given the modules its imports name
  (`summarize.mdt` the module `shared.mdt`, beside it; `drafts.mdt` and `review.mdt` the two modules of
  `acme.connectors/`); every one checks with its
  modules, and one that imports a module of `fixtures/library/` is refused when
  checked alone, at that import (E1604), so that it has no `hash` output. The shaped
  migration, `migrate-all.mdt`, has three outputs more: `check_subprogram` of each
  sub-program of `migrate-all.plans/` under its envelope.
- **`diagnostics-0.6/`**: the whole result of every compile case of 0.6 and of the
  checks and `load` of every 0.6 program, in the layout and formats of `diagnostics/`
  (`conformance-1.json`, `golden-1.json`, `summary.json`;
  `crates/mandate-testkit/tests/diagnostics_0_6.rs`). They hold the messages and spans
  the cases do not compare.

Both files are written by the Rust, and only on purpose: a normal run makes them
again and fails when the committed file differs; `MANDATE_UPDATE_0_6=1` (passed on by
`scripts/wasi-test.mjs`) writes them instead. They catch a regression; they do not say
a rule is right, which the cases do. Beside them,
`crates/mandate-testkit/tests/language_0_6.rs` checks every 0.5 fixture and every 0.5
conformance case with only its header rewritten to 0.6, against its 0.5 run (version
and hashes aside; a program 0.6 reads otherwise on purpose, because it imports a module
its check is not given or has a `///` line, would be left out by a named rule that lists
it, and none does), and that every code whose reference is the Rust compiler
(`mandate_ir::codes`, `Reference::Rust`) and was added by 0.6 (every one but those
`mandate_ir::codes::CODES_0_7` lists) has a case of 0.6 that expects it, and every
code a case of 0.6 expects is in the table.

## The gates of 0.7

Language 0.7 (spec/attention.md) is the Rust compiler's alone too, and is held the
same way, by gates of its own beside those of 0.6:

- **Conformance cases of 0.7**, `"language": "mandate/0.7"`, written by hand and
  skipped by the TypeScript reference compiler as those of 0.6 were, until it was
  retired at the tag `ts-reference-final` (`RUST_ONLY_LANGUAGES` is `mandate/0.6` and
  `mandate/0.7`). The cases today: `S02i` (a 0.7 program checks), `S02j` (an
  unknown field of a 0.7 program, E0104), `S02k` and `S02l` (a 0.7 program with a lock
  of format 0.6, and of 0.7), `E0140d` (an unknown field of a 0.7 lock, E0140), `E1509` to `E1509b`, the stages: `A01` to `A01b`, `E0101h`, `E0104h` to `E0104j`, `E1901` to
  `E1901b` and `E1902` to `E1902g`, and the reports: `A02` to `A02b`, `A03`, `E0101i`,
  `E0104k` to `E0104o`, `E0121g`, `E1501b`, `E1502a`, `E1705b`, `E1705c`, `E1903` to `E1903e`, `E1904`
  to `E1904v` and `E1905` to `E1905g`, `std.patterns` 2.0.0: `E1609` to `E1609c`,
  `E1603b` and `L10` to `L10e`, the attention bound: `E1906` to `E1906p`,
  `E1907` to `E1907c`, `E1908` to `E1908e`, `E1706c` to `E1706e`, `E1709e` to `E1709g`, `E1501c`, `E1501d`, `S04b`, `S04c` and `E0220h`,
  and the owner and the lock of 0.7: `A04`, `E1910` to `E1910b`, `E1911`, `E1911a`, `E1705d`,
  `E1501e`, `E1502b`, `E0140e` to `E0140h`, `E1307f`, `L11` and `L11a`, and E1909: `A05`,
  `E1909` to `E1909f` and `E1609c` (whose lock now gives the two roles their classes)
  (`conformance/README.md`, "Cases of 0.7").
- **`golden/0.7.json`**: for every 0.7 program of `fixtures/attention/` (eleven today,
  `asks.mdt`, `minimal.mdt`, `owner.mdt` (with its lock of 0.7, which gives role classes and asks for the
  promotion ladder), `reports.mdt`, `shapes.mdt`, `stages.mdt`, `view.mdt` (with its lock), and `batch.mdt`, `fan-out.mdt` and `maker-checker.mdt`,
  which apply the patterns of `std.patterns` 2.0.0 with their locks, and `invoices.mdt`, the acceptance program, with its lock and its libraries; 177 outputs), the digest of each output text, made
  by the code of `golden/0.6.json` (`crates/mandate-testkit/tests/golden_0_7.rs`).
- **`diagnostics-0.7/`**: the whole result of every compile case of 0.7 and of the
  checks and `load` of every 0.7 program, in the layout of `diagnostics-0.6/`
  (`crates/mandate-testkit/tests/diagnostics_0_7.rs`; the code is shared with
  `diagnostics_0_6.rs`, `tests/rust_diagnostics/`).
- **`attention-0.7/facts.json`**: the attention facts of every workflow of every 0.7
  program of `fixtures/attention/` (23 workflows of 11 programs today), and of a sub-program, as the door `attention_facts`
  gives them with the program's modules, `{ "<program>": { "<workflow>": <facts> } }`
  (`crates/mandate-testkit/tests/attention_0_7.rs`, which also holds the door to the
  function, `mandate_check::attention_facts`). Their shape is below ("The attention facts").

- **`attention-0.7/view.json`**: the attention view of every workflow of every 0.7
  program of `fixtures/attention/`, as the door `attention` (a Rust-only door of
  `mandate-views`, `RUST_DOORS`) gives it with the program's modules and its lock (the
  `<name>.lock.json` beside it), `{ "<program>": { "<workflow>": { "json", "md", "html" } } }`
  (`crates/mandate-testkit/tests/attention_view_0_7.rs`). **What the Node server matches
  (`bridge/test/cli-replay.test.ts`, `bridge/test/mcp-replay.test.ts`):**
  - the command `view <program> --attention --workflow W --format json|md|html` gives these
    texts for that workflow (the JSON as the door gives it, pretty-printed; the Markdown and the
    HTML are the document `# Attention: W`);
  - without `--workflow`, the JSON is one object `{ format, kind, program, workflows: [view] }`
    (also for a program of one workflow), and the Markdown and the HTML are one document, the
    program's title and a `## Attention: W` heading for each workflow (for a program of one
    workflow, the document of that workflow); the digests of these are in `golden/0.7.json`
    (`view --attention --format json|md|html`);
  - the MCP `project` tool with `view: "attention"` answers in JSON, as the other views of
    `project` do (the content text is the view pretty-printed): with `workflow` the view of
    that workflow (`"<w> is not a workflow of this program"` for another name), without it the
    object of every workflow, the very text the command prints with `--format json`; it takes
    `lock` and `libraries` (the lock's `std.patterns` pin is read) and answers a program
    before 0.7 with `"view attention is of a program of language 0.7 or later"`. The stored
    conversations `project-attention-0.7` and `authoring-0.7` of `mcp/` ask for this view, and
    `crates/mandate-cli/tests/mcp.rs` holds the native answer to the command's output.

The four are written by the Rust with `MANDATE_UPDATE_0_7=1` (passed on by
`scripts/wasi-test.mjs`) and compared on every other run. Beside them,
`crates/mandate-testkit/tests/language_0_7.rs` checks that a 0.6 program relabelled
`mandate @ 0.7` checks as it did: every 0.6 program of `fixtures/library/` (10, every
output of `golden/0.6.json`), and every compile case of 0.6 whose program declares
0.6 (253 of 267: the five library cases have no program, and nine cases of 0.6 hold a
program of another version), with the whole result of its door; only the version's
text may differ, and the hashes, each only as a renaming. It also checks that every
code 0.7 adds (`CODES_0_7`: E1509, E1901 to E1911) has a case of 0.7 that expects it.
`crates/mandate-testkit/tests/asks_0_7.rs` holds the attention bound on generated
programs (240 programs, 908 counts): a body of the constructs of the table of sites,
`if`, `switch`, `loop max_iter n`, `par` (`restart_all` nested through calls), `on error`, a contract's `require`, a map's body and calls, against the generator's own count, role by
role; the body in a loop of k rounds is k times it, an `if` of two bodies the larger,
a body moved into a function called twice twice it.
`crates/mandate-testkit/tests/stages_0_7.rs` checks that a stage changes nothing but
where the statements after it stand: each of those 0.6 programs, relabelled 0.7 and
with stage markers put into the top level of each body of a workflow written out and
of a pattern (seeded by its path; the first statement always), gives every output
the relabelled program gives, value by value, its paths `/defs/D/body/i` and its
spans' lines moved by the markers before them, the IR and `fmt` with the markers
taken out, and the same static nodes, costs and role sites; only the hashes may
differ, as a renaming. The same test puts reports of pure fields in the same
places (before every statement a marker may stand before, to the first role the
program names or its lock binds, in a pattern to its first role slot): every output,
node count and cost is the same, and the role sites are those of the unmarked
program and one more for each report its workflows hold.
`crates/mandate-ir/tests/language_0_7.rs` holds the two schemas of 0.7 to those of 0.6,
pointer by pointer (the IR schema of 0.7 adds the statements `stage` and `report`, and
`ReportField`).

### The attention facts

The door `attention_facts` (a library door of `mandate-check`, `LIBRARY_DOORS`, with no
TypeScript function) takes what the door `check` takes and the name of a workflow,
`{ text, kind, opts?, workflow }`, checks the program as `check` does (asking for the
running program), and gives the facts of that workflow, or `null` when the program does
not check, is older than 0.7 or defines no such workflow. The facts are of the running
program, the program a run runs (`check`'s `linked`, the expansion for a workflow that
applies a pattern): every `path` is the JSON Pointer of a statement there, the one the
runtime runs (its command ids are these paths with `@k` for a loop's iteration and the
like, and a sub-program's command before them). A field's `type`, `class` and `known`
are what the static checks' typing gave its value. The shape, `mandate/attention/0.1`,
for `MatchAll` of `fixtures/attention/reports.mdt` (the program hash shortened):

```json
{
  "format": "mandate/attention/0.1",
  "workflow": "MatchAll",
  "program": "sha256:e79e…",
  "stages": [
    { "path": "/defs/MatchAll/body/0", "name": "collect", "title": "Collect the items", "index": 0 },
    { "path": "/defs/MatchAll/body/3", "name": "work", "title": "Work on each item", "index": 1 },
    { "path": "/defs/MatchAll/body/5", "name": "exceptions", "title": "Decide on the exceptions", "index": 2 },
    { "path": "/defs/MatchAll/body/7", "name": "commit", "title": "Commit what was accepted", "index": 3 }
  ],
  "reports": [
    { "path": "/defs/MatchAll/body/2", "role": "accountant", "title": "Items collected", "stage": "collect",
      "multiplicity": 1,
      "fields": [ { "name": "items", "type": "Int", "class": "confidential", "known": "plain" } ] },
    { "path": "/defs/MatchAll/body/9", "role": "accountant", "title": "Batch done", "stage": "commit",
      "multiplicity": 1,
      "fields": [ { "name": "posted", "type": "Int", "class": "confidential", "known": "plain" },
                  { "name": "declined", "type": "Int", "class": "confidential", "known": "plain" },
                  { "name": "failed", "type": "Int", "class": "confidential", "known": "plain" } ] }
  ]
}
```

- `stages`: the top-level stages of the workflow's body in order, `index` from 0.
- `reports`: every report of the body in the order of a depth-first walk; `role` the
  role it is addressed to (in an expansion, the one the application binds); `stage` the
  name of the stage of the top-level statement it stands in, or `null`; `multiplicity`
  how many times one run can show it, an integer or `"unbounded"` (1 at the top level
  and in a branch, `n` in `loop max_iter n`, multiplied through nested loops, twice in a
  branch of a `par` that `supervise restart_all` runs again).
- `fields`: in the order written; `type` as the compiler shows a type; `class` the data
  class of the value; `known` one of `verified`, `plain`, `model` (`Inferred`, a model's
  output) and `external` (`Untrusted`, outside content): the level of the type, the
  weakest wrapper deciding, also among the wrappers of its elements and fields, and no
  better than the weakest value the field is made of (a template that interpolates a
  model's output is a model's output), but for a count `len` gives, which is `plain`.
- Every list is an array, since the canonical form sorts an object's members and the
  order is the order a person reads; a consumer that looks a node up builds its index
  from `path`. The members of the attention bound (below) came after these, which
  they did not change; a consumer ignores a member it does not know. The facts are no
  part of the IR or of any hash, and asking for them changes nothing `check` gives.

After `reports`, the attention bound (spec/attention.md "The attention bound",
`crates/mandate-check/src/asks.rs`): every question a run can put to a person, every
effect site, the totals, the declared `asks`, and the rows out of the total. For
`Planning` of `fixtures/attention/asks.mdt` (a review that escalates, an approval, a
merge the envelope hands to a person, a `plan`; the program hash, the paths of the
second review row and the governance row shortened):

```json
{
  "questions": [
    { "path": "/defs/Planning/body/2/value", "wait": "/defs/Planning/body/2/value", "kind": "review",
      "role": "accountant", "shown": "public", "known": "plain", "deadline_ms": 86400000,
      "on_no_answer": "escalates", "escalates": { "to": "finance_lead", "deadline_ms": 86400000 },
      "stage": "review", "multiplicity": 1, "only": null, "items": 4, "waivable": ["Short.short"] },
    { "path": "…/body/2/value", "wait": "…", "kind": "review", "role": "finance_lead", "shown": "public",
      "known": "plain", "deadline_ms": 86400000, "on_no_answer": "declined", "stage": "review",
      "multiplicity": 1, "only": "on_escalation", "items": 4, "waivable": ["Short.short"] },
    { "path": "/defs/Planning/body/4/value", "wait": "/defs/Planning/body/4/value/contract/accept/owned/call",
      "kind": "verify", "role": "code_owner", "shown": "public", "known": "plain", "deadline_ms": null,
      "on_no_answer": "waits", "stage": "merge", "multiplicity": 1, "only": null,
      "contract": "Ready", "criterion": "owned" },
    { "path": "/defs/Planning/body/5/value", "wait": "/defs/Planning/body/5/value/authorize", "kind": "effect",
      "role": "release_manager", "shown": "public", "known": "verified", "deadline_ms": null,
      "on_no_answer": "waits", "stage": "merge", "multiplicity": 1, "only": null },
    { "path": "…/body/5/value", "wait": "/defs/Planning/body/5/value/governance", "kind": "governance",
      "role": "owner", "shown": "public", "known": "verified", "deadline_ms": null, "on_no_answer": "waits",
      "stage": "merge", "multiplicity": 1, "only": "governance_file" }
  ],
  "effects": [
    { "path": "/defs/Planning/body/5/value", "effect": "git.merge", "multiplicity": 1, "counted": true,
      "role": "release_manager", "batch": false, "stage": "merge" }
  ],
  "totals": {
    "questions": 5,
    "by_role": [ { "role": "accountant", "questions": 1 }, { "role": "code_owner", "questions": 1 },
                 { "role": "finance_lead", "questions": 1 }, { "role": "owner", "questions": 1 },
                 { "role": "release_manager", "questions": 1 } ],
    "reports": []
  },
  "asks": 5,
  "budget_exceeded": [
    { "path": "/defs/Planning", "wait": "/defs/Planning/on/budget_exceeded", "kind": "pause", "role": null,
      "shown": "public", "known": "plain", "deadline_ms": null, "on_no_answer": "waits", "stage": null,
      "multiplicity": 1, "only": "budget_exceeded" }
  ],
  "plans": [
    { "path": "/defs/Planning/body/7/value", "wait": "/defs/Planning/body/7/value/amendment",
      "kind": "plan", "role": "platform_lead", "shown": "public",
      "known": "model", "on_no_answer": "refused_to_lead", "stage": "finish", "multiplicity": 1,
      "from": "asks_left" }
  ]
}
```

- `questions`: one row for each place a run can ask, in the order of a depth-first
  walk; a site of a function or a contract is at its own path in the definition
  (`/defs/f/body/…`, `/defs/C/require/…`), once, with the times every call of it can
  reach it in all, the stage of its calls when they all stand in one (else `null`), and
  the highest class and the weakest level of every call. `kind` is one of a **closed list**,
  one name for each row of the table of sites, which the runtime tags every wait it
  opens with: `verify` (a `human.approve` of a criterion, `accept` or `invariant`, of the
  contract a `verify` checks against), `ask` (`human.ask`), `escalate`, `pause` (without
  `then`), `supervise_escalate` (`multiplicity` 5 for each run of the delegation),
  `effect` (an effect the program hands to a person: the envelope's `approve E by r`, an
  environment's `by human` tier, `owner` for an irreversible one), `changeset` (a
  member's authorization, at `…/members/<m>`, and the set's approver), `governance` (the
  owner's gate of an action that may carry a governance-class file: every effect and
  member but a connector's write tool and a batch commit step, marked `only:
  "governance_file"`, since only the action's `prepare` says which files it carries),
  `review` (and its escalation, `only: "on_escalation"`), `plan` (a lead's amendment
  request, in `plans`). `wait` is the wait in its **static** form: the site's IR path
  and the part the runtime adds for the wait (`/contract/<group>/<criterion>[/all/i]/call`,
  `/authorize`, `/governance`, `/escalate`), or nothing; with `kind` it names one row (a
  review and its `only: "on_escalation"` row share the review's wait), and the runtime
  tags each wait it opens with this static site. A run's command id is not this text
  (spec/attention.md "What each question records"): it adds iterations (`@i`, `#allN`,
  `[i]`, a delegation's attempt `#k` before `/escalate`), a function's site stands under
  its call (`<call>>f/…`), a contract's under its `verify` (`<verify>/contract/…`), a
  handler's under its episode (`/defs/W/on/i@n/…`), and a sub-program's under its command
  (`<plan>/program/<n>…`). `role` the role asked, or `null`; `shown` the highest data
  class of what it shows (the contract's arguments, the question's text, the review's
  map outcomes, the effect's parameters, at least the lead's class in a sub-program, and
  in a function or a contract at least what its calls and `verify`s hand it, through
  every caller) and `known` how that is known, both as the static checks' typing gave
  them, with the floor of a report's field; `deadline_ms` from a
  constant `deadline:`; `on_no_answer` one of `waits`, `unmet` (an approval with a
  deadline), `escalates` (with `escalates: { to, deadline_ms }`, the escalated deadline
  counted from the escalation), `declined`, `refused_to_lead`; `multiplicity` as a
  report's; `only` `null`, `on_escalation` or `governance_file`. A `verify` row alone
  has `contract` and `criterion`, the names whose approval it is, as written; a review's
  rows alone have `items`, the most items its one decision is about (the bound of the
  map it reviews: its `max`, else the envelope's `agents`; or `"unbounded"`), and
  `waivable`, the criteria its roles may waive as `Contract.criterion`, in the order of
  the program (`[]` when none); no other row has these members. `known` is no better
  than what the value is made of, through bindings, templates and functions' results,
  as a report's field (spec/attention.md "What is shown"). Under the runtime's
  configuration an authorization's suffix does not name its row: the owner's gate is
  the `governance` row of the effect's path whichever suffix its wait has, and an
  authorization by a role the effect's row here, else its `effects` row (one by path).
- `effects`: every effect site, an `effect` or a change set's member: `effect` its name,
  `counted` whether the total counts its authorization (the program hands it to `role`),
  `batch` a batch commit step, which never asks a person whatever the runtime's
  configuration says. At the start of a run the runtime adds the `multiplicity` of each
  site with `counted: false` and `batch: false` that its configuration hands to a
  person.
- `totals`: `questions` the total `T` (the larger branch of an `if`, so the roles'
  counts may add up to more), `by_role` `A`, each role by name and `null` (no role)
  last, `reports` `R`, the reports to each role. A count is an integer, or the string
  `"unbounded"` (a loop without `max_iter`, a recursion, a count past 2^53 − 1), which no
  reader takes for a number.
- `asks`: the `asks` the workflow's budget declares, or its envelope's; `null` without.
- `budget_exceeded`: the questions of the `on budget_exceeded` handler, or without one
  the pause the runtime falls back to (at `/defs/<W>`, waiting at
  `/defs/<W>/on/budget_exceeded`): `only: "budget_exceeded"`, out of the total, asked
  each time the budget runs out (`multiplicity` per time).
- `plans`: each `plan`, a row of its own, out of what is left of `asks`: each sub-program
  is held at its admission (its declared `asks`, or its static total), each amendment
  request counted when the lead asks it, decided by the envelope's owner. `wait` is
  `<plan>/amendment`, the static form of the request's wait; a run's command id puts
  the lead's turn and tool call between, `<plan>/step/<n>/tool/<k>/amendment`.

`facts.json` holds, beside the programs, the facts of a lead's sub-program that applies
a listed shape (`fixtures/attention/shapes.plans/noted.mdt`, under `Planning` of
`shapes.mdt`), as the runtime asks for them at its admission: the door given the
sub-program as its check reads it (`opened(sub, parent)`, `kind: "json"`), its parent
among `opts.modules`, and `opts.claim` `{ envelope, lead }`; its paths are in the
program it runs as (`running` of `check_subprogram`), the pattern's stages, its report
to the role the application binds, and its question.

## The gates of 0.8

Language 0.8 (spec/assurance.md) is read by the Rust compiler alone, and it behaves as
0.7 does but for the rules that page states: a program that begins `mandate @ 0.8` and
meets none of them gives what the same program gives under `mandate @ 0.7`, with the
version text and the hashes that carry it changed. It is held by gates of its own beside those of 0.7:

- **Conformance cases of 0.8**, `"language": "mandate/0.8"`, written by hand and
  skipped by the TypeScript reference compiler (`RUST_ONLY_LANGUAGES` now holds
  `mandate/0.6`, `mandate/0.7` and `mandate/0.8`): `S02m` (a 0.8 program checks), `S02n` (an
  unknown field of a 0.8 program, E0104), `S02o` (a 0.8 program with a lock of format 0.7),
  `E1609d` (a program of 0.7 imports a module of 0.8, E1609), `E1609e` (a program of 0.8
  imports a module of 0.7) and `E1603c` (a program of 0.5 imports a module of 0.8, E1603),
  and of the rules of 0.8: `E0301e` (a connector's tool, marked `irreversible` or not, as a member
  of a change set, E0301), `E0405d` and `E0405e` (a name bound again before an `on error` handler,
  E0405), `E0120h` (the handled `let`'s name in its handler, E0120), of a connector's tool
  marked `irreversible`: `E0405`, `E0405a`, `E0405b`, `E0405c` (E0405 in 0.8), `E0101j`,
  `E1401c`, `E1401d`, `E1505n` and `E1708p`, `E0240` to `E0240z` (G2: a model's
  output and critical effects, E0240, with the type of `Confident(x)`, E0210 and E0230), and
  `E0210f` to `E0210j` and `E0211` (where a key, a parameter and a template of a critical write
  come from, E0210 and E0211)
  (`conformance/README.md`, "Cases of 0.8").
- **`golden/0.8.json`**: for the 0.8 programs of `fixtures/assurance/` (`minimal.mdt` and `shop.mdt`: two
  programs, 17 outputs each), the digest of each output text, made by the code of
  `golden/0.6.json` (`crates/mandate-testkit/tests/golden_0_8.rs`).
- **`diagnostics-0.8/`**: the whole result of every compile case of 0.8 (52 cases) and of the
  check and `load` of every 0.8 program, in the layout of `diagnostics-0.6/`
  (`crates/mandate-testkit/tests/diagnostics_0_8.rs`; the code is shared with
  `diagnostics_0_6.rs`, `tests/rust_diagnostics/`).
- **`MANDATE_UPDATE_0_8=1`** writes these two, and only these two, as `MANDATE_UPDATE_0_7=1`
  writes those of 0.7; the same run without it compares byte for byte.
- **The relabelling gate**, `crates/mandate-testkit/tests/language_0_8.rs`: every compile case
  of 0.7 whose program declares 0.7 (the checks `check`, `check_amendment`,
  `check_patched` and `check_subprogram`, 134 today) and every 0.7 program of the fixtures
  (eleven) is given again with its header `mandate/0.8`, and its result must be what it is
  as 0.7 in everything but the version text and the digests that carry it (81 hashes
  renamed in the fixtures), and what the rows of its slices allow: G2 (E0240) refuses five
  fixtures as 0.8 and the cases `A01`, `A02`, `A05` and `E1609c`, whose rows allow the
  diagnostic, `ok` and the hashes of their checks and the outputs a refused program has not. It names what it leaves out: eight library cases, of `mandate publish` and `mandate upgrade`
  on the libraries `acme.reports` (`L10` to `L10e`) and `acme.owners` (`L11`, `L11a`), which have no program to relabel,
  and nine whose program declares another
  version (`A01b`, `A02b`, `E0104h`, `E0104k`, `E1603b`, `E1609`, `E1609a`, `E1911`, `E1911a`);
  a case of 0.7 added or taken away changes those lists, and the test fails until they are edited.
- **The upgrade check**, `runtime/test/upgrade-0_8.test.ts`: a package of 0.7 and a package of 0.6,
  each locked, that version 1.0.0 stored with a run waiting on a question (`runtime/test/fixtures/upgrade-1.0.0.json`,
  recorded at `3c4a87d`: the rows of the store and the bytes of the artifacts, the signed decisions, and what 1.0.0 did with the
  answer) start, resume and replay under the code of 0.8 as they did, and give the same check output (with the lock), hashes,
  card (Markdown and HTML, for 0.7) and package digest.

The relabelling gate holds, as rows of slice S5, the card's sentences of rule G3
(spec/assurance.md, "Idempotency across runs"): a batch commit step's key holds " across
runs of 0.8" where 0.7 says " within this run" (Markdown, HTML and `commits[].text`), and a
card with a write has one paragraph after its table of connector tools. In `golden/0.8.json` the
card of `shop.mdt`, which has a keyed write, has that paragraph, so its `md` and `html` digests
are those of the card with it (the JSON card is unchanged); `minimal.mdt` has no write and its
digests do not change.

The versions the Rust compiler reads list `mandate/0.8` in E0103 (the message and
`facts.expected`); the four stored files that print that list, `conformance/S02h/case.json`,
`vectors/diagnostics-0.6/conformance-1.json`, `vectors/mcp/apply-patch.json` and
`vectors/mcp/limits.json`, changed by that and by nothing else (S02h's unknown version
is now `mandate/0.9`), as did `bridge/test/facade-shape.json`'s record of `load` and `check`.

## run-traces/: what the TypeScript runtime did

Traces of the runtime in `runtime/` as its own tests drive it, at the commit
`index.json` names. They are evidence for the runtime written in Rust: the twin of a
program, given the same answers from outside, must do the same, or the difference must
have a row in `deviations.json`. A trace is not a rule. Where a trace and the
specification differ, the specification holds.

| File | Holds |
|---|---|
| `<test file>/<case>.json` | one trace, `mandate/run-trace/0.1` |
| `sources/` | the programs, the libraries and the large inputs the traces name by digest |
| `index.json` | every trace: its test, class, phase, use, flags, SHA-256 and deviations |
| `EXCLUDED.json` | every test case without a trace, and why |
| `deviations.json` | the known differences: a defect of the TypeScript, a new format, or a feature that is cut |
| `coverage.json` | the event types and action transitions the traces reach, and those they do not |

A trace has `given` (the programs, the steps the test took, and what the adapters
answered, in order), `seen` (what each step gave, the calls made, and the runs, events,
actions and records at the end), `sites` (the names of the program's commands) and
`servers` (the addresses of the tool servers).
Identifiers, digests and keys are renamed in the order they appear (`run1`, `op1`,
`dig1`), and times are relative to the first clock. The files are canonical JSON
(RFC 8785) in ASCII, and a line feed.

- `given.runtimes`: every runtime of the test and how it was set up, and `runtime` in a
  step says which took it (`uses`: the runtimes a command made for itself). It holds how
  decisions are taken and whose the keys are (no `member`: no lock names the key), the
  evidence keys, the timers, the store of artifacts, the adapters there are and the
  class of each tool. `rate_limits`, `violation_limit`, `plan_check_ms`, `libraries`
  and `evidence.in_process_methods` are there only when they were set. `same_as` is one
  runtime whose settings the test changed.
- `P1#2`: a package with the digest of `P1` and another content.
- `use`: an `oracle` can be compared step by step. `evidence` cannot be replayed as
  it is, and its flags say why: the test wrote to the store (`tampered`), called below
  the runtime's doors (`driven_below_the_api`), replaced a part (`mocked`,
  `patched:*`), ran steps at once (`concurrent`), shares a setup, gave a function or an
  object the recorder cannot write down (`unrecorded_argument`), gave a value too large to
  keep (`given_cut`), or depends on something outside that is not recorded
  (`outside_not_recorded`, `adapter_not_recorded`): the egress proxy, or the host's own tools.
- `phase`: the phase of the main plan that needs the behaviour. `later` is a kept
  behaviour with no phase yet, the agent loop with tools among them.
- `order: partial`: branches of a `par` or a `map` are sorted by branch. Their order
  against each other means nothing.
- The counters `revision` and `fence` are left out of what is seen, and stay in a
  decision that was given. A twin takes the revision from its own run.
- `raw` holds the text of an error. It is never compared.
- `$source` names a file of `sources/`. `$large` is a value left out for its size: its
  length in characters, and its SHA-256. `$utf8` is a value of bytes, written as text; in
  `$latin1` each character is one byte.

`runtime/harvest/run.mjs` writes the folder. It runs the tests unmodified, with a
recorder around the runtime's entry points, and `runtime/harvest/manifest.json` gives
every test file its class. It fails when a file or a case is not accounted for, when a
test fails, or when a trace holds a path or a name of the host. After `npm ci` and
`npm run build`:

```sh
node runtime/harvest/run.mjs --check   # harvest again and compare with what is here
node runtime/harvest/run.mjs           # harvest and write
```

The traces were recorded on Windows. A case that skips itself there is in
`EXCLUDED.json`. CI does not harvest.
The tag `ts-runtime-final` names the last commit that holds both the TypeScript runtime and
this tool as the traces were made.

## v1/: the formats of 1.0

These vectors belong to the pages of `spec/v1/`. A case names the rule it holds a
reader to, and the page wins over the vector. The expected results come from the
JavaScript here, which shares no code with the Rust that is held to them.

| Directory | Page | Written and checked by |
|---|---|---|
| `v1/canonical/` | `canonical.md` | `v1/make-a.mjs` |
| `v1/ir/` | `ir.md`: programs, texts, the order of texts, templates, functions | `v1/make-a.mjs` |
| `v1/lock/` | `lock.md` | `v1/make-a.mjs` |
| `v1/decision/` | `decision.md` | `v1/make-b.mjs` |
| `v1/journal/` | `journal.md`: exports and the trust document to check them with | `v1/make-b.mjs` |
| `v1/values/` | `canonical.md` and `ir.md`: exact numbers, dates, texts, tables | `v1/values/make.mjs` |

```sh
node vectors/v1/make-a.mjs --check        # without --check it writes the files
node scripts/rules.mjs                    # what proves each rule: spec/v1/proofs.md; --write writes it
node vectors/v1/make-b.mjs                # with --write it writes the files
node vectors/v1/values/make.mjs --check   # without --check it writes the files
```

CI runs all three, and `conformance/run/check.mjs` for the run cases of 1.0.
`v1/decision/browser.json` is the one file that no script writes: a real browser
made its signatures.

## Where the Rust compiler is not held to the TypeScript

### What "the same diagnostics" means

A gate holds the Rust compiler to a stored result of the TypeScript with every
member of it, in order, as text; nothing is masked but the one entry the Rust's
list of language versions has more ("The versions only the Rust compiler reads"
below). For a result of `check` and
the doors that stand on it that is `ok`, `hashes` and every diagnostic whole
(`code`, `severity`, `message`, `at` with its path and span, `docs`, `facts` and
`repair`), in the order the compiler gives them, with the members of each in
the compiler's order. The gates that do this:

| Gate | Against | Items | Test |
|---|---|---|---|
| golden outputs | the digest of each output text of every program (`check`, `load`, `ir --canonical`, `fmt`, `hash`, the views, `sandbox`, the card) | 234 | `crates/mandate-testkit/tests/golden.rs` |
| diagnostic vectors | the whole result of every compile case of `conformance/` and of the checks of every golden program | 193 | `crates/mandate-testkit/tests/diagnostics.rs` |
| diff vectors | the results of the comparing functions and the documents of 183 pairs | 183 | `crates/mandate-testkit/tests/diff_vectors.rs` |
| corpus | every call the TypeScript's own tests make to a front door, input and whole result | 1226 | `crates/mandate-testkit/tests/corpus.rs` |
| conformance cases | `ok`, the diagnostics one to one by `code` and `path`, `facts` as a subset, `hashes` (the rule of `conformance/README.md`; messages and spans are held by the diagnostic vectors) | 543: the TypeScript's 125, and 267 of language 0.6 and 151 of 0.7 written by hand | `crates/mandate-testkit/tests/conformance.rs` |
| syntax and spans | the IR, its span table, every diagnostic and the text `fmt` prints, for every input of `syntax.json` and `spans/` | 1056, 541, 480 and 21 | `crates/mandate-syntax/tests/` |
| written inputs | what the TypeScript gives for inputs written to reach what no stored result does (`crates/mandate-check/tests/*/inputs.json`, `crates/mandate-views/tests/data/inputs.json`), written by `scripts/caps-vectors.mjs`, `front-vectors.mjs`, `lock-vectors.mjs`, `static-vectors.mjs`, `doors-vectors.mjs` and `views-vectors.mjs` until the tag `ts-reference-final`, frozen since | | `crates/mandate-check/tests/`, `crates/mandate-views/tests/vectors.rs` |
| tool schema digests | the digest `schemaDigest` of `runtime/src/mcp-client.ts` (built to `runtime/dist`) gives for 34 MCP tools written as JSON text (no `outputSchema`, `outputSchema` empty or null, member order, nested and deep schemas, non-ASCII and astral names and strings, members sorted by UTF-16, lone surrogates, numbers JSON writes differently from their text, empty objects, a member given twice), with the canonical text it hashes, and 29 texts the door must refuse; written by `scripts/tool-digest-vectors.mjs` (found by the `scripts/*-vectors.mjs` loop of CI and `docker/run-job.sh`) | 34 tools, 29 refused | `crates/mandate-check/tests/connector_doors.rs` (door `tool_schema_digest`) |
| MCP tool list of 0.7 | the output text of the door `mcp_tools` for `mandate/0.7` (`vectors/mcp-tools/mcp-tools-0.7.json`: the tools with their input schemas, and what the modern protocol era adds), written by the Rust with `MANDATE_UPDATE_0_7=1` and compared on every other run; beside it the test holds the set of differences between the frozen list and the list of 0.7 (each a change `spec/attention.md` names), that the door answers the same twice, and that no tool signs, approves, decides or promotes | | `crates/mandate-check/tests/mcp_tools.rs` (door `mcp_tools`) |
| JSON doors | the output text of every call of `crates/*/tests/json_doors/inputs.json`, each through a door of `doors.json` beside it and through the TypeScript function it stands for, serialised by the door contract (`scripts/json-doors-vectors.mjs`, its function `doorJson`, until the tag `ts-reference-final`; frozen since); every door has a call | 159 calls over 46 doors (`mandate-check`) and 68 over 13 (`mandate-views`), each also through the dispatcher of `mandate-doors` | `crates/mandate-check/tests/json_doors.rs`, `crates/mandate-views/tests/json_doors.rs`, `crates/mandate-doors/tests/doors.rs` |
| run-time authority decisions | the output of every recorded case of `bridge/test/authority-cases.json` and every generated case of `authority/cases.json` (see its section), through the JSON door of its function, twice, as a value and as text | 169 and 1227 | `crates/mandate-check/tests/authority.rs` |

Each gate prints `ran N, passed M, pending K`. A pending item is held to failing by
omission only (the Rust gives the stored diagnostics with some left out, in order, and
nothing else); every pending list is empty, and a gate fails when a pending item
passes or a list names no item. When a golden output does not match, the texts the
golden gate writes with `MANDATE_GOLDEN_OUT` (see "The golden output texts") show
the difference against those of another build.

Two of these compare less than a whole result, for a reason: the conformance gate
leaves messages and spans to the diagnostic vectors, which run the same cases; and
the `check` calls of the lock vectors (`scripts/lock-vectors.mjs`, retired) are compared on the diagnostics of
the lock (E0140 to E0142, E0504, W0504, E0903 to E0905, E1502, E1802, E1803) and on
`ok`, since their inputs are written to reach the lock alone.

### What they do not reach

Everything the Rust compiler is knowingly not held to, with how many and where it is
listed by name. Each list is in the test that holds the Rust to the rest, and a test
fails when an entry of a list passes or names nothing.

- **The versions only the Rust compiler reads: 17 stored results, by one rule.** The
  Rust compiler reads languages 0.6 (spec/library.md), 0.7 (spec/attention.md) and
  0.8 (spec/assurance.md), which the TypeScript never will, so what lists the versions a compiler reads has three
  entries more: E0103's message (`… or "mandate/0.5" or "mandate/0.6" or
  "mandate/0.7" or "mandate/0.8"`, and the parser's `'…'` form) and its `facts.expected`, and
  `LANGUAGE_VERSIONS` of the `tables` door. Beside them, the door's
  `LANGUAGE_VERSION`, the newest version, is `mandate/0.8` where the TypeScript's is
  `mandate/0.5`. Before any comparison with a stored result of the TypeScript,
  `mandate-testkit`'s module `rust_only` takes `mandate/0.6`, `mandate/0.7` and `mandate/0.8` out of
  that list (`KNOWN_VERSIONS`) and gives `LANGUAGE_VERSION` the TypeScript's value
  (`NEWEST_VERSION`); nothing else is changed, and no other module changes a result
  before it is compared. Each gate that applies the rule counts the stored results it
  changed something in, and `rust_only::PINNED` holds the count, so the rule cannot
  come to cover more without a commit that says so: invalid IR diagnostics
  (`crates/mandate-ir/tests/schema.rs`) 5; syntax vectors (`crates/mandate-syntax/tests/syntax.rs`)
  2; diagnostic vectors 2; conformance cases 2 (S02a and S02b, run by the Rust but
  written for the TypeScript); corpus 5 (the stored results that hold an E0103, which
  the corpus counts when it is read, since its test compares one entry at a time); the
  JSON doors of `mandate-check` 2 (the `tables` call, and the `codes` call of the next
  item; the count is kept by the directory of the calls, `json doors of crates/mandate-check/tests/json_doors`, so the same call set is pinned once whether its own test or the dispatcher of `mandate-doors` runs it). No golden output, diff vector or
  version gate holds an E0103. A case or vector of 0.6 is compared whole, with no rule.

- **The codes only the Rust compiler has: 1 stored result, by one rule.** The table of
  codes has the rows of language 0.6 (E1602 to E1604, E1401 to E1408, E1504 to E1508,
  E1301 to E1307;
  `Reference::Rust`), after
  every row of the TypeScript's, and the `codes` door gives the whole table. Its one
  stored call (`codes: the table`, in `crates/mandate-check/tests/json_doors/`) is
  compared with those rows taken out (`rust_only::RUST_CODES`), the others whole and in
  their order; it is counted in the JSON doors' 2 above. No other stored result holds
  the table: `vectors/codes.json` has the TypeScript's rows alone (see `codes.json`), the
  `tables` door's `CODES` is the TypeScript's rows, and the `explain` calls stored ask
  for codes of 0.5. What the doors answer for the rows of 0.6 is held by
  `crates/mandate-check/tests/language_0_6.rs`.

- **The corpus: nothing excluded.** `OUT_OF_SCOPE` (whole doors) and `EXCLUDED` (single
  entries) in `crates/mandate-testkit/tests/corpus.rs` are both empty: the ACS/Rego
  target and the envelope card are ported, and the gate prints `corpus acs_target: ran
  2, passed 2` and `corpus: 1226 entries, ran 1226, excluded 0`.
- **`KNOWN_PATCH_DIFFERENCES` in `crates/mandate-views/tests/vectors.rs`: 8 of the 129
  written patch inputs.** Four set `__proto__` as the last token of an `add`
  (`proto-add-defs`, `proto-add-root`, `proto-then-add`, `proto-smuggle-plain`): in
  JavaScript that sets the prototype of a plain object, whose members the schema
  validation then sees; Rust has no prototypes, adds no member, and the patch does
  nothing. Four have a `path` or `op` that is not a string (`path-missing`,
  `path-number`, `path-null`, `path-array`): the TypeScript throws a `TypeError` and
  puts the value itself in `at.path`; Rust reads it as the text a template would
  give. The gate prints `patches: 8 of 129 known to differ`.
- **`THROWS_IN_TYPESCRIPT` in `crates/mandate-check/tests/statics.rs`: 1 of the 38
  written checks.** A type named like a member of `Object.prototype` (`a type named
  toString where another is expected`): `NUMERIC_WIDENING[ua.name] ?? []` reads a
  function, and the TypeScript throws a `TypeError`. Rust has no such member and gives
  the E0201 for the mismatch, which the test holds to the documented text.
- **The deepest programs: 11 shapes** (`deep` in `crates/mandate-check/tests/statics/inputs.json`,
  the test `the_deepest_programs_that_load_are_checked_as_the_typescript_checks_them`).
  Each is a program as deep as one that loads can be (64 definitions, an IR 64 deep).
  Node's default stack is too small for the TypeScript to check most of them (it throws
  `RangeError`), so the retired `scripts/static-vectors.mjs` checked them in a worker thread with a
  256 MB stack and stores the digest of the result; the Rust is held to that digest within
  a stated stack (1 MiB under WebAssembly, 8 MiB natively). The reading of text has a
  limit of its own: the TypeScript reads the arguments of a call and the fields of a
  record literal without counting their nesting until V8's stack runs out (some 2,600
  to 3,000 levels), and throws `RangeError`; the Rust refuses the 65th level with
  `MDT-E0105`, as it does for every other nesting. The same holds for the canonical
  text of a capability that is a sum 200,000 long. These three are in
  `crates/mandate-syntax/tests/deep.rs` (`calls_nested_as_deep_as_the_size_limit`,
  `records_nested_as_deep_as_the_size_limit`, `a_capability_too_deep_for_typescript_to_sort`),
  where the Rust's diagnostic is written down; no vector carries these inputs.
- **The `fmt` round trip excludes 2 programs of 99: `conformance/E1402b/program.mdt` and `conformance/S11j/program.mdt`.**
  `crates/mandate-syntax/tests/roundtrip.rs` prints `excluded 2: does not read
  (refused with no program): conformance/E1402b/program.mdt (MDT-E1402); conformance/S11j/program.mdt (MDT-E0101)`. Each case expects
  that refusal; a file excluded by this rule must give an error and no program, and
  one that reads after all fails the gate. The 97 others (the six programs of 0.6 in `fixtures/library/` and the programs and modules of the 0.6 cases in `conformance/` among them; a 0.6 case whose text is refused gives it inline in its `case.json`, so it is not a file here) are read, printed, read back to
  the same canonical IR, and printed to the same text.
- **A lone UTF-16 surrogate.** A Rust string cannot hold one, so where the TypeScript's
  message quotes half of a surrogate pair (an unexpected character outside the Basic
  Multilingual Plane) the Rust holds U+FFFD, and no vector has such an input or
  message (`reader.json`, `syntax.json`); `crates/mandate-ir/tests/api.rs` says what the
  Rust gives. The corpus leaves out a call whose input or result holds one (none today).
- **`KNOWN_DIFFERENCES` in `crates/mandate-check/tests/json_doors.rs`: 2 inputs, held to
  what the Rust gives.** Neither is an input a valid program or lock can give, and no
  vector carries them; the test fails when the Rust gives the TypeScript's answer, so
  that the entry comes off.
  - `packaged_lock` of a lock that is a string with a character outside the Basic
    Multilingual Plane (`"a😀"`): the TypeScript spreads `{ ...lock }` by UTF-16 code
    unit and gives `{"0":"a","1":"\ud83d","2":"\ude00"}`; the Rust spreads by code point
    and gives `{"0":"a","1":"😀"}`, so the package hash differs too. The halves of a
    surrogate pair are lone surrogates, which a Rust string cannot hold (see above). A
    lock is an object (the schema refuses any other value, E0140), and a string of the
    Basic Multilingual Plane is spread the same in both (a vector of the
    retired `scripts/lock-vectors.mjs` and a call of the doors hold that).
  - `sandbox_requirements` of an agent whose `budget.time.ms` is not a number
    (`"20m"`): `agentTimeout` gives the value as it is, and the requirement's
    `limits.timeout_ms` is `"20m"` in the TypeScript; the Rust reads `time.ms` as an
    integer and gives `null` (and where only the skills have a time, the TypeScript's
    `Math.max` turns their values into numbers, `NaN` written `null`). The schema
    requires `time.ms` to be an integer (`$defs/Budget`), and the requirements are made
    of a program that checks. Carrying any JSON value there would change the type of
    `SandboxRequirement::timeout_ms` and of `requirement_for`'s parameter, and copy
    `Math.max` over JavaScript's `ToNumber`. The `requirement_for` door takes
    `timeoutMs` as a number or `null` and answers `bad_input` to a string (the
    TypeScript puts the string in `limits.timeout_ms`), as the door contract says for a
    member of the wrong JSON type.
- **One corpus call: 1 of the 1227 distinct calls.** The `validate_lock` call of
  `compiler/test/lock.test.ts` whose input holds a number that is not an integer, which
  the strict reader refuses (`left_out` in `vectors/corpus/summary.json`). The same
  `summary.json` says that a call is also left out when it gave two results or holds a
  credential-shaped string; none does.
- **`LAXER` in `crates/mandate-views/tests/json_doors.rs`: 12 documents and views the
  views' doors refuse where the TypeScript answers.** Each is outside the TypeScript's
  types (a string where an array is, which the TypeScript iterates as its characters; a
  mark or a language that is not of its type, read by its truthiness or written as text;
  a member of a view that is not of its type, written as it is), and the typed reader of
  the Rust's doors answers `bad_input` (`to_markdown`, `to_html`, `architecture_blocks`,
  `authority_blocks`). The test holds each to that refusal and names what the TypeScript
  gives. No document or view the compiler makes has such a member, and the bridge's
  comparison of the two compilers in its tests (`bridge/test/compare.ts`, until the tag
  `ts-reference-final`) excused none: a call with one was a divergence.
- **A lone UTF-16 surrogate in a document given to `toMarkdown` or `toHtml`, through
  the bridge.** A request to the module cannot carry one (its reader refuses it, as the
  IR's does), and a document can hold text a model wrote. So the bridge sends each lone
  surrogate of the document as U+FFFD (`bridge/src/rust.ts`, `wellFormed`), and the Rust
  writes U+FFFD where the TypeScript wrote the surrogate through. Until the tag
  `ts-reference-final` the bridge's tests compared the two with the TypeScript's lone
  surrogates as U+FFFD (the rule `rendering-lone-surrogate` of `bridge/test/compare.ts`). Every other value a request
  cannot carry is the next entry's.
- **A value a request cannot carry, through the bridge: answered by the
  TypeScript, refused by the bridge.** The module's strict reader takes integers within
  ±(2^53−1) only, no −0, no lone UTF-16 surrogate, at most 128 levels of nesting; JSON
  has no hole in an array and no `undefined` in one, which `JSON.stringify` would write as
  `null` where the TypeScript reads them otherwise. A value of these (a fraction, −0, a lone
  surrogate anywhere but a document given to `toMarkdown` or `toHtml`, a hole, an
  `undefined` item, nesting past 128, or what is not JSON at all) is never changed to fit:
  the bridge refuses the call (`CompilerFailure`, kind `unrepresentable`, naming where by a
  JSON Pointer and what kind of value, never a string's text). The TypeScript answers it
  (an E0106 or E0107 for a program or a lock, a refusal or an answer elsewhere). What each
  caller then gives: a package loaded with such a program or lock is refused
  (`load_verification_failed`, where the TypeScript gives the diagnostic and also refuses
  it); a lead's sub-program or amendment that holds one is `check_failed`, with the pointer,
  where the TypeScript gives the E0106 or E0107; a run whose narrowing, map or delegation
  meets one at run time stops for a person (`compiler_failed`), where the TypeScript
  answers (`notText`, a `bad_scope` violation, for a narrowing whose value is a number); the
  command line exits 2, where the TypeScript's prints the diagnostic and exits 1; the MCP
  server answers with an error, where the TypeScript's answers the tool; a journal whose
  exported package holds one does not hold (`package_mismatch`), as in the TypeScript.
  The bridge's tests compare no such call: the Rust's refusal is thrown as it is.
