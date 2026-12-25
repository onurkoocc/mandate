# The journal and its export, 1.0

The journal is the list of what happened in a run. Each event carries the hash
of the one before. Content that may be personal is outside the chain: an event
holds only a salted commitment to it, so the content can be erased and the
chain still verifies. An export carries the chain, the signed decisions, the
evidence and the payloads in one file that anyone with the public keys can
check.

Status: draft. The format is permanent once the project owner approves it.

Built on [`canonical.md`](canonical.md) and [`decision.md`](decision.md).
Shapes: [`journal.schema.json`](journal.schema.json). Vectors:
`vectors/v1/journal/`. The page and the schema bind together.

This page gives out the format names `event`, `anchor`, `evidence`, `export`,
`seal`, `trust`, `operation` and `idempotency`.

## What it proves

Someone who can write to the ledger but lacks its key cannot change, drop, add
or reorder an anchored event without a verifier saying so. Limits:

- **Whoever holds the ledger key can write another history.** The key is on the
  same machine and account as the ledger. Only an export kept elsewhere shows
  the difference.
- Someone who holds the ledger can cut the newest events together with their
  anchors. The shorter run verifies. Again only an earlier export shows it.
- Times come from the machine's clock.
- A verifier cannot compute keyed values (`hmac-sha256:`) again. It checks only
  that they are used in order.
- `withheld` and `erased` payloads are counted, not judged. What a person set (a
  mode, limits, the outcome of a send) stands in the signed record in the clear
  and is always judged. Without the request of a call or a tariff of the run the
  amount of its cost is not computed again (JNL-94). The report counts these
  costs. Without the request of a question of kind `answer` a verifier does not
  say whether it counts against `asks` (JNL-97), and without its request or its
  answer not whether the check of `sample_rows` was passed (JNL-96).
- Which question is the check of `sample_rows` is the word of the runtime, the
  `ask` of its request. One question of the program to its owner, stored as the
  check, is not counted against `asks`. A check stored as a question of the
  program is judged as one: a verifier does not see that it was refused.
- `adapter`, `effect`, `irreversible` and `retry` of an action are the word of the
  runtime. An export holds of the adapter's manifest only the digest. So that no
  policy covers an irreversible action (JNL-32), and that only an idempotent one is
  sent again while a send is open (JNL-33), rests on that word.
- What an `operation_` event says of another run (`owner_run`, `owner_event`,
  `reason`) cannot be checked from the export of one run.
- A verifier does not check that the text of a card fits its request, package or
  list of payloads. Only a replay makes the text again (DEC-62, JNL-39).
- What a call used is only the word of the runtime. A verifier checks that the
  counts of tokens add up and what they cost by the recorded tariff. It cannot
  see whether the service gave these counts or charged this amount, whether the
  tariff was right, or whether a request to a model was written down as a step
  of another `kind`. A cost that stays `null` is counted in the report. A cost
  above its `reserved` or above the limit is not refused, because a service can
  count more tokens than were reserved.
- The limits of a run are judged when a step begins, a write is prepared or a
  question is opened (JNL-97). A step that ends after the time is used up is not
  refused, nor is the send of a write that was prepared before. Nor does a
  verifier say that a run went on after an `asks_exhausted`.
- A verifier does not say whether the `step` of a request is one of the program,
  nor which requests to a model were sent to another computer.
- The binding stays home. Whether it named the key of a decision for its role
  (DEC-64), and how many supervised runs came before (LOCK-15), an export cannot
  show. Nor can it show whether it named a model to which data leaves the
  computer (LOCK-25). So a verifier does not report that an `egress_approved` is
  missing or comes after a request, or that a request was sent after the last
  approval that the journal names had ended.
- A verifier does not run the program. Whether the check of `sample_rows` was
  asked when it had to be, and whether it showed the right rows (LOCK-17,
  LOCK-18), it does not say.
- What a person signed is not always what happened next. A decision that no
  event uses is counted in the report (JNL-73), not judged, but for the cases
  of JNL-80 and JNL-30.
- **A business key can be guessed also after an erasure** by someone who has the
  ledger with its secret: the keyed value of an operation stays (JNL-13).

## Events

`{"format","ledger","run","seq","revision","at","prev","type","data"}`

- **JNL-1** (vector). An event is a document of format `event`; its digest
  under CAN-40 is its **hash**.
- **JNL-2** (vector). `seq` counts from 1 without a gap. `prev` is the hash of
  the event before and `null` at 1. Refused as `seq_gap`, `prev_mismatch`,
  `hash_mismatch`.
- **JNL-3** (vector). `ledger` is `ldg_` and 32 hex digits, drawn at random when
  the ledger is made. `run` is `run_` and 32 hex digits, drawn at random. Every
  event of a run carries both. Refused as `ledger_mismatch`, `run_mismatch`.
- **JNL-4** (vector). `revision` is the number of state events (names in `run_`)
  up to and including this one. Refused as `revision_mismatch`.
- **JNL-5** (vector). A type that is not on this page is refused as
  `unknown_event`, except a **note**: a type that starts with `x_`. A verifier
  hashes and counts a note and judges nothing by it. A replay of the runtime that
  wrote the note reads it (JNL-39). Whatever changes how a run is judged
  needs a feature name, never a note. In the data of a note every object that
  has the members `commit`, `of` and `class`, at any depth, is a slot. It MUST
  have the shape of one, refused as `shape`, and it is cited like any other
  (JNL-64).
