# Assurance (0.8)

**Status: in progress.** This page opens language 0.8. A program that begins
`mandate @ 0.8` is read everywhere that a program of 0.7 is read, and it
behaves as the same program does under `mandate @ 0.7` but for the rules this
page states: today the scope of an `on error` handler
([below](#on-error-in-08)), a connector's write tool marked `irreversible`
([below](#a-connectors-irreversible-write-tool)) and what E0405 asks of an
irreversible effect ([below](#e0405-in-08)). This version adds no diagnostic
code. What 0.8 will add is added to this page, section by section, with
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
to relabel, nine whose program declares another version, which is no
program of 0.7, and six sub-programs and amendments whose parent is refused
as 0.8, each named with the diagnostics its parent gets). Its table of
exceptions holds a row for each output of a 0.8 program that 0.8 changes,
naming the output and the place: E0405 where a program built from
`fixtures/attention/asks.mdt` gets it ([below](#e0405-in-08)), and the note
on tool classes on the card ([below](#a-connectors-irreversible-write-tool)).
A row that allows nothing is an error. The scope of `on error` in 0.8
changes no output of those programs and cases, so it has no row.

- **No new word.** The list of reserved words and the contextual words do
  not change.
- **The schema.** The IR of a 0.8 program is closed by its own schema,
  `spec/ir-0.8.schema.json`: the 0.7 schema with its `$id`, its `title`, its
  `description` and the `language` enum (`["mandate/0.8"]`) changed, and
  one member added: a connector tool's `irreversible`, which is `true`
  ([below](#a-connectors-irreversible-write-tool)). The schemas of 0.1 to
  0.7, and what they accept, do not change. The IR of a 0.8 program that
  marks no tool is the IR of its 0.7 program but for its `language`. The
  member is E0104 in the IR of an earlier program, since the earlier schema
  closes its objects, and a program of 0.8 whose IR has a member the 0.8
  schema does not name is E0104, as one of 0.7 is. In the IR of a 0.8
  program two parameters of one definition (a contract, a function, an
  effect, an extern, a workflow, a pattern, a connector's tool, an agent's
  skill, an environment's read) that share a name are E0121, as they are
  in the text, since the run binds the last of them; so are they in a
  definition of an imported module that the program reaches, of any
  language, at the `use` of that module.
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
- A function of a module of an older language that the program reaches is
  typed with the program's rules, its handlers in the scope the run
  evaluates them in. A name such a handler reads or calls that names
  nothing there is not reported by the program's check: the module's own
  check, under its own language, judges the module. The run stops there
  with `unbound`, so no value of that handler reaches a later statement.
  The checker gives that name the unknown value; a handler that is that
  name alone adds nothing to what the statement and its handlers join to
  ([`docs/KNOWN-LIMITS.md`](../docs/KNOWN-LIMITS.md)).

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

### A connector's irreversible write tool

In a program of 0.8 a connector's write tool may be marked `irreversible`:
a write the program cannot undo, such as an order placed or a payment made.

```
tool place_order(order: Verified<Order, Approved>, key: Text) -> Receipt<Text>
  critical
  irreversible
  idempotency key key
  retry_class reconcilable
  reconcile by find_order
```

- The word is read only where a member of a tool stands, and only in a
  program of 0.8 or later. Everywhere a name is read (a key, `reconcile by`,
  `compensation`, a `let`, a parameter, a tool's name) it stays a name, and
  the list of reserved words does not change. In a program of 0.1 to 0.7 it
  is the E0101 it was, byte for byte. The formatter prints the flags in the
  order `read_only`, `critical`, `irreversible`.
- In the IR the tool has `"irreversible": true` only when it is written
  ([`ir-0.8.schema.json`](ir-0.8.schema.json), `$defs.Tool`). The schemas of
  0.6 and 0.7 have no such member: a tool that carries it in an IR of 0.6
  or 0.7 is E0104.
- The mark does not imply `critical`: the tool declares `critical`, its
  idempotency key and its retry class itself. The mark is of the write
  class, so a tool written with `irreversible` alone is E1401 `missing`
  (`critical, idempotency key, retry_class`, `E1401d`), and one written with
  `read_only` as well is E1401 `both` (`E1401c`). Given twice it is E0101
  (`E0101j`). A `compensation` beside it means what it means on any write
  tool ([`library.md`](library.md#tool-classes)).
- The tool is an irreversible effect, as a declared `irreversible` effect
  and `git.merge`, `deploy` and `migrate` are: an argument that may rest on a
  waiver is E1505 (`E1505n`); a call in a map's body is E1708 with the
  condition `irreversible` (`E1708p`), never a batch commit step; and the
  call is held to E0405 as 0.8 states it ([below](#e0405-in-08), `E0405`).
- The runtime reads the mark (`effectInfo`). The action's default
  authorizer is a person of the role `owner`, as for every irreversible
  effect; an envelope's `approve E by r` and an environment's tier `by
  human` take precedence over the default and over a policy. A program that
  starts the run through the runtime's interface may hand the effect to a
  policy with `startRun`'s `authorize`, as it may a declared irreversible
  effect. A value that rests on a waiver is refused there,
  `waived_irreversible`. The approval E0405 asks for is not this
  authorization: it is the wait of the argument's contract, which no
  policy takes.
- The views show the mark. The authority view's tool reads
  `shop.place_order (write, critical, irreversible, retry reconcilable)`,
  and the card's cell `critical, irreversible, retry reconcilable`; the
  card's JSON gives the tool `"irreversible": true` only when it is marked.
  In a program of 0.8 every irreversible effect (declared, of `std` or a
  marked tool) reads `(irreversible; a person authorizes by default)` in
  the authority view, the program's document and the comparison, where 0.1
  to 0.7 keep `(irreversible; a person authorizes)`. The card of 0.8 says
  after its table of connector tools that their classes are declared by
  the program, not proven by the server. The comparison of two programs
  says `~ connector shop.place_order became irreversible` (a governance
  change, `irreversible_added`) and `… is no longer irreversible` (a
  governance change too). A library's authority signature records the
  tool as `write reconcilable, irreversible` and the effect of a workflow
  that calls it as irreversible, so giving or taking away the mark widens
  the signature ([`library.md`](library.md#the-authority-signature)).

### E0405 in 0.8

In a program of 0.8 or later every irreversible effect (a declared
`irreversible` effect, `git.merge`, `deploy`, `migrate`, a connector's tool
marked `irreversible`), whether called or a member of a change set, is
E0405 unless one of its arguments is all of these:

- Its type is `Verified<T, C>`, and an `accept` criterion of `C` is decided
  `by human.approve(…)`. A `human.approve` in an `invariant` alone does not
  count, in any version.
- It may not rest on a waiver (E1505 says where it may).
- It is the value the person saw: the value of `verify s against C(…)`,
  where `s` is a variable and one of `C`'s positional arguments is `s`
  itself. The person waiting on the criterion is shown the contract's
  positional arguments, the values its parameters are bound to (the run
  binds no named argument to a parameter, so `Approved(o: o)` does not
  count), and the value's digest binds the effect's argument to that
  `verify`'s subject. So `verify actual against Approved(dummy)` and
  `verify Order {…} against Approved(Order {…})` do not count (`E0405b`).
  What the person sees of an argument is what the class ceiling of their
  role lets them see: an argument above it is masked and approved by its
  summary (docs/KNOWN-LIMITS.md), so "saw" is the value as shown to them.
- A `let` of no declared type or of the value's own type, and a read of
  a variable, carry it; a join (`if`, `switch`, `on unmet`, `on error`, a
  handled `par`) keeps it only if every side carries it, but for a side
  that gives no value: a block that ends in a `return`, or a form an error
  refused, in a program that does not check. A `let` of another declared
  type (one the checker cannot type among them), a field, an item, a
  variant's payload, a function's result, an operator's value, a loop's
  value and a workflow's parameter do not, nor does any value made of it.
- Only a positional argument of the effect counts, at the parameter of its
  place among the positional ones: the run binds no named argument of an
  effect, a tool or a change set's member to a parameter.
- It stands at a parameter whose declared type is `Verified`, of one
  argument (`Verified<T>`, as the standard effects take) or two. At a
  parameter of type `T` the runtime does not check the evidence again.

An earlier `human.approve` in the body does not count: `let a =
human.approve(role: r)`, `true or human.approve(…)` and `false and
human.approve(…)` before the effect leave it E0405 (`E0405a`). Each member
of a change set that cannot be undone is held to the rule with its own
arguments, at `…/members/<component>` (`E0405c`). The message names the
rule:

```
Irreversible effect {name} needs an argument at a parameter of type Verified, verified by a contract whose accept criterion a person approves, with the verified variable itself among the contract's arguments; from mandate/0.8 an earlier human.approve does not count (§6.3).
```

A program of 0.1 to 0.7 keeps the rule and the message it had: any
`human.approve` in the same frame meets it, and so does a value verified
against a contract a person approves, whatever its subject; a member of a
change set is not held to it ([`docs/KNOWN-LIMITS.md`](../docs/KNOWN-LIMITS.md)).

### A connector's tool in a change set

A connector's write tool is never a member of a change set (a read tool is
E1104 there). A member's use is scoped by its component's repository, so a
capability `tool.call(c, t)` that the workflow holds does not cover the
tool there, and the member is E0301 at `…/members/<component>`, whose
message names the capability that is missing rather than the shape
(`E0301e`). This is what the release 1.0.0
does for a program of 0.7, and 0.8 keeps it.

## What the runtime does

The runtime loads a package of language 0.8 with the rules it has for 0.7,
and what 0.8 adds above: a connector's write tool marked `irreversible` is
an irreversible effect, authorized by a person by default, and the card
notes that a tool's class is declared. A package of an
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
pattern's handler, a bound `reconcile` (E0712) and a handler of an
older module's function, which the program's check does not report on
(`crates/mandate-check/tests/on_error_0_8.rs`). A connector's write tool in
a change set is held by `E0301e`.
