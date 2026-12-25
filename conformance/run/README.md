# Run cases

A case is one claim about a runtime of Mandate 1.0: this program, with these
people, inputs, adapters and model answers, and these steps, ends like this and
writes this journal. It is written for any implementation. A runtime is driven
from outside and judged only by what it answers, what it calls and the export of
its journal.

`node conformance/run/check.mjs` checks the cases themselves. It needs no
runtime. `crates/mandate-conformance` runs them. While no runtime implements its
trait, every case is pending, which is never counted as passed.

## A case

`conformance/run/<ID>/` holds `case.json`, closed by `case.schema.json`, and
`program.mdt`. `other.mdt` is a second program. `program.ir.json` is a program as
IR: when the reader of the text refuses `program.mdt`, it is the same mistake
written by hand, which the runtime must refuse as well. Only a mistake that the
grammar has no place for (`syntax`) has no IR.

An id is `D` and the number of a defect of the old runtime, or the id of a rule of
`spec/v1/`, with a letter when there are several. `rules` names every rule that the
case holds a runtime to, and is empty when the case rests only on a choice below.
For a defect, `old` says how the old behaviour is red:

- `trace`: a recorded run of the old runtime in `vectors/run-traces/` went that way;
- `probe`: a test in `runtime/harvest/defects.test.ts` shows it;
- `source`: it was only read in the source of the old runtime. Nothing ran.

| Member | Meaning, and what holds when it is absent |
|---|---|
| `clock` | the time at the start; 2027-01-15T08:00:00.000Z. The clock moves only by `advance` |
| `answer_within` | how long a question may wait; no deadline |
| `approved` | the mode the owner approves the package for before the first start; that of the start. `null`: nobody approves it |
| `assurance` | `retest` stop, `sample_rows` 0, `supervised_runs` 0 |
| `signed_by` | who signed the package as its preparer; nobody |
| `sees` | the highest class a role may see; confidential |
| `people` | their roles and keys; `ana`, who holds every role, with a software key |
| `inputs` | what each input of the binding holds |
| `adapters` | what differs from a plain adapter, in which a write is `non_retryable`; `changed` is a file that is not the pinned one |
| `script` | what an adapter does at a call, or at its `nth` call; it does what it is asked |
| `model` | the answers of the model, in order, as the text it sends |
| `tariff` | `null`: there are no prices. A million tokens of any kind cost 1 USD, all day |
| `secrets` | adapter → its secret's name → the `entry` of the safe that the binding names, and the `value` in that entry; no adapter needs one |
| `folders` | output → its path; `/made-up/` and the output's name |
| `interrupt` | what others do right after the commit of an event, before its worker goes on; `nth` 1 |
| `crash` | the process dies there, once each; `before_commit` loses that event |
| `sweep` | see below |

A `script` entry: `apply`; `refuse` with a typed `fault`; `not_sent`, with proof
that nothing left, which is not counted as a call; `lost_before` and `lost_after`,
no answer, and the write did not or did happen; `error_before` and `error_after`,
the same with an error of the protocol; `die_before` and `die_after`, the adapter
itself ends; `return`, applied, with `raw` as the answer; `answer`, what a
reconciliation finds. `meanwhile` are steps that others do before the call returns,
or before the worker of `interrupt` goes on. When the runtime cannot do such a step
yet, the case is pending.

The binding's model has `max_output_tokens` 2000. A call of the model reserves
those and an estimate of its input, which for the short texts of these cases MUST
stay under 1000 tokens. So a call never fits into 1000 tokens and always into 5000.

`steps` run in order. `worker: another` is a second process over the same store.
After a crash the next step is done by a new process. `decide` reads the card,
checks what `card` says of it, and signs with the key of the person.

## What is expected

`runs` gives for each run its last state, its result and its journal. Two checks
come with every run and are not written down: its export verifies, and its replay
calls nobody and gives the same end. Three more hold for every case: a write with a
business key and its reconciliation are given one key of JNL-14 for each business
key, which no event holds, and nothing else is given one; each record that a person
signs has a nonce of its own, which the source of random values gave; and the
runtime asks for every secret and folder that the case names.

`protection` in a report is compared by value. `absent` names texts that must not
stand in the events, the package line, the binding or the whole export. `world` counts per operation: `calls` that
reached it, and `applied`, how often it took effect.