- **JNL-6** (vector). `run_accepted.features` and the header's `features` name
  what a reader must know. An unknown name is refused as
  `unsupported_feature` before the shape is judged. A 1.0 reader knows none.
- **JNL-7** (case). An event and the change of state that it tells MUST be
  written in one transaction. After a crash the runtime reads what is stored;
  it never assumes that a commit without an answer was lost.
- **JNL-8** (case). Free text, file names, paths, parameters, answers and
  results MUST NOT stand in an event, except in a slot. Command ids, workflow,
  role, contract and criterion names come from the program; they never hold a
  value of the run.

## Payloads

A **slot** is `{"commit","of","class"}`. `commit` is a commitment under CAN-43,
`of` is its purpose, `class` is `public`, `internal`, `confidential` or
`restricted`. The tables below write a slot as `⟨purpose⟩`.

- **JNL-10** (vector). The purposes are `input`, `manifest`, `tariff`, `card`,
  `decision_payload`, `request`, `result`, `detail`, `params`, `receipt`,
  `file` and `subject`. The value under `file` is the raw digest of the file's
  bytes and under `card` it is a text; a present value of another form is
  refused as `payload_mismatch`. So is one under `tariff` that has not the
  shape of a tariff of [`lock.md`](lock.md) with decimals of CAN-22 and the
  bands of LOCK-60, one under `request` in an `infer` step that is not the
  request of LOCK-64, and one under `manifest` that is not
  `{"paths":{name: path}}`, the place on this computer of each input and output
  of the program. Its names are those of the inputs and outputs of the exported
  program, no fewer and no more. Every export holds its program (JNL-65); a
  reader of a journal without the program does not judge the names. Elsewhere
  the value is one of the language (CAN-20 to CAN-28). A verifier checks that such
  a value gives its commitment, not that a runtime wrote a good value of the
  language.
- **JNL-15** (vector). A payload value and the program MUST NOT be deeper than 60
  (CAN-7). Refused as `depth`. The same commitment always has the same purpose
  and class. Refused as `payload_mismatch`.
- **JNL-11** (case). Value and salt MUST be stored apart from the events, in the
  same database, so that one transaction covers both.
- **JNL-12** (case). A value that cannot be written in canonical form is not
  stored. The command fails as `unstorable_result`, with the digest of the raw
  bytes in `detail`.
- **JNL-13** (vector). The key of an operation must be found again in later runs,
  so it cannot have a salt of its own. It is
  `"hmac-sha256:" + hex(HMAC-SHA-256(secret, format + "\n" + JCS(statement)))`
  over `{"destination","effect","format","key"}` of format `operation`, with a
  32 byte secret that never leaves the ledger. It stays after an erasure, because
  without it a payment could be made twice. Whoever has the secret can then still
  test a guess, such as an invoice number. The card of an erasure MUST say so.
- **JNL-16** (case). The parameters of an operation are never a keyed value, only
  a slot. To compare them the runtime computes the commitment again with the
  salt of the owner's payload. When that payload is erased they cannot be
  compared, and the operation is `operation_held` with `params_erased`.
- **JNL-14** (case). The key sent to another system is the same HMAC over the
  `operation` statement with the format name `idempotency`. So a log over there
  does not name an operation in an export.

## Event types

⚓ marks an event that is anchored. `command` is the id of the step. Amounts are
`{"tokens","steps","asks","seconds","spend":{"USD":"0.5"}}`, each optional,
with decimal text (CAN-22, CAN-23). In limits an absent member means that there
is no limit. `seconds` is the time that IR-56 of [`ir.md`](ir.md) counts. `?`
marks a member that may be `null`.

### State of the run

| Type | Data | From → to |
|---|---|---|
| `run_accepted` ⚓ | `features`, `package`, `binding`, `workflow`, `owner`, `mode`, `trigger`, `assurance`, `limits`, `input` ⟨input⟩, `manifest` ⟨manifest⟩, `retention_days`? | none → accepted |
| `run_running` ⚓ | none | accepted, waiting, attention_required → running |
| `run_waiting` ⚓ | `waits`: the open questions | running → waiting |
| `run_attention_required` ⚓ | `reason`, `actions`: the open actions, `detail`? ⟨detail⟩ | accepted, running, waiting → attention_required |
| `run_succeeded` ⚓ | `result` ⟨result⟩, `outputs` [⟨file⟩] | running → end |
| `run_failed` ⚓ | `fault`, `command`?, `detail`? ⟨detail⟩ | running → end |
| `run_cancelled` ⚓ | none | any state but the ends → end |
| `package_approved` ⚓ | `decision`, `mode`, `card`, `origin`? | accepted; the package may run in `mode` |
| `egress_approved` ⚓ | `decision`, `mode`, `card`, `origin`? | accepted or running; data may leave for a model on this approval, which was signed for `mode` |
| `tariff_recorded` | `tariff` ⟨tariff⟩ | keeps the prices used |
| `lease_acquired` | `fence`, `reason` | a worker owns the run |
| `lease_revoked` | `fence`, `reason` | nobody owns it |
| `cancel_requested` | `by`: `person` or `halt` | nothing more is sent |

