# Known limits

This page lists what Mandate 1.0 does not do, or has not shown, for a reader
who is deciding whether to trust and use it. Each entry says what does not
hold, what you can do about it today, and where the fact is stated: a
specification section, or the source file that shows it. Where a version's
specification already states a limit, the entry here is short and the
specification is the authority.

The seven invariants in [`README.md`](../README.md#invariants) say where they
do not hold today. Invariants 1, 5 and 7 carry exceptions: unsigned mode,
a cancel that needs no signature, and a run begun before the journal chain.
They are not repeated here.

## What has been shown, and to whom

- **No independent user has tried it.** The end-to-end flow has been run by
  the project's author with a simulated agent, and by automated tests. No
  one outside the project has used it, and no participant who does not write
  software has taken part.
- **The live session is recorded in part.** In the session of 18 November
  2026 four of the eight acceptance criteria passed and four have no
  recorded result. It used a simulated agent in place of a model, a
  simulated ERP and mailbox, and a clock moved by hand. A real model, a real
  sandbox, real elapsed time and a real ERP were not shown. Reference:
  [`spec/attention.md`](../spec/attention.md#acceptance).
- **External systems in the tests are simulated.** The recovery tests
  (`runtime/test/recovery.test.ts`) use simulated adapters, and the Temporal
  tests (`runtime/test/temporal.test.ts`) use a local test server. No test
  runs a real MCP server, a review under Temporal, or a lost reply from a
  real external system. Reference:
  [`spec/attention.md`](../spec/attention.md#not-in-07). What you can do:
  try the flow against a test system before you point it at a real one.
- **The acceptance rehearsal does not check credentials and egress.** Its
  live run reaches the simulated ERP directly, not through the egress proxy
  with secrets. The live kit in `fixtures/attention/live/` does go through
  the proxy. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **The runtime is TypeScript on Node; the compiler is Rust.** The runtime
  and the Node `mandate` command call the Rust compiler as a WebAssembly module
  (`bridge/`). They need Node in the versions `package.json` names.

## Promotion and approval

- **A promotion is a coarse standing permission.** One signed promotion
  holds for every later run of the same package and workflow in its target
  mode, not for one run. It does not bind what a `design` run did beyond its
  success, nor the runtime's configuration that a later run is held to
  (`authorize`, connectors, egress). A changed package is a new hash and
  needs new promotions. Reference:
  [`spec/attention.md`](../spec/attention.md#promotion).
- **The comparison a promotion rests on looks at effects and parameters
  only.** The shadow diff pairs the actions that two runs recorded, node by
  node, by effect, parameters and the digests of frozen files
  (`runtime/src/views.ts`, `shadowDiff`). What a run did not record as an
  action is not compared. In the session of 18 November the promotion screen
  counted all six posts as not in the design run, although the design run's
  result listed simulated posts. What you can do: read the design run's
  result as well as the screen before you sign.
- **A promotion cannot be withdrawn.** It stops holding only with a new
  package hash, when its signer's key leaves the runtime's trusted keys, or
  when the evidence it was made on changes. A run looks for its promotion
  when it starts; resuming a run does not look again
  (`runtime/src/runtime.ts`, `promotionAtStart`). Reference:
  [`spec/attention.md`](../spec/attention.md#promotion).
- **A card approval and a promotion bind no store.** They are evidence about
  a package hash. An operator of a second store that trusts the same
  decision keys can replay them there. In one store this cannot happen.
  What you can do: give each environment its own decision keys. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **Replaying a `read_only` run returns `partial`.** A replay does not give
  back a `would_apply` action, so the replay of a `read_only` run that
  writes through a connector stops at its first write. A `design` run and a
  `live` run replay to their result. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07),
  `runtime/src/interp.ts`.
- **A stop has guarantees but no time bound.** After `mandate halt` nothing
  is written and nothing starts or resumes, but a call already sent to an
  external system is not recalled, and the specification gives no bound on
  the time to the last external effect. Reference:
  [`spec/boundary.md`](../spec/boundary.md#halt).
- **There is no separation of duties.** The author of a program can approve
  its own governance change. Reference:
  [`spec/attention.md`](../spec/attention.md#not-in-07).
- **A running run cannot be amended when its package applies a pattern or
  pins a library.** The request is refused by name
  (`unsupported_language`). Reference:
  [`spec/library.md`](../spec/library.md#not-in-06).
- **A connector's write tool is never irreversible.** It is a critical
  effect, so the rule that an irreversible effect needs a person's approval
  (E0405) does not apply to it. The runtime's `authorize` policy decides
  who authorizes the write. Reference:
  [`spec/library.md`](../spec/library.md#tool-classes).

## Questions and people

- **Reading is not authenticated, and there is no server.** A caller of
  `waits`, `watch` or a role's view names its own role and member. There is
  no listener and no hosted console, so a shared network service is not
  supported. Run Mandate where everyone who can reach the command may read
  what the roles may read. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **A model's own confidence can skip a question.** A `Decision` that
  `threshold` or `top_margin` turns into `Confident` is decided by the
  confidence the model reports about itself (`runtime/src/interp.ts`,
  `decide`). The card and the attention view state the most questions a role
  can be asked. They do not mark which of them the model's report can skip.
  What you can do: put an independent criterion (a test, a `static` check, a
  verifier) beside a decision that matters.
- **`abstain_if` passes the check and stops the run.** The compiler accepts
  it as a decision policy ([`spec/core.md`](../spec/core.md#23-decisions)).
  The runtime does not implement it and ends the call with an `unsupported`
  violation (`runtime/src/interp.ts`). What you can do: use `threshold` or
  `top_margin`.
- **`asks` bounds one run.** There is no limit per role, per person or
  across runs, and the budget is also one run's. A finished run keeps its own
  `asks` reservation, so its budget report can show `reserved: 1`. It is
  cosmetic. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **A second live run repeats a write.** The operation key sent to the
  external system includes the run id, so a second `live` run over the same
  inbox posts the same invoices again as other operations. What you can do:
  do not start a second live run over work the first one finished.
  Reference: [`spec/attention.md`](../spec/attention.md#known-limits-of-07),
  `runtime/src/interp.ts`.
- **`mandate decide` signs a masked wait after the word `yes`.** A member can
  decide on a value that is masked from them in two cases: the parameters of
  an effect that only the runtime's configuration hands to a person, and a
  value whose class the stored facts do not give. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **A role's view does not say why work failed.** It shows that a step was
  refused or failed, and `mandate status` prints a count of failed work, not
  the reasons (`runtime/src/cli.ts`). The reason is in the audit view
  (`mandate show --audit`). Reference:
  [`spec/attention.md`](../spec/attention.md#acceptance), which says that no
  event of class S3 or S4 is in a role's stream.
- **Plain module chains are not linked transitively.** A module that
  imports a name from a third module, outside a library, is not followed
  past the module the program imports. A question reached only that way is
  missed by E1501 and by the question count. What you can do: keep the
  question in a module the program imports directly, or ship the modules as
  a library pinned in the lock. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07),
  `crates/mandate-check/src/modules.rs`.
- **Notifications are told no history, and are at least once.** A channel
  met for the first time hears of the waits still open and nothing before.
  A receiver may get one notification twice and knows the repeat by its
  `id`. A webhook credential goes in a header; a secret carried in the URL
  path, as some chat services' incoming webhooks use, is not supported.
  Reference: [`spec/attention.md`](../spec/attention.md#notifications).

## Data classes

- **Languages 0.3 to 0.5 let a function launder a data class.** A function
  that reads confidential data and returns it as `Text` yields a value of
  its arguments' class, so the value can pass to a model that may receive
  public data only. Programs of 0.3 to 0.5 are still checked this way on
  purpose. Since 0.6 a call has the class of what the function returns.
  What you can do: write programs that handle classified data in 0.6 or
  later. Reference: [`spec/attention.md`](../spec/attention.md#static-rules),
  `crates/mandate-check/src/statics/expr.rs`.
- **Masking is for runs of 0.7.** A run of 0.1 to 0.6 shows or hides whole
  classes in a role's view. An event already written is not reclassified.
  Reference: [`spec/attention.md`](../spec/attention.md#not-in-07).
- **E1909 does not follow implicit flow.** A question asked only on a branch
  whose condition reads confidential data is not compared with the role's
  class. The diagnostic does not name the value that raises the class.
  Reference: [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **A lead's identifiers are not masked; a shape's titles are masked too
  much.** Workflow names, report field names, contract and criterion names
  that a lead model chose are shown as written. The stage and report titles
  of a listed shape are masked as if a lead had written them. Reference:
  [`spec/attention.md`](../spec/attention.md#masking-and-how-a-value-is-known).

## Recovery, replay and operations

- **The sandbox hosts give `process` isolation, shared.** A requirement for
  more is refused by name. The Windows host reaches no host through the
  egress proxy, so it refuses outbound hosts, method limits and credentials
  by name. TLS interception, and `git`, PostgreSQL, container-engine and
  Temporal traffic through the proxy, are not provided. Reference:
  [`spec/runtime.md`](../spec/runtime.md#not-in-this-runtime-yet).
- **The container host cannot write to a path only its owner may write, on
  a native Linux Docker engine.** The container's process is root without
  its capabilities. What you can do: give the container a workspace its
  process can write. Reference:
  [`spec/runtime.md`](../spec/runtime.md) ("Known limit: who the container's
  process is").
- **The gateways follow redirects, and a model's output is journaled as it
  is.** The model and GitHub gateways follow redirects. Output that holds
  U+0000 is journaled unchanged. A sandboxed agent's tool output reaches the
  model without escaping `<` and `>`. The older verifier process ignores the
  `escape` member. Reference:
  [`spec/library.md`](../spec/library.md#not-in-06).
- **The egress proxy is a reference implementation.** Its own limits (a
  local process can connect to a session's port, DNS can change between
  requests, bodies are not scanned) are in
  [`spec/egress.md`](../spec/egress.md#limits).
- **The Windows search helper stops on the first unreadable entry.** The
  `grep` helper that runs inside the Windows sandbox follows links and ends
  the whole search when one entry cannot be read
  (`runtime/src/sandbox-helper.ts`).
- **Under Temporal, a workflow that failed with `unfit_host` is driven again
  only by starting the run again.** A signal does not do it, and the expiry
  activity does not treat a halted scope as the drive activity does
  (`runtime/src/temporal/index.ts`, `runtime/src/temporal/activities.ts`).
- **The journal gives limited evidence.** Someone who holds the database and
  the runtime's key can rewrite it, and the export carries no decision or
  evidence records. Reference:
  [`spec/journal.md`](../spec/journal.md#what-it-proves-and-what-it-does-not).
- **The OpenTelemetry export sends no credential.** Its one header is
  `content-type`, so a collector that wants an API key cannot be reached
  directly (`runtime/src/otel.ts`).

## Diagnostics and checking

- **`by static a and b` applies `static` to `a` only.** The parser reads `b`
  as a verifier call. Write `by static (a and b)` or
  `by static a and static b`. Reference:
  `crates/mandate-syntax/src/parser/decl.rs`.
- **A missing workflow input is not refused at the start.** `startRun`
  skips a missing top-level parameter, creates the run, and the run stops
  later with `missing_input` (`runtime/src/runtime.ts`,
  `runtime/src/interp.ts`). A wrongly typed input is refused at the start.
- **`restart(max: n)` is checked against the limit of five retries only
  when `n` is an integer literal** (E0713;
  `crates/mandate-check/src/statics/authority.rs`).
- **Model tiers priced in different currencies are not combined
  correctly.** The worst-case bound takes the largest token and amount
  values of the tiers, but the currency of the first tier
  (`crates/mandate-check/src/lock.rs`). What you can do: price all tiers of
  an agent in one currency.
- **A module passed in an MCP call replaces a server module of the same
  name.** The specification says a call adds its own
  ([`spec/mcp.md`](../spec/mcp.md)); `modules_for` in
  `crates/mandate-cli/src/mcp/tools.rs` spreads the call's modules over the
  server's.
- **A type named like a member of `Object.prototype` (`toString`) gets the
  wrong schema.** The runtime looks the name up in a plain object first
  (`runtime/src/schema.ts`). What you can do: do not name a type `toString`
  or `constructor`.
- **Small texts are wrong in places.** E0105 says "the 0.1 limit" in every
  version. A negative amount in a program of 0.1 to 0.4 prints as `-2.-5 USD`
  in cost texts; from 0.5 a negative literal is E0104. The system model that
  the onboarding program writes declares `mandate/0.3`
  (`runtime/src/onboard.ts`).
- **The card, the views and the diagnostics are in English.** The card's
  fixed sentences have no other language.
- **The live kit's simulated answers are not marked.** With the simulated
  agent, the journal records the simulated answers as a model's output, and
  the store's history carries shifted times. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
