# Assurance (0.8)

**Status: in progress.** This page opens language 0.8. Language 0.8 is a
draft: no tagged release carries it, and its rules may still change. A
program that begins `mandate @ 0.8` is read everywhere that a program of 0.7 is read, and it
behaves as the same program does under `mandate @ 0.7` but for the rules this
page states: today the scope of an `on error` handler
([below](#on-error-in-08)), a connector's write tool marked `irreversible`
([below](#a-connectors-irreversible-write-tool)), what E0405 asks of an
irreversible effect ([below](#e0405-in-08)), G2: a model's own statement
cannot open the way to a critical effect
([below](#a-models-output-and-critical-effects)), whose diagnostic is the one
code 0.8 adds, `MDT-E0240`, where the key, the parameters and a template of a
critical write come from
([below](#where-a-key-and-a-template-come-from)), and a write's key held
across runs ([Idempotency across runs](#idempotency-across-runs-rule-g3)). What 0.8
will add is added to this page, section by section, with the part that
implements it. Language 0.8 is read by the Rust compiler alone, as 0.6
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
`fixtures/attention/asks.mdt` gets it ([below](#e0405-in-08)), the note
on tool classes on the card ([below](#a-connectors-irreversible-write-tool)), and
the scope of a batch commit step's key and the paragraph on a write's key
on the card ([below](#the-card)).
A row that allows nothing is an error. The scope of `on error` in 0.8
changes no output of those programs and cases, so it has no row. G2
refuses five of the fixtures (`batch`, `invoices`, `reports`, `stages`,
`view`: each verifies a model's output against a criterion a person may
waive that compares it), the cases of 0.7 that check three of them (`A01`, `A02`,
`E1609c`) and the case `A05` (a constant criterion a person may waive):
their rows allow the diagnostic E0240, `ok` and the hashes of their checks,
and the outputs a program refused does not give.
The gate also relabels one program of its own,
`crates/mandate-testkit/tests/language_0_8/connector.mdt`: a connector with a
read tool and a keyed write committed in a batch commit step, and no model,
which 0.8 accepts, so that the rows on a connector's tools on the card are
seen while G2 refuses the three fixtures that have such tools.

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

A function of an older module is typed by its module's language, and a
pattern's expansion by the program's: the expansion of a 0.7 library's
pattern into a 0.8 program is read by the rules of 0.8.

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
Irreversible effect {name} needs an argument at a parameter of type Verified, verified by a contract whose accept criterion a person approves, with the verified variable itself among the contract's arguments; from mandate/0.8 an earlier human.approve does not count (§6.3). Missing here: {missing}.
```

`{missing}` is the first of these that holds: `{name} has no parameter of type
Verified`; `no positional argument stands at that parameter`; `the argument
there was not verified by a contract a person approves`; `a person may waive
what the argument there was verified against`; `the argument there is not the
value the person saw, which is the verify's own value, of a variable given to
its contract`.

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

### A model's output and critical effects

G2: in a program of 0.8 a model's own statement cannot open the way to a
critical effect. The check runs once every check before it passes (warnings
do not stop it), on the program the checks read (the expansion of one that
applies a pattern), and its diagnostic is `MDT-E0240`, whose fact `reason`
names the rule. This section states the trace and the rules that read it:
`waivable_criterion`, `peeked_argument`, the type of `Confident(x)`,
`ungrounded_verify` and the gate rule (`branch`, `loop`, `early_return`).
What the rule leaves out is in
[`docs/KNOWN-LIMITS.md`](../docs/KNOWN-LIMITS.md#a-models-decision-and-critical-effects-08).

**The trace.** The checker walks each workflow as the run executes it and
marks each value that reads a model's output, *traced*:

- `infer`, `plan`, a `delegate` or `spawn` of a slot or of a skill without a
  body, and a parameter whose type is or holds `Inferred<…>`, `Decision<…>`
  or `DecisionOutcome<…>` (in a field, a type argument, a refinement or a
  variant's payload of a union, in any form the IR allows, a union written
  inline in the parameter's type or in a field included), are traced. So is
  a parameter with no type, or with a type form the checker cannot read, and
  an expression or statement of a kind it does not know (IR a person wrote):
  nothing shows that it reads no model. A value made of traced parts (a
  record, a list, a template, a field, an operator, a call of a tool or of
  a standard function) is traced. A literal, a definition (a constant is read
  through its value), `time.now()`, `human.ask(…)` and `escalate human(…)`
  are not. What `human.review(…)` gives carries the trace of the list it is
  given: how many items it sorts is that list's.
- A `delegate` under `supervise degrade(to: F)` hands the skill to `F` when
  the agent it names fails (on some runs only): its value carries what the
  skill of each of the two agents gives, and what the named agent's skill
  reads, which decides whether it fails (`peek` included); it is traced
  when either has no body.
- A function, and a skill with a body, is unfolded at each call with what
  its arguments carry; its value is what its last expression and each
  `return` carry. The value of a branch whose condition, subject or left
  operand is traced is traced, as is the value of a `loop` whose `until` is,
  and a function that returns from such a branch, or from a `loop`'s body,
  carries what its condition carries, `peek` included. A workflow's
  `ensures` reads `result` as the workflow's result, what its body's last
  expression and each `return` carry, in a scope of its own: a parameter
  named `result` is hidden there.
- A function's, a skill's and a contract's parameters are bound as the run
  binds them: to the positional arguments alone, in order. A named argument
  binds no parameter, and a parameter with no positional argument holds
  nothing.
- A call of a name that a function of the program has calls that function,
  as the run does, whatever built-in has the name. A name with a `.` never
  calls one, whatever the IR defines under that name. `peek`, `quote` and
  `len` read their first argument alone, as the run evaluates it, and carry
  what it carries: the length of a traced list is traced, and the length of
  a list read with `peek` is read with `peek` (`E0240u`, `E0240v`). A call
  `c.t(…)` where `c` names a connector and no variable is a call of its
  tool, as the run resolves it before any built-in, and carries what its
  arguments carry; when `t` is also `narrow` or a built-in's name, its
  arguments are a place the run may not evaluate (below). Any other call
  `e.narrow(…)`, whatever `e` is, is a capability, of which the run
  evaluates neither `e` nor an argument. A capability of a `map`'s or a
  `delegate`'s `with caps` that narrows with an argument other than a text
  literal reads what it
  narrows as the run reads a capability there, then each of its arguments
  in turn as a place the run may not evaluate (below): the run evaluates
  them only when what it narrows comes out as exactly one capability, and
  stops at a value it refuses. Any other capability of a `with caps` the
  run reads as written, and evaluates none of it. In a prompt, `quote(x,
  …)` is the data `x`, whatever the program names `quote`.
- Each place the walk enters is read by what the run does there, in one of
  three ways. What the run always evaluates when it comes there is walked
  as evaluated. What the run never evaluates is walked for its events
  only: a question there is an event and no gate, a branch there decides
  nothing, and a `return` there does not return; the ways go on both
  through it and past it. That is the arguments of `peek`, `quote` and
  `len` but the first, of `narrow` as an expression and what it narrows, of
  `escalate human(…)` but its message; the arguments of
  `data.read` and `human.review` that the run reads as written; a
  capability of a `with caps` that the run reads as written; and the
  arguments of a `supervise` strategy, which the run reads by name alone.
  What the run evaluates in some runs only, or what the compiler cannot
  tell it evaluates, is walked as evaluated, and a way goes on past it
  too. That is the right operand of `and` and `or`, each argument of a
  capability of a `with caps` that narrows with an argument other than a
  text literal, and every place the compiler has no rule of its own for,
  such as the arguments of a call the run cannot make. A branch, a
  `return` and an event there count as they do anywhere else. A question
  there is a gate only on the ways through it, never on
  the way past it, and only where it would be a gate anywhere else: the
  exclusions under "The gate rule" still hold there. So a question in the
  right operand of `and` or `or` can clear a decision taken before it for
  an effect after it within the operand, and a decision taken within the
  operand before it for an effect after the operand; it never clears a
  decision taken before the operand for an effect after the operand, which
  the way past the operand reaches. A question in an argument of a
  narrowing capability is no gate at all, since a question anywhere in a
  `with caps` is excluded. What is reported of a place is reported from
  there in each of the three: a critical effect there is checked, a `verify`
  there is read for `waivable_criterion` and `ungrounded_verify`, an
  argument read with `peek` there for `peeked_argument`, and the rules of
  the first step hold there.
- A pattern's names in a `switch` carry the subject's trace, the item of a
  `map` carries the list's, the value of a `map` carries the list's too (how
  many items it gives is the list's) and what its body read (each item is
  `Ok` or `Failed` by whether the body failed, which that decides; `peek`
  included), and a `par` binds each branch to its
  value. After a `par` an `on error` handles, a branch's name is its
  branch's value or the one it had before, and which of them depends on
  what the `par` read: it carries that too, `peek` included.
- An `on error` handler runs in the scope of the statement it handles
  ([above](#on-error-in-08)); the names of its pattern, and its value, are
  traced when the handled statement read a traced value or called a model,
  and read with `peek` when it read a value read with `peek`; whether the
  run enters the handler depends on what the statement read, so a `return`
  in it carries that, as a `return` from a branch does. What the body of a
  delegated skill reads is read by the `delegate`'s statement.
  A name the handler reads that names nothing there (the handler of an older
  module's function, which the program's check does not report on) is
  traced: the checker does not read the unknown value it gives that name as
  one that reads no model.
- A value read from outside (a file, a database, a connector) with
  arguments that are not traced is not traced.

**A contract at a `verify`.** Each `verify` unfolds its contract with what
the subject and the arguments carry, and a `require`, a `static` part of a
criterion and the arguments of its verifier calls are read with them. A
verifier that is not a call, such as a `verify` (`by verify b against
D(…)`), the run hands no argument and does not evaluate: it is a place the
run never evaluates (above). A `static` part may also read a model of its
own (`peek(infer …)`). The terms:

- A `verify` is *traced* when its subject, an argument (positional or
  named), a `require` or a `static` part is traced there. A `require` and a
  `static` part read the parameters as the positional arguments bind them
  (`E0240t`).
- A `static` part is *independent* when it is not traced and not constant:
  a constant part reads no parameter and no model (`true`, `1 < 2`, a named
  constant). `by static false` is independent, though it is constant: it is
  met by no input. A part reads a parameter only when it reads it on every
  way the run may take through it: one read in the right operand of `and`
  or `or`, on one arm of a `switch` or one way of an `if` alone, or where
  the run may not evaluate (below), is not counted, so `by static true or
  c.risk < 3` is constant. Nor is one read only in a function's last
  expression when the function may `return` a value that reads none before
  it, in a `map`'s body (a map of no item gives no value of it), in an
  `on error` handler when the statement it handles reads none, or in an
  `on unmet` when the subject reads none. A `loop`'s body runs at least
  once (its `max_iter` is at least 1), so a parameter its body reads on
  every way is read. A `return` in a `require` or a criterion of a
  contract that is verified inside a function ends that function: what it
  gives reads a parameter of the contract around the function only when
  each parameter of the contract it leaves is bound to a value that does.
- A criterion is *independent* when each of its `static` parts is and one of
  its parts is not `review(…)`: a call of another verifier
  (`test.suite(…)`, `human.approve(…)`) or a `static` part. A `require` is
  no criterion.
- A *person contract* has no `waive by` and an `accept` criterion with a
  `human.approve` part.

The value a `verify` gives carries what its subject carries, but for a
`verify` of a variable, handed whole as a positional argument to a person
contract: then the person approved what the variable holds, and the verified
value carries nothing, neither a model's output nor a `peek`. A variable
handed by name is not handed whole: the run binds no named argument, and the
person is shown nothing in its place (`E0240s`); nor is a field of it, or a
record that holds it (`E0240y`). A value `on unmet` gives, and the name it
binds, are traced when the `verify` is traced or a criterion has a
`review(…)` part, and they keep what they read with `peek` (`E0240y`).
Whether the run enters `on unmet`, or the `on error` handler its `Rejected`
reaches, depends on what the `verify` reads (its subject, its arguments,
its `require`s and its criteria's parts): the name `on unmet` binds, the
value the `verify` gives with an `on unmet`, and a `return` in either,
carry that, `peek` included.

**`waivable_criterion`.** A traced `verify` whose contract has a criterion
with `waive by` that is not independent is E0240 at the `verify`, once for
each such criterion (facts `contract`, `criterion`): a model's own claim
cannot pass a criterion a person may waive. The self-review program of the
release 1.0.0, relabelled 0.8 (`E0240`), is refused so, for its
`confident` criterion, and so is it with `and f.task == c.task` added
(`E0240a`); with `by static false` (`E0240b`) or an independent verifier
(`E0240c`) in that criterion it checks. A constant criterion is no
independent one (`E0240f`), and a criterion that reads a model of its own
makes the `verify` of a value that reads none traced (`E0240g`).

**`peeked_argument`.** An argument of a critical effect (a declared
`critical` or `irreversible` effect, a critical effect of the standard
library, a connector's write tool) or of a critical member of a change set
that is read with `peek` is E0240 at the argument (fact `effect`), and not
E0210; so is the `idempotent_by` key of such an effect or of a change set, at
the key (a change set's fact `effect` is `changeset`). Each `peek` keeps its
W0207. What `peek` reads stays so through a function's value, a record, a branch's value and a length (`E0240i` to
`E0240l`, `E0240v`), to a change set's critical member (`E0240w`) and to a
connector's write tool (`E0240x`), and a variable verified whole against a
person contract is no longer (`E0240m`).

**`ungrounded_verify`.** A traced `verify` whose contract has no independent
criterion there, and which asks a person when it is not met (its `on unmet`,
or the handler its `Rejected` goes to, holds a question), is E0240 at the
`verify` (fact `contract`): the model decides whether a person is asked. The
way out is an `accept` criterion that no model's output decides, such as a
test or `human.approve`, as the message says.
The relabelled `fixtures/attention/maker-checker.mdt` is refused so, for
`Moved`, at its slot argument.

**The graph.** The checker unfolds each workflow into one control-flow
graph, as the run executes it (`runtime/src/interp.ts`): a function and a
contract at a `verify` at each call; a `delegate` or `spawn` as one node,
since the run hands the skill to the agent (a skill with a body is read for
what it gives, as a function is, and adds nothing to the graph; under
`supervise degrade(to: F)` the node stands for `F` too); an `if` and a
`switch` with an edge for each arm (a missing `else` from the entry to what
follows); `and` and `or` with an edge past their right operand; a `loop`
with its body, its `until`, a back edge and its exit; a `map` with an edge
past its body for no item, from the end of its body back to its start, and
from a node of the body that can fail (but by `BudgetExceeded`) back to the
body's start, where the run goes on with the next item, and past the map, as
the map's error; a `par` from its entry to each branch and from each branch to
its exit (with no branch, from its entry to its exit, as the run goes on); a record's fields in the order of their names; a change set's plan, its
key, its members' arguments in the order it commits them, then each member
and the set; a `map`'s `with caps` once for each item, before the items,
with an edge past them for no item; a `delegate`'s arguments, timeout and
capabilities in that order; each argument of a narrowing capability of a
`with caps`, and each place the walk has no rule of its own for, with an
edge past it ([above](#a-models-output-and-critical-effects)); a
`verify` with its `require`s, then its criteria in the order the run takes
them: by method (a `static` part, a `test.*` verifier, another verifier,
`human.approve`; a criterion of several parts goes with the last of them),
then by name (UTF-16), `accept` and `invariant` together. The parts of a
criterion run in their order, each of them whether or not one before it
was met, each at its own place: a `static` part as its expression, a call
of a verifier other than `human.approve` as its arguments and then the
place where it reserves budget, before the parts after it. Each criterion's
end is a node, and from each of them and each `require` an edge goes to "not met",
then `on unmet` or `Rejected`: a criterion a person answers is asked only
when every one before it was met, so those before it are a way past its
question. A criterion a person answers is a question, and the "met" of the
last of them is a gate for a person contract when nothing the run evaluates
in that criterion after its last `human.approve` part can decide on a
model's output: no model branch is walked there, and, when the `verify` has
an `on unmet` or its `Rejected` reaches an `on error` handler, no
`static` part there reads a model's output and no part there is
`review(…)`. Otherwise the "met" is no gate, and the end of an approval
never is. An `on error` handler gets an edge from the start of the
statement it handles and from each of its nodes (whatever its pattern), so a
failure with no node of its own (`?` on an `Err`) reaches it too, and from
there to the outer handlers when none of its patterns is a name or `_`; its
own nodes go only to outer handlers, and a function's outer handlers are
those of its call. A `return` goes to what follows the call, or to the
workflow's exit (from a `map` body or a `par` branch too, and from a
contract's expression). A budget handler (`on budget_exceeded in W`) gets an
edge from each node that reserves budget (`infer`, `plan`, a `delegate` or
`spawn` with the steps of its agent, and each call of a verifier other than
`human.approve` in a criterion, `review(…)` included, at its own place) and goes back to that node alone and to the end of the
run: each such node has a copy of the handler of its own, so no way leads
through the handler from one of them to another (past 64 of them in a
workflow, one copy serves them all, which refuses more and never less). A
workflow with no budget handler pauses when its budget runs out and asks
whether to go on, so it is read as one whose handler holds a single `pause`,
with the same edges. An
error no handler catches ends the run and has no edge.

**The bound.** Since a function and a contract are unfolded once for each
way to reach them, the work of the check can double with each level of
contracts that verify twice against the one below, and a part of a body is
walked again each time the body is. So the check of one workflow takes at
most 500000 steps (`GATE_STEPS` in `crates/mandate-ir/src/limits.rs`),
counted, never timed, so that a program gets the same answer on every
machine. Each piece of work the check does takes steps in proportion to it,
so that its work is at most a fixed amount for each step. The walk takes a
step for:

- each expression it enters, and each place of an expression it reads
  that holds none; each statement of a block; each handler of the
  workflow;
- each node of the graph it reaches, whether it adds the node to the graph
  or reads past it (the value of a constant, the body of a skill, a handler
  other than the budget handler); each edge it adds to the graph;
- each function or skill body it unfolds, and one more for each body it is
  already inside;
- each name of a scope it copies; each edge of a front of ways (the edges
  the next node is reached by) it copies, and each edge of the two fronts
  it merges;
- each `on error` statement and map around a node that the node can fail
  into, and each one around a `verify` or an effect, looked at; each
  condition and each contract around a `return`;
- each parameter of a body, and each type form and type name its type is
  read through; each pattern of a `switch` arm or an `on error` handler;
- at a `verify`, each criterion of the contract and each part of its
  verifier; at a change set, each name of its order and each member; at a
  `delegate` or a `plan`, each agent, each effect its skill declares, each
  capability and each value and scope item it gives, and, for each effect
  of the program and of std, one for each capability held and one more;
  each capability of a `with caps` and each argument it is given;
- for a name nothing binds, each module the program uses;
- each 64 bytes of a place or a name it builds, copies or looks up: the
  place of an expression, a statement or a node, the name of a variable, a
  callee, an effect, a contract, a criterion, an agent or a skill, the name
  of a body it compares with those it is inside.

Reading the graph takes a step for each node and each edge as the edges
are turned round; for each visit of a node in the walk back from the exit;
for each node and each edge in each round that finds the post-dominators,
and for each climb toward a common post-dominator; for each point of a
branch; each time a branch's ways are followed, for each start, each node
reached and each edge looked at; for each effect a branch reaches with no
gate, and each 64 bytes of the branch's place; and, for `ungrounded_verify`,
for each `verify`, each edge out of its "not met" and each node of a
handler looked at.

A constant's value is walked when a workflow first reads it and counted in
that workflow; a later workflow reads what it gives without walking it
again. A workflow that passes the limit leaves nothing of what it read, so
the next workflow that reads the constant walks it and counts it. A
workflow whose check passes the limit is E0105 at `/defs/<W>`, with the
message "`W` takes more than 500000 steps in the gate check; the 0.8 limit
is 500000. Split `W` into smaller workflows." and the fact `limit`; nothing
in it depends on how far past the limit the check went. The walk of that workflow stops once the limit is
passed: at the step that passes it, or, for the two pieces of work that
are charged when they end (the scan for ungrounded verifies and the merge
of a front), at their end. No E0240 of that workflow is given, whatever was
found before the stop: the program is refused by the E0105. The other
workflows are checked as they would be without it. The E0105s of G2 come
before its E0240s, in the order of the workflows. The chain of contracts
above, in a workflow that does nothing but verify, passes the limit at
13 levels.

**The gate rule.** These are the terms:

- A *model branch* is an `if` whose condition is traced, a `switch` whose
  subject is (a result of `threshold` or `top_margin` included), an `and` or
  `or` whose left operand is, a `loop` whose `until` is, and a model-checked
  `verify` (a `require` or a criterion of it reads a model's output, or a
  criterion has a `review(…)` part) that has an
  `on unmet` or whose `Rejected` reaches an `on error` handler. The length of
  a traced list, whether an error happens, the budget handler and a
  `Rejected` that reaches no handler are no model branch.
- Its *region* is what its branch points reach before the first node every
  path from them to the exit passes (their nearest common post-dominator), or
  all they reach when there is none. The ways of an `if`, a `switch`, an `and`
  or `or`, a `loop`, a `par` and a `verify` meet again at a node of their own,
  so a branch whose arms hold no event is silent though a branch with one
  follows it at once.
- An *event* is a question (each place of the question count, and the pause
  of a workflow with no budget handler), a `verify`, a
  critical effect (an exempt one too), a checked `plan` or `delegate`, and a
  call of a function that holds one. An effect is a place of the question
  count when a person authorizes it or the owner is asked about a
  governance-class file it may carry: every declared or standard effect, and
  a connector's tool only when a person authorizes it; a batch commit step in a
  map's body is none. A model branch whose region holds an
  event is a *decision*; one whose region holds none only chooses a value,
  which is traced.
- A *gate* is the normal end of `human.ask`, of `escalate human(…)` and of a
  `pause` with no `then`, and the "met" edge of a `verify` against a person
  contract when nothing after the last person's answer decides
  ([above](#a-models-output-and-critical-effects)). `human.review`, the authorization of an effect, of a change set
  and of a governance file, a `human.approve` call alone, an `escalate` whose
  target is not `human(…)`, `supervise escalate`, the budget handler's
  questions, an independent verifier, and a question or `verify` in an
  argument of `len`, `quote`, `peek`, `narrow`, `human`, `human.*`,
  `data.read` or a decision primitive (`threshold`, `top_margin`,
  `abstain_if`; `quote(x)` in a prompt and a criterion's
  `human.approve(…)` included), anywhere in the target of an `escalate`
  (every argument of `human(…)`, its message included, and any other
  target, which the run evaluates whole), or anywhere in a `with caps`,
  are no gate (they are events).
- A *checked effect* is a critical effect call that neither the envelope nor
  an environment exempts, a critical member of a change set, and a `plan` or
  a `delegate` to an agent or a skill with no body whose capabilities allow a
  critical effect (the first such effect by name); under `supervise
  degrade(to: F)` a `delegate` is one when that holds of the agent it names
  or of `F`.

A checked effect that a decision reaches by a path of the graph that passes
no gate is E0240 at the effect (facts `effect`, `decision`, the IR path of
the decision's construct). A question before the decision does not count; a
path to the effect in a later round of a loop is a path. The checker does
not relate conditions that read no model: a program that asks in both arms
of the same untraced condition is refused too. The `reason` is
`early_return` when the decision's region holds a `return`, else `loop`
when the decision is an `until`, else `branch`. One diagnostic is given for
each effect, for the decision whose path is the smallest (UTF-16) among
those that reach it; the decision's path is not moved to the program's own
text. The shapes of the step are held, one program each, by
`crates/mandate-check/tests/gates_0_8_rule.rs`.

**`Confident(x)`.** In a source of 0.8 the pattern `Confident(x)` of a
decision binds `x` as `Inferred<T>`, where 0.7 binds a plain `T`: its use
where a plain `T` is wanted is E0210 (`E0240n`). Closed patterns such as
`Confident(Bug)` and the coverage check of the `switch` (E0230) read the
`Inferred<T>` as before (`E0240o`, `E0240p`). The language of the source
that holds the pattern decides, not the program's: a function of a module of
0.7 that a program of 0.8 reaches binds a plain `T` as it does alone. The
trace does not depend on it: the name carries the subject's trace whatever
the module's language, and in a program of 0.8 it holds a model's output
("Where a key and a template come from", below), so a critical effect does not
take what such a function makes of it.

**Where and in which order.** One diagnostic is given for each place, kind
and criterion; a place inside a function or a contract is the place in the
definition (`/defs/f/body/…`), whichever call reaches it. They are sorted by
the place (UTF-16), then by kind (`waivable_criterion`, `peeked_argument`,
`ungrounded_verify`, then the gate rule), then by the criterion's name.
After that a place in a definition of another module moves to the first
call in the program's own text that reaches the definition, with the facts
`definition`, `module` and `at`, as E1501 does, and a place the expansion of
a pattern wrote moves to the slot argument it came from or to
`/defs/W/apply`, as E1904 does. The
diagnostics come after those of 0.7, and a program that has an error before
G2 gets none (`E0240q`).

### Where a key and a template come from

In a program of 0.8 or later two more places say what a critical write rests
on. A *critical write* here is a call of a `critical` or `irreversible` effect,
declared or of the standard library, a call of a connector's write tool, and a
change set. The type of a value says where the value comes from; it *holds* a
model's output when `Inferred<…>`, `Decision<…>` or `DecisionOutcome<…>`
stands anywhere in it (a field, a type argument, a refinement or a variant's
payload, through the types it names), and an outside value when
`Untrusted<…>` does. What stands in a `Verified<…>` was verified with it and
does not count. A program's own type named `Decision` or `DecisionOutcome`,
written with no argument, is the program's and holds what its definition says;
a model's decision given where it is written is still followed, as below.

**The key.** The `idempotent_by` key of a critical write holds neither a
model's output nor an outside value: otherwise it is E0210 at the key
(`E0210f`). Whoever chooses the key decides whether the write is sent again,
so a model that writes one key twice, or two keys for one piece of work, would
decide it. A key read with `peek` is E0240 (`peeked_argument`, above), and
what the write gives carries the trace of its key as it does its arguments'.
A key is made of the workflow's inputs, of what the run read by them, or of a
verified value. An answer of `human.ask` is `Untrusted<Text>`, so it is
verified before it is a key.

**The parameters.** The type of a parameter of a `critical` or
`irreversible` effect, and of a connector's write tool, holds neither: in 0.8
E0210 at the parameter's type reads the whole type, so `List<Inferred<Text>>`
and a record with an `Untrusted<Text>` field are refused as `Inferred<Text>`
is (`E0210j`). A write tool of a module of an earlier language may have such a
parameter, as its own check reads the top of the type only; a program of 0.8
that calls it with a value whose type holds either gets E0210 or E0211 at the
argument.

**The template.** A template outside a prompt, and `quote(…)`, give a `Text`
whatever they are given. The text *holds* what was put into it: a value whose
type holds a model's output or an outside value, or a text that holds one. So
does every other value whose type says less than the types of what it is made
of, and it holds what they hold:

- what `+`, `-`, `*` or `/` gives, which has the type of its left operand:
  `"note: " + [k]` is a `Text` that shows the list;
- a list literal, which is typed by one of its items;
- a range, a prompt, and a member of a value whose fields the checker does not
  see;
- what may be one of several values (a `switch`, an `if`, an `on unmet`, an
  `on error`, and the names of a `par` after one) when they have no type in
  common, the `null` of an `if` without `else` among them;
- what a `delegate` under `supervise degrade(to: B)` gives, which has the
  type the skill named gives it: it holds a model's output when B's skill has
  no body, and an outside value when B is a remote agent (`E0210i`);
- a value given where a type that says less is written: a type named without
  its argument (`List`), or a field whose type is its record's parameter.

A name that a pattern binds to a part whose type the checker does not see (the
`m` of `Failed(Rejected(m))`) is known as the weakest part of the whole is.
A value that holds a model's output so is E0210, and one that holds an outside
value E0211, at an argument of a critical effect or of a critical member of a
change set, and either is E0210 at the key of a critical write (`E0210g`,
`E0211`). What was read with `peek` is E0240 there, in a template or not.

**A parameter that takes anything.** Some parameters of the critical effects
of the standard library have no type: the one of `git.revert` and of
`git.close_pr`, what `git.comment` comments on, and the environment of
`deploy` and of `migrate`. They take a value as a typed parameter does: one
whose type holds a model's output is E0210 and one whose type holds an outside
value E0211, at the argument, of a call and of a member of a change set
(`E0210h`); `peek` is E0240 there too. A record is refused for any field its
type says is from outside, so an issue whose body is `Untrusted<Text>` is
verified first, or a field of it is given; the message names the field. A
verified value is taken, and so is a value whose type the checker does not see
and nothing known less well went into: the pull request `git.open_pr` gave.
These two are given with the checks of types.

The compiler follows the text where the value itself goes, along the walk of
the trace (above): through a `let`, whatever type it declares; an operator, a
list and the item of a `map`; a record and a field of it (a field of a record
literal holds what that field was given, and the other fields nothing of it);
the value of a `switch`, an `if`, a `par`, an `on unmet` or an `on error`;
and a function or a skill with a body, unfolded at each call, of whatever
module and language. In a prompt `{quote(v)}` is the built-in `quote`, also
in a program with a function of that name. The text does not go where a value
is only decided by it: the arm of a `switch` over it, a length (`len(xs)`,
`xs.length`), a comparison, `in`, `not`, `and` and `or`, what a tool, an
effect or the standard library gives for it, and what a person answers. The value of a `verify` that
is met holds nothing unverified, whether the value was verified before it was
put into the text (`"{v}"`) or the text was verified (`verify "{k}" against
C(…)`, or through a name).

**Known limit.** So a model can still pick a key it does not write, with no
diagnostic and no question: `idempotent_by "{id}-{len(k)}"`, a `switch` over
`threshold(d, …)` whose arms give `"a"` or `"b"`, or a function that reads
`k` and returns one of two texts. Two runs of one input can then make two
keys, and the write is sent twice.

The E0210 and E0211 of a text are given with the diagnostics of G2, at the
same places and in the same order, after `waivable_criterion` at one place,
and like them only once every check before them passes. A program of 0.1 to 0.7 has neither
rule ([`docs/KNOWN-LIMITS.md`](../docs/KNOWN-LIMITS.md#a-models-decision-and-critical-effects-08)).

## What the runtime does

The runtime loads a package of language 0.8 with the rules it has for 0.7,
and what 0.8 adds above: a connector's write tool marked `irreversible` is
an irreversible effect, authorized by a person by default, and the card
notes that a tool's class is declared; a keyed write is claimed across
runs, with the card's sentences on it ("Idempotency across runs"); and an
agent's loop counts its repairs by kind
([`runtime.md`](runtime.md#agent-loops-82), **Repairs**). A package of an
earlier language is loaded and run as before. A package whose language is
unknown (`mandate/0.9`) is rejected at load. A package's modules are each
verified under the rules of their own language, so a 0.7 package that holds
a 0.8 module that its main does not import loads, and the module is
verified alone with the rules of 0.8; the main's check does not change, and
the card reads the main's version. A carried module that fails its own check
is refused at load, `load_verification_failed`, whatever its language.

## Idempotency across runs (rule G3)

In a run whose main program is of 0.8 or later, a keyed call of a connector's
write is claimed across runs: a second run with the same business intent at
the same destination does not send the write again. It uses the first run's
receipt, fails with the conflict, or stops for a person. Runs of 0.1 to 0.7 do
not see claims, and nothing of theirs changes.

### Scope

- A run has an operation scheme when its main program is of 0.8 or later:
  `runs.operation_scheme` is `mandate/operations/0.1`, written with the run,
  and the run's first event after `run_accepted` is `operation_scope
  {scheme}`. A run without a scheme never reads or writes `operations`.
- What is claimed: in a `live` run with a scheme, a call of a connector's write
  tool with `idempotent_by`, whatever its key evaluates to: a key that is
  `null` is a key like any other, and two runs whose key is `null` claim one
  row. Inside one run a `null` key is not shared as another key is: two items
  of a batch commit step whose key is `null` are not one action under the key.
  The second item meets its own run's claim: it uses the receipt the first
  confirmed when its arguments are equal (`operation_reused`), and is
  `Rejected(idempotency_conflict)` with the claim's detail when they differ
  (`operation_conflict`). Once the first item's write is confirmed, the
  second item adds no request to the adapter, either way (the first item's own
  write can take more than one request, as any write does). The outcome does not depend on
  timing, as the items run one at a time. `read_only` and `design` runs claim
  nothing.
  `git.open_pr`, the configuration's adapters and the members of a change set
  do not claim (see "Known limits").

### Wire format

- `destination = digest("request", {"adapter":"mandate-connector@0.6",
  "endpoint":…, "credential":…, "tool":…})`: the effective endpoint the lock
  binds, the credential's name, the tool's name.
- `claim_key = digest("operation", {"scheme":…, "tenant":…, "destination":…,
  "key":…})`, where `key` is the business key's value.
- `params_digest = digest("request", {"destination":…, "arguments":…})`, the
  call's arguments by parameter name, without the key parameter.
- The operation key sent to the server is today's: the owner's `K`
  (`Op1`). A run that takes a claim over sends its own (`Op2`).

### The table `operations`

One row per claim: `claim_key` (primary key), the owner's `tenant`,
`destination` and `params_digest`, the claiming call's `effect`, `owner_run`,
`owner_operation` (unique), `state` (`claimed` or `confirmed`), and, once
confirmed and never after, `receipt` (JSON; a JSON `null` receipt is JSON
`null`), `receipt_digest`, `confirmed_run`, `confirmed_seq` and
`confirmed_hash`, the event that established the confirmation. A check
constraint holds the five confirmation columns all null on a `claimed` row and
all set on a `confirmed` one. The schema adds the table and the column
`runs.operation_scheme` without a default; existing runs keep `null`.

### Events

The eight events below are written only in a run with a scheme. Each is of
visibility class `S3`, and `WatchRun` gives a role nothing of them
([`boundary.md`](boundary.md)).

| Event | Members |
|---|---|
| `operation_scope` | `scheme` |
| `operation_claimed` | `claim`, `operation`, `destination`, `effect`, `params_digest` |
| `operation_reconciled` | `claim`, `owner_run`, `owner_operation` (the key asked), `answer` (`applied`, `not_applied`, `unknown`); `receipt_digest` only when `applied` |
| `operation_reused` | `claim`, `owner_run`, `owner_operation`, `receipt_digest`, `established_by` (`run`, `seq`, `hash`) |
| `operation_conflict` | `claim`, `owner_run`, `owner_operation`, `owner_state`, `claim_params_digest`, `run_params_digest`; `receipt_digest` only when the claim is confirmed |
| `operation_held` | `claim`, `owner_run`, `owner_operation`, `owner_state`, `reason` (`owner_active`, `not_applied`, `unknown`, `not_reconcilable`, `receipt_incompatible`, `legacy_open`) |
| `operation_taken_over` | `claim`, `previous_run`, `previous_operation`, `why` (`rejected`, `cancelled`, `never_committed`), `operation`, `params_digest` |
| `operation_confirmed` | `claim`, `operation` (the owner's key), `receipt_digest` |

### Command reuse

A call that ends without a send of its own (it uses a receipt, adopts the
owner's confirmed work, or meets a conflict) records the command
`<node>/reuse`, kind `reuse`, with the request `{"claim":…,
"params_digest":…}` and `request_digest = digest("request",
{"kind":"reuse","request":<request>})`. Its result is `{"receipt":…,
"owner_run":…, "owner_operation":…, "established_by":{"run":…, "seq":…,
"hash":…}}`, or the error `Rejected("idempotency_conflict", {"claim":…,
"owner_run":…, "owner_operation":…, "claim_params_digest":…,
"run_params_digest":…})`. It is written in the transaction of its G3 event,
with the in-transaction forms of `Journal.dispatch` and `complete`: no
reservation and no cost (`reserved` `{}`, `cost` `{}`), `inside` as for any
command, and the events `command_dispatched`, (`action_confirmed` on an
adoption), `operation_reused` or `operation_conflict`, `command_completed`. A
recorded `reuse` is read before the claim and the gate decide anything, so a
second arrival writes nothing, and one recorded with another request digest is
`nondeterministic_replay`. A replay reads the receipt or the conflict from the
command and never reads `operations`. The command is written in a run whose
cancel was requested too, when it settles a commit made before the cancel; a
call without an action of its own in such a run throws `Cancelled` without
looking at the claim.

The search order of a claiming call: in a replay, a batch item's
`<node>/refused`; the `<node>/prepare` command; `<node>/reuse`; the call's own
action (with the shared key of a map or a sub-program, whose parameter
conflict comes first, as before); last, in a `live` run only, the claim's
row. From `reuse` to the row the search runs in the claim's turn of the run's
queue.

### Durable order

Every step is one transaction under the run's lock and fence, then the row's
lock (`for update`); the lock order is the run's, then the row's, everywhere.
Each step records its event, its command and its row change together: the
claim (`operation_claimed`, the row, `action_prepared`); a take-over
(`operation_taken_over`, the row's new owner, `action_prepared`); the owner's
confirmation (`action_confirmed`, `operation_confirmed`, the row); another
run's positive answer (`operation_reconciled` `applied`, the row); a negative
answer (`operation_reconciled` and `operation_held`); a hold without a query
(`operation_held`); a reuse, an adoption or a conflict (the `reuse` command
and its events). A conflict is thrown after its transaction has committed. A
worker that dies between two steps evaluates the call again on resume; the
search order finds a step that ended the call. A hold does not end the call:
each resume of the run, now `attention_required`, evaluates it anew.

### Confirmation

A claim becomes `confirmed` in one of two ways, each by an event that carries
the receipt's digest, in the transaction of the row's update:

- **By the owner:** its action is confirmed by `finishAction` (its send, its
  own reconciliation, a recovery's query, a cancel's "too late") while the row
  is `claimed` and owned by that action: `operation_confirmed` right after
  `action_confirmed`, whose payload does not change.
- **By another run:** a run asks the owner's key and gets `applied`: its
  `operation_reconciled`.

A row already `confirmed`, or owned by another key, is not touched and no
`operation_confirmed` is written. A run that uses a receipt writes the
confirming event's run, sequence number and chain hash as `established_by`.

### Reconciliation in a 0.8 run

`Runtime.reconcileAction` asks only an `unknown_outcome` action. Any other
(`prepared`, `dispatched`, `confirmed`, `rejected`, `cancelled`,
`would_apply`) is left as it is: no adapter is asked, nothing is written,
`reconcile_requested` included, and the run is given back as it stands. A
signed request reads the state under the run's lock in the transaction that
would record the decision, and records nothing unless the action is still
`unknown_outcome`. The state and the number of answers recorded for the
action (its outbox row's `attempts`) are read right before the adapter is
asked, and the answer is written only while both are as read: an answer that
comes after the action moved on, or after it left `unknown_outcome` and came
back to it (sent again and its answer lost), is stale, writes nothing, and
nothing is driven. `Runtime.cancelAction` writes its answer only from the
state and the number of answers it read, and `Journal.commit` (`prepared`),
the interpreter's dispatch (`dispatched`) and `wouldApply` (`prepared`) only
from the state they read, under the run's lease. In a run with a scheme every
write of an adapter's answer names the state it was read in. Reconciliation, cancel
and `finishAction` of a run of 0.1 to 0.7 are as before.

### Taking over

A claim is taken over, whatever the parameters, when its owner's operation is
proven not applied: the owner's action is `rejected` or `cancelled`, or it
never reached the outbox and the owner's run has ended (`never_committed`).
The row's `owner_run`, `owner_operation`, `params_digest` and `effect` become
the new owner's, conditional on the owner and state it read, and the new owner
prepares its own action, sent with its own key `Op2`.

### The ownership gate

A commit of an action of a claim, a recovery that would send a `dispatched`
action again, and an `unknown_outcome` action before it stops the run, pass
the gate under the row's lock. The row owned by the action and `claimed`:
send as before. The row owned by the action and `confirmed` (another run's
query confirmed it, or a late "not applied" came after): the action adopts
the receipt and is confirmed with it, its outbox row settled in the same
transaction, and the call records `reuse`; nothing is sent and no
authorization is consumed. The row owned by another key: the commit is
refused with `operation_conflict`; no outbox row and no `action_committed`.
A receipt that does not fit the calling tool's result type holds
(`receipt_incompatible`).

### A second run

A second run never sends while the owner's operation may have left the
runtime and has not settled. It uses a receipt when the parameters are equal
(`params_digest`), the receipt fits and the owner's class is not above its
own. The receipt, carried as the tool carries its result
(`{"result": receipt}` when the result type is not a record), is held to the
calling tool's result schema. The owner's class is the data class of the
connector of the row's `effect` in the program the owner's run runs; it is
compared with the class of the calling tool's connector, and the class of a
program that cannot be read is `restricted`. A receipt shown under a lower
class than it was obtained under would reach readers the owner's run masks
it from.

| Found | The second run | Events |
|---|---|---|
| no claim, no open old action | claims, prepares as before | `operation_claimed` |
| no claim, an open old action | stops | `operation_held` (`legacy_open`) |
| `confirmed`, equal parameters, the receipt fits, the owner's class not above | uses the receipt | `operation_reused` |
| `confirmed`, other parameters | fails, `Rejected(idempotency_conflict)` | `operation_conflict` |
| `confirmed`, equal parameters, the receipt does not fit or the owner's class is above | stops | `operation_held` (`receipt_incompatible`) |
| `claimed`, the owner's outbox row there and its action unsettled, the same reconciliation contract | asks `Op1`: `applied` confirms the row and the call goes on as on a confirmed row; `not_applied` or `unknown` stops | `operation_reconciled`, then `operation_reused`, `operation_conflict` or `operation_held` |
| the same, another contract, or one that cannot be read | stops | `operation_held` (`not_reconcilable`) |
| a take-over holds | takes over | `operation_taken_over` |
| `claimed`, no outbox row, the owner's run going on | stops | `operation_held` (`owner_active`) |

Another run's query:

- **The contract.** The run asks only when both sides agree on: the write's
  retry class, `reconcilable` on both; its connector's data class; the
  `reconcile by` tool's name, its one
  parameter's name and the schema digest the lock pins for it; and the schema
  its answer is held to, with whether it is carried in `result`. The owner's
  side is read from the program the owner's run runs and the lock it was
  packaged with, for the row's `effect`. When the process has not loaded that
  program, it is loaded on demand from the store (the package, and the running
  program the owner's run stored), so a second run started or resumed in
  another process, as after a restart, asks as it would in the owner's
  process. A program that cannot be read, its package gone or refused or the
  compiler failing on it, is a contract that cannot be read
  (`not_reconcilable`); an error of the store itself is thrown, as elsewhere.
- **The tool.** The run asks with its own bound tool; the answer is held to a
  schema equal to the owner's, so it is of the owner's receipt type.
- **The order.** (1) Under the run's lock and the row's: the row is read and
  the key to ask, its run and its effect are kept; nothing is written. (2)
  The request, holding no lock. (3) Under the same locks: in a run whose
  cancel was requested nothing is written and the call is `Cancelled`; while
  the row is still `claimed` by the key that was asked, the answer is
  written; otherwise the answer is stale, proves nothing of any other key,
  writes nothing, and the call is evaluated again. A run whose lease was
  taken between (1) and (3) writes nothing.
- **A denied query.** A query the egress proxy denied is a violation,
  `egress_denied`, at the step `<node>#reconcile`, and the run stops; no G3
  event, the row unchanged.

A claim whose owner is another node of the same run waits for the claim's
turn of the run's queue, then: a confirmed claim with equal parameters, a
fitting receipt and a class not above the calling connector's is used; one
with equal parameters that does not fit, or of a higher class, holds; an
owner proven not applied is taken over; anything else is
`Rejected(idempotency_conflict)` without a send.

### Old actions

A run of 0.1 to 0.7 stores no business key. While a claim has no row, a 0.8
run looks for an action of the same effect name (`<connector>.<tool>`), in
the same tenant, of a run without a scheme, that can still send: `dispatched`
or `unknown_outcome` whatever its run's state, or `prepared` in a run that has
not ended. If one is found the run stops, `operation_held` (`legacy_open`),
naming the least such operation key; each resume checks again. The absence
of the row and the old action are read in one statement. Once the claim has
a row, the check is not made: a second run of the same key, and the owner's
own later drives, never look for old actions, whatever an old run does after
the claim was made.

### A held run

`operation_held` stops the run for a person (`attention_required`) with the
event's members as the stop's `operation_held`. `Runtime.resume` evaluates the
call again. `mandate cancel` follows today's rule: a run with a `dispatched`
or `unknown_outcome` action stays `attention_required` (`open_actions`), any
other ends `cancelled`. A new business key is a new operation and is no way
out of a hold.

### Errors

No new error name. The conflict of a claim is `Rejected(idempotency_conflict)`
with the detail `{claim, owner_run, owner_operation, claim_params_digest,
run_params_digest}`, only in a run with a scheme; the conflict within a run
over a shared key keeps its detail byte for byte.

A run cannot change the claim key of its own call: the endpoint and the
credential's name come from its package's lock, the tool and the business
key from its program, the tenant from its policy, and an amendment changes
only the envelope; the configuration holds a connector's transport, which
is not part of the destination. An action whose drive finds no row under the
claim key it computes (the store was changed outside the runtime) is not
sent: the gate stops the run for a person with the violation `bad_connector`
(`attention_required`), nothing of the gate written, and a resume stops the
same way unless it first reconciles a `dispatched` action, as below. A
`prepared` action's run then ends `cancelled` on `mandate cancel`; an
`unknown_outcome` action is reconciled as any; a `dispatched`
action, stopped there, has no way on through a person's reconciliation
or a cancel (a 0.8 reconciliation leaves it as it is and a cancel keeps the
run `attention_required`); it arrives there in two ways: its recovery found
it not applied (a `reconcilable` tool), or its tool's retry class is neither
`non_retryable` nor `reconcilable` (for example `idempotent`), so that its
recovery went straight to the gate. The stop is final in the second way only.
In the first, a resume reconciles the action again before the gate, and an
`applied` answer (the server applied the write after all) confirms the action
with that receipt and the run goes on: with no row that names the action as
its owner the action is confirmed without a claim, and a row changed from
outside that kept its owner is confirmed with the action. An `unknown` answer
records the action `unknown_outcome` first, and the run still stops, now with
an action a person can reconcile; only a `not_applied` answer leaves it
`dispatched` and stopped as before.

### Export

The events and digests are in the exported chain. No G3 event carries a
receipt, as no action event does; a receipt the workflow returns is in the
export as any result is, in `run_succeeded`'s `result`. The export of a run that used a receipt shows
the owner, the key asked, the confirming event and the receipt's digest; the
export of the run that confirmed shows, at the same sequence number, the same
chain hash and receipt digest. The confirming event is not a state event: it
is in the unanchored tail of its run until that run's next state event, so
`established_by` is signed evidence only where the confirming run's export
has `anchored_through` at or past its `seq`. `verify-journal` reads an
event's type in three places: the type is part of each event's hash, so a
changed type breaks the chain; the first event must be `run_accepted`, which
names the manifest and the package; and each state event (the eight `run_*`
events) must be anchored. The G3 events are not state events, an unknown type
otherwise verifies as any event, and the format does not change.

### The card

A batch commit step's sentence in a card of 0.8 ends `idempotent by {key}
across runs of 0.8. Nobody is asked about one item.` (Markdown, HTML and
`commits[].text`). A card of 0.8 whose table of connector tools has a write
says after the table, and after the note on tool classes ([above](#a-connectors-irreversible-write-tool)):
"Each write called with an idempotency key is
idempotent by that key across runs of 0.8 of the same tenant and control
plane that call the same tool on the same server with the same credential: a
later run reuses the first result when its arguments are the same, and
otherwise stops or fails. A run of 0.7 or earlier does not see these keys,
and the members of a change set keep their key within their run." Cards of
0.1 to 0.7 do not change.

### Known limits

- The claim is by the key. A key that a model's output only decides ("Where a
  key and a template come from") can differ in two runs of one input, and
  then both send the write.
- `git.open_pr` and the configuration's adapters do not claim: their durable
  target is not where G3 can read it. Members of a change set do not claim.
- An account is known by its credential's name; binding the same name to
  another account is the same destination.
- Two bindings that reach one server as two destinations can send one piece
  of work twice: another host name or address, a path that differs in case,
  a trailing slash (`/mcp` and `/mcp/`), or percent-encoding the URL parser
  does not normalise, or two credential names for one account.
- Re-pinning a schema does not split the scope: an old receipt that does not
  fit the new result type holds the second run (`receipt_incompatible`).
- A connector's class does not split the scope either: a run whose connector
  is of a lower class than the one the receipt was obtained through is held
  (`receipt_incompatible`) and stays held. No command releases it in this
  version.
- The programs of one tenant that call the same tool at the same endpoint
  with the same credential share their keys. One can take a key before the
  program it was meant for and hold it up, receive the receipt of its write
  when the parameters are equal, or learn from
  `Rejected(idempotency_conflict)` that a key was used.
- A second run stops on the `reconcile by` tool's `null` answer. A sent
  operation that never settles keeps its business key until its owner settles
  it.
- When the owner's reconciliation puts its action back to `prepared` and no
  new commit follows (the authorization expired, a cancel, a halt, or the
  program handled `Rejected`), the claim stays `claimed` with an outbox row;
  no take-over holds, and a second run stays held (`not_applied`, or
  `not_reconcilable`). No command releases it in this version.
- A run whose reconciliation contract differs from the owner's does not ask
  and stays held (`not_reconcilable`).
- A worker that dies between the hold's record and the run's state asks the
  same read-only query again on resume; the journal can show two
  `operation_reconciled` for one query.
- If an adapter's proof that `Op1` was not applied was wrong, `Op1` and `Op2`
  may both be applied.
- **Transition.** The protection holds only between runs whose main program
  is of 0.8 or later. With a run of 0.1 to 0.7 one piece of work can be sent
  twice when the old action settled before the 0.8 run's check, when the old
  run prepares its action after the check or after the 0.8 run claimed, or
  when the old action uses another effect name. The check by tenant and
  effect name also holds a 0.8 run on an open old action of another key:
  one open action of a run of 0.1 to 0.7 (`dispatched`, `unknown_outcome`,
  or `prepared` in a run that has not ended) holds every 0.8 claim of the same
  effect in the tenant that has no row yet, whatever its business key, until a
  person settles it; a claim whose row exists is decided by its row, and an
  open old action does not hold it.
- A claim row removed outside the runtime, or whose `claim_key` was changed
  there, stops the run of its open action (`bad_connector`) and the action
  is not sent. No other change of a row is looked for: the runtime decides on
  the row as it stands. A `dispatched` action stopped so has no way on in
  this version, except that a resume reconciles one of a
  `reconcilable` tool again, an `applied` answer confirms it and an `unknown`
  answer makes it `unknown_outcome` ("Errors").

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
- a keyed write of a 0.8 run is sent once across runs as "Idempotency across
  runs" says, on PGlite and on PostgreSQL (`runtime/test/operations.test.ts`,
  `runtime/test/operations-ground.test.ts`), and a 0.8 run beside the runs
  the release 1.0.0 left holds on their open actions
  (`runtime/test/upgrade-connectors.test.ts`); the card of 0.8 says so
  (`crates/mandate-views/tests/card_0_8.rs`).

The scope of `on error` is accepted when the cases `E0405d`, `E0405e` and
`E0120h` give their stored results, and each of their programs, and one that
binds a name of its own after the handler, gives as 0.7 what the release
1.0.0 gives, and when the same file holds the rest of the rule as 0.8 beside
0.7: a bound name spelled as a strategy, a constant after a failed `par`, a
pattern's handler, a bound `reconcile` (E0712) and a handler of an
older module's function, which the program's check does not report on
(`crates/mandate-check/tests/on_error_0_8.rs`). A connector's write tool in
a change set is held by `E0301e`.

G2 is accepted when the cases `E0240` to `E0240z` give their stored
results (`E0240z` is the bug-fix workflow of `fixtures/fixbug/` standing
alone in 0.8, which G2 does not refuse), when the self-review program as 0.7
gives what the release 1.0.0 gives (it checks, with a W0601 for each of its
six static criteria), and when two files hold the rest:
`crates/mandate-check/tests/gates_0_8.rs` (a name an older module's handler
reads from nowhere, a definition of another module, one diagnostic for each
place, kind and criterion, in their order, the parameters bound by position
alone, `Confident(x)` in a function of a module of 0.7 that a program of 0.8
reaches, the value of a `map`, and modules of other languages) and
`crates/mandate-check/tests/gates_0_8_rule.rs` (the gate rule, one program
for each shape, and each of them relabelled 0.7 with no E0240).