`mode` is `test`, `dry_run`, `supervised` or `live`. `trigger` is `manual`.
`lease_acquired.reason` is `start` for the first worker and `resume` when the
worker before let go. It is `worker_gone` when that worker is known to have ended,
such as one from before the computer was started again, and `takeover` when it was
only silent for too long.
`lease_revoked.reason` says why the host took the run from its worker: `cancel`
after a person cancelled the run, `halt` for a halt, `stale` when the worker was
silent for too long.
`assurance` holds the three settings in force (LOCK-14). The
manifest holds the files and folders of the run (JNL-10). A card is
`{"locale","template","text":⟨card⟩,"hidden"}`, where `hidden` counts the
fields that the role may not see.

### Steps and budget

| Type | Data | Meaning |
|---|---|---|
| `command_dispatched` | `command`, `attempt`, `kind`, `request` ⟨request⟩, `reserved` | new, throttled or lost → dispatched |
| `command_completed` | `command`, `attempt`, `outcome`, `fault`?, `result`? ⟨result⟩, `cost`? | dispatched → succeeded or failed; `cost` `null`: not known yet |
| `command_throttled` | `command`, `attempt` | dispatched → throttled, nothing spent |
| `charge_possible` | `command`, `attempt`, `reserved` | dispatched → lost; the attempt may have cost this much |
| `charge_settled` | `command`, `attempt`, `cost` | an unknown cost is known |
| `map_started` | `command`, `items`, `parallel` | |
| `map_ended` | `command`, `succeeded`, `failed` | |
| `budget_exceeded` | `episode`, `dimension`, `currency`? | the next step does not fit |
| `limits_raised` | `decision`, `from`, `to` | new limits |
| `asks_exhausted` | `command`, `limit` | a question was not asked |
| `violation` | `command`?, `code`, `detail`? ⟨detail⟩ | a rule was broken |

`kind` is `adapter`, `infer`, `file`, `clock` or `random`. The request of `infer`
names the step, the provider and the model (LOCK-64 of [`lock.md`](lock.md)).
The `cost` of an `infer` step has `tokens`, `spend` and
`"by_kind":{"cache_read","cache_write","input","output"}`, the tokens of each kind
(JNL-94).

### Questions and evidence

| Type | Data | Meaning |
|---|---|---|
| `wait_opened` | `command`, `kind`, `role`, `action`?, `about`?, `request` ⟨request⟩, `deadline`? | a question is open |
| `card_shown` | `command`, `card` | what the person was shown |
| `decision_received` ⚓ | `command`, `decision`, `payload`? ⟨decision_payload⟩, `origin`? | open → decided |
| `decision_refused` | `command`?, `reason`, `key`? | stays open; `reason` is one of `decision.md` |
| `wait_expired` | `command` | open → expired |
| `wait_closed` | `command`, `reason` | open → closed with the run |
| `evidence_recorded` | `evidence`, `command`, `contract`, `criterion`, `method`, `passed`, `decision`? | a criterion was checked |

| Wait `kind` | About | Decisions |
|---|---|---|
| `approve` | an action, or a criterion when `action` is `null` | `approve`, `decline` |
| `answer` | a question of the program or a check of `sample_rows` (LOCK-16) | `answer` |
| `budget` | higher limits; asked of the program's owner | `raise_limits`, `decline` |
| `reconcile` | an open action | `reconcile` |

`about` is set exactly when an `approve` question is about a criterion:
`{"command","contract","contract_digest","criterion","subject"}`, the command
that checks it, the digest of the contract's definition (IR-2) and the
⟨subject⟩ that is judged. Its evidence record has the same members.

`wait_closed.reason` is `cancelled` when the run is cancelled or halted, for a
question that is then of no use: each one but a `reconcile` question about an
open visit, whose answer still counts. It is `run_ended` when the run ends for
another reason, such as a fault, while the question is open.

The ⟨request⟩ is what the person is asked, and the card is made from it:

| Wait `kind` | `ask` | Other members |
|---|---|---|
| `answer`, a question of the program | `question` | `question`, `shown`, `answer` |
| `answer`, the check of `sample_rows` | `sample` | `rows`: the rows to check, `of`: how many there are in all |
| `approve`, a criterion | `criterion` | `label`, `shown` |
| `approve`, an action | `write` | `output`, `file`, `shown`, `irreversible` |
| `budget` | `budget` | `dimension`, `limits`, `used` |
| `reconcile` | `reconcile` | `output`, `file`, `shown` |

- **JNL-95** (case). The ⟨request⟩ of `wait_opened` is a value of the language with
  the members of its row. `question`, `label` and `output` are texts as the program
  writes them. `shown` is a list of `{"label","value"}`. There and in `rows` a value
  with parts is written `{"fields":[{"label","value"}]}`, a row of a file with
  `from` beside it, the source, and what no check accepted as `$inferred` (CAN-28).
  `answer` is `{"is"}` with `bool`, `int`, `text` or `date`,
  `{"is":"money","currency"}`, or
  `{"is":"enum","ty","choices":[{"name","label"}]}`. In `shown` and `rows` an enum
  value is the text of its label, or its name when it has none, `None` is `null`,
  and `Some(v)` is written as `v`. `limits` and `used` are lists of
  `{"name","amount"}`, for `spend` with `currency`.

### Actions

An action is one write to the outside. A **visit** is one try to send it. A
visit is **open** from its `action_committed` until something settles it.

