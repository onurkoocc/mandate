# Run cases

A case is one claim about a runtime of Mandate 1.0: this program, with these
people, inputs, adapters and model answers, and these steps, ends like this and
writes this journal. It is written for any implementation. A runtime is driven
from outside and judged only by what it answers, what it calls and the export of
its journal.

`node conformance/run/check.mjs` checks the cases themselves. It needs no
runtime. `crates/mandate-conformance` runs them on `crates/mandate-engine`. A case
that needs something the runtime cannot do yet is pending, which is never counted
as passed.

`crates/mandate-conformance/tests/twins/` holds twins of the recorded runs of the old
runtime in `vectors/run-traces/`: programs of 1.0 that are held to what a trace shows,
with a named rule for each difference. `twins.json` also names every kept behaviour
that has no twin, with the reason.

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
- `probe`: a test in `runtime/harvest/defects.test.ts` showed it;
- `source`: it was only read in the source of the old runtime. Nothing ran.

The files that `probe` and `source` name are not in this tree any more. They are in
git's history, last at commit `60d71398`.

| Member | Meaning, and what holds when it is absent |
|---|---|
| `clock` | the time at the start; 2027-01-15T08:00:00.000Z. The clock moves only by `advance` and while the runtime waits for the model |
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
| `destination` | the `company` and the `country` that the model of the binding sends its data to; the model is on this computer |
| `tariff` | `null`: there are no prices. A million tokens of any kind cost 1 USD, all day |
| `secrets` | adapter → its secret's name → the `entry` of the safe that the binding names, and the `value` in that entry; no adapter needs one |
| `folders` | output → its path; `/made-up/` and the output's name |
| `interrupt` | what others do right after the commit of an event, before its worker goes on; `nth` 1 |
| `crash` | the process dies there, once each; `before_commit` loses that event |
| `sweep` | see below |

The `revision` of a model's answer is the approved one when it is absent, and `null`
when the service names none. A `fault` beside `raw` says why an answer that was paid
for is none. Instead of an answer, `do` is `throttled`, the service asks to wait,
for the time in `after` when it says one; `not_sent`, with proof that nothing left, because
of `fault`; `refused`, nothing was spent and asking again brings nothing until what `fault`
names is mended; `held`, the request left, may have cost something and must not be
sent again before a person has looked, because of `fault`; or `lost`, no answer. `calls` of the model counts each of them.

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
checks what `card` says of it (`one_of`: exactly one of these texts is on it), and
signs with the key of the person. With `forge`
another key signs, or that member of the record is another before it is signed. A
`replay` whose `expect` says `complete` tells whether every event was made again; a
replay after an erasure cannot do that.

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
repeated nor looked up and its visit is still open. An answer of the model that is
lost in such a death is given again to the next request.

## How a journal is checked before a runtime exists

`check.mjs` completes each expected journal to a signed export: it adds the quiet
events, slots, decisions, evidence, anchors and the seal. The reference verifier of
`spec/v1/journal.md` must answer `verified` and name the expected state. So an
expected order that the journal rules forbid is found here. It also checks each
case against the schema, reads each program with the reference reader, and wants
every defect 1 to 25 and every rule marked "case" in a case, or in `rules.json`
with the reason why it is proved elsewhere. `node scripts/rules.mjs` then writes
`spec/v1/proofs.md`, the list of what names each rule, and wants a proof for each
reason that a rule refuses with; `tests` in `rules.json` names the Rust tests
among them. `node scripts/faults.mjs --run`, by hand, breaks rules one by one in a
copy and wants a test to fail. A name of a refusal, a fault or a reason
must stand in `spec/v1/` or on this page.

## Limits

- A call returns before the runtime does the next thing. So a case can show that a
  halt or an error starts no further row, and cannot show that a call under way is
  cut off.
- A case shows that a rule is kept in its own situation. A rule named in a case is
  not proved for every other one.

## Names that `spec/v1/` does not give

These cases fix them; the runtime follows, or the case is changed with a reason.

- a program is refused: `class_above_max` (IR-52), `missing_record_field`,
  `duplicate_record_field` (IR-75);
- an adapter is refused: `adapter_schema`, a schema that LOCK-46 forbids;
- a start is refused: `egress_not_approved`, `missing_input`, `unknown_input`, `wrong_input`,
  `refinement_failed`, `supervised_runs_missing`;
- a step is refused: `run_ended`, `run_is_driven`, `stale_lease`, `not_reconcilable`,
  `wrong_answer`;
- a run fails: `refinement_failed`, `stopped`, `contract_unmet`,
  `operation_conflict`, `declined`, `too_many_questions`, `tokens`, `asks`,
  `answer_expired`, `model_request`, which says that the request itself is wrong;
- a row of `infer_each` fails: `model_refused`;
- a run needs a person: `model_key` and `model_credit`, which the service refuses,
  `model_busy`, a wait of more than a minute, `model_unavailable`,
  a name of the network such as `name_unresolved` when no attempt left,
  `model_redirected`, an address that answers with another one, `model_not_local`, a
  model that another computer runs, and
  `egress_not_approved`, when the approval for an outside model has ended since the start;
- a question is closed: `cancelled`.

Where the page of a rule does give a name, the case uses that one.

## Choices on which `spec/v1/` is silent

Four choices stay here. An export looks the same whatever a runtime does about
them, so no rule of the format can state them. A runtime that does otherwise
breaks the case and not the format.

- `lease_acquired` of a run that is taken over, `action_prepared`,
  `action_authorized` and `action_committed` are commits of their own (D14, D14a,
  D14c, JNL-36a). A case needs a place at which the process can die or lose its run. Only
  the commit of `action_committed` before the send is a rule.
- A run that nobody has written to for 10 minutes may be taken over (D14a, D14c,
  JNL-23), and not before a minute after the `time_ms` of a write that is under
  way. The fence of JNL-23 keeps two workers apart whatever the number is, so the
  number sets only how long a dead run waits.
- A model with a `destination` is asked nothing, in `test` and `dry_run` too, before
  the owner approved the same package with the same binding in any mode (LOCK-25,
  JNL-22, JNL-22a). In those two modes `egress_approved` names the decision,
  because `package_approved` is for runs that write.
- A request that did not leave, that has to wait or that is refused is a
  `command_throttled`: nothing was spent. The runtime waits as long as the service
  says, or 2, 4, 8, 16 and 32 seconds and a little more, and sends it a sixth time at
  most (JNL-24 to JNL-24e, JNL-24h). A cancel or a halt ends the wait. For a longer wait than
  a minute, and for what a person has to mend, the run needs attention.
- A request that left, may have cost something and must not be repeated is a
  `charge_possible`, and its reservation stays held (JNL-24f). An answer of a model
  that is not the one of the binding is no answer of a row: its cost is a
  `charge_settled` (JNL-24g). In both the run needs attention before any other row is
  asked about, and a person who resumes it asks again.
