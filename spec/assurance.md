# Assurance (0.8)

**Status: in progress.** This page opens language 0.8. A program that begins
`mandate @ 0.8` is read everywhere that a program of 0.7 is read, and it
behaves as the same program does under `mandate @ 0.7` but for the rules this
page states: the scope of an `on error` handler
([below](#on-error-in-08)), and G2: a model's own statement cannot open the
way to a critical effect ([below](#a-models-output-and-critical-effects)),
whose diagnostic is the one code 0.8 adds, `MDT-E0240`. This version adds no
construct. What 0.8 will add is added to this page, section by section, with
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
program of 0.7). A slice of 0.8 that changes an output of a 0.8 program
adds a row to its table of exceptions, naming the output and the place, and
a row that allows nothing is an error. The scope of `on error` in 0.8
changes no output of those programs and cases, so it has no row. G2 refuses
five of the fixtures (`batch`, `invoices`, `reports`, `stages`, `view`:
each verifies a model's output against a criterion a person may waive that
compares it), the cases of 0.7 that check three of them (`A01`, `A02`,
`E1609c`) and the case `A05` (a constant criterion a person may waive):
their rows allow the diagnostic E0240, `ok` and the hashes of their checks,
and the outputs a program refused does not give.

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
  or `DecisionOutcome<…>`, are traced. A value made of traced parts (a
  record, a list, a template, a field, an operator, a call of a tool or of
  a standard function) is traced. A literal, a definition (a constant is read
  through its value), `time.now()`, `human.ask(…)` and `escalate human(…)`
  are not. What `human.review(…)` gives carries the trace of the list it is
  given: how many items it sorts is that list's.
- A function, and a skill with a body, is unfolded at each call with what
  its arguments carry; its value is what its last expression and each
  `return` carry. The value of a branch whose condition, subject or left
  operand is traced is traced, as is the value of a `loop` whose `until` is,
  and so is the value of a function that returns from such a branch.
- A function's, a skill's and a contract's parameters are bound as the run
  binds them: to the positional arguments alone, in order. A named argument
  binds no parameter, and a parameter with no positional argument holds
  nothing.
- `peek`, `quote` and `len` read their first argument alone, as the run
  evaluates it, and carry what it carries: the length of a traced list is
  traced, and the length of a list read with `peek` is read with `peek`
  (`E0240u`, `E0240v`); `narrow` as an expression reads none.
- A pattern's names in a `switch` carry the subject's trace, the item of a
  `map` carries the list's, the value of a `map` carries the list's too (how
  many items it gives is the list's), and a `par` binds each branch to its
  value.
- An `on error` handler runs in the scope of the statement it handles
  ([above](#on-error-in-08)); the names of its pattern, and its value, are
  traced when the handled statement read a traced value or called a model.
  A name the handler reads that names nothing there (the handler of an older
  module's function, which the program's check does not report on) is
  traced: the checker does not read the unknown value it gives that name as
  one that reads no model.
- A value read from outside (a file, a database, a connector) with
  arguments that are not traced is not traced.

**A contract at a `verify`.** Each `verify` unfolds its contract with what
the subject and the arguments carry, and a `require`, a `static` part of a
criterion and the arguments of its verifier calls are read with them. A
`static` part may also read a model of its own (`peek(infer …)`). The
terms:

- A `verify` is *traced* when its subject, an argument (positional or
  named), a `require` or a `static` part is traced there. A `require` and a
  `static` part read the parameters as the positional arguments bind them
  (`E0240t`).
- A `static` part is *independent* when it is not traced and not constant:
  a constant part reads no parameter and no model (`true`, `1 < 2`, a named
  constant). `by static false` is independent, though it is constant: it is
  met by no input.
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
E0210; each `peek` keeps its W0207. What `peek` reads stays so through a
function's value, a record, a branch's value and a length (`E0240i` to
`E0240l`, `E0240v`), to a change set's critical member (`E0240w`) and to a
connector's write tool (`E0240x`), and a variable verified whole against a
person contract is no longer (`E0240m`).

**`ungrounded_verify`.** A traced `verify` whose contract has no independent
criterion there, and which asks a person when it is not met (its `on unmet`,
or the handler its `Rejected` goes to, holds a question), is E0240 at the
`verify` (fact `contract`): the model decides whether a person is asked.
The relabelled `fixtures/attention/maker-checker.mdt` is refused so, for
`Moved`, at its slot argument.

**The graph.** The checker unfolds each workflow into one control-flow
graph, as the run executes it (`runtime/src/interp.ts`): a function and a
contract at a `verify` at each call; a `delegate` or `spawn` as one node,
since the run hands the skill to the agent (a skill with a body is read for
what it gives, as a function is, and adds nothing to the graph); an `if` and a
`switch` with an edge for each arm (a missing `else` from the entry to what
follows); `and` and `or` with an edge past their right operand; a `loop`
with its body, its `until`, a back edge and its exit; a `map` with an edge
past its body for no item, from the end of its body back to its start, and
from a node of the body that can fail (but by `BudgetExceeded`) back to the
body's start, where the run goes on with the next item, and past the map, as
the map's error; a `par` from its entry to each branch and from each branch to
its exit; a `verify` with its `require`s and criteria in order, then the
person's step and "met", and from each of them to "not met", then `on unmet`
or `Rejected`. An `on error` handler gets an edge from the start of the
statement it handles and from each of its nodes (whatever its pattern), so a
failure with no node of its own (`?` on an `Err`) reaches it too, and from
there to the outer handlers when none of its patterns is a name or `_`; its
own nodes go only to outer handlers, and a function's outer handlers are
those of its call. A `return` goes to what follows the call, or to the
workflow's exit (from a `map` body or a `par` branch too, and from a
contract's expression). A budget handler (`on budget_exceeded in W`) gets an
edge from each node that reserves budget (`infer`, `plan`, a `delegate` or
`spawn` with the steps of its agent, and a criterion that calls a verifier
other than `human.approve`, `review(…)` included) and goes back to that node alone and to the end of the
run: each such node has a copy of the handler of its own, so no way leads
through the handler from one of them to another (past 64 of them in a
workflow, one copy serves them all, which refuses more and never less). An
error no handler catches ends the run and has no edge.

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
- An *event* is a question (each place of the question count), a `verify`, a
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
  contract. `human.review`, the authorization of an effect, of a change set
  and of a governance file, a `human.approve` call alone, an `escalate` whose
  target is not `human(…)`, `supervise escalate`, the budget handler's
  questions, an independent verifier, and a question or `verify` in an
  argument of `len`, `quote`, `peek`, `narrow`, `human.*`, `escalate
  human(…)`, `data.read` or a decision primitive are no gate (they are
  events).
- A *checked effect* is a critical effect call that neither the envelope nor
  an environment exempts, a critical member of a change set, and a `plan` or
  a `delegate` to an agent or a skill with no body whose capabilities allow a
  critical effect (the first such effect by name).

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
the module's language.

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