| Type | Data | Meaning |
|---|---|---|
| `action_prepared` | `command`, `operation`?, `effect`, `adapter`, `irreversible`, `retry`, `params` ⟨params⟩, `files` [⟨file⟩], `evidence` | none → prepared |
| `action_authorized` | `command`, `by`, `decision`?, `expires`? | may be sent until `expires` |
| `action_committed` ⚓ | `command`, `visit`, `fence` | the visit is open; written before the send |
| `action_confirmed` | `command`, `visit`, `receipt` ⟨receipt⟩ | done; settles all visits |
| `action_rejected` | `command`, `visit`, `fault`, `detail`? ⟨detail⟩ | done; the adapter proved that nothing was applied |
| `action_not_sent` | `command`, `visit` | settles this visit only; not one byte left |
| `action_unknown` | `command`, `visit`, `detail`? ⟨detail⟩ | the visit stays open |
| `action_reconciled` | `command`, `answer`, `source`, `decision`?, `receipt`? ⟨receipt⟩ | see JNL-83 |
| `action_cancelled` | `command` | prepared → done, never sent |
| `action_would_apply` | `command` | prepared → done, never sent, in `test` and `dry_run` |

`action_authorized.by` is `person` when a person approved the write, in the
decision that `decision` names, and `policy` when no person was asked.
`retry` is `idempotent`, `reconcilable` or `non_retryable`.

### Once across runs

`operation` is a keyed value of JNL-13. `owner_run` and `owner_event` name the
other run and the hash of its event. `receipt` is `null` when the owner has
none: a person settled it (JNL-83), or its receipt was erased.
`operation_taken_over.reason` says how the action of the owner ended without being
applied: `owner_rejected`, `owner_cancelled`, or `never_committed` when the run of
the owner ended and nothing was sent. `operation_held.reason` says why nobody can
tell yet whether it was applied:

| `reason` | The owner |
|---|---|
| `owner_active` | has not sent it and its run has not ended, or has sent it and its run is running |
| `unknown_outcome` | sent it, its run is not running and the outcome is not known |
| `params_erased` | may have applied it, but its parameters were erased, so nobody can compare them |

| Type | Data | Meaning |
|---|---|---|
| `operation_claimed` | `command`, `operation`, `params` ⟨params⟩ | this action owns the operation |
| `operation_taken_over` | `command`, `operation`, `params` ⟨params⟩, `owner_run`, `owner_event`, `reason` | it owns it now; the owner never applied it |
| `operation_reused` | `command`, `operation`, `owner_run`, `owner_event`, `receipt`? ⟨receipt⟩ | already done; nothing is sent |
| `operation_conflict` | `command`, `operation`, `owner_run`, `owner_event` | same key, other parameters |
| `operation_held` | `command`, `operation`, `owner_run`, `owner_event`, `reason` | a person must look |
| `operation_reconciled` | `command`, `operation`, `owner_run`, `owner_event`, `answer` | what the other system said |

### Erasure

| Type | Data | Meaning |
|---|---|---|
| `payload_erased` ⚓ | `commits`, `reason`, `decision`?, `card`?, `origin`? | after the end; value and salt are gone |

## Rules of a run

A verifier replays the events in order. The first rule that fails names the
result.

- **JNL-20** (vector). The first event is `run_accepted`, and states follow the
  table above. Refused as `run_order`.
- **JNL-21** (vector). Beside state events, a state allows only the events of this
  table, and notes in every state. Refused as `run_order`, and after the end as
  `event_after_end`.

  | State | Events |
  |---|---|
  | `accepted` | `package_approved`, `egress_approved`, `tariff_recorded`, `lease_acquired`, `lease_revoked`, `cancel_requested` |
  | `running` | all but `package_approved` and `payload_erased` |
  | `waiting` | `card_shown`, `decision_received`, `decision_refused`, `wait_expired`, `wait_closed`, `limits_raised`, `evidence_recorded`, `action_authorized`, `action_reconciled`, `action_cancelled`, `charge_possible`, `charge_settled`, `lease_acquired`, `lease_revoked`, `cancel_requested` |
  | `attention_required` | those of `waiting` and `wait_opened` |
  | the ends | `charge_settled`, `payload_erased` |

- **JNL-22** (vector). A `supervised` or `live` run MUST NOT enter `running`
  before a `package_approved` whose decision signs its package, its binding and
  its mode; an approval of `live` also covers `supervised`. With several
  approvals one that covers the mode is enough: a later one takes none back.
  Refused as
  `package_not_approved`, or as `terms_mismatch` when the event names another
  mode than the person signed.
- **JNL-93** (vector). `egress_approved` names an approval on which data leaves
  the computer for a model (LOCK-25). The runtime writes it before the first
  request that rests on this approval, unless the last `package_approved` or
  `egress_approved` names the same one. Its decision is an `approve_package` of
  the run's package and binding and passes every step of `decision.md` at the
  time of the event, with the card and the origin of the event. `mode` is the
  mode that the person signed, or it is refused as `terms_mismatch`. In a run
  in the mode `supervised` or `live` it covers that mode, or it is refused as
  `egress_not_approved`. It uses the decision up in no way: the same approval
  may start the run and be named again. It does not stand for a
  `package_approved`. When the event is written, and that no approval is named
  twice in a row, binds only the runtime: a verifier does not judge it.
