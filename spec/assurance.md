# Assurance (0.8)

**Status: in progress.** This page opens language 0.8. A program that begins
`mandate @ 0.8` is read everywhere that a program of 0.7 is read, and it
behaves as the same program does under `mandate @ 0.7` but for the rules this
page states: today the scope of an `on error` handler
([below](#on-error-in-08)). This version adds no construct and no diagnostic
code yet. What 0.8 will add is added to this page, section by section, with
the part that implements it. Language 0.8 is read by the Rust compiler alone, as 0.6
and 0.7 are (the TypeScript reference compiler, since retired, stopped at
0.5 and does not read it: E0103), and the runtime's compiler is the Rust
compiler's module and no other ([`library.md`](library.md#the-bridge)).

Everything on [`attention.md`](attention.md) holds for a 0.8 program as it
holds for a 0.7 one, the lock format included, and is not repeated here.

## Language

### Version gating

A file names the version first: `mandate @ 0.8`. Every rule of 0.7 holds
for a 0.8 program, and a 0.7 program relabelled `mandate @ 0.8` checks as it
did, but where a rule of this page says otherwise: the same diagnostics, whole (code, message, span, facts), and the same
`load`, IR, formatted text, views, document, card, comparison with itself,
`sandbox` and sub-programs. What may differ is the version's text
(`mandate/0.8` for `mandate/0.7`, `mandate @ 0.8` for `mandate @ 0.7`) and
the hashes, whose domain prefix names the version, each only as a renaming:
a hash of 0.7 is the same hash of 0.8 wherever it stands, and no two hashes
of 0.7 are one of 0.8. The gate that holds this is
`crates/mandate-testkit/tests/language_0_8.rs`, over every program of
`fixtures/attention/` and every compile case of 0.7 that declares 0.7 (the
cases it leaves out it names: eight library cases, which have no program
to relabel, and nine whose program declares another version, which is no
program of 0.7). Its table of exceptions is empty: a slice of 0.8 that
changes an output of a 0.8 program adds a row there, naming the output and
the place, and a row that allows nothing is an error. The scope of `on
error` in 0.8 changes no output of those programs and cases, so it has no
row.

- **No new word.** The list of reserved words and the contextual words do
  not change.
- **The schema.** The IR of a 0.8 program is closed by its own schema,
  `spec/ir-0.8.schema.json`: the 0.7 schema with its `$id`, its `title`, its
  `description` and the `language` enum (`["mandate/0.8"]`) changed, and
  nothing else. The schemas of 0.1 to 0.7, and what they accept, do not
  change. Since 0.8 adds no member to the IR, the IR of a 0.8 program is the
  IR of its 0.7 program but for its `language`. A member that a later
  rule of 0.8 adds will be E0104 in the IR of an earlier program, since
  the earlier schema closes its objects; today a program of 0.8 whose IR has
  a member the 0.8 schema does not name is E0104, as one of 0.7 is.
- **The lock.** 0.8 has no lock format of its own. A lock names its own
  format in `lock` and is read by the schema of that format, so a program of
  0.8 is given the lock format of 0.7 (`mandate/lock/0.7`), and a lock of a
  format 0.8 would name (`mandate/lock/0.8`) is not read.
- **`std.patterns`.** The built-in library is unchanged: a program of 0.8
  that imports `std.patterns` without a pin reads 2.0.0, as one of 0.7 does,
  and may pin 1.0.0.
- **Unknown versions.** The cases and tests that hold `mandate/0.8` to be an
  unknown version move to `mandate/0.9`. E0103's list of known versions
  gains 0.8; the list is made from the language table, so it cannot lag.
  The four stored results that print the list (`conformance/S02h`, the
  result of that case in `vectors/diagnostics-0.6/`, and the two MCP
  vectors `vectors/mcp/apply-patch.json` and `vectors/mcp/limits.json`) are
  the only stored results of 0.1 to 0.7 that change, and each changes only
  by the entry `mandate/0.8` in the list (and `mandate/0.9` for the unknown
  version of `S02h`).
- **The tools.** The MCP server of the native `mandate` command says
  `mandate/0.8` for its language; its `tools/list` answer, bytes and all, is
  the list of 0.7, and the `spec` tool is unchanged ([`mcp.md`](mcp.md)). The
  `mcp_tools` door gives 0.8 the list of 0.7.

### A newer module

The rule of [`attention.md`](attention.md#stdpatterns-200) on a newer module
holds with 0.8 as the newest language: a program of 0.6 or later that
imports a module, or whose lock pins a library, of a language newer than its
own is E1609, and a program of 0.1 to 0.5 is E1603. A program of 0.8 reads
the modules of every earlier language. So:

- a 0.7 program that imports a 0.8 module is E1609 (`E1609d`);
- a 0.5 program that imports a 0.8 module is E1603 (`E1603c`);
- a 0.8 program that imports a 0.7 module checks (`E1609e`).

A module given to the check that has an error of its own is refused with
that error: a 0.7 program that imports a 0.8 module with an error gets the
module's error, not E1609.

### `on error` in 0.8

An `on error` handles the first statement before it that is not an `on
error` ([`core.md`](core.md), §8.7), and the run evaluates its handler in
the scope that statement ran in: without the names the statement binds, for
the statement failed before binding them. In a program of 0.8 the checker
resolves and types the handler in that same scope:

- In the handler, the name a handled `let` binds and each branch name of a
  handled `par` are what the run reads under that name before the
  statement: a binding of the body, or a definition of the module, such as
  a constant. A name that names nothing there is unknown: E0120 at the
  handler (`E0120h`), where the name resolution reads names. It does not
  read them in an argument of a call of anything but a function of the
  program, such as `len(y)`, in any language, so a handler `len(y)` is not
  refused ([`docs/KNOWN-LIMITS.md`](../docs/KNOWN-LIMITS.md)).
- A handler written as a supervision strategy (`restart`, `restart(max:
  2)`, `reconcile` …) is one only when nothing binds its name in that scope:
  no `let`, parameter, pattern or definition. A name that is bound is the
  value the run reads under it, and a call of it is E0120, a call of
  nothing the program can call. So `on error(UnknownOutcome) => reconcile`
  where a binding is named `reconcile` is E0712.
- After the handlers, the name of a `let` is the join of the statement's
  value and the handlers' values, as in 0.6 and 0.7. A `par` that fails
  binds none of its names, whatever its handler is, a strategy included: so
  after its handlers each branch name is the join of the branch's value and
  what the run reads under the name before the `par`, or the branch's value
  when the name names nothing there.
- A pattern is read the same way where the program checked is of 0.8: the
  names its handler gives are those of the scope before the handled
  statement, for the authority it brings (E1302) and for what an argument
  of a slot used there would name (E1306).
- A function of another module that the program reaches is typed with the
  program's rules. A name that a handler of it reads or calls, that names
  nothing in the scope the run evaluates that handler in, and that the
  statement it handles, or the statement of a handler around it, binds, is
  E0120 where the program first reaches the function, once per function and
  name, with the facts `definition`, `module` and `at`, as the other
  diagnostics of another module's definitions are: the module's own check,
  of 0.7 or earlier, reads that handler after the statement. It is found
  from the text of that function alone, so what another function reads,
  even one the handler calls, is not the handler's.

So a value that reaches a later check through such a name is one the run
can give there. A `let` or a `par` that binds a name again before a handler
that gives that name lends the handler nothing: with `x` first verified
against a contract no person approves and then bound again to a value
verified against one a person approves, the `x` after the handler is either
value, and an irreversible effect given it is E0405 (`E0405d` for a `let`,
`E0405e` for a `par`).

The runtime does not change, and neither do the checks of a program of 0.1
to 0.7, where the checker reads the handler with the names the handled
statement binds, a name after a failed `par` as the branch's value, and a
handler spelled as a strategy as one whatever binds its name
([`docs/KNOWN-LIMITS.md`](../docs/KNOWN-LIMITS.md)).

### A connector's tool in a change set

A connector's write tool is never a member of a change set (a read tool is
E1104 there). A member's use is scoped by its component's repository, so a
capability `tool.call(c, t)` that the workflow holds does not cover the
tool there, and the member is E0301 at `…/members/<component>`, whose
message names the capability that is missing rather than the shape
(`E0301e`). This is what the release 1.0.0
does for a program of 0.7, and 0.8 keeps it.

## What the runtime does

The runtime loads a package of language 0.8 with the rules it has for 0.7:
the same checks, the same card and the same approval. A package of an
earlier language is loaded and run as before. A package whose language is
unknown (`mandate/0.9`) is rejected at load. A package's modules are each
verified under the rules of their own language, so a 0.7 package that holds
a 0.8 module that its main does not import loads, and the module is
verified alone with the rules of 0.8; the main's check does not change, and
the card reads the main's version. A carried module that fails its own check
is refused at load, `load_verification_failed`, whatever its language.

## Acceptance

The scaffold is accepted when:

- a 0.7 program relabelled 0.8 gives every output it gave
  (`crates/mandate-testkit/tests/language_0_8.rs`);
- the 0.8 programs of `fixtures/assurance/` and the 0.8 cases of
  `conformance/` (`S02m`, `S02n`, `S02o`, `E1603c`, `E1609d`, `E1609e`) give
  the stored results of `vectors/diagnostics-0.8/` and
  `vectors/golden/0.8.json`, byte for byte;
- a package of 0.7 and a package of 0.6 that the release 1.0.0 stored, each
  locked, with a run waiting on a question, give the same check output,
  hashes, card (0.7) and package digest, and the run resumes with its signed
  answer, ends as it ended and replays; a second run of the package starts
  (the upgrade check, `runtime/test/upgrade-0_8.test.ts`, from a fixture
  recorded by the release itself). Packages of the other versions, from 0.1 to
  0.5, are not recorded.

The scope of `on error` is accepted when the cases `E0405d`, `E0405e` and
`E0120h` give their stored results, and each of their programs, and one that
binds a name of its own after the handler, gives as 0.7 what the release
1.0.0 gives, and when the same file holds the rest of the rule as 0.8 beside
0.7: a bound name spelled as a strategy, a constant after a failed `par`, a
pattern's handler and a handler of another module's function
(`crates/mandate-check/tests/on_error_0_8.rs`). A connector's write tool in
a change set is held by `E0301e`.