The journal is a list of events in order. An event is its type, or its type with a
part of its data:

- a slot (`{commit, of, class}`) is written as the value it stands for;
- `"$w"` for a command, an action or an operation is a name: the first use binds
  it, and later uses must be the same;
- `decision_received` may also have the `kind` and `terms` of the decision, and
  `evidence_recorded` its `subject`;
- `later` is the time since the event before it, for the checker alone.

Quiet events are skipped unless the case names their type: `lease_acquired`,
`lease_revoked`, `tariff_recorded`, `command_dispatched`, `command_completed`,
`map_started`, `map_ended`, `card_shown`, and all `x_…`. Any other event that is not
in the list is a failure.

`sweep` runs the case once with no crash, then once for each commit and call of
that run and each time in `down_for`, dying there. Each of these runs must end with
the same state, result and `applied`. Only a death between the commit of
`action_committed` and the commit of what became of it may end instead in
`attention_required`, applied at most as often, when the write can be neither
repeated nor looked up and its visit is still open.

## How a journal is checked before a runtime exists

`check.mjs` completes each expected journal to a signed export: it adds the quiet
events, slots, decisions, evidence, anchors and the seal. The reference verifier of
`spec/v1/journal.md` must answer `verified` and name the expected state. So an
expected order that the journal rules forbid is found here. It also checks each
case against the schema, reads each program with the reference reader, and wants
every defect 1 to 25 and every rule marked "case" in a case, or in `rules.json`
with the reason why it is proved elsewhere. A name of a refusal, a fault or a reason
must stand in `spec/v1/` or on this page.

## Limits

- A call returns before the runtime does the next thing. So a case can show that a
  halt or an error starts no further row, and cannot show that a call under way is
  cut off.
- A case shows that a rule is kept in its own situation. A rule named in a case is
  not proved for every other one.

## Names that `spec/v1/` does not give

These cases fix them; the runtime follows, or the case is changed with a reason.

- a program is refused: `type_error`, `class_above_max` (IR-52), `not_accepted`
  (IR-100, IR-101), `missing_record_field`, `duplicate_record_field` (IR-75);
- an adapter is refused: `adapter_schema`, a schema that LOCK-46 forbids;
- a start is refused: `missing_input`, `unknown_input`, `wrong_input`,
  `refinement_failed`, `package_not_approved`, `supervised_runs_missing`;
- a step is refused: `run_ended`, `run_is_driven`, `stale_lease`, `not_reconcilable`;
- a run fails: `refinement_failed`, `stopped`, `contract_unmet`, `empty_key`,
  `invalid_parameters`, `operation_conflict`, `too_many_questions`, `tokens`, `asks`,
  `answer_expired`;
- a run needs attention: `open_actions`;
- an operation is held: `unknown_outcome`; a question is closed: `cancelled`.

Where the page of a rule does give a name, the case uses that one.

## Choices on which `spec/v1/` is silent

These cases also fix behaviour that no rule gives. They are choices, not rules: a
runtime that does otherwise breaks the case and not the format.

- An empty business key, or one of white space alone, fails the run before anything
  is prepared (D06).
- Parameters are checked against the manifest's schema after the action is
  authorized and before it is committed. What does not fit is cancelled and never
  sent (D12a).
- A later run whose operation has an owner with an unknown outcome holds it and does
  not ask the other system itself (D12).
- An unknown write that is `idempotent` or `non_retryable` opens a `reconcile`
  question at once. A `reconcilable` one opens none, because the adapter can be asked
  (D11, D11a, D12, D13, D25a, JNL-36).
- `operation_claimed` comes before `action_prepared`.
- `lease_acquired` of a run that is taken over, `action_prepared`,
  `action_authorized` and `action_committed` are commits of their own (D14, D14a,
  D14c, JNL-36a).
- A run that nobody has written to for 10 minutes may be taken over (D14a, D14c,
  JNL-23).
- A halt is written as `cancel_requested` by the run that finds it, before its next
  send. A write with an open visit then waits for a person, and any other is
  cancelled (D14, JNL-36, JNL-36a, JNL-36b).
- In a template an `Int` is written as its canonical text and a `Text` as it is
  (D05, IR-97, IR-102). How an amount, a `Dec`, a date or a `Bool` looks there is open,
  and no result here depends on it. A card shows an amount with the digits of its
  canonical text (D01, IR-103).