- **JNL-23** (vector). `fence` grows with every `lease_acquired`. `run_running`
  and `action_committed` need a lease, and the latter its current fence.
  Refused as `lease_order`.
- **JNL-24** (vector). Attempts of a command count from 1. A command is sent
  again only after `command_throttled`, or after `charge_possible` when its lost
  attempt had a reservation; its `reserved` is that of the attempt. `cost` `null`
  and `charge_possible` are settled at most once. `charge_possible` gives the
  attempt up: an answer that arrives later is not recorded, and its cost, when it
  becomes known, is a `charge_settled`. A success has a result and no fault; a
  failure has a fault.
  A map starts and ends once, with no more results than items.
  Refused as `command_order`.
- **JNL-94** (vector). The known `cost` of an `infer` attempt, in its
  `command_completed` or its `charge_settled`, has `by_kind`, `tokens` and
  `spend`. `tokens` is the sum of the four kinds. `spend` holds one currency,
  that of the `spend` limit of the run. At least one `tariff_recorded` stands
  before the attempt's `command_dispatched` (LOCK-63). When the request of the
  attempt and every tariff recorded before it are `present`, a verifier
  computes the amount again: exactly one of these tariffs has the `provider`
  and the `model` of the request, it is in the currency of `spend`, and the
  amount is the cost of LOCK-62 in the band of the UTC minute in which the
  attempt was sent, the `at` of its `command_dispatched`. The cost of every
  other step has no `by_kind`, `tokens` or `spend`. Refused as `cost_mismatch`.
- **JNL-97** (vector). A run stays within the limits in force (IR-55). At each
  `command_dispatched` and `action_prepared` the time counted by IR-56, up to
  this event, has not reached `seconds`. At each `command_dispatched` no member
  and no currency of its `reserved` passes its limit, together with what the
  attempts before it use: the known `cost` of each, and the `reserved` of each
  whose cost is not known. A throttled attempt uses nothing. At each `wait_opened`
  the questions opened so far that count are no more than `asks`: those of kind
  `budget`, those about a criterion, and those of kind `answer` whose `ask` is
  `question`. Refused as `limits_mismatch`.
- **JNL-96** (vector). The check of `sample_rows` is a question of kind `answer`
  whose `ask` is `sample` (LOCK-16). Its `role` is the program's owner, and a run
  opens it once. Refused as `wait_order`. Once it is opened, there is no
  `action_committed` and no `run_succeeded` before its answer is `true`. Any other
  answer, or none, is refused as `sample_refused`. An answer that is received but
  not `present` is not judged.
- **JNL-25** (vector). A question is opened once and ends once. `role` is a role
  of the exported program, and for `budget` its owner, who approved the limits.
  `action` names an action with an open visit for `reconcile`, a known action or `null` for
  `approve`, and is `null` for the others.
  `wait_expired` comes after the deadline. `run_waiting` names exactly the open
  questions. Refused as `wait_order`. No question is open at the end of a run.
  Refused as `wait_left_open`.
- **JNL-26** (vector). `decision_received` needs an open question and passes
  every step of `decision.md` with this context: the question's role, deadline
  and event hash; the event's revision, time, payload and origin; the card of
  the last `card_shown` with the signed text, shown in the same revision. Refused
  by the reason of the step. A decision is received once. After that it is used
  at most once: an approval by one `action_authorized` or, like a `decline`, by
  one `evidence_recorded`, new limits by one `limits_raised` and a reconcile
  answer by one `action_reconciled`. `package_approved` and `payload_erased` use
  their decision themselves. Refused as `decision_reused`. An `egress_approved` uses
  none up (JNL-93).
- **JNL-27** (vector). An event that rests on a decision MUST name one received
  before it, of the right kind and for the same action. A reconcile answer covers
  only the visits that began before its question was opened: it is used only
  when no visit began after that, not even one that is settled. Refused as
  `authorization_missing` for `action_authorized`, otherwise as
  `decision_mismatch`.
- **JNL-28** (vector). `mode`, `limits_raised.to` and the `answer` of a person
  MUST equal the `terms` of the signed record. Refused as `terms_mismatch`.
- **JNL-29** (vector). `limits_raised.from` are the limits in force. `to` has the
  same members and currencies, so a raise neither adds a limit nor takes one
  away, and none is lower. Refused as `limits_mismatch`.
- **JNL-91** (vector). `budget_exceeded` with the dimension `seconds` stands only
  where the time counted by IR-56, up to this event, has reached the limit in
  force. Refused as `limits_mismatch`.
- **JNL-30** (vector). A `static` criterion names no decision. A
  `human.approve` criterion names the decision on the question whose `about`
  equals the record's `command`, `contract`, `contract_digest`, `criterion` and
  `subject`, and passed exactly when the person approved. Refused as
  `decision_mismatch`. While a received decision on a criterion has no evidence
  record, there is no `action_committed` and no `run_succeeded`. Refused as
  `evidence_missing`.
- **JNL-31** (vector). `action_prepared.evidence` names evidence that an
  earlier `evidence_recorded` recorded as passed. Refused as `evidence_missing`.
- **JNL-32** (vector). An action is sent only when it is authorized, and no
  later than `expires`. A person's authorization ends with the decision's own
  `expires`. A policy's always has an end, may be renewed and never covers an
  irreversible action. Refused as `authorization_missing`,
  `authorization_expired`.
