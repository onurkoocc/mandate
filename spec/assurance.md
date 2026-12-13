# Assurance (0.8)

**Status: in progress.** This page opens language 0.8. A program that begins
`mandate @ 0.8` is read everywhere that a program of 0.7 is read, and it
behaves as the same program does under `mandate @ 0.7` but for the rules this
page states: today the scope of an `on error` handler
([below](#on-error-in-08)), a connector's write tool marked `irreversible`
([below](#a-connectors-irreversible-write-tool)), what E0405 asks of an
irreversible effect ([below](#e0405-in-08)) and a write's key held across runs
([Idempotency across runs](#idempotency-across-runs-rule-g3)). This version
adds no diagnostic code. What 0.8 will add is added to this page, section by
section, with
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
`fixtures/attention/asks.mdt` gets it ([below](#e0405-in-08)), the note
on tool classes on the card ([below](#a-connectors-irreversible-write-tool)), and
the scope of a batch commit step's key and the paragraph on a write's key
on the card ([below](#the-card)).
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
notes that a tool's class is declared; and a keyed write is claimed across
runs, with the card's sentences on it ("Idempotency across runs"). A package
of an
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
(`params_digest`) and the receipt fits: the receipt, carried as the tool
carries its result (`{"result": receipt}` when the result type is not a
record), is held to the calling tool's result schema.

| Found | The second run | Events |
|---|---|---|
| no claim, no open old action | claims, prepares as before | `operation_claimed` |
| no claim, an open old action | stops | `operation_held` (`legacy_open`) |
| `confirmed`, equal parameters, the receipt fits | uses the receipt | `operation_reused` |
| `confirmed`, other parameters | fails, `Rejected(idempotency_conflict)` | `operation_conflict` |
| `confirmed`, equal parameters, the receipt does not fit | stops | `operation_held` (`receipt_incompatible`) |
| `claimed`, the owner's outbox row there and its action unsettled, the same reconciliation contract | asks `Op1`: `applied` confirms the row and the call goes on as on a confirmed row; `not_applied` or `unknown` stops | `operation_reconciled`, then `operation_reused`, `operation_conflict` or `operation_held` |
| the same, another contract, or one that cannot be read | stops | `operation_held` (`not_reconcilable`) |
| a take-over holds | takes over | `operation_taken_over` |
| `claimed`, no outbox row, the owner's run going on | stops | `operation_held` (`owner_active`) |

Another run's query:

- **The contract.** The run asks only when both sides agree on: the write's
  retry class, `reconcilable` on both; the `reconcile by` tool's name, its one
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
turn of the run's queue, then: a confirmed claim with equal parameters and a
fitting receipt is used; a confirmed one that does not fit holds; an owner
proven not applied is taken over; anything else is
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
- A claim row removed or changed outside the runtime stops the run of its
  open action (`bad_connector`) and the action is not sent; a `dispatched`
  one has no way on in this version, except that a resume reconciles one of a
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
