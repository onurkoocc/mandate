# Mandate runtime, 0.1 to 0.7

This is the reference runtime in `runtime/`. It runs a checked package
against adapters and keeps every decision that must survive a crash in
PostgreSQL. A section mark such as §8.3 names a section of the language's
original design, and the diagnostics cite the same numbers.

The page describes the runtime of releases 0.1 to 0.7. The parts that came
with 0.4 and 0.5 are specified in [`envelope.md`](envelope.md) and
[`boundary.md`](boundary.md); here they are named where they touch the
runtime's storage, load-time checks, control API, control CLI and
configuration, and linked. Release 0.6 is specified in
[`library.md`](library.md) and implemented: the runtime runs a 0.6
package on the Rust compiler, and what 0.6 changes here is listed under
[Release 0.6](#release-06-implemented).

## Scope

The runtime has two parts:

- **The PostgreSQL-backed core.** A worker drives a run, and
  `Runtime.resume` starts a new worker after a crash.
- **Temporal scheduling** (`@mandate/runtime/temporal`). Temporal decides
  when `resume` runs: it starts and retries workers, holds deadline timers,
  and wakes a run after a control call.

PostgreSQL stays the authority for the journal, authorizations, the budget
ledger and actions. So the scheduler changes who calls `resume`, not what a
run may do. Without Temporal, the caller's process drives a run inline.

Two database drivers share one interface (`runtime/src/db.ts`):

- **node-postgres** for a PostgreSQL server.
- **PGlite**, PostgreSQL compiled to WebAssembly, for in-process tests and
  local runs.

## Storage

| Table | Holds |
|---|---|
| `packages` | Content-addressed packages: program, lock, and the imported modules it was checked with |
| `runs` | State, revision, lease fence, cancel flag, waiting / attention / result / error / summary; the manifest and its hash R |
| `workspace_claims` | Which run holds each component's working copy |
| `events` | The run's append-only event log; in a chained run each event's `hash` ([`journal.md`](journal.md)) |
| `journal_anchors` | The anchor signed at each state change of a chained run: the state event's seq, hash and time, the key id and the signature ([`journal.md`](journal.md#anchors)) |
| `commands` | One row per nondeterministic step: request digest, state, result or error, cost |
| `budgets` | Limit and settled amount per dimension (`tokens`, `steps`, `spend:<currency>`) |
| `reservations` | Upper-bound reservations per command and dimension |
| `actions` | External actions: digest, frozen parameters, retry class, state, receipt |
| `authorizations` | Bound to one action digest, with an expiry; `consumed_by` is unique |
| `evidence` | Contract criteria results that back a `Verified` value |
| `decisions` | Each signed decision record a person's message took (0.4): its id, package, run and command, kind, member, role, key id, the record and its signature, and when it was accepted ([`envelope.md`](envelope.md#signed-decisions)) |
| `inbox` | Inbound message keys with their payload digests |
| `outbox` | Committed actions waiting for, or past, delivery |
| `artifacts` | Which run (and tenant) recorded which artifact digest; the bytes live in the artifact store |
| `rate_buckets` | The shared token buckets of the rate limits: each bucket's key, its tokens and when it was last refilled ([Rate limits](#rate-limits-and-throttled-86-v14)) |
| `changesets` | Each change set of a run: its digest, members, state and summary ([Change sets](#change-sets)) |
| `otel_cursors` | For each OpenTelemetry endpoint and run, the last event sequence number exported to it and when ([`boundary.md`](boundary.md#the-opentelemetry-projection)); the export's one write |
| `halts` | Each halt of a tenant, or of every tenant (`tenant` null): its id, reason, who halted and when, who lifted it and when ([`boundary.md`](boundary.md#halt)). `runs` is indexed by `(tenant, state)` for a halt's sweep |

The `events` table holds these types, every one the runtime writes. The
class of each, for the views, is in
[`boundary.md`](boundary.md#classes); a test reads the runtime's sources
and fails on a type without a class.

- **The run's state and lease:** `run_accepted`, `run_running`,
  `run_waiting`, `run_cancelling`, `run_attention_required`,
  `run_succeeded`, `run_failed`, `run_cancelled` (each anchors a chained
  run, [`journal.md`](journal.md#anchors)), `cancel_requested`,
  `lease_acquired`, `lease_revoked`.
- **Commands and the budget:** `command_dispatched`, `command_completed`,
  `command_throttled`, `charge_pending`, `charge_settled`,
  `budget_exceeded`, `limits_raised`, `map_started`, `map_ended`.
- **Waits and decisions:** `wait_opened`, `wait_expired`,
  `decision_received`, `input_received`, `decision_refused`,
  `criterion_approved`, `criterion_denied`, `governance_approved`,
  `governance_denied`, `reconcile_requested`, `envelope_approved`,
  `amendment_requested`, `package_amended`.
- **External actions:** `action_prepared`, `action_authorized`,
  `action_committed`, `action_confirmed`, `action_rejected`,
  `action_unknown_outcome`, `action_cancelled`, `action_would_apply`.
- **Change sets:** `changeset_prepared`, `changeset_would_apply`,
  `changeset_simulated`, `changeset_committed`, `changeset_partial`,
  `changeset_failed`.
- **A lead's sub-programs:** `program_submitted`, `program_refused`,
  `program_admitted`.
- **Others:** `violation` (0.5, [`boundary.md`](boundary.md#violations)),
  `guarantee_lowered`, `sandbox_stopped`.

Every write that must be atomic runs in one transaction that first locks the
run's row (`select … for update`). This covers reserve plus dispatch,
consuming an authorization plus writing the outbox, cancel against dispatch,
and recording a result. Writers of one run are serialized that way. A start,
in the transaction that creates its run, and a lease, in the transaction
that takes it, first take a halt lock of their tenant, shared, which a halt
takes exclusive; it comes before any row lock
([`boundary.md`](boundary.md#halt)).

## Commands and replay (§8.3)

The workflow body is deterministic. Each step that is not deterministic is
a command: delegates, model calls, verifier calls, reads, time, randomness
and waits for people. A command's id is the IR path of the node that issued
it. Three suffixes extend the path:

- `@i` for a loop iteration;
- `#n` for a restart attempt;
- `>fn/body` for an inlined function.

Before a command runs, the journal is asked for its result. Recovering from
a crash means running the same body again, and so does `ReplayRun`. If the
journal recorded a command with a different request digest, the run stops
with the violation `nondeterministic_replay`.

A command is at least once. A crash between the call and its record sends
the call again. External effects are protected separately, as described
below.

## Artifacts (§16.1)

Large data stays out of events and commands. The artifact store keeps it
by content: an artifact is named by the SHA-256 of its bytes,
`blob:sha256:<hex>` (`runtime/src/artifacts.ts`). It holds:

- the files an action will apply, frozen when the action is prepared;
- what a check ran against: the working copy's tree, a manifest of
  `path → sha256` (`mandate/tree/0.1`).

The bytes are kept once, in a content-addressed directory
(`<dir>/sha256/<2 hex>/<hex>`), or in memory for in-process runs. Access is
not shared. The `artifacts` table records which tenant and run stored which
digest, and a run reads only its own artifacts:

- A digest recorded by another tenant or another run is refused exactly
  like one nobody stored (`artifact_not_found`), so a refusal does not say
  whether the artifact exists (G08).
- Reading hashes the bytes again; bytes that no longer match their digest
  are refused (`artifact_corrupt`).

`Runtime.artifact(run, ref)` reads one, and `mandate artifact <run> <ref>`
prints it.

## Budget (§8.6)

A command reserves its upper-bound cost when it is dispatched, in the same
transaction:

```text
available = limit − settled − active reservations
```

If the reservation does not fit, the command is refused with
`BudgetExceeded`. A known cost settles and closes the reservation. If the
cost is `"unknown"`, the reservation stays active until `settleCharge`
reports the real charge (R16). Run limits are the minimum of the
workflow's budget and the caller's limits. For a workflow with an
envelope that budget is the envelope's, and it has one more dimension,
`agents`: the delegation attempts the run may start
([`envelope.md`](envelope.md#the-ledger)).

A delegate reserves the budget written at the call, else the skill's, else
the agent's: the same budget the compiler adds up for E0501. `time` is a
deadline, not a ledger dimension, so it is not reserved.

Among siblings that run at the same time (the branches of a `par`, the
items of a `map`) the order in which they reserve is not defined: a
reservation goes to whichever sibling takes the run's row lock first. When
the budget covers only some of them, which sibling gets `BudgetExceeded`
can differ between runs and between stores (PGlite and PostgreSQL were
seen to differ). Results and decisions of a `map` are in input order;
reservations are not.

When a reservation does not fit, the run does not fail. Each time this
happens is a numbered episode, recorded as a `budget_exceeded` event:

1. The workflow's `on budget_exceeded` handler runs. Without a handler,
   the run pauses. FixBug's handler, `pause and human.ask(…)`, opens an
   input wait. Its command id carries the episode: `/defs/FixBug/on/0@0/…`.
2. The run is `waiting` with
   `{ kind: "budget_exceeded", detail, handler, episode, command, request }`.
   The `command` is the wait to answer with `SubmitInput`.
3. `raiseLimits` raises the run's limits. It is a governance change
   (§13.2), recorded as `limits_raised` with who made it and the limits
   before and after. It can only raise a limit that exists (`not_a_raise`),
   never above the workflow's own budget (`above_program_budget`; that
   needs a new program version, or an amendment of the envelope). Like a
   decision, it names the revision it was made on and is deduplicated by
   message.
4. Answering the question resumes the run. The body runs again against the
   journal, so finished commands are not called again. The command that
   did not fit is dispatched again. If it still does not fit, the next
   episode asks again.

A handler that asks nobody leaves the run failed with `BudgetExceeded`.

`budgetReport` returns the run's budget table:

- per dimension: limit, settled, active reservations and what is available;
- per command that reserved or spent anything: its label (`Agent.skill`
  for a delegate), what it reserved, which reservations are still open, and
  the cost it reported (`"unknown"` until a late charge is settled).

## Models (§5.2, §8.6)

`AnthropicModel` (`runtime/src/anthropic.ts`) is the model adapter for real
calls. It runs in the runtime process, so the API key never reaches an
agent's sandbox. Everything it sends is pinned by the package's lock file
([`lock.md`](lock.md)):

- **Model and effort.** A call runs under a model tier: the capability
  named by `using`, or else the only model tier in scope. The tier's model
  and effort are sent with every request. Effort is always explicit.
- **Reservation.** Before the call is dispatched, its input is counted with
  the token-counting endpoint. The reservation is that input plus the
  output limit, priced as if nothing hits the cache. The count is made only
  for a call that will really be sent: a call already in the journal is not
  counted again. A call whose input is over the locked limit is not sent.
- **Settlement.** The call settles at the usage the API reported:
  - `tokens`: every token the model processed;
  - `spend`: each kind of token at its own price;
  - `steps`: one.
- **Snapshot.** The model id that answered, the locked id, the effort,
  the stop reason, the usage and the request id are journaled with the
  result, in the `command_completed` event's `meta`.
- **Failures.**
  - A request the API rejected with a status is not billed. A 429 or
    5xx is a `Timeout`; any other status is `Rejected`. Either way the
    command settles at zero.
  - A broken or timed-out connection may have been billed, so its cost is
    `"unknown"` and the reservation stays (R16).
  - A refusal is `Rejected("refusal")`.
- **No fallback.** No refusal fallback is configured, because a fallback
  would answer with a model the lock does not name.

`infer T from e` asks for `T` through structured output: the JSON Schema
of `T` (`runtime/src/schema.ts`), with the input in a `<data>` block that
the system prompt marks as data only. The answer is checked against the
same schema again whatever the provider promised: one that does not fit is
`Rejected("schema_mismatch", problems)`. A `Path` in it keeps the Path rule
([`core.md`](core.md#paths), G14).

## External effects (§8.5, §8.8, §8.9)

1. **Prepare.** The adapter validates the parameters and reads the files
   the action will apply. The runtime stores the files in the artifact
   store, and prepare is a journaled command (`<node>/prepare`) whose result
   keeps their digests, so a resumed worker finds the same action. The
   runtime then freezes everything into an action digest. The digest covers
   the package, run, node, effect, adapter id, adapter contract digest,
   parameters, evidence, idempotency key and the files' digests. The
   operation key is derived from the tenant, run, node and action digest.
   Execute later gets the files from the store: it sends the bytes that
   were frozen, whatever happened to the working copy since.
2. **Authorize.** By default, policy authorizes the action, and a person
   authorizes an irreversible one; `StartRun` can override this per effect.
   A person's approval applies only to the digest they saw, and only before
   the wait's deadline (R15).
3. **Commit.** One transaction does four things:
   - checks that the authorization exists and matches the digest (E0406);
   - checks that it was not consumed by another action (E0407) and has not
     expired;
   - checks that the run was not cancelled (R08);
   - consumes the authorization and writes the outbox record.

   Only after that is the adapter called.

At run time, a parameter declared `Verified<T, C>` must carry evidence for
`C` (INV-13). Without it the effect fails with `PolicyDenied`.

Evidence is bound to what it checked (G01, INV-05). A test records the
working copy's files with their digests. Before an action is created, every
file it will apply must appear, with the same digest, in each such piece of
evidence the action's parameters carry. A file changed since the check, or
one the check never saw, makes the evidence stale: the run stops with the
violation `stale_evidence` (`attention_required`), and nothing is
prepared or sent.

A worker may find an action already dispatched, because the previous worker
died after commit. The adapter's retry class then decides what happens:

| Retry class | On resume |
|---|---|
| `idempotent` | Sent again under the same operation key; the remote system applies it once |
| `reconcilable` | The system of record is asked first; sent only with proof it was not applied |
| `non_retryable` | Never sent again; the action becomes `unknown_outcome` |

An `unknown_outcome` is never retried blindly. The run needs attention
until `ReconcileAction` resolves it (R04, R05).

In a run whose main program is of 0.8 or later, a keyed write is also
claimed across runs, and a commit, a send again and an `unknown_outcome`
pass an ownership gate first; `ReconcileAction` and `CancelAction` write
their answer only from the state they read
([`assurance.md`](assurance.md#idempotency-across-runs-rule-g3)).

Two more operations of the adapter contract (§16.1) are optional on an
adapter:

- **`ValidateBinding`.** Before a run starts, the runtime asks each adapter
  of an effect the workflow can reach whether it serves the program's
  binding. For `git.*`, the binding is the repositories of the workflow's
  `git.pr(…)` capabilities. A run an adapter cannot serve does not start
  (`unsupported_binding`).
- **`Cancel`.** `CancelAction`, which `CancelRun` also calls for every
  action with an unknown outcome, asks the adapter to stop it:
  - Cancelled, with the adapter's proof: the action is resolved as never
    applied.
  - Too late: it was applied, and its receipt is recorded.
  - Unknown: nothing changes.
- **`Stop`.** A cancelled run's agent processes are stopped in their
  sandboxes, not left to their timeouts (`sandbox_stopped`; see
  `spec/sandbox.md`).

### `git.open_pr` on GitHub

`GitHubPullRequests` (`runtime/src/github.ts`) opens a pull request in one
repository, through GitHub's REST API. Its token is a fine-grained one for
that repository only. It is held in the runtime process and
never reaches a sandbox.

`git.open_pr(checked)` opens one pull request with the files the checked
draft names (`patch.files` and `tests.files`), read from the working copy
the agents changed:

- one commit on top of the base branch;
- on the branch `mandate/<issue>-<op>`;
- `<op>` is derived from the operation key, so the same operation always
  names the same branch.

The pull request body names the operation, the action digest and the
authorization.

The effect is `reconcilable`:

- `Reconcile` looks for a pull request from a branch of the operation, and
  reports it applied, or proves it was not.
- Sending the action again reuses the branch, and finds an existing pull
  request instead of opening a second one.
- After a lost response there is one pull request.

`Prepare` refuses a file outside the working copy, or one that is not in
it. `Cancel` is too late once a pull request exists.

## Contracts and evidence (§10)

`verify x against C(…)` checks C's `require` clauses, then its criteria
in order of their method: static checks, tests, evals and reviews, then
people; by name within each group. A criterion that combines methods runs
with its last one. Each check records one evidence row: contract,
criterion, method, passed, detail, and its subject. The subject is a
digest of the contract's arguments; a check of the working copy adds its
files by digest, and the tree as an artifact. A criterion that names several checks (`static … and
review(…)`) records one row per check, so a review is never the only
evidence for it. Only when every criterion passed does the value become
`Verified<T, C>`, carrying the ids of its evidence. The ids also enter the
action digest of any effect that receives the value.

A criterion `human.approve(role: r)` is a wait for a person, not a
verifier call:

- It is asked last, and only once every other criterion has passed. Nobody
  is asked to approve a change whose checks already failed; the criterion
  is then reported unmet without asking.
- The wait's request names the contract, the criterion, the role and the
  contract's arguments, and a `subject_digest` over them. `DecideAction`
  must name that digest, so a decision applies only to what the person was
  shown (G02).
- An approval is evidence for the criterion, with who decided as its
  detail. It authorizes no action; external effects are still authorized
  on their own (below).
- `human.approve(role: r, deadline: d)` waits at most `d`. The deadline is
  fixed when the wait opens, and a new worker does not move it. Past it,
  the criterion is unmet and recorded with `expired: true`. That holds
  whether `tick` (under Temporal, a durable timer) gets there first or a
  late `DecideAction` does. The run then goes to `on unmet` like any other
  unmet criterion.

### Evidence records (§10.3)

Every check writes one evidence record, and the runtime signs it with the
control plane's ed25519 key (`runtime/src/evidence.ts`). The agent never
produces evidence. A record names:

- **What was checked:** the run, the package, the contract and the hash of
  its definition, the criterion, the method, and whether it passed.
- **Against what (`subject`):** a digest of the contract's arguments; for a
  check of the working copy, its files by digest and the tree as an
  artifact.
- **By whom (`producer`):** the runtime for a static criterion; the person,
  their role and the channel for `human.approve`; for a verifier call, the
  verifier's handler, the sandbox its tests ran in, and for a review the
  judge's model snapshot and prompt digest.
- **With which outputs (`artifacts`):** test logs by phase and result, the
  diff and the review, each a reference into the artifact store.
- **When (`at`).**

The signature covers `mandate/evidence/0.1\n` followed by the record's JCS
bytes. It is stored with the key's id, the SHA-256 of its public key. A
runtime trusts its own key and the public keys it is given.

`verifyEvidence(run)` checks every record against its signature. The
runtime also checks before an effect uses a `Verified` value (G03). The
value's evidence ids are looked up in the run's store, never taken on the
value's word. Each must:

- be evidence of this run, for the value's contract;
- have passed;
- be signed by a trusted key, exactly as recorded;
- carry a verifier attestation that holds when its check requires one,
  and hold any attestation it carries (below).

Together they must cover every criterion of the contract. With a verifier
of its own configured, every part of a criterion must have a passing
record of that part's method, once per part: under `and`, a static part's
record does not cover the verifier's check beside it. Otherwise the run
stops with the violation `forged_evidence`, before anything is prepared.

### The runtime's verifier

`SandboxVerifier` (`runtime/src/verifier.ts`) checks test criteria in the
runtime process, where the agents cannot reach. Every test runs in a new,
read-only sandbox of its own, over a copy of the working copy:

- **`test.suite([names])`.** Each named suite must pass. A suite is pinned
  by default: its files are taken from the base commit, before any agent
  ran, and run over a copy of the working copy. An agent that weakens,
  deletes or adds a test file changes nothing about what runs. The record
  lists the pinned files by digest, and the ones the agents changed (G06).
  `{ "files": "…", "pinned": false }` runs the working copy's files instead.
- **`test.red_then_green(patch, tests)`.** The new tests must fail with
  the patched files as they were at the base commit, and pass as the
  agents left them. The files the patch and the tests name are what the
  agents said: a file outside the working copy is unmet, by name, before
  anything is copied. This is G14's second line: the `Path` type refuses
  such a name first, and every use of a path checks it again.
- **Copies.** A copy holds the working copy's real files and directories.
  Links the agents left are not copied, and the verifier writes or deletes
  in a copy only through real directories: the linked `node_modules` is
  never written through.
- **`review(model: tier, isolated)`.** A model reviews the diff in a fresh
  context. It is reserved and settled like any model call, and never
  enough on its own (E0603).

### A verifier of its own

With `verifier.process` in `mandate.runtime.json`, the checks run in a
separate process (`runtime/src/verifier-main.ts`), which the runtime
starts and talks to over stdio, one JSON-RPC 2.0 message per line
(`open`, `key`, `upperBound`, `check`; `runtime/src/verifier-service.ts`).
It runs the same `SandboxVerifier`, and signs each result with its own
ed25519 key, which the runtime process never reads. What it signs, its
*check attestation*, is:

```json
{
  "format": "mandate/check-attestation/0.2",
  "run": "run-1", "contract": "FixAccepted", "criterion": "suite_green", "method": "test.suite",
  "part": "/defs/FixBug/body/…/contract/accept/suite_green",
  "request": "sha256:…",
  "passed": true, "detail": { … },
  "subject": { "src/a.ts": "sha256:…" },
  "producer": { "kind": "runtime", "handler": "mandate-sandbox-verifier@0.2", "sandbox": "mxc:process" },
  "logs": [ { "kind": "test_log", "phase": "after", "result": "pass", "digest": "sha256:…" } ],
  "cost": null
}
```

`run`, `contract`, `criterion`, `method` and `part` say which check the
attestation is for. `part` is the path in the program of the criterion's
part that was checked, for a part of `and` ending in `/all/<i>`. With the
run, the method and the result it gives the evidence id of the check's
record. The runtime sends the run and the part with each `check`, beside
the request (`check { request, binding: { run, part } }`). The request is
unchanged, so its digest, which is the check's command identity in the
journal, and every evidence id stay as they were.

The signature covers the format name and a newline, followed by the
statement's JCS bytes. `ProcessVerifier`, on the runtime's side, computes
the same statement from the request, the run and part it sent, and the
result it received. It accepts the result only when the signature
verifies against a pinned verifier key. Otherwise the criterion is not
met, with the detail `unattested_check`: a result the verifier did not
sign for this check never passes, and neither does one signed in the
format before 0.2 or for another run or part.

An accepted result's `producer` carries `process: "separate"` and the
attestation (statement, key id, signature) into the evidence record.

Which records need an attestation is read from the program and the
configuration, never from the record. With trusted verifier keys, a
check's method is *attested* unless it is `static`, `human.approve`, or a
method the configuration checks in the runtime's process: the boundary
checks (`test.suite_each`, `test.contract`, `test.integration`, `test.ci`,
`test.planned`) when `boundary` and `sandbox` are set, and the onboarding
checks (`test.system_specs`, `test.consumes`, `test.commands`) when
`onboard` is set. These need the run's working copies, so they run in
front of the verifier process. `verifyEvidence` and the `Verified` check
(G03) then require of each record:

- it is a record of the run it is stored under, and its stored row names
  the contract, criterion and method its signed record names;
- its method is one the program declares for its criterion;
- if its method is attested, a `mandate/check-attestation/0.2`
  attestation that verifies under a trusted verifier key, says what the
  record says (passed, detail, the files checked, and each output's
  digest), and was made for this record: its `run`, `contract`,
  `criterion` and `method` are the record's, and the evidence id its
  `run`, `part` and `method` give with the record's result is the
  record's own.

A record that carries an attestation must hold it, whether or not one is
required, and a 0.2 attestation must name the record's check. So the
runtime's key alone cannot make a check pass: a record whose attestation
was taken out, whose method was changed, or whose attestation was made
for another criterion, another part of its criterion, or another run,
does not hold. A `mandate/check-attestation/0.1` attestation names none of
these, and never stands for a check that requires one.

Two kinds of evidence therefore show as invalid once the runtime has
trusted verifier keys: evidence made while no verifier process was
configured, which carries no attestation, and evidence attested before
0.2, whose attestations are 0.1. Without trusted verifier keys, only an
attestation a record carries is checked, as before.

The verifier creates its key on first use (`.mandate/verifier.key` by
default) and writes its public half to `<key>.pub`, which the runtime
trusts unless `verifier.process.trusted` names other public keys.

The verifier process does not inherit the runtime's environment. It gets
what a program needs to run on Linux and on Windows (the search path, the
system directories, the temporary and home directories, the locale and
the time zone) and the sandbox SDK's settings. When the configuration has
`model`, it also gets the model's credentials and the settings that reach
its API, for model-backed checks; with the model gateway on, it gets a
gateway session's address and placeholder in their place, never the key
([`boundary.md`](boundary.md#the-control-planes-gateways)). It never gets `MANDATE_GITHUB_TOKEN` or
a read broker's database URL. The process that creates its key gets only
what a program needs.

Unmet criteria go to `on unmet(c)`, or else fail the verify with
`Rejected`. An answer to an `escalate` there is the escalation's value,
never a `Verified` one, so an effect that requires the contract still
refuses it (INV-13).

## Agent loops (§8.2)

With `Adapters.loop` set (`{ chat, sandbox }`), a skill without a body of a
local agent runs as an agent loop in the runtime process
(`runtime/src/loop.ts`). Without it, `Adapters.agents` answers a delegation
in a single call (the simulation).

The loop runs in the control plane:

- The model is called from the runtime, so the API key never enters the
  sandbox.
- Each tool call runs as a process in the agent's sandbox
  (`SandboxHost.execute`).
- The sandbox is built from the delegation's grant
  ([`sandbox.md`](sandbox.md)). Its network is closed, but for the hosts of
  the agent's `net.https` capabilities, which it reaches only through the
  egress proxy, on a host that holds a sandbox to one
  ([`boundary.md`](boundary.md#sandbox-egress)); model calls need none from
  inside (`modelsInControlPlane`).

**Tools.** They come from the grant (`runtime/src/tools.ts`):

| Capability | Tools | Process in the sandbox |
|---|---|---|
| `fs.read(P…)` | `read_file`, `list_dir`, `grep` | `cat`, `ls -1Ap`, `grep -rnI` |
| `fs.write(P…)` | `write_file`, only below P | `sh -c 'mkdir -p … && cat > "$1"'`, the content on stdin |
| `exec(…)` | `run`, only the listed commands and argument prefixes | the command itself, in the first readable path |
| — | `finish`, which hands back the result | — |

The runtime checks every path and command against the grant before it
starts a process. This only gives the model a clear refusal; the sandbox
enforces the same limits again. Tool output is cut at 20,000 characters.
A call refused because the grant does not give what it asks is a
violation, recorded once for its step, and a run stops at its violation
limit; one refused for its input is not
([`boundary.md`](boundary.md#violations)).

**Journal.** Every step is a command below the delegation's own:

```text
<delegate>/step/<n>               a model turn
<delegate>/step/<n>/tool/<k>      a tool call of that turn
<delegate>/plan/<i>               a step of a checked plan
```

A lead's sub-program runs below its delegation too, under a command of
its own, `<plan>/program/<n>`, and its commands below that
([`envelope.md`](envelope.md#plan)). They are not the lead's steps and are
not charged to its budget.

The conversation is rebuilt from the journal, so recovery sends nothing
already recorded again, and replay calls neither the model nor the
sandbox.

**Budget.** The delegation reserves the agent's budget, less what its
finished steps already spent. A turn is charged to that reservation:

- It must fit in what is left (else `SkillFailed(StepLimit)`).
- Its cost is settled at once.
- The reservation shrinks by the same amount.

A dimension the agent's budget leaves out is reserved from the run as
usual. A turn reserves its counted input plus the output limit (see
[Models](#models-52-86)) and one step. A call whose input is over the
locked limit is not sent (`ContextExhausted`).

**Ending.** The model calls `finish` with a value. The value is checked
against the skill's result type (`runtime/src/schema.ts`):

- A result that does not fit goes back to the model to repair.
- So do a tool the agent does not have, and arguments outside the schema
  or the grant.
- The model may repair a limited number of times; see **Repairs**.

**Repairs.** In a run whose main program is of 0.8 or later:

- *By kind.* `SchemaMismatch`, `InvalidTool` and `InvalidArguments` are
  counted apart. The model may repair each at most twice (`MAX_REPAIRS`); a
  third of one kind ends the loop with that kind. Every refused call counts,
  also when one turn holds several.
- *A reply cut off at the output limit* has a counter of its own, also of
  two, and its third ends the loop as `SchemaMismatch`. It is judged before
  anything in the reply: none of its calls runs, `finish` and a submitted
  plan included, and no violation is recorded for them. A cut-off reply that
  holds no call, or nothing, is one too, and not a turn that ended without
  `finish`. An empty one is not kept in the conversation. The model is told
  to make smaller steps.
- *Progress gives the chances back.* After a turn that observed something
  new, in the sense `Stuck` uses (below), all four counters are zero. The
  turn is judged whole first: a refusal in it is counted when it is met and,
  if it is the third, ends the loop there, whatever else the turn holds;
  else the turn's own refusals are forgotten with the earlier ones. A turn
  that observed nothing new gives nothing back, so a loop without progress
  is never repaired more than twice for one kind. A loop that progresses is
  ended by its steps and its budget.
- *A command and its arguments in one string* (`command: "node --test"`) is
  a malformed call, `InvalidArguments`, and not a violation. Its answer shows
  the call in its right form, the command and the list of arguments apart.
  The runtime does not run that form itself. This holds only when the grant
  does not list the whole string as a command (`commands: ["npm", "npm test"]`
  lists `npm test`, which is then that command's name), `args` is
  absent or empty, the string is words of ASCII letters, digits and
  `_@%+=:,./-` with spaces between them, and the call in its right form
  would run: it fits the tool's schema, and the commands, the argument
  prefixes and the working directory of the grant allow it. Any other string
  is judged as a command's name, as before, once `args` is given; without
  it the call does not fit the tool's schema.

The same counters and rules hold in both phases of `plan_execute`. A run
that was in flight under a build before these rules may not resume
(`nondeterministic_replay`); a finished one replays from its record.

In a run whose main program is of 0.1 to 0.7 one counter of two repairs
serves the whole loop and is never given back, a reply is looked at for a
cut-off only when it holds a call, and never under `plan_execute`, and a
command in one string is judged as a command's name once `args` is given.

The main program's language decides for every loop of the run: for an agent
of a module of another language, and for the agents of a lead's
sub-program, whose language is its parent's.

The loop stops with `SkillFailed(kind, detail, partial)` (§8.7):

| `kind` | When |
|---|---|
| `Stuck` | The same tool and arguments `repeats` times in the last `window` calls; the call is not run (V11). Or `stall` turns in a row that observed nothing new |
| `StepLimit` | The agent's steps, tokens or spend cannot cover another turn |
| `SchemaMismatch`, `InvalidTool`, `InvalidArguments` | Still wrong after the repairs; a reply cut off too often is a `SchemaMismatch` |
| `ContextExhausted` | The conversation is over the locked input limit |
| `Refused` | The model declined |

When a parallel branch fails (fail_fast), a loop stops before its next
step, and leaves its delegation in flight, as after a crash. If the run goes
on, for example after a person raised its budget, the loop resumes from
the journal. In a run of a package of 0.7 or later, when several branches
fail in one round, the block fails with the fault of the first of them in
the order of the branches' names; in a run of an older package, it fails
with the fault that stopped the others. A replay takes the rule from the
package, not from the journal, so the journal of a package of 0.7 written
by a build before this rule may replay with the other fault.

`partial` lists the files the loop wrote. A turn observed something new
when one of its tool calls returned something the loop had not seen from
that tool with those arguments. The thresholds come from the agent's
`progress`, defaulting to 8, 3 and 5 ([`ir.md`](ir.md#what-02-adds)).
`stall` looks only at turns whose calls were judged: a turn that made no
call, or whose reply was cut off at the output limit, neither counts towards
it nor starts the count again. Repairs bound those turns. `plan_execute` does
not use `stall`.

**plan_execute.** The model is first offered only `submit_plan`, the list
of tool calls it needs. The runtime checks the whole plan before running
any of it:

- every tool is one the agent has;
- every argument fits the tool's schema and the grant;
- the plan is no longer than the agent's `steps` limit.

A rejected plan never runs (V16). The model may repair it, as **Repairs**
says; a rejected plan counts once, as the kind of its first problem. A checked plan then runs step by step. The model sees
the results, and is offered only `finish`.

**On an executor.** An agent the lock binds to Claude Managed Agents runs
the same loop, but with the executor's chat (`Adapters.loop.executor`). Its
turns run in a session of the service, opened as `<delegate>/session` and
closed as `<delegate>/session/close`. Its tools still run here, in its
sandbox. Nothing above changes, with one exception: the rule for a reply cut
off at the output limit never applies, because the executor's chat does not
report a cut-off. A turn ends there with tool calls, as an ended turn, as a
refusal or with a fault. See [`executors.md`](executors.md).

## Supervision and `par` (§7.4, §8.7)

- **Restart.** `supervise restart(max, backoff)` restarts a delegate on
  `Timeout` or `SkillFailed`, and never on other faults. Backoff is
  exponential with jitter. The jitter is a journaled command, so replay
  neither draws it again nor waits.
- **Timers.** Who waits out a backoff depends on the runtime. Inline, the
  worker sleeps. With durable timers (`{ durableTimers: true }`, which a
  Temporal worker's runtime must use):
  - the start of the wait is a journaled `time` command, so its end is
    fixed;
  - until the end, the run is `waiting` with
    `{ kind: "timer", request: { reason, until, deadline } }`, and no
    worker holds its lease;
  - `tick` resumes the run once the end has come. A worker that resumes it
    earlier waits again, for the same end.
- **Escalate.** `supervise escalate(human)` (optionally `role: "…"`) asks a
  person when the delegate fails with `Timeout`, `SkillFailed`,
  `PolicyDenied` or `Rejected`. The run waits for input
  (`<delegate>/escalate`) with the fault, the attempt and the options
  `retry` and `fail`. The answer `retry` runs a new attempt; any other
  answer lets the fault stand. A person may be asked at most 5 times.
- **Degrade.** `supervise degrade(to: F)` hands the job once to the
  fallback agent `F` on `Timeout` or `SkillFailed`: the same skill with the
  same arguments, as the command `<delegate>~F`, under `F`'s own grant. `F`
  does the same job with no more authority (E0715). Its fault, if any, is
  the delegation's.
- **Not handled by supervision.** `BudgetExceeded` goes to the run's
  budget handler, `Throttled` to the rate limiter, and `UnknownOutcome` to
  reconciliation.
- **Branch results.** `par` branches start together, and their results are
  bound by branch name, never by completion order.
- **`fail_fast`.** Under `fail_fast` (the default), the first fault stops
  the other branches before their next dispatch. The block still ends only
  when every branch has settled, so an external action already in flight is
  followed to its result (R10).

## Remote agents and delivery (§9.6, G12)

A2A does not require a server to deduplicate messages by id, so a task sent
twice may run twice. A delegation to a remote agent is sent at most once
unless its adapter says the partner's server deduplicates messages
(`AgentAdapter.remoteProfile`):

- **Required.** A remote binding with `require idempotent_messages` does
  not start against an adapter without that guarantee
  (`unsupported_binding`).
- **Lowered.** Otherwise the run records `guarantee_lowered` when it
  starts. A task found in flight after a crash is not sent again: the run
  needs attention (`delivery_unknown`), and a person decides.
- **Deduplicated.** For a server that deduplicates, a task in flight after
  a crash is sent again under the same command, as for any other command.

## Timeouts and postconditions (§4.6, §8.7, §9.1)

- **`delegate … timeout d`.** Each attempt must finish within `d` of its
  start. The start is a journaled `time` command (`<delegate>/started`), so a
  resumed worker keeps the same deadline, and a restart gets a deadline of
  its own.
  - An agent loop is stopped before its next step once the deadline has
    passed. A step not sent by then is never sent.
  - An adapter that answers in one call gets the deadline in its request. A
    result that arrives after it is discarded; what the call spent is
    settled.
  - Either way the attempt fails with `Timeout({ delegate, after_ms })`. A
    loop's fault keeps the files it wrote (`partial`). `Timeout` can be
    restarted.
- **`ensures e`.** After the body returns, `e` is evaluated with `result`
  bound to the result. A run whose result breaks it fails with
  `Rejected({ reason: "ensures" })`, or needs attention if one of its
  actions is still unresolved.

## Tests (§6.4)

A program's `test` blocks run with `mandate test <program>`
(`runtime/src/testing.ts`). Each runs workflows against deterministic
handlers, on an in-process database of its own:

| Handler | Stands for |
|---|---|
| `Time = fixed_clock("<ISO time>")` | The clock; it starts there and moves only when the run waits |
| `Model = replay("<file.jsonl>")` | Recorded answers, one JSON object per line: `{ "for": "Agent.skill" \| "infer", "ok": … }` or `"error"`, with an optional `"cost"`; each key's answers are used in order |
| `Fs = memfs("<dir>")` | The working copy: `fs.read_text` and `fs.list` read it, and checks and git effects see its files |
| `Verify = pass_all()`, `results(criterion: Bool, …)` | Contract checks |
| `git = fake_git()` | Every `git.*` effect, applied in memory |
| `Human = auto_approve(role: r)`, `auto_decline(role: r)`, `answer("<text>")` | A person who decides every wait for role `r` (any role without it), or answers every question |

A 0.4 program takes signed decisions only
([`envelope.md`](envelope.md#signed-decisions)), so for one the runner
makes up the people as well: two members with keys of their own for every
role the program names and for `owner`, bound in the test's lock. The
first decides for the role; the second decides an approval that must be
`distinct_from` an earlier one. When the workflow has an envelope, the
first member of its owner role approves the test's package before the run
starts. An earlier program's test decides by name, as before.

- **Arguments.** `run W(args) expect e` runs `W`. `fixtures.<name>` is the
  JSON file `fixtures/<name>.json` next to the program.
- **Expectations.** `expect ok` means the run succeeded. `failed`,
  `waiting`, `attention_required` and `cancelled` name the state it must
  end in.
- **Files.** Handler files and fixtures must be inside the program's
  directory.
- **Unknown handlers.** A handler the runner does not know fails the test
  by name. An effect with no handler stops the run, as an unconfigured
  adapter does (`no_handler`).

Swapping handlers is possible only in tests. In a real run, the runtime
picks every handler (INV-03).

## Rate limits and `Throttled` (§8.6, V14)

A budget says how much in total; a rate limit says how much per unit of
time, and they are kept apart (`runtime/src/ratelimit.ts`).

- **Shared buckets.** Token buckets live in PostgreSQL (`rate_buckets`), so
  every run and every worker draws from the same ones:
  - `model`: every model call, meaning `infer`, an agent loop's turns and a
    review;
  - `model:<tier>`: model calls of one tier;
  - `tool`: an agent loop's tool calls.

  A bucket holds up to `capacity` tokens and refills at `perSecond`. A call
  takes one token from each bucket that applies, or from none.
- **Throttled.** A call is `Throttled({ retry_after_ms })` when a bucket is
  empty, or when the provider says so (the Anthropic adapter maps 429 and
  529, with `retry-after`). Then:
  - it is not a `BudgetExceeded`;
  - it is not an attempt a supervisor counts;
  - its reservation is released (`command_throttled`), so nothing is held
    while it waits;
  - it waits `retry_after_ms`, on a durable timer when the runtime has
    them, and is sent again under the same command id.

  After 20 throttles the `Throttled` fault reaches the program.
- **Back pressure.** At most `queue` calls (default 100) may wait on a
  bucket. Past that, a call fails at once with
  `Throttled({ …, queue_full: true })`. It is never queued silently.
- **Configuration.** `rateLimits` in `mandate.runtime.json`, or
  `RuntimeOptions.rateLimits`.

- **Priority classes.** A run is `high` (work a person waits for) or
  `normal` (batch; the default), set at `StartRun` or with
  `mandate run --priority high`. A bucket may keep `reserve` tokens that
  only `high` calls may take, so batch runs cannot drain it while a person
  waits.

## Run states

| State | Meaning |
|---|---|
| `accepted`, `running` | Created; a worker holds the lease |
| `waiting` | For input, a decision, or a person after `budget_exceeded` |
| `attention_required` | An action has an unknown outcome, or an invariant was violated |
| `succeeded`, `failed`, `cancelled` | Terminal |

No run reaches a clean terminal state while one of its actions is
`dispatched` or `unknown_outcome` (INV-12). Cancelling a run records the
request; it does not erase anything. A dispatch after the cancel request is
refused. An action already in flight is followed to its real result and
listed in the run's summary (R09).

A run that no worker is driving (`accepted`, `waiting`,
`attention_required`) is ended by the cancel itself, which takes its lease
as a halt does: the fence goes up when the cancel is recorded and again
when the run is ended, and the run's state and actions are read again under
its row lock before it is ended. A worker that took the lease before the
cancel was recorded writes nothing more. One that takes it while the cancel
asks an adapter to stop an action (for a person's answer, a decision, a
timer) dispatches nothing, since the cancel is recorded, and writes nothing
once the cancel has ended the run. A run that such a worker ended first is
left as it ended, whatever that end is. So a run ends once, and a cancelled
run does not leave `cancelled`. A `running` run keeps its worker, which
ends the run itself at its next dispatch.

A halt is the hard stop of a tenant, or of every tenant: it ends each of
their open runs at once, `cancelled` or, with an action open,
`attention_required`, drops their leases so no result in flight is
written, and refuses starts and leases in its scope until it is lifted
(`halted`; [`boundary.md`](boundary.md#halt)).

## Load-time verification (§3.5, S09)

`StartRun` does not trust whoever built the package. It:

- recomputes the program and package hashes;
- requires every imported non-std module to be pinned in the lock, and every
  module the package carries (a system model) to hash to its pin and pass
  the checks itself (`module_hash_mismatch`);
- when the lock pins models, requires it to be well formed
  (`malformed_lock`) and to pin every model tier the program names
  (`unlocked_model_tier`);
- when the lock binds agents to an executor, requires the binding to fit
  the program and the lock (`unfit_binding`, E0903–E0905), and then asks
  the executor's ValidateBinding before the run starts
  (`no_executor`, `unsupported_binding`;
  [`executors.md`](executors.md));
- runs the compiler's checks on the canonical IR again;
- refuses a language version it does not run, and of 0.4 `agents` in a
  budget that is not an envelope's, which it does not run yet
  (`unsupported_language`; [`envelope.md`](envelope.md));
- refuses a package whose lock sets a field it does not enforce yet, by
  its name (`unsupported_lock`; none today:
  [`boundary.md`](boundary.md#lock-05)), and one whose lock sets
  `isolation` or `egress` for a program of 0.1 to 0.4, which they would
  not apply to (`load_verification_failed`, E1803);
- when the lock sets `host`, reads the host's tools it names and refuses a
  host that falls short (`unfit_host`): a tool missing or unreadable,
  below its least version, or a setuid `bwrap`. Nothing of the run is
  written. Every resume checks the host the same way before it takes the
  lease, and an unfit host leaves the run as it was. With a scheduler,
  `StartRun` does not read its own host's tools: the host that is checked
  is the worker's, when it resumes the run
  ([`boundary.md`](boundary.md#host-fitness));
- when the lock binds a credential, or the control plane's gateways are on,
  or, with a sandbox configured, a sandbox of the package reaches a host,
  requires the egress proxy: a runtime that names none refuses the start
  (`no_egress_proxy`), and a proxy that does not answer or does not hold
  the credential does too (`egress_unavailable`;
  [`boundary.md`](boundary.md#the-egress-proxy));
- refuses a start in a halted scope (`halted`), a run id that is empty, and a
  run id or a tenant that is not well-formed Unicode or holds U+0000
  (`invalid_run_id`, `invalid_tenant`);
- when the lock lists members or roles, requires it to be well formed
  (`malformed_lock`), and for a 0.4 package requires every role it names
  to have a member (`unbound_role`, E1502);
- does not start a 0.4 package when it is in unsigned mode
  (`signed_decisions_required`);
- starts a workflow with an envelope only on a stored approval of the
  package by a member of the envelope's owner role, which it checks again
  (`unapproved_envelope`, H03;
  [`envelope.md`](envelope.md#approving-an-envelope));
- checks the input against the workflow's parameter types, with the same
  schemas a model's answer is checked against (`input_mismatch`). A `Path`
  in it keeps the Path rule (G14). A type the program imports but does not
  define accepts any value.

## Control API (§16.1)

| Operation | `Runtime` method |
|---|---|
| `StartRun` | `startRun` (and `resume` for a new worker) |
| `GetRun` | `getRun`, with `budgetReport` and `evidence` |
| `SubmitInput` | `submitInput` |
| `DecideAction` | `decideAction`: an action's approval, or a contract's `human.approve` |
| (governance) | `approveEnvelope`: an owner's approval of a package's envelope, before any run of it |
| `CancelRun` | `cancelRun` |
| `ReconcileAction` | `reconcileAction` |
| `ReplayRun` | `replayRun` (adapters that refuse every call) |
| (journal) | `exportJournal` and `verifyJournal`: the run's chained journal as an outsider checks it, and that check under the runtime's trusted keys ([`journal.md`](journal.md)) |
| (governance) | `raiseLimits`: a person raises the run's limits after `budget_exceeded` |
| (halt) | `halt`, `liftHalt` and `halts`: an operator's hard stop of a tenant or of every tenant, its lift, and the list of halts; not a message of a person, so it is not signed ([`boundary.md`](boundary.md#halt)) |

Every message by which a person changes a run is a decision record the
person signs ([`envelope.md`](envelope.md#signed-decisions)):
`submitInput`, `decideAction`, `raiseLimits`, `reconcileAction` and
`cancelRun` take one, and `approveEnvelope` one about a package. `shown`
returns what a record must name now, and
`verifyDecisions` checks again each record a run took. In unsigned mode
(`RuntimeOptions.decisions.mode`), a package of 0.1 to 0.3 takes the
caller's word for who decided, as before 0.4.

`SubmitInput` and `DecideAction` carry the run revision the person saw, as
`GetRun` returned it. Every state change and every cancel request raises
the revision. An answer given on an older revision is refused with
`stale_revision` and records nothing: the wait stays open and the person
has to look again. The check comes after deduplication, so a resent copy of
an accepted message is still a no-op.

### Repeating a start

`StartRun` writes the run, `accepted`, in one transaction and then hands it
to a worker: inline, or by starting its workflow on the scheduler. A start
that names its run id (`runId`; `mandate run --run-id`) is safe to repeat
under that id when its answer was lost after the run was written: the
hand-off failed, the scheduler failed, its answer did not arrive, or the
process stopped before the run was `running`. The run is written once, its
budget and its questions are reserved once, its working copies are prepared
by the start that writes it and by no repeat (unless that preparation takes
longer than ten minutes, after which its claim can be taken over, as said
below, and the start that takes it prepares them again), it gets one driver,
and each
external action is applied once. A start that names no run id gets a new
one each time, so a repeat of it is another run.

The guarantee holds when the start is repeated through a runtime of the same
kind as the first one: with the scheduler if the run was started with one,
inline if it was started inline. The caller sees to this. A repeat through
the other kind can give the run two drivers: an inline repeat claims a run
that is still `accepted` while the scheduler's worker drives it too.

A repeat is checked as a first start is before the run is looked up. Among
these checks are the package's verification, the host's fitness (inline),
the workflow and its
input, the attention facts and the `asks` limit, the egress proxy's
readiness, the connectors' and the agents' bindings, the executor, the
envelope approval and the promotion. So are the halt of the run's scope and
the connectors' tool schemas, held to the digests the lock pins. A repeat can therefore be refused by
one of them although the run exists (for example once the approval it
started under was revoked); it then changes nothing of the run.

A start under the id of a run that exists is the same request when it asks
for the same package, workflow, tenant, input, mode, envelope approval,
promotion, running program and attention facts as the run's manifest (made
again with the run's own components, which come from its working copies and
not from the request), the same policy (`authorize`,
`authorizationTtlMs`, `priority`) as the run's, and the same limits as the
run was accepted with (its `run_accepted`; a raise or an amendment since
does not count). Defaults are applied before the comparison.

- The same request writes nothing. A run past `accepted` is returned as it
  is. An `accepted` run is handed over again as a first start hands it
  over: with a scheduler, its workflow is started, which is a no-op when the
  scheduler already has it running (one that completed because the run
  ended after the repeat read it is started again: its worker takes a lease
  on the ended run, recording `lease_acquired` each time it takes one, and
  does nothing more);
  inline, the start claims the run's first drive
  (a lease), which a run gives while it is still `accepted`, whether or not
  an earlier start claimed it and stopped. Before the claimant writes the
  run `running` under its lease, no tool is called, no model or agent is
  asked, no working copy is changed and no change is committed to a
  repository. Before then each start makes the requests of a first start's
  checks, among them asking the egress proxy whether it is ready, each tool
  adapter and the executor to validate their bindings, and the connectors'
  servers for their tool lists (`tools/list`), and the claimant reads its
  host's tools for its fitness. What is written before then is the
  claimant's lease (`lease_acquired`) and, when a check of its resume stops
  the run, that stop, with a violation for a connector request the proxy
  denied. So of the starts
  that claim it only the one whose lease is still the run's gets past that
  write and acts. The others write nothing more and return the run as it is.
- Another request is refused with `run_id_taken`, which names what differs,
  and nothing of the run changes.

For a program that works on components, each working copy is claimed by its
root before anything is prepared, and admits one start at a time. A start
takes a root's claim only where the root is free: no claim, a claim whose
run has ended, or a claim whose run was never written and that is ten
minutes old. The claim is taken in one statement, so of two starts that
claim a free root at once only one gets it. A start of the same run id that
needs a root another start of it is preparing is refused with
`workspace_busy` and prepares nothing; repeated once the run is written, it
gets the run. Two starts of one run id whose requests name no root in
common both prepare at once; the first to write is the run, and the other
is a repeat of it (it gets the run, or is refused with `run_id_taken`). A
start of another run id is refused with `workspace_busy`, naming the run
that holds the root. The transaction that writes the run checks that each
root's claim is still the start's run id's, and holds it to the end of that
transaction.

A claim older than ten minutes is taken over while its start may still be
preparing, so both preparations run, and neither is undone. Between two
starts of the same run id the first to write is the run. A start whose
claim a start of another run id took over writes no run. Either way, the
preparation of the start that does not write the run can still change the
working copies after the other start prepared them, and after it wrote its
run, so they may not be at the bases the run's manifest names. A start
whose claim is no longer its run id's when it would write its run (taken
over, or gone) looks the run id up: when a run of its id exists (one that
may already have ended and given its claims back), it is a repeat of that
run; otherwise it is refused with `workspace_busy` and gives back nothing
of the other start's.

A start that ends without writing its run (refused, failed, or met a run of
its id that another start wrote first) gives back the claims it took, and
only those. A root that the manifest of a run of its id names stays claimed
for that run, whatever the time of its claim, until the run ends. A start
that stops between its claim and writing its run cannot give its claims
back: until they are ten minutes old, a repeat of the
run id, and any other start that needs those working copies, is refused with
`workspace_busy`; after that, the next start takes them over.

A run is handed over again only by a repeated start. `tick` takes over no
run that is still `accepted`: such a run may belong to a scheduler whose
first activity is only late.

`tick` expires decision waits whose deadline passed. `settleCharge` records
a late charge, and `purgePayloads` applies retention, after which a replay
reports `incomplete_replay` (R14). Inbound messages are deduplicated by
`(tenant, sender, message_id)`. The same key with a different payload is
refused, never silently chosen (R03).

Simulated adapters (`runtime/src/sim.ts`) can confirm, reject, lose a
response, time out, or hold a call until the test releases it. Fault
injection (`runtime/src/faults.ts`) can stop a worker at any of these
points:

- after dispatch;
- before the result is recorded;
- after it is recorded;
- after commit;
- after the adapter returned.

## Control CLI

A person runs a program, and answers it, from a terminal. The
commands are in the runtime (`@mandate/runtime/cli`) and are reached
through the `mandate` command that Node runs (`bridge/src/cli.ts`), which
hands each of them to the runtime and runs every other command, `check`
and `mcp` among them, as the Rust command line inside the compiler's
WebAssembly module. The native `mandate` (`crates/mandate-cli`) has none of
these commands:

```sh
mandate run <program> --workflow W --input <json|file> [--run-id ID] [--limit spend=20USD] [--module FILE]… [--libraries DIR]
mandate status <run> [--json]
mandate key new [--out FILE]
mandate approve-envelope <program> --key FILE [--member NAME] [--workflow W] [--lock FILE] [--module FILE]… [--json]
mandate approve <run> --revision N --key FILE [--member NAME]
mandate decline <run> --revision N --key FILE [--member NAME]
mandate answer <run> --revision N --key FILE [--member NAME] <text>
mandate review <run> --revision N --key FILE [--member NAME] [--waive I,J] [--decline K]
mandate cancel <run> [--key FILE]
mandate reconcile <run> <operation> [--key FILE] [--member NAME]
mandate raise-limits <run> --revision N --key FILE [--member NAME] --limit spend=30USD
mandate amend <run> --revision N --key FILE [--member NAME] (approve | decline)
mandate decision <run> <digest>
mandate verify-decision <record.json> --key <public key.pem> [--lock FILE] [--waive I,J --decline K]
mandate journal export <run> [--out FILE]
mandate journal key [--out FILE]
mandate journal verify <export.json> --key <public key.pem> [--key FILE]… [--json]
mandate halt (--tenant T | --all) [--reason TEXT] [--by WHO] [--json]
mandate halt --lift (--tenant T | --all) --by WHO
mandate halt --list [--json]
mandate replay <run>
mandate artifact <run> <blob:sha256:…>
mandate show <run> [--format md|html|json] [--role R | --audit]
mandate otel export --endpoint URL [--run R | --tenant T] [--follow] [--json]
mandate egress serve [--config FILE]
mandate onboard --component NAME=DIR… [--host HOST=NAME]… [--repo NAME=OWNER/REPO]… [--name MODULE]
mandate drift --module MODEL --component NAME=DIR… [--json]
mandate deploy <program> --target managed-agents [--lock FILE] [--agents A,B] [--name PREFIX] [--harness-tokens N]
mandate connector pin <program> [--lock FILE] [--config FILE] [--module FILE]… [--libraries DIR]
mandate promote <run> --to read_only|live --key FILE [--member NAME] [--yes]
mandate waits (--role R | --member M) [--tenant T] [--json]
mandate watch --member M --out DIR [--follow] [--interval 10s] [--refresh SECONDS]
mandate watch <run> --role R --jsonl
mandate decide --key FILE [--member NAME]
```

`review` decides a 0.6 review wait and `connector pin` writes the schema
digests of a 0.6 package's connectors into its lock
([`library.md`](library.md#the-lock-binding-and-schema-digests)); `--libraries`
names the directory the libraries a lock pins are read from.

`waits`, `watch` and `decide` (0.7) read only the projections of a run for a role
and submit decisions through the paths above; they are described in
[`attention.md`](attention.md#the-command-line).

`reconcile` is signed when `--key` is given. A run of a signed package (a
0.4 program, or a runtime configured for signed decisions) requires the key;
for any other run it may be left out.

`deploy` writes an executor binding into the lock; it needs
`CLAUDE_API_KEY` and no configuration ([`executors.md`](executors.md)).

`journal export` writes a run's chained journal with its manifest and
package, as one snapshot, and `journal key` the public keys its anchors are
verified against: every key the runtime trusts, read and never made.
`journal verify` checks an export with those keys alone and, like
`verify-decision`, reads no configuration and no database. It exits 0 when
the journal is verified, 1 when it is broken or unchained, and 2 when nothing
could be checked ([`journal.md`](journal.md#the-report)). A run id or a tenant
that is not well-formed Unicode, or holds U+0000, is refused at the start
(`invalid_run_id`, `invalid_tenant`).

`halt` is an operator's hard stop of a tenant or of every tenant; it reads
no package and no secret, prints each run it ended, and exits 1 when the
halt is in force but revoking what the runtime holds open failed. Its scope
is exactly one of `--tenant T` and `--all`; `--reason` and `--by` are
recorded with the halt. `--lift` lifts the halts of exactly the scope it
names, recorded with `--by` (needed), takes no `--reason` and brings no run
back; `--list` takes no scope and lists every halt, in force or lifted.
`--json` prints the halt's report, the lifted halts or the list
([`boundary.md`](boundary.md#halt)). With `egress.admin` in the
configuration, `halt` also revokes the egress proxy's sessions of its scope.

`otel export` posts the journal of one run (`--run`), of a tenant's runs
(`--tenant`) or of every run, as OpenTelemetry spans without content, to the
collector at `--endpoint`, from the cursor each run has for that endpoint.
It takes no lease and writes no event; its one write is `otel_cursors`.
`--run` and `--tenant` together, and an endpoint the command cannot use, are
usage errors (exit 2); a failed post exits 1. `--follow` goes on exporting
until SIGINT or SIGTERM, and `--json` prints the report
([`boundary.md`](boundary.md#the-opentelemetry-projection)).

`egress serve` runs the reference egress proxy, from `--config` (the proxy's
own file, `./mandate.egress.json` by default; it is not the runtime's
configuration) and the secrets in its own environment. It opens no database,
and serves until SIGINT or SIGTERM ([`egress.md`](egress.md#running-the-proxy)).

`--limit` takes `spend`, `tokens`, `steps` and, for a workflow with an
envelope, `agents`, separated by commas, and for a package of 0.7 `asks`,
a whole number of questions ([`attention.md`](attention.md#asks-at-run-time);
for an earlier package it is refused, `unsupported_limit`). `approve-envelope` signs a
package's envelope so that its runs may start
([`envelope.md`](envelope.md#approving-an-envelope)); for a package of 0.7
also one whose workflow has an `owner`. `promote` is that owner's promotion
of a 0.7 workflow up the ladder `design`, `read_only`, `live`
([`attention.md`](attention.md#promotion)). `amend` is the
owner's decision on an amendment a lead asked for: `status` shows who
asks, both package hashes, each line of the envelope that changes and the
lead's reason ([`envelope.md`](envelope.md#amendments-n04)).

**Configuration.** Each call reads `mandate.runtime.json`, or the file
`--config` names. It holds the database and the adapters:

```json
{
  "database": "pglite:.mandate/db",
  "artifacts": ".mandate/artifacts",
  "evidence": { "key": ".mandate/evidence.key" },
  "decisions": { "keys": ".mandate/decision-keys" },
  "plan": { "checkMs": 2000 },
  "violations": { "limit": 3 },
  "rateLimits": { "model": { "capacity": 50, "perSecond": 1 } },
  "model": { "provider": "anthropic" },
  "executor": { "managed-agents": { "pollMs": 1000, "maxTurnMs": 3600000 } },
  "sandbox": { "host": "mxc", "baseline": ["/usr/local"] },
  "github": { "repo": "owner/name", "base": "main", "workdir": "/work/repo" },
  "verifier": { "workdir": "/work/repo", "base": "seed", "suites": { "unit": "test/**/*.test.ts" }, "command": ["node", "--test"], "process": { "key": ".mandate/verifier.key" } },
  "egress": { "admin": "/run/mandate/egress.sock", "gateways": { "model": "anthropic", "github": "github" } },
  "libraries": { "dir": "libraries", "wait_days": 7, "revoked": ["sha256:…"] }
}
```

- **Database.** `pglite:<dir>` keeps the database in a directory, so a run
  outlives each call; `postgresql://…` uses a server.
- **Artifacts.** The artifact store's directory, `.mandate/artifacts` next
  to the configuration by default.
- **Evidence key.** The control plane's ed25519 key, `.mandate/evidence.key`
  by default, created on first use and readable by its owner only.
  `"trusted": ["old.pem"]` names other public keys whose evidence counts.
  `mandate rotate-key` replaces the key: the new one signs from then on,
  and the old one's public half is kept in `trusted-keys/<key id>.pem`
  next to the key, where every later call loads it, so evidence it signed
  still verifies. Its private half is gone. To stop trusting an old key,
  remove its file: what it signed then shows `SIGNATURE INVALID`.
- **Decisions.** `decisions.keys` is the directory of the members' public
  keys, `<key id>.pem` each, `.mandate/decision-keys` by default. The lock
  says whose each key is. `"mode": "unsigned"` lets a package of 0.1 to 0.3
  take `--by NAME` in place of `--key FILE`, as before 0.4; without it
  every decision is signed. See
  [`envelope.md`](envelope.md#signed-decisions).
- **Plan.** `plan.checkMs` is the longest the check of a lead's
  sub-program may take, in milliseconds, 2000 by default. See
  [`envelope.md`](envelope.md#limits).
- **Libraries.** `libraries` (0.6) names the directory of libraries, the
  waiting period and the revoked digests ([`library.md`](library.md#the-local-directory));
  a package that carries a revoked digest is not loaded. `--libraries DIR`
  takes the directory's place for one command.
- **Violations.** `violations.limit` is how many violations stop a run, a
  whole number, at least 1. Without it a 0.5 package's run stops at 3 and
  an earlier package's run never; every run records its violations
  ([`boundary.md`](boundary.md#violations)).
- **Executor.** `executor.managed-agents` runs the agents the lock binds
  to Claude Managed Agents there, each delegation in a session of its own.
  Their tools still run in `sandbox`. See [`executors.md`](executors.md).
- **Verifier process.** `verifier.process` runs the checks in a process of
  their own with their own key (`key`, default `.mandate/verifier.key`;
  `trusted`, default the key's `.pub` file). See "A verifier of its own".
- **Secrets.** They come only from the environment: `CLAUDE_API_KEY` or
  `ANTHROPIC_API_KEY` (and `CLAUDE_WORKSPACE_ID` for a key that is not scoped
  to a workspace), and `MANDATE_GITHUB_TOKEN`. With a gateway on, that
  gateway's secrets belong to the egress proxy, and a command that can run
  an adapter refuses while it finds one in the environment
  (`credential_in_environment`): `run`, `approve-envelope`, `approve`,
  `decline`, `answer`, `cancel`, `reconcile`, `raise-limits` and `amend`.
  `status`, `show`, `denials`, `artifact`, `decision` and `shadow-diff` are
  built without adapters, and `replay` with every adapter refused, so they
  run with the secret in the environment, as `halt` does; the message for
  `cancel` points to `mandate halt`. The verifier process and `docker` get only the
  variables they need (see "A verifier of its own" and "Boundary
  verifier").
- **Egress.** `egress { admin, gateways: { model, github } }` names the
  egress proxy and turns the control plane's gateways on: the model and
  GitHub adapters then hold placeholders, the proxy holds the secrets, and
  the gateway's secret may not be in the runtime's environment. See
  [`boundary.md`](boundary.md#the-control-planes-gateways). With `admin`,
  a sandbox on Linux reaches its agent's hosts through the proxy, in a
  forward session of its own ([`boundary.md`](boundary.md#sandbox-egress)).
- **Missing adapters.** An adapter the configuration leaves out is refused
  when a run reaches it, and never simulated.
- **Strict reading.** Unknown fields in the file are an error.

**`status`.** It shows what the run waits for:

- for an approval: the contract, criterion, role, subject and digest;
- for an answer: the question;
- in both cases, the command to answer it at the current revision.

It also shows the budget table, the evidence with whether its signature
holds, and the actions. `mandate show` prints the run's views
([`views.md`](views.md)), as Markdown, a self-contained HTML page, or JSON;
with `--role R`, what a role of the program may see of the run, and with
`--audit`, everything, with its events and its chain's status
([`boundary.md`](boundary.md#views-by-role-and-the-audit-view)).

**Decisions and revisions.** A decision names the revision the person saw.
If the run has moved since, the decision is refused (`stale_revision`) and
nothing is recorded but, for a signed one, that it was refused. What a
person approves is bound to the digest that `status` showed. The person
signs the decision with their own key (`--key`): the record names the
package, the run, the revision, the wait and that digest, and the lock of
the run's package says which member the key belongs to.

`fixtures/fixbug-target/` holds FixBug bound to a seeded test project,
with its lock and input. `runtime/test/gate3.test.ts`
rehearses the acceptance run with a scripted model, on Linux with
Bubblewrap:

- every agent and every test runs in a real sandbox;
- red-then-green fails at the base commit and passes after the fix;
- the code owner approves;
- one pull request is opened.

## Temporal scheduling (§16.1)

Temporal's history holds only scheduling. There is no distributed
transaction between it and PostgreSQL. Each run has one workflow, with the
id `mandate-run/<run id>`, and the workflow loops:

1. It calls the `drive` activity, which runs `Runtime.resume`.
2. If the run is terminal, the workflow ends with the run's state.
3. If the run is waiting or needs attention, the workflow sleeps until a
   `wake` signal arrives, or until the deadline of the wait the run is in.
4. On a signal it drives the run again. When the deadline passes, the
   `expire` activity runs `Runtime.tick`. That expires a decision's wait
   (R15), or resumes a run whose timer is due (a restart's backoff); either
   way the run goes on. A backoff is a Temporal timer, never a sleep inside
   an activity.
5. **Continue-as-new.** After 200 waits, or sooner when Temporal suggests
   it, the workflow continues as a new execution with an empty history
   (`TemporalDriver(client, queue, { waitsPerHistory })`). Nothing is lost:
   the run's state is in PostgreSQL, and the new execution drives the run
   first. A wake sent meanwhile reaches the new execution.

Activities heartbeat. When a worker dies, Temporal retries the activity on
another worker, which takes a new lease and resumes from the journal. The
lease fence stops the old attempt from writing. An activity retry is never
the business idempotency: commands and actions are deduplicated in
PostgreSQL.

The host that is checked against the lock's `host` is the worker's
([`boundary.md`](boundary.md#host-fitness)). A worker whose host is unfit
takes nothing and writes nothing (`unfit_host`). Its activity, `drive` or
`expire`, is tried 3 times in all (`UNFIT_ATTEMPTS`), 1 s and then 2 s
apart, so that a fit worker on the same task queue can take it. The
attempts are counted as Temporal counts them, so one that a dead worker
spent counts too. Then the activity fails without a retry and the workflow
fails with it: its failure has the type `unfit_host` and the refusal as its
message, with the activity's failure as its cause. The run stays as it
was, and `mandate status` shows it so. A control call made meanwhile
records its decision, and its wake finds no workflow, so nothing drives the
run. Once a fit worker serves the queue, `TemporalDriver.start(runId)`
starts the run's workflow again under the same id, which Temporal allows
for a closed workflow, and the new execution resumes the run from its
journal. A run whose workflow is still running is left as it is.

With a `TemporalDriver`, the control API only records decisions:
- `StartRun` starts the run's workflow. It does not read this host's
  tools.
- `SubmitInput`, `DecideAction`, `CancelRun`, `ReconcileAction` and `tick`
  record their decision in PostgreSQL and signal the workflow.

The worker's own `Runtime` has no driver, because it is the one that
drives runs.

The same mechanisms are tested under Temporal against a local dev server:
- a crash after a recorded result (R01) and after commit (R02);
- input and approval;
- a deadline timer (R15);
- a restart's backoff on a durable timer;
- continue-as-new after several waits;
- cancel;
- reconciliation (R04);
- a caller whose host is unfit, and a worker whose host is unfit, for
  `drive` and for `expire`, with the run brought back by a fit worker.

## Release 0.6 (implemented)

*The rules are in [`library.md`](library.md); this is what they change
here. A package of 0.1 to 0.5 runs as above.*

- **The compiler** is called through the bridge, as an in-process
  WebAssembly module, for every language version
  ([`library.md`](library.md#the-bridge)); there is no other compiler
  behind the bridge (the modes of 0.6, which could name the TypeScript
  compiler or compare the two, are gone). A failure
  of the module while a run is driven stops the run for a person
  (`compiler_failed`); at load it refuses the package
  (`load_verification_failed`).
- **Load.** A 0.6 package carries the manifest and modules of every
  library its lock pins. `StartRun` refuses one whose library does not
  hash to its pin, or that the lock does not pin
  (`library_digest_mismatch`), or that is revoked (`library_revoked`,
  read from `libraries.revoked` in `mandate.runtime.json`, whatever else
  is wrong with it), and runs the compiler's checks again, closed imports
  and library pins among them (`load_verification_failed`). A contract
  whose criterion names the method `verify` or `waiver` is refused
  (`reserved_method`). The runtime runs every construct of 0.6: nothing is
  refused for not being run yet.
- **The stored running program.** A run of a program that applies a
  pattern, or whose lock pins a library, stores the running program (the
  expansion, with every definition it sees linked in) when it starts and
  names it in its manifest, `expanded`. A resume and a replay run the
  stored program, never a new one; one that is missing or does not hash to
  the manifest is `expansion_mismatch`. A sub-program that applies a
  pattern stores its own at its admission (`program_admitted.running`).
- **Connectors.** Every declared tool is bound at a start, in every mode
  (`bad_connector`). A `read_only` or `live` start asks each connector's
  server for its tools and refuses a schema that differs from the lock's
  digest (`tool_schema_mismatch`); a resume asks again and stops the run as
  `attention_required` on a difference. A connector's calls go only
  through the egress proxy (`no_egress_for_connector`), from the control
  plane: an agent's read tools run in the runtime, not in its sandbox, and
  a request takes at most 120 seconds. A design run answers read tools
  from samples (`PolicyDenied(no_samples)`). `mandate connector pin
  <program>` writes the schema digests into the lock.
- **The review wait.** `human.review` opens one wait of kind `review` for a
  list; it is decided by a signed decision of kind `review` (`mandate
  review <run> --revision N --key FILE [--member NAME] [--waive I,J]
  [--decline K]`), refused as `incomplete_review` when it does not decide
  every open item once, and as `past_deadline` after the deadline. Past
  its deadline the wait goes once to `escalate_to`, with a deadline of its
  own counted from the escalation; past that, every open item is
  declined. A waiver is an evidence record of method `waiver` beside the
  failed one, accepted for a `Verified` value only with a valid decision
  of a role the criterion names, and a `Verified` value rests on exactly
  one whole-verify record (method `verify`, criterion `*`). A person's
  answer, and the input of a run, may not hold a member of the runtime's
  own values (`$…`; `reserved_value`, `unkeepable_value`).
- **The batch commit step.** An item's critical effect in a map is
  authorized by policy alone, under an operation key named by the map
  and the item's key; one that would need a person fails with
  `PolicyDenied(person_in_map)`, and `StartRun` refuses a run whose policy
  would ask one.
- **Shapes.** Under an envelope with `shapes` a sub-program is admitted
  only when its check named a listed shape. An amendment of a package that
  applies a pattern or pins a library is refused by name.
- **A resume** of a run whose package carries a revoked library stops the
  run as `attention_required` (`library_revoked`).
- **The command line.** `mandate review` and `mandate connector pin` are
  the Node command's; `--libraries DIR` (and `--config`) tell a command
  where the libraries a lock pins are. The native `mandate` of
  `crates/mandate-cli` has the compiler's commands and the library
  commands, and none that controls a run.
- **Views.** `mandate status` and `mandate show` write the untrusted text
  of a 0.6 run in quotes, with every code point a terminal does not print
  as itself escaped, and `show` has a `reviews` section
  ([`views.md`](views.md)).

## Release 0.7

*Implemented. The rules are in [`attention.md`](attention.md#run-time); this
is what they change here. A package of 0.1 to 0.6 runs as above.*

- **New commands.** `mandate tick [--follow] [--interval 10s] [--no-notify]`,
  `mandate promote <run> --to read_only|live --key FILE [--yes]`, `mandate
  watch --member M --out DIR [--follow] [--refresh SECONDS]` and `mandate
  watch <run> --role R --jsonl`, `mandate waits (--role R | --member M)
  [--tenant T] [--json]`, `mandate decide --key FILE`, and `mandate run
  --limit asks=N`. `approve-envelope` also approves a package whose 0.7
  workflow has an `owner`. A native `mandate mcp` joins the native command
  ([`mcp.md`](mcp.md#07)).
- **The driver loop.** Outside Temporal nothing called `tick` before 0.7, so no
  deadline passed from the command line. `mandate tick` selects the runs that
  wait, calls `tick` for each under its own package (a decision expires, a
  review is escalated or expires, a timer is due; in a 0.7 run for every open
  wait whose deadline has passed, not only the one `runs.waiting` names),
  drives a 0.7 run whose wait was decided and not driven on, and then sends
  notifications. It acts under
  each run's lock, so it and a Temporal worker do not act twice on one run.
- **`asks`.** A row of its own in the run's budget, the declared `asks` and
  the caller's limit taken together as every limit is (`minLimits`); with
  neither, no limit. A start whose bound under the runtime's `authorize`
  configuration is above the limit is refused (`attention_above_asks`). A
  wait is counted when it opens, and one past the limit is not asked
  (`Rejected(asks_exhausted)`, the event `asks_exhausted`).
- **The control API** gains `watchRun` (a role's events, filtered by class,
  then through a fixed allow-list of fields per event type, masked; polled
  with a cursor), `listWaits` (the open decisions of every run, for a role or
  a member) and `promote` (a signed decision of kind `promote`).
- **The ladder.** With `promotion: "required"` in the lock, a `read_only`
  run starts only on a promotion from a succeeded `design` run of the same
  package and workflow, and a `live` run on one from a succeeded `read_only`
  run, with the shadow diff's digest; otherwise `unpromoted`. A promotion
  holds for every later run of the same package hash and workflow in its
  target mode; one from a run that did not succeed, of another package or
  workflow, or that skips a mode is refused (`bad_promotion`). A workflow with
  an `owner` starts in no mode before its card is approved
  (`unapproved_envelope`).
- **Notifications.** A cursor pump, at least once, for 0.7 runs only: S0 to
  the role asked (a wait that asks no role to the owner role) and S1 to the
  roles that ask for outcomes and to the owner role, in order per channel and
  run, through an HTTPS webhook (only through the egress proxy) or a local
  file, with a fixed payload and no content. Configured under
  `notifications` in `mandate.runtime.json`, not in the lock.
- **Storage.** `notify_cursors`, `notify_dead`, a partial index of the
  waiting commands; the manifest gains `attention` (the stored facts, read
  back by every resume and replay, `facts_mismatch`) and `promotion`.

## Not in this runtime yet

- **Automatic compensation.** 0.1 offers it to a person and never runs it.
- **Sandbox egress on Windows.** The AppContainer host reaches no host
  through the egress proxy, so it refuses outbound hosts, method limits and
  credentials by name ([`boundary.md`](boundary.md#sandbox-egress)).
- **A host that isolates more than `process`.** Every sandbox host reports
  `process` and shared; a requirement above that is refused by name
  ([`boundary.md`](boundary.md#levels)).
- **TLS interception**, and `git`, PostgreSQL, container-engine and Temporal
  traffic through the egress proxy ([`boundary.md`](boundary.md#what-stays-outside-it)).
- **Masking by data class in the views of a run**; a role's view and the
  audit view show or hide whole classes ([`boundary.md`](boundary.md#views-by-role-and-the-audit-view)).
  It is 0.7's, for 0.7 runs only ([`attention.md`](attention.md#masking-and-how-a-value-is-known)).
- **Decision and evidence records in a journal export**
  ([`journal.md`](journal.md#the-export)).

## Workspace and run manifest

A program that works on components of a system model starts from one base
commit per component.

- **Before the run.** `StartRun` finds the components the program refers
  to. It claims their roots in `workspace_claims`; a root that another
  unfinished run holds is refused with `workspace_busy` before anything in
  it is touched. The workspace adapter then checks each one out at its base
  commit. A finished run (`succeeded`, `failed`, `cancelled`) releases its
  claims. A program that works on components and a runtime without a
  workspace adapter do not start (`no_workspace`, INV-11).
- **The manifest.** The run records what it started from:
  `{ format: "mandate/run-manifest/0.1", package, workflow, tenant, input:
  <digest>, components: { name: { repo, root, base } } }`. A run under an
  envelope also lists the approval it started under, `envelope_approval:
  { decision, member, role, key }`. The manifest's hash, R, is
  `digest("run", manifest)`. The same program from another base commit is
  another R. `mandate show` lists R and each component at its commit;
  verifier calls are told the components (`VerifyRequest.workspace`).
- **`GitWorkspace`** (configuration `"workspace": { "components": { "<name>":
  { "url": …, "ref": "main" } } }`). It clones a missing root, fetches the
  ref, and checks out the fetched commit, detached and byte for byte
  (`core.autocrlf=false`). It removes untracked work an earlier run left
  and keeps ignored files (dependencies). Its credentials stay in the
  control plane.
- **Sandboxes.** Each delegation's sandbox is built from its grant, so it
  sees only its components' roots: an agent working on `mcp` cannot read
  or write `core` (`runtime/test/workspace.test.ts`, also on a real
  Bubblewrap and AppContainer host).

## Governance-class files

Before an action carrying files is authorized, its files are matched
against the governance class ([`system.md`](system.md#governance-class-files)).
If any match, their owner (the component's `owner`, or `owner` outside a
change set) must approve:

- a `policy` authorizer becomes the owner's decision;
- another person's decision waits for the owner's own first, at
  `<node>/governance`. That decision request carries `gate: "governance"`,
  the files and `then` (the role that decides next). Approving it records
  `governance_approved` and creates no authorization; declining it records
  `governance_denied` and the action is `Rejected` with the files.

Every decision request for such an action carries `governance`: the files
and their class.

## Change sets

`changeset` extends prepare → authorize → commit to one action per
component; [`system.md`](system.md#change-sets) has the semantics.

- **Storage.** The `changesets` table holds the set digest S, the members
  in commit order (component, effect, operation, action digest, approver,
  and the evidence ids the member's change carries), a summary (the plan,
  its digest and evidence, the order, the declared changes, the approver)
  for the change set view, and the state. A read_only run records its set
  as `would_apply`, and a design run as `simulated`. Otherwise the state
  is `prepared`, `committing` (the first member's commit
  consumed S's authorization), `committed`, `partial` (some members landed)
  or `failed` (none did). Events `changeset_prepared`,
  `changeset_committed`, `changeset_partial` and `changeset_failed`.
- **Commit.** `Journal.commit` takes the set's authorization as well. In the
  same transaction it checks that the authorization exists, is for S, and
  was not consumed by another set (E0406, E0407), and that it has not
  expired.
- **Waits.** A member's approval is a `decision` wait at
  `<changeset>/members/<component>/authorize`, with the member's
  `action_digest`, `changeset` (S) and `component`. The set's approval is
  one at `<changeset>/authorize` with `action_digest` = S. `mandate approve`
  answers both.
- **Partial set.** The run's `attention` is
  `{ changeset_partial: { set, applied, stopped_at, not_sent, compensation } }`.
  `mandate reconcile` (ReconcileAction) on the stopped member's operation
  resumes the run.
- **`git.merge`** (`GitHubMerges`): configured with `"github": { "repos": […] }`
  and MANDATE_GITHUB_TOKEN. Its retry class is `reconcilable`.

## Boundary verifier

`BoundaryVerifier` answers `test.suite_each`, `test.contract`,
`test.integration`, `test.ci` and `test.planned`, and passes every other method to the
verifier it wraps. Verify requests carry the system
(`VerifyRequest.system`): every component with its repository, root, base
commit, language, commands and interfaces, and every interface with its
protocol, spec and provider.

Configuration (`mandate.runtime.json`):

```json
"boundary": {
  "integration": { "dir": "../acme-system/compose", "files": ["base.yml", "staging.yml", "integration.yml"], "service": "e2e" },
  "ci": { "mode": "rerun", "workflow": "ci" },
  "pinned": { "mcp": ["test/**"] },
  "extraRead": { "core": ["/root/.m2"] }
}
```

- `integration` writes an override that builds each of the run's components
  from its working copy and makes the default network internal. It reads
  the resolved configuration back (`docker compose config`) and refuses
  published ports and networks that are not internal. Each overridden
  service gets an image name of the project's, so candidate images never
  replace others. It runs `build`, then `run --rm <service>` (which starts
  what the service depends on), and then `down -v --rmi local`. `docker`
  gets what a program needs to run, the Docker client's settings
  (`DOCKER_HOST`, `DOCKER_CONTEXT`, `DOCKER_CONFIG`, `DOCKER_CERT_PATH`,
  `DOCKER_TLS_VERIFY`, and `XDG_RUNTIME_DIR` for a rootless engine) and the
  `env` the configuration gives, with `MANDATE_ENV`; none of the runtime's
  secrets.
- `suite_each` runs a component's tests as its change left them and lists
  the test files that differ from the base commit (`tests_changed`). Files
  `pinned` names run as they were at the base commit.
- A component's toolchain (a JDK, an interpreter) may live in a container:
  `ContainerHost` is a sandbox host for the same contract. It runs each
  command in its configured image with `--network none`, all capabilities
  dropped, a read-only root file system and a tmpfs `/tmp`. Only the
  policy's paths are mounted, read-only unless writable, and the
  allow-list is enforced before start. A linked dependency directory is
  mounted in its place, read-only, with tmpfs cache directories. It is
  probed and planned like MXC (isolation `container`).
  **Known limit: who the container's process is.** It starts the
  container with no `--user`, so the process is root inside it, but with
  every capability dropped, `CAP_DAC_OVERRIDE` among them. On a native Linux
  engine a bind mount keeps the host's ownership and modes, so that root is
  an ordinary user to the files: it cannot create or change anything in a
  write path that only its owner may write (a tool's write exits non-zero,
  "Permission denied"), and what it does create is owned by root. Reads
  work where the files are world-readable. Docker Desktop's file sharing
  and a rootless engine do not enforce ownership this way, so the limit does
  not show there. Today an operator gives the container a workspace its
  process can write (mode 777 on the write paths, or paths owned by root).
  This is not fixed: starting the container as the runtime's own uid and gid
  is the change that would remove it. `runtime/test/container.test.ts` pins
  the behaviour on a Linux engine (`WRITES_OWNER_ONLY_PATH`).
- `ci` reads GitHub Actions (MANDATE_GITHUB_TOKEN). Attestation
  verification is a pluggable hook (`GitHubCi.attest`); without one, every
  result is unattested.
- Evidence records name the producer `mandate-boundary-verifier@0.3`.

## Read broker and run modes

- **`ReadBroker`** (`adapters.broker`): `query(ReadRequest)` →
  `{ rows, masked, as_of, truncated, row_count }`. The request carries the
  environment, the read, its component, the query or log filter from the
  IR, the parameters, `max_rows`, every field's data class and the caller's
  `max_class`.
- **`DeclaredReads`** is configured per `<environment>/<component>`:
  `"broker": { "prod_sim/core": { "url_env": "MANDATE_PROD_SIM_CORE_URL" }, "prod_sim/mcp": { "logs": "data/prod_sim/logs" } }`.
  Database URLs come from the environment only. SQL `:name` placeholders
  become `$n` and run as `select * from (<query>) limit max_rows + 1` in a
  `read only` transaction with a statement timeout. Logs are
  `<component>.jsonl` filtered by the read's expression (comparisons,
  `and`, `or`, `not`, literals, fields, parameters; nothing else runs).
- **`SampleReads`** (`adapters.samples`, `"samples": "samples.json"`)
  answers design runs from rows by `<environment>.<read>`. A design run
  without samples fails the read with `PolicyDenied(no_samples)`; a run
  without a broker, with `no_broker`.
- **Modes.** `StartRun({ mode })` / `mandate run --mode design|read_only|live`.
  The manifest records the mode. A read_only effect is prepared and then
  recorded `would_apply` (an action state that is never open); it returns
  `{ would_apply, effect, action_digest, operation }`. A design effect is
  a `simulate` command. Evidence records of non-live runs carry `mode`.
- **`shadowDiff(rt, a, b)`** / `mandate shadow-diff`: see
  [`system.md`](system.md#reads-and-run-modes).

## Onboarding verifier and drift

- **`OnboardVerifier`** (`runtime/src/onboard.ts`; configured by
  `"onboard": { "hosts": {…}, "extraRead": {…}, "timeoutMs": n }`) answers
  `test.system_specs`, `test.consumes` and `test.commands`, and hands
  every other method to the verifier it wraps. Each takes the draft's path
  and `at:`, the component whose working copy holds it. Its evidence
  names the draft, binds to every component's working copy, and comes from
  handler `mandate-onboard-verifier@0.3`.
- Repositories are read at the run's base commit (`git archive`), never
  as the working copy left them. `test.commands` runs each component's
  build and test commands in the sandbox, writable only in that tree.
  Linked dependency directories are readable and never writable. With no
  network, a build that fetches dependencies needs a cache that
  `extraRead` makes readable. A command that cannot run fails the
  criterion; it is not skipped (INV-11).
- `hosts` maps a network name to a component (by default, each
  component's own name). The scanner matches `http(s)://<host>` URLs, and
  a quoted host as the default of a `*HOST*`, `*URL*`, `*ISSUER*` or
  `*ENDPOINT*` setting. It skips tests, `docs`, dependency and build
  directories.
- `scan`, `draft` and `drift` are exported. `mandate onboard` and
  `mandate drift` (no configuration needed) print a draft module, or the
  findings (`--json`). `drift` exits 1 on drift, and 0 when there are only
  warnings.