- **JNL-80** (vector). After a `decline` on an action it is neither authorized
  nor sent again, whoever would authorize it; an open visit is still settled and
  an action that is not done is cancelled. Refused as `action_declined`. In the
  same way an action is not sent again once a person's reconcile answer
  `applied` or `unknown` is received, whatever the adapter says. Refused as
  `resend_forbidden`.
- **JNL-81** (vector). In a `supervised` run only a person authorizes an action.
  Refused as `authorization_missing`.
- **JNL-84** (vector). An authorization covers one write, however many sends that
  takes. It stays in force until `expires` after `action_not_sent` and after
  `not_applied`, because then nothing was written. With several
  authorizations one that has not ended is enough: a later one takes none back.
- **JNL-33** (vector). Visits count from 1. While a visit is open, only an
  `idempotent` action is sent again. An answer may belong to any open visit, also
  to an earlier one that is answered late. Refused as `action_order`,
  `resend_forbidden`.
- **JNL-34** (vector). `action_rejected` is valid only while no other visit is
  open: a refusal of the second send says nothing about the first. After
  `action_not_sent` an earlier visit stays open, and a visit that was
  `action_unknown` never becomes `action_not_sent`. Refused as `action_order`.
- **JNL-92** (vector). An action is prepared once, before any other event that
  starts with `action_`; the `operation_` events of its command come before
  (JNL-86). Until it is done it is prepared, with or without an open visit. Only then
  it is authorized, sent, cancelled or said to be applied in a dry run, and the
  last two need that no visit is open; `action_would_apply` stands only in `test`
  and `dry_run`, after no `decline`. An event that settles a visit names an open
  one. `action_confirmed`, `action_rejected`, `action_cancelled`,
  `action_would_apply` and the answers of JNL-83 that say so make it done, and
  no event about its state follows. Refused as `action_order`.
- **JNL-83** (vector). `action_reconciled` needs an open visit. `applied`: the
  action is done; `receipt` is set exactly when the adapter says so, because a
  person has none. `not_applied`: all open visits are settled and the action is
  prepared again. `unknown` from the adapter changes nothing. `unknown` from a
  person says that nobody can find out: the action is done, is never sent again
  and its outcome stays unknown. Refused as `action_order`.
- **JNL-35** (case). `action_not_sent` is written only when the host itself
  knows that no byte left. `action_rejected`, and `not_applied` from an adapter,
  need the adapter's typed answer `not_applied`. Any other error after a send is
  `action_unknown`.
- **JNL-36** (vector). After `cancel_requested` nothing is sent: no
  `action_committed` and no `command_dispatched` of any kind. Refused as
  `send_after_stop`. In `test` and `dry_run` there is no
  `action_committed`; files are read and models are called as in any run. Refused
  as `mode_forbids_send`.
- **JNL-37** (vector). `run_attention_required.actions` names exactly the
  actions with an open visit. Refused as `action_order`. At the end of a run
  every prepared action is done, and a run in which a person answered `unknown`
  does not end as `run_succeeded`. Refused as `open_action_at_end`.
- **JNL-82** (vector). At the end of a run an attempt that has a reservation and
  no answer has its `charge_possible`. A run that succeeds has an answer to every
  command and an end to every map. Refused as `open_command_at_end`.
- **JNL-38** (vector). An action with an `operation` is sent only by the
  command that claimed it or took it over with the same `params` commitment, and
  an operation has one owner in a run. The owner does not reuse, hold or conflict
  with its own operation. After `operation_reused` nobody in the run claims, takes
  over or sends the operation, and after `operation_conflict` nobody claims it or
  takes it over; an owner that claimed it before the conflict may still send.
  After `operation_held` it may be claimed or taken over, because its owner may
  have ended. Refused as `claim_missing`, `claim_order`.
- **JNL-39** (case). A replay calls no adapter and no model. It reads from the
  journal what came from outside: times, salts, answers, and what the runtime
  wrote into notes of its own, such as how long it waited before it asked a
  model again. It makes every other event again and compares each event hash.
  It stops at the first difference as `replay_diverged` with its `seq`.
- **JNL-85** (case). A business key that is an empty text, or white space alone,
  names nothing. The run fails as `empty_key` before the operation is claimed or
  the action prepared.
- **JNL-86** (case). An action with a business key is prepared only after its
  `operation_claimed` or `operation_taken_over`.
- **JNL-87** (case). The parameters are checked against the `input_schema` of the
  manifest after the action is authorized and before it is committed. Where they
  do not fit, nothing is sent: the action is cancelled and the run fails as
  `invalid_parameters`.
- **JNL-88** (case). When the owner of an operation in another run does not know the
  outcome, a later run holds it as `unknown_outcome` and needs attention as
  `operation_held`. While it runs it does not ask the other system by itself: the
  run that sent the write settles it.
- **JNL-89** (case). For an `idempotent` or `non_retryable` action whose outcome is
  unknown, and which is not sent again, the runtime opens a `reconcile` question to
  the program's owner before the run needs attention as `open_actions`. For a
  `reconcilable` one it opens none, because the adapter can be asked.
- **JNL-90** (case). A run that finds a halt writes `cancel_requested` with `by`
  `halt` before its next send. A visit still without an answer becomes
  `action_unknown`, and a prepared action with no open visit is cancelled. With an
  open visit the run needs attention (JNL-89), otherwise it ends as cancelled.

## Anchors

- **JNL-40** (vector). For each event marked ⚓ the ledger key signs, in the
  same transaction, the statement
  `{"at","format":"mandate/anchor/1.0","hash","key","ledger","run","seq"}`
  with `ed25519` (CAN-50, CAN-53). `at` and `hash` are those of the event. No
  other event has one. Refused as
  `anchor_missing`, `anchor_mismatch`, `anchor_unreferenced`, `unknown_key`,
  `signature_invalid`.

So no decision, send or erasure is ever in the unsigned tail. Late charges and
notes may be; the report counts them as `unanchored`.

## Evidence

`{"format","features","ledger","run","package","command","contract",
"contract_digest","criterion","method","passed","subject","detail","decision",
"at","key"}`. `subject` ⟨subject⟩ is what was checked, `detail` ⟨detail⟩ or
`null` is why it failed.

- **JNL-45** (vector). A record is a document of format `evidence`, signed by
  the ledger key. Its digest is its id. `method` is `static` or
  `human.approve`.
- **JNL-46** (vector). Records and `evidence_recorded` events match one to one
  and agree in `command`, `contract`, `criterion`, `method`, `passed` and
  `decision`; the record is of this ledger, run and package and not later than
  the event. Refused as `evidence_missing`, `evidence_mismatch`,
  `evidence_unreferenced`.
- **JNL-48** (vector). The contract of a record and of an `about` stands in the
  exported program: `contract_digest` is the digest of its definition, it has the
  criterion with the method that is named, and the question goes to the role that
  the criterion names. Refused as `contract_mismatch`.
- **JNL-47** (case). A failed check is recorded like a passed one, in the same
  transaction as its event.

## Erasing

- **JNL-50** (case). Erasing MUST remove value, salt and file bytes and write
  `payload_erased` in one transaction, then clear the database's free pages and
  its write-ahead log. When several runs of the ledger cite a payload, each gets
  the event in that transaction, with a decision of the owner of its program over
  the same list. A payload that a run without an end cites waits for that end: it
  is not on the list, and the card names the run.
- **JNL-54** (case). A run MUST NOT cite a payload that is erased. An approval
  whose card is erased starts no new run: the owner approves the package again.
- **JNL-51** (vector). A payload is erased only after the run's end.
  `commits` is the complete signed list, sorted; at least one is of this run,
  and none is first cited by the event itself. Refused as `run_order`,
  `erasure_mismatch`.
- **JNL-52** (vector). With `reason` `request` the event names an `erase`
  decision of the owner over exactly this list, and its card. With `retention`
  `decision`, `card` and `origin` are `null`, and at least `retention_days` days
  have passed since the end. Refused as `erasure_unauthorized` or by the reason of the decision.
- **JNL-53** (case). Copies that left the ledger (exports, backups, the files
  themselves) and the keyed value of an operation (JNL-13) are outside this rule,
  and the card says so.

## The export

One file. Each line is one JSON object and a line feed (U+000A).

| Line | Content | How many, order |
|---|---|---|
| `header` | `format`, `features`, `ledger`, `run`, `package`, `binding`, `exported_at`, `counts` | 1 |
| `package` | `document`: the package document, `program`: the program | 1 |
| `event` | `event`, `hash` | by `seq` |
| `anchor` | `statement`, `sig` | by `seq` |
| `decision` | `id`, `envelope` | by first use |
| `evidence` | `id`, `record`, `sig` | by first use |
| `payload` | `commit`, `state`, `of`, `salt`, `value`, `data`, `enc` | sorted by `commit` |
| `seal` | `statement`, `sig` | 1, last |

- **JNL-60** (vector). Every line MUST be canonical text (CAN-13), at most
  16 MiB, and end with a line feed. Refused as `not_canonical`, `syntax`,
  `invalid_utf8`, `depth`, `too_large`, `bad_line_end`. A name given twice shows
  as `not_canonical`. A line that does not fit the schema is refused as `shape`,
  `unknown_field`, `missing_field` or `time`. A reader MAY also limit the whole
  file and then refuses it as `too_large`; that reason has no stored vector.
- **JNL-61** (vector). Kinds stand in the order of the table, and `counts` holds
  the number of lines of each kind. Refused as `line_order`, `count_mismatch`.
- **JNL-62** (vector). The seal's statement is
  `{"at","digest","format":"mandate/seal/1.0","key","ledger","lines","run"}`:
  the raw digest and the number of all lines before it, signed by the ledger
  key. Refused as `seal_missing`, `seal_invalid`, `unknown_key`. So any changed
  byte is found.
- **JNL-63** (vector). A payload line has one of these states:

  | State | Meaning | `salt`, `value`, `data` |
  |---|---|---|
  | `present` | here | set; `data` only for `file`, and may be `null` |
  | `erased` | erased under an event of this run | `null` |
  | `withheld` | the exporter left it out and says so | `null` |

  `enc` is `null`; it is kept for `journal.encrypted_payloads`. A member that
  does not fit the state is refused as `shape`.
- **JNL-64** (vector). Slots cited in events and evidence match the payload
  lines one to one. Refused as `payload_missing`, `payload_unreferenced`. An
  exporter that lacks a payload without an event for it MUST NOT write
  `erased`. Refused as `erasure_unrecorded`.
- **JNL-65** (vector). `document` has the shape of a package document of
  [`lock.md`](lock.md), or it is refused like any other line (JNL-60). The
  exported package is the one of `run_accepted`: the digest of `document` is
  `package` and the digest of `program` is `document.program`. `package` and
  `binding` of the header are those of `run_accepted`. Refused as
  `package_mismatch`. The binding stays home; the export has only its digest.
- **JNL-68** (vector). The run follows the exported package. The program has one
  workflow, and `workflow` and `owner` of `run_accepted` are its name and its
  owner. Refused as `workflow_mismatch`. `limits` has every limit of the
  workflow's `budget`, a minute as 60 seconds, and none is higher. Refused as
  `limits_mismatch`. No setting of `assurance` is less strict than that of the
  package (LOCK-14). Refused as `assurance_loosened`. Beyond this and JNL-48 a
  verifier does not judge the program by [`ir.md`](ir.md).
- **JNL-66** (vector). Every decision that an event names is in the file, and no
  other. Refused as `decision_missing`, `decision_unreferenced`.
- **JNL-67** (case). An export is read from one snapshot of the database, not
  from a copy of its file. Files are left as digests unless the person asks for
  their bytes.

## The verifier

It reads the export and a trust document, and nothing else:
`{"format":"mandate/trust/1.0","ledger","ledger_keys":[{"key","public_key"}],
"member_keys":[key record of decision.md]}`.

- **JNL-70** (case). The trust document MUST reach the reader by another way
  than the export. A key inside an export proves nothing.
- **JNL-71** (vector). The steps run in this order. The first failure ends the
  check and is reported with its reason and, where one is known, its `seq` or
  line.

| Step | Checks | Refused as |
|---|---|---|
| 1 Read | JNL-15, JNL-60, format, features, event types | above, `unsupported_format`, `unsupported_feature`, `unknown_event` |
| 2 Seal | JNL-61, JNL-62 | above |
| 3 Chain | the trusted ledger, JNL-1 to JNL-4 | above |
| 4 Package | JNL-65, JNL-68 | above |
| 5 Anchors | JNL-40 | above |
| 6 Payloads | JNL-10 with the request of each `infer` step, JNL-15, JNL-63, JNL-64; each `present` value gives its commitment, each `data` its digest; an erased one is really absent | above, `payload_mismatch`, `payload_after_erase`, `erasure_mismatch` |
| 7 Evidence | JNL-45, JNL-46, JNL-48 | above |
| 8 Decisions | each `id` is the digest of its record | `decision_mismatch` |
| 9 Replay | JNL-20 to JNL-38, JNL-48 for `about`, JNL-52, JNL-66, JNL-80 to JNL-84, JNL-91 to JNL-94, JNL-96, JNL-97, every step of `decision.md` but DEC-64 | above |

- **JNL-72** (vector). The result is one of: `verified` (exit code 0); `broken`
  (1); `unreadable`, when step 1 cannot read the file, and `unsupported`, for an
  unknown format, feature or event type (both 2). Only `verified` is good news.
- **JNL-73** (vector). A verified report MUST say: the state and whether it is
  an end, the events, the last anchored `seq` and the events after it, payloads
  present, erased, withheld and given as digest only, decisions by the
  protection of their keys, evidence, outcomes that a person called unknown,
  received decisions that no event used, calls that may have cost something
  that the journal does not say, costs of a model that could not be computed
  again because a payload is not `present`, and notes. An `answer`, and a
  `decline` that is not about a criterion, need no such event and are not
  counted there.
- **JNL-74** (vector). An export of format 0.1 is refused as
  `unsupported_format`: its first line is not a JSON object whose `line` is
  `header`, and its first 4096 bytes hold `mandate/journal-export/`. The verifier
  of release 1.0.0 reads it.
- **JNL-75** (case). The verifier MUST NOT share code with the compiler or the
  runtime. What they share is the vectors.

## Reserved

These feature names are given out now and have no meaning yet. A 1.0 reader
refuses each under JNL-6.

| Name | For |
|---|---|
| `journal.schedule` | `trigger` `scheduled` and the time source |
| `journal.undo` | digests and copies of files before they are changed |
| `journal.encrypted_payloads` | payloads under a key of the system's vault, in `enc` |
| `journal.escalation` | a question that passes to another role after its deadline |
| `journal.agent_tools` | a model step that calls tools |
| `journal.isolated_step` | steps in an isolated process |
| `journal.reread` | a second blind reading |
| `journal.learned_rule` | a rule made from answers |
| `journal.query` | approved database queries |
| `journal.shadow` | shadow runs |
| `journal.server` | a shared ledger on a server |

## Vectors

`index.json` lists the exports, why each exists and what the verifier says of
it with `trust.json`. `keyed.json` holds the values of JNL-13 and JNL-14. The
package in these exports holds a real program, and its digest is computed by the
readers of the program and of the lock too. The steps in the exports are made up
and not those of that program. `vectors/v1/make-b.mjs` writes and checks them,
and those of decisions:

```
node vectors/v1/make-b.mjs                compare the files and check them
node vectors/v1/make-b.mjs --every-byte   also change every byte of one export
node vectors/v1/make-b.mjs --write        write them again
```

Its keys and salts are derived from plain words and protect nothing.
