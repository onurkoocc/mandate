# Known limits

This page lists what Mandate 1.0 does not do, or has not shown, for a reader
who is deciding whether to trust and use it. Each entry says what does not
hold, what you can do about it today, and where the fact is stated: a
specification section, or the source file that shows it. Where a version's
specification already states a limit, the entry here is short and the
specification is the authority.

The seven invariants in [`README.md`](../README.md#invariants) say where they
do not hold today. Invariant 1 carries two exceptions, unsigned mode and a
cancel that needs no signature, and invariant 7 one, a run begun before the
journal chain. They are not repeated here.

## What has been shown, and to whom

- **No independent user has tried it.** The end-to-end flow has been run by
  automated tests, and once by hand by the project's owner, who took both
  parts of it, with a simulated agent. No one outside the project has used
  it, and no participant who does not write software has taken part.
- **The live session is recorded in part.** In the live session of 0.7, held on 18 November
  2026, four of the eight acceptance criteria passed and four have no
  recorded result. It used a simulated agent in place of a model, a
  simulated ERP and mailbox, and a clock moved by hand. A real model, a real
  sandbox, real elapsed time and a real ERP were not shown. Reference:
  [`spec/attention.md`](../spec/attention.md#acceptance).
- **External systems in the tests are simulated.** The recovery tests
  (`runtime/test/recovery.test.ts`) use simulated adapters, and the Temporal
  tests (`runtime/test/temporal.test.ts`) use a local test server. No test
  runs a real MCP server or a review under Temporal. The only tests against
  real services (`runtime/test/live.test.ts`: a real model call, and a real
  GitHub pull request whose reply is lost and then reconciled) run only when
  `MANDATE_LIVE=1` is set, spend real money, and are not part of the
  automated checks. Reference:
  [`spec/attention.md`](../spec/attention.md#not-in-07). What you can do:
  try the flow against a test system before you point it at a real one.
- **The acceptance rehearsal does not check credentials and egress.** Its
  live run reaches the simulated ERP directly, not through the egress proxy
  with secrets. The live kit in `fixtures/attention/live/` does go through
  the proxy. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **The runtime is TypeScript on Node; the compiler is Rust.** The runtime
  calls the Rust compiler as a WebAssembly module (`bridge/`). The Node
  `mandate` command is a launcher: it hands the commands that control a run to
  the runtime and runs every other command, `mcp` included, as the Rust command
  line inside that module. They need Node in the versions `package.json`
  names. The native `mandate` of the release files has the compiler's commands
  only and runs nothing. Reference: [`docs/REFERENCE.md`](REFERENCE.md#rust).
- **A very large input on standard input fails differently through Node.**
  An input of several hundred megabytes (600 MB, read as `mandate check -`)
  ends through the Node command with the module's message
  `memory allocation of … bytes failed`, then `the module trapped
  (unreachable)` and exit status 2, where the native command reports E0105 for
  an input over its limit. The module's memory has a ceiling of 256 MiB
  (`bridge/src/wasm/host.ts`, `bridge/src/wasm/session.ts`); the native
  process has none. What you can do: use the native `mandate` for an input
  that large.
- **After a compiler failure, `mandate mcp` through Node reads its `--module`
  files again.** When the compiler fails on a request, the Node command answers
  that request with a `-32603` error and starts the server again with the same
  arguments, so each `--module` file is read again
  (`bridge/src/wasm/session.ts`; `crates/mandate-cli/src/commands.rs`). A file
  edited since the server started changes the answers that follow, and a file
  removed ends the server, with an error, after the answer to that request. The
  native server has no such restart. What you can do: restart the server after
  you edit modules.
- **A lock or an index file is written in place.** `mandate add` and
  `mandate upgrade` write the lock, and `mandate publish` writes the files of a
  version and its index last, each with one write over the file itself
  (`crates/mandate-cli/src/libraries.rs`). A failure in the middle of a write,
  a full disk for one, can leave the file cut short, and the earlier file is not
  kept. What you can do: keep locks and published libraries under version
  control.
- **A Windows path with the prefix `\\?\` is cut or joined wrongly through
  Node.** The helper that answers the parent and the join of a path
  (`bridge/src/wasm/session.ts`, `rustParent` and `rustJoin`) takes the prefix of
  a path that starts with `\\?\UNC\server\share\` to end after `UNC`, where the
  native command's prefix includes the server and the share. The parent of the share's own root comes out as
  `\\?\UNC\server`, not as no parent, and the join of a path that starts with a
  separator onto such a path loses the server and the share. The parent of a
  name directly under such a share comes out without the trailing separator.
  A join of a relative name onto any path with the `\\?\` prefix also
  differs when the path or the name holds a `.` or `..` name, a `/`, or
  repeated separators: the native command rebuilds such a join from its
  components (Rust's `PathBuf::push` on a verbatim path), dropping `.`,
  applying `..` and joining with `\`, and the helper joins the text as it is.
  What you can do: name the path with a drive letter or
  without the `\\?\` prefix, or use the native `mandate`.
- **The MCP server's version is its interface's, not the product's.**
  `serverInfo.version` is `0.2.0`, the version of the server's tool
  interface. Stored recordings pin it, so it does not follow the product's
  version (`crates/mandate-cli/src/mcp/mod.rs`, `SERVER_VERSION`). The
  product's version is `mandate --version`.

## The release files

- **The package is not on a registry.** Nothing is published to the npm
  registry or to crates.io. The `mandate` package is installed from the file
  `mandate-<version>.tgz` of a GitHub release, and its `package.json` is
  `private`, so `npm publish` refuses it (`scripts/pack.mjs`). A package named
  `mandate` on the npm registry is not this project. What you can do: check
  the file against `SHA256SUMS` before you install it.
- **The tarball has no Temporal driver, and resolves its transitive
  dependencies when it is installed.** `scripts/pack.mjs` leaves out
  `@mandate/runtime/temporal` and `@temporalio/*`: a run under Temporal is
  driven from a checkout. The third-party packages the runtime imports are
  listed at the versions of `package-lock.json`, but what those packages
  depend on is resolved by npm when the tarball is installed, so two installs
  made at different times can differ below that level.
- **Agents that must run in a sandbox need a package the tarball does not
  install.** The sandbox hosts, Bubblewrap on Linux (`runtime/src/mxc.ts`) and
  AppContainer on Windows (`runtime/src/mxc-windows.ts`), load
  `@microsoft/mxc-sdk/v1` when they first run. When it cannot be loaded the
  host reports that it enforces nothing, and every agent that must run in a
  sandbox is refused by name; the run fails closed and does not run
  unsandboxed. The tarball lists no optional package, because a default
  install that included the SDK failed where a dependency of it has no
  prebuilt binary for the platform and needs build tools. What you can do: install it
  next to the package, `npm install -g @microsoft/mxc-sdk@1.0.0`, which needs
  Node 24 or later and, on Linux, can need Python and a C++ compiler. A
  program with no such agent, `examples/hello` among them, is not affected.
- **The executables are not signed.** The macOS executables are not signed or
  notarized, so macOS can refuse to start a downloaded one until you allow it.
  The release workflow has no signing step for any of the files
  (`.github/workflows/release.yml`).

## mandate init

- **A killed `init` leaves what it wrote.** When the process is killed by a
  signal, the files it had written stay. What you can do: run it again; it
  refuses and names each of them, so you can remove them first.
- **The printed commands are for a POSIX shell.** The single quotes around
  the `--input` value, and those of the `cd` line, do not work the same in
  PowerShell. What you can do: run them in `sh`, `bash` or Git Bash, or
  quote the JSON for your shell.
- **A folder swapped for a link while `init` runs can still send the key
  elsewhere.** `init` refuses a link in place of `.mandate`,
  `.mandate/keys` or `.mandate/decision-keys` before it writes, and checks
  each folder again as it makes it: a swap before that step ends with exit 1
  and what was written removed. Only the window between that step and the
  write of the key is open: whoever can write `--dir` can rename `.mandate`
  and put a link in its place, whoever can write a `.mandate` that was there
  before `init` can do the same with `.mandate/keys`, and the key would be
  written where the link points. On Linux and macOS `init` creates
  `.mandate` and `.mandate/keys` readable by their owner only (mode 0700),
  so another user cannot swap `.mandate/keys` inside a `.mandate` that
  `init` made. On Windows `.mandate` takes the permissions of `--dir`, so
  whoever can write `--dir` can swap `.mandate/keys` there too. A
  `.mandate` that was there is left as it was, whatever its mode. `--dir`
  itself and the folders above it can be links and are not checked. What you
  can do: run `init` in a folder only you write to.
- **On Windows only a member's key and the folder `init` makes for it are
  yours alone.** `init` gives `.mandate/keys`, when it creates it, and
  `init` and `mandate key new` give the key file, before the key is written
  in it, an access control list with one entry, yours. An administrator of
  the machine can still take them. Where that list cannot be set (a drive
  without access control lists, such as FAT or exFAT), both end with exit 1
  and leave no key. Everything else takes the permissions of the folder it is
  made in, or keeps its own: a `.mandate/keys` that was there before `init`,
  the folder `mandate key new` writes in, `.mandate` and the database in it.
  So does the evidence key, which the runtime makes on first use and
  `mandate rotate-key` makes again (`evidence.key` in the configuration,
  `.mandate/evidence.key` by default): whoever can read its folder can read
  it, and sign evidence and journal anchors as the runtime. A command does not
  check who can read a key file on Windows, one copied there included. What you
  can do: on Windows, keep `.mandate` and the evidence key in a folder only
  the account that runs the runtime can read, such as one in its user profile,
  set before the first run; for a folder that is there, take the others' access
  away with
  `icacls <folder> /inheritance:r /grant:r "<account>:(OI)(CI)F"`, and look
  with `icacls` at what is left on the folder and on each key file in it
  (`icacls <path> /remove <name>` takes an entry away). If someone else could
  read the evidence key, `mandate rotate-key` makes another, but the old one's
  public half stays trusted, for what it signed and for what its reader still
  signs with it, until you take its file out of `trusted-keys` next to the
  key; the evidence it signed then no longer verifies.
- **`init` does not look inside an existing `.mandate/`.** A database left
  there by an earlier run that holds `hello-1` makes the printed
  `mandate run … --run-id hello-1` fail with `run_id_taken`. What you can
  do: run `init` where there is no `.mandate/`, or pass another `--run-id`.
- **A `.gitignore` with another hard link is changed under that name too.**
  `init` appends its lines to the file in place, so every name of the same
  file shows them. What you can do: give the folder its own `.gitignore`
  before you run `init`.
- **`init` does not prove that git ignores the key.** It keeps the lines
  `.mandate/` and `*.key` in force in the `.gitignore` of `--dir` only. When
  `--dir` is not in a git repository, or the repository's other rules (a
  `.gitignore` of another folder, `.git/info/exclude`) decide otherwise,
  `init` does not show that the key is ignored. What you can do: run
  `git check-ignore .mandate/keys/<name>.key` before your first commit.

## Promotion and approval

- **A program that runs as you can sign as you.** A member's private key is
  a plain file, not encrypted: `mandate init` writes it under
  `.mandate/keys/` in the project folder, and `mandate key new` where
  `--out` says (`mandate.key` in the current folder by default). Its
  permissions, as Mandate sets them, keep other ordinary accounts out, not
  an administrator and not a program of your own account. A coding agent with a shell that you start under your account can
  read the key and run `mandate approve` with it, and the signature is then
  the same as yours: neither the runtime nor `verify-journal` can tell who
  used the key. This follows from the file permissions; no test shows it.
  What you can do: run such an agent under another account, in a container
  or in a virtual machine that cannot read the key, and give no agent that
  Mandate runs a folder that holds a key. A key kept outside the project
  (`--key` takes any path) is harder to come across, but a program of your
  account can still read it.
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
  action is not compared, and a `design` run records none: the screen counts
  every action of the run promoted as not in the design run. Under those
  counts, `mandate promote` and the text of `mandate shadow-diff` show the
  design run's simulated sends and how many of them the other run has at the
  same node with the same effect and positional arguments, with another, or
  not at all (a change set member's target is not compared). These lines are
  not signed: neither the value of `shadowDiff`, nor `shadow-diff --json`,
  nor the subject of a promotion holds them. What you can do: read these
  lines, and the design run's result, before you sign.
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
- **Replaying some runs returns `partial`.** A replay gives back a write
  only when its action was confirmed. It does not give back a
  `would_apply` action, so the replay of a `read_only` run that writes
  through a connector stops at its first write. It does not give back a
  refused write either: a `live` run whose program handled `Rejected` and
  went on to succeed replays up to that write and stops there. A `design`
  run, and a `live` run whose every write was confirmed, replay to their
  result. What you can do: read such a run's result from the run itself
  (`mandate status`), not from its replay. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07),
  `runtime/src/interp.ts`.
- **A stop has guarantees but no time bound.** After `mandate halt` nothing
  is written and nothing starts or resumes, and, where the configuration
  names an egress proxy, its open sessions are cut. A call already sent to
  an external system is only asked to stop (`Cancel`), which the system may
  not honour, and the specification gives no bound on the time to the last
  external effect. Reference: [`spec/boundary.md`](../spec/boundary.md#halt).
- **There is no separation of duties.** The author of a program can approve
  its own governance change. Reference:
  [`spec/attention.md`](../spec/attention.md#not-in-07).
- **A running run cannot be amended when its package applies a pattern or
  pins a library.** The request is refused by name
  (`unsupported_language`). Reference:
  [`spec/library.md`](../spec/library.md#not-in-06).
- **A connector's write tool is irreversible only when a program of 0.8
  marks it.** In 0.6 and 0.7 it is a critical effect, so the rule that an
  irreversible effect needs a person's approval (E0405) does not apply to
  it, and the runtime's `authorize` policy decides who authorizes the
  write. In 0.8 a write tool may be marked `irreversible`. Reference:
  [`spec/assurance.md`](../spec/assurance.md#a-connectors-irreversible-write-tool).
- **No switch of the command line or of `mandate.runtime.json` sets who
  authorizes an irreversible effect.** A person of the role `owner` does by
  default. Handing the effect to a policy needs `startRun`'s `authorize`
  option, from a program that starts the run through the runtime's
  interface. Reference:
  [`spec/assurance.md`](../spec/assurance.md#a-connectors-irreversible-write-tool).
- **In 0.1 to 0.7 `irreversible; a person authorizes` names the default
  authorizer.** The authority view and the comparison say it of every
  irreversible effect; in a run given a programmatic `authorize` policy, with
  no envelope `approve` and no environment tier `by human` for the effect, a
  policy authorizes the action. A program of 0.8 says `a person authorizes by
  default`. Reference: `crates/mandate-check/src/view_shared.rs`
  (`workflow_effects`).
- **A person sees a wait's arguments up to the class ceiling of their role.**
  An argument above it is masked, and the person approves it by its summary.
  Languages 0.7 and 0.8. Reference: `runtime/src/mask.ts` (`hides`).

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
  verifier) beside a decision that matters. This holds for languages 0.1 to
  0.7, whose programs give what the release 1.0.0 gives. In 0.8 the check
  refuses a critical effect such a decision reaches without a person being
  asked (E0240), within the limits of the next section.
- **`abstain_if` passes the check and fails at run time.** The compiler
  accepts it as a decision policy
  ([`spec/core.md`](../spec/core.md#23-decisions)). The runtime does not
  implement it and raises an `unsupported` violation when the decision is
  made (`runtime/src/interp.ts`, `decide`). What you can do: use
  `threshold` or `top_margin`.
- **`asks` bounds one run.** There is no limit per role, per person or
  across runs, and the budget is also one run's. A finished run keeps its own
  `asks` reservation, as stored and in `status --json` (`reserved: 1`); its
  text report shows it as `unused 1 (run ended)`. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **A write is idempotent within a run, not across runs.** The operation key
  sent to the external system includes the run id, so a second `live` run
  over the same inbox posts the same invoices again as other operations. The
  card of a 0.7 package says so ("idempotent by `<key>` within this run");
  the card of a 0.6 package says "idempotent by `<key>`" with no scope, and
  does not say it. What you can do: do not start a second live run over work
  the first one finished, or write the program in 0.8. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07),
  `runtime/src/interp.ts`, `crates/mandate-views/src/card_library.rs`.
- **In 0.8 a write's key holds across runs of 0.8 only.** With a run of 0.7
  or earlier one piece of work can be sent twice: when the old action
  settled before the 0.8 run looked, when the old run prepares its action
  after the 0.8 run looked or claimed (once a claim has a row, no run of its
  key looks for old actions again), or when it uses another effect name.
  One open action of an earlier language (`dispatched`, `unknown_outcome`,
  or `prepared` in a run that has not ended) holds every 0.8 claim of the
  same effect in the tenant that has no row yet, whatever its business key,
  until a person settles it; a claim whose row exists is decided by its row,
  and an open old action does not hold it. What you can do: let the runs of earlier languages over the same work
  end before 0.8 runs start. Reference:
  [`spec/assurance.md`](../spec/assurance.md#known-limits),
  `runtime/src/journal.ts`.
- **In 0.8 two bindings of one server are two destinations.** A destination
  is the endpoint the lock binds, the credential's name and the tool: another
  host name or address for the same server, a path that differs in case, a
  trailing slash (`/mcp` and `/mcp/`), percent-encoding the URL parser does
  not normalise, or two credential names for one account let one piece of
  work be sent twice. A credential name bound to another account is the same
  destination. `git.open_pr`, the configuration's adapters and the members of
  a change set do not claim across runs. What you can do: bind each server
  by one URL and each account by one credential name. Reference:
  [`spec/assurance.md`](../spec/assurance.md#known-limits).
- **In 0.8 a key that is `null` is not shared inside one run.** Across runs
  `null` is a key like any other. Inside one run, two items of a batch commit
  step whose `idempotent_by` key is `null` are not one action under the key, as
  two items with an equal key that is not `null` are. Once the first item's
  write is confirmed, the second item adds no request to the connector (the
  first item's own write can take more than one request, as any write does).
  The second item uses
  the first item's confirmed receipt when its
  arguments are equal, and is `Rejected(idempotency_conflict)` when they
  differ, with the detail of the claim's conflict (`owner_run`, the two
  parameter digests) where another key gives the older detail of the shared
  key. The outcome is the same on every repetition. What you can do: give each item
  a key that is not `null`. Reference:
  [`spec/assurance.md`](../spec/assurance.md#scope),
  `runtime/src/interp.ts`.
- **In 0.8 a claim removed outside the runtime stops its run.** A run's
  claim key does not change between two drives: the endpoint and the
  credential's name come from the run's package lock, and the configuration
  holds only a connector's transport. When the store no longer holds the
  claim an open action was made under (its row removed, or its `claim_key`
  changed, by hand), nothing is sent and the run stops for a person with `bad_connector`; a
  resume stops the same way unless it first reconciles a `dispatched`
  action, as below. A `prepared` action's run ends `cancelled` on
  `mandate cancel`, and an `unknown_outcome` action is reconciled with
  `mandate reconcile` as any. A `dispatched` action, stopped there, has no way
  on through a person: a 0.8 reconciliation leaves it as it is, and `mandate
  cancel` keeps the run `attention_required`. It arrives there in two ways:
  its recovery found it not applied (a `reconcilable` tool), or its tool's
  retry class is neither `non_retryable` nor `reconcilable` (for example
  `idempotent`), so that its recovery went straight to the gate. The stop is
  final in the second way only. In the first, a resume reconciles the action
  again before the gate, and an `applied` answer (the server applied the write
  after all) confirms the action with that receipt and the run goes on: with no
  row that names the action as its owner the action is confirmed without a
  claim, and a row changed from outside that kept its owner is confirmed with
  the action. An `unknown` answer records the action `unknown_outcome` first,
  and the run still stops, now with an action a person can reconcile; only a
  `not_applied` answer leaves it `dispatched` and stopped as before. No other
  change of a row is looked for: the runtime decides on the row as it stands,
  so a receipt, a state, an owner or a parameter digest written by hand is
  taken as the claim's own, and can give a run a receipt no server sent, or
  have a write sent twice or not at all. What you can
  do: leave the table `operations` to the runtime. Reference:
  [`spec/assurance.md`](../spec/assurance.md#errors),
  `runtime/src/journal.ts`.
- **A package the runtime is given is plain data.** The runtime copies a
  package before it checks it, so a package that holds what cannot be copied (a
  function or a symbol) fails with the platform's `DataCloneError`, not with
  the check's own answer. A package is JSON, so this stays as it is and
  has no violation code.
- **In 0.8 a second run can stay held.** It stops while the first run's write
  may have left and has not settled; on the `reconcile by` tool's `null`
  answer; when the two runs' reconciliation contracts or their connectors'
  classes differ (`not_reconcilable`); on an old receipt that no longer fits a re-pinned
  result type, or that was obtained through a connector of a higher data class
  than the second run's (`receipt_incompatible` too; a first run whose package
  cannot be read counts as `restricted`); and when the first run's action went
  back to `prepared` and was never committed again: no take-over holds and no
  command releases the claim in this version. A worker that dies between
  the hold and the run's state asks the same read-only query again on
  resume. If an adapter's proof that the first operation was not applied was
  wrong, both may be applied. What you can do: settle the first run
  (`mandate reconcile`, `mandate cancel`) and resume the second; a receipt of
  a higher class stays held, so declare one class for one server in every
  program that calls it. Reference:
  [`spec/assurance.md`](../spec/assurance.md#known-limits).
- **In 0.8 the programs of one tenant share their keys.** A claim is found by
  the tenant, the destination and the business key, not by the program:
  another program of the same tenant that calls the same tool at the same
  endpoint with the same credential can take a key first and hold up the
  program it was meant for; with the same arguments it receives the first
  run's receipt, unless its connector's class is lower; and with other
  arguments it learns from `Rejected(idempotency_conflict)` that the key was
  used, with the first run's id, its operation key and the digest of its
  arguments. What you can do: run programs that do not trust each other under
  tenants of their own, or give each its own credential name; either way their
  writes no longer share a key, and one piece of work can be sent by both.
  Reference: [`spec/assurance.md`](../spec/assurance.md#wire-format),
  `runtime/src/journal.ts`.
- **A tool's class is what the program declares.** That a tool is
  `read_only` comes from its declaration alone; the descriptions an MCP
  server gives its tools are dropped. A server that asks for the idempotency
  key and still applies a repeated write twice is not told apart, and a
  `non_retryable` write can end with its outcome unknown. Languages 0.6 to
  0.8; the card of 0.8 says so after its table of connector tools.
  Reference: `runtime/src/mcp-client.ts`, `runtime/src/connectors.ts`.
- **A connector tool's `compensation` is offered to nobody.** The card does
  not show it and the runtime does not read it (`compensationOf` gives only
  a declared or `std` effect's), so "offered to a person after a partial
  failure" in [`spec/library.md`](../spec/library.md#tool-classes) does not
  hold for a connector's tool. Languages 0.6 to 0.8. Reference:
  `runtime/src/interp.ts`.
- **`mandate decide` signs a masked wait after the word `yes`.** A member can
  decide on a value that is masked from them in two cases: the parameters of
  an effect that only the runtime's configuration hands to a person, and a
  value whose class the stored facts do not give. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
- **A role's view does not say why work failed.** It shows that a step was
  refused or failed and the tag of the fault, with no message and no
  arguments (`runtime/src/views.ts`, `Exceptions`). The reason is in the audit view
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

## A model's decision and critical effects (0.8)

In a program of 0.8 a critical effect that a model's decision reaches
without a person being asked is refused (E0240,
[`spec/assurance.md`](../spec/assurance.md#a-models-output-and-critical-effects)).
The rule has these limits.

- **Before 0.8 a template drops where its values come from, and a model may
  make a key.** In a program of 0.1 to 0.7 `"{k}"` is a plain `Text` though
  `k` is a model's output or an outside value, so a critical effect takes the
  text where it refuses `k` itself; and nothing checks the `idempotent_by`
  key, so a model's output can be the key and decide whether a write is sent
  twice. 0.8 refuses both (E0210, E0211,
  [`spec/assurance.md`](../spec/assurance.md#where-a-key-and-a-template-come-from)).
  What you can do before 0.8: verify a value before you put it into a text for
  a critical effect, and make the key from the workflow's inputs.
- **A model can still pick a key it does not write.** 0.8 follows a model's
  output that is in the key, not one that only decides which key it is:
  `idempotent_by "{id}-{len(k)}"`, a `switch` over `threshold(d, …)` whose
  arms give `"a"` or `"b"`, and a function that reads `k` and returns one of
  two texts are all accepted, with no diagnostic and no question. The
  consequence: two runs of one input can make two keys, and then the write is
  sent twice, for nothing ties the second key to the first. What you can do:
  make the whole key from the workflow's inputs, or verify what picks it
  first.
- **A yes or no about a model's output is plain.** `"{k}" == "yes"`,
  `[k] == ["yes"]`, `"yes" in [k]`, and `not`, `and` and `or` of them give a
  `Bool` that 0.8 does not follow, so one bit of a model's output can reach a
  critical effect's argument or key in a text, with no diagnostic. What you
  can do: verify the value before you compare it.
- **A remote agent declared `trust trusted` is taken at its word.** What its
  skill gives is of the type the skill declares, so a critical effect takes it
  with no diagnostic, though the other party may have asked a model. What you
  can do: leave the declaration out, so that the result is `Untrusted<…>`, or
  declare the skill's result `Inferred<…>`.
- **What a text holds is followed to critical writes only.** A text that holds
  a model's output is a `Text` everywhere else: a tool that only reads, a
  person's question, a file and the workflow's result take it, and
  `if "{k}" == "yes"` types though `if k == "yes"` does not (a critical effect
  that such an `if` decides still needs a gate). Where two records that
  both hold such a text meet, as the arms of a `switch` give them, the
  compiler takes every field of the result to hold it, so it can refuse a
  field that does not.
- **An effect that takes anything refuses a whole record for one field.**
  `git.revert`, `git.close_pr`, what `git.comment` comments on and the
  environment of `deploy` and `migrate` have no type, so the compiler reads
  the type of what they are given: a record with an `Untrusted<Text>` field,
  an issue with its body for one, is E0211 though the effect may read only
  its number. What you can do: give the field the effect needs, or verify the
  record first. Before 0.8 these parameters take a model's output and an
  outside value with no diagnostic; verify the value yourself.
- **`Inferred` and `Untrusted` are read by name.** A program's own type with
  one of these names is taken for the built-in one, and so is its own
  `Decision` or `DecisionOutcome` with a parameter, so a critical effect
  refuses a text of it. What you can do: give the type another name.
- **A flow with no critical effect.** It may ask a person only when the model
  is unsure. Three shapes are outside the rule: a branch on a model's
  decision that skips a question in a flow with no critical effect, a
  question in a loop whose `until` the model decides, and a model's output
  handed to a function whose question it decides.
- **An error is no branch.** An agent that fails on purpose to reach a
  handler's question, or succeeds to avoid it, is outside the rule; the edges
  of a caught error are still paths. So is the effect on later choices of the
  time (`time.now`) and the budget an agent spends.
- **A check that ends the run.** A `verify` whose `Rejected` no handler
  catches is no decision. A model's output can pass a criterion that cannot
  be waived, whose failure ends the run, on its way to a critical effect; the
  criterion is the author's guard.
- **An exempt effect.** When a G3 receipt is used, an exempt effect gets
  neither a question nor a new action in this run.
- **What is asked.** The compiler proves that a person answered at the gate,
  not what the question was about.
- **The length of a list.** A model can drop the question of `human.review`
  by giving an empty list, or items that a criterion that cannot be waived
  refuses. A later critical effect that does not depend on the items is
  outside the rule. The `review(…)` part of an independent criterion chooses
  which of the items the independent part passed are shown; it can only add
  a question.
- **A sub-program a model writes.** It is checked when it is accepted but is
  not made to hold a question; the envelope's `approve` and `asks` rules
  hold.
- **Outside state.** A value written to a file, a database or a connector
  and read back with arguments that read no model is not traced.
- **What a verifier checks.** The compiler proves that a criterion calls a
  verifier other than `review`, not that the verifier checks the right fact.
- **What the run does not evaluate refuses more than it needs.** The
  compiler reads each place by what the run does there: what it always
  evaluates, what it never evaluates, and what it evaluates in some runs
  only or the compiler cannot tell. A place of the second kind (an
  argument of `peek`, `quote` or `len` but the first, of `narrow` as an
  expression, of `escalate human(…)` but its message, of a `supervise`
  strategy, a capability of a `with caps` read as written, a criterion's
  verifier that is not a call, such as `by verify b against D(f(b))`) is still read
  for what is reported of a place. A critical effect there is a checked
  effect, a `verify` there gets `waivable_criterion` or `ungrounded_verify`
  (`len("x", verify x against C(x) on unmet(o) => fix(x))`), and a value
  read with `peek` there `peeked_argument`, though the run neither runs
  nor verifies it.
- **What the run may skip refuses more than it needs.** A place of the
  third kind is read both as evaluated and as skipped: a branch there can
  be a decision, a `return` there may return, and a question there clears
  a decision only on the ways through it. So a question in the right operand
  of `and` or `or`, or in the arguments of a call the compiler has no rule
  for, clears no decision taken before that place for a critical effect
  after it, though a run that evaluates the place may ask it; it can clear
  a decision taken within the place for an effect after the place. No
  question inside a `with caps` is a gate at all: in
  `delegate A.s(x) with caps PR.narrow(f(t))` a question that `f` asks
  clears no critical effect after the delegation, though a run may ask it
  whenever `PR` is one capability. A contract's parameter read there, or
  on one arm of a `switch`, one way of an `if` or the right operand of
  `and` or `or`, does not make a criterion independent:
  `by static ok or c.risk < 3`, with
  `ok` a constant, is constant for it, though `c.risk` is read whenever
  `ok` is false. So is a parameter read only in a function's last
  expression when the function may `return` a value that reads none, in a
  `map`'s body, in an `on error` handler or in an `on unmet`: `by static under(limit)`, with
  `fn under(n: Int) -> Bool { if n > 5 { return false } n < 3 }`, is
  constant for the rule though `under` reads `n` on every way, so a
  `waive by` on that criterion is refused at a traced `verify`. Each of
  these only adds ways, events and reports
  to what the rule reads, so each refuses a program the run could not have
  misled, and none of them passes one.
- **A handler's `return` carries what its statement read.** Whether the run
  enters an `on unmet`, or the `on error` handler a statement fails into,
  depends on what the `verify` or the statement read, so a `return` there
  carries it, `peek` included, though the run may never enter the handler
  for that reason: in `fn choose(b: Bool) -> Int { let v = verify b against
  C(b) on unmet(o) => switch true { _ => { return 1 } }; 0 }`, with `C`'s
  only criterion `by static true`, the `verify` is always met, yet
  `effect pay(choose(peek(x)))` is refused (`peeked_argument`).
  So does the value a `verify` with an `on unmet` gives, a branch's name
  after a `par` an `on error` handles, and the value of a `delegate`'s
  handler when the skill's body read the value: `let v = verify 1 against
  C(peek(x)) on unmet(o) => 1` gives `1` either way, yet `v` is read with
  `peek`. The list a `map` gives carries what its body read, since each
  item is `Ok` or `Failed` by whether the body failed: with `let rs = map
  it in xs max 4 { verify it against C(peek(m)) }`, `effect pay(len(rs))`
  is refused (`peeked_argument`), though the length is `xs`'s. Under
  `supervise degrade(to: F)` the value carries what the named agent's skill
  read, even when nothing it read can make it fail.
- **A person's approval is no gate when a model's part follows it.** The
  parts of a criterion run in their order, so in `accept a "a" by
  human.approve(role: clerk) and static (b or ask())` the person is asked
  before a model's value decides whether a question follows. The "met" of a
  `verify` against such a contract is no gate when the criterion its last
  approval is in walks a model branch after the approval, or, when the
  `verify` has an `on unmet` or a handler its `Rejected` reaches, has a
  `static` part after it that reads a model's output or a `review(…)` part
  after it. That holds even when the branch cannot change the outcome:
  with `b` a parameter bound to a model's output, `by human.approve(role:
  clerk) and static (b or true)` is always met once the person approves,
  yet its "met" clears no decision before the `verify`. Written with the
  approval last, the criterion is a gate.
- **A question in an argument of a built-in is no gate, though the run asks
  it.** The run asks a question in `quote(…)` in a prompt
  (`{quote(human.ask(q, role: clerk))}`) and in an argument of a
  criterion's `human.approve(…)` (`deadline: dl()` with `dl` asking), but
  neither clears a decision: a question there is an event and no gate, as
  in any argument of `len`, `quote`, `peek`, `narrow`, `human.*`,
  `data.read` or a decision primitive.
- **A `return` out of a contract verified inside a function.** A `return`
  in a `require` or a criterion of a contract `D` verified inside `f` ends
  `f`. What it gives reads a parameter of the contract `f` is called from
  only when every parameter of `D` is bound to a value that does: with
  `contract D(a: Change, k: Bool) { require switch true { _ => { return
  a.risk < 3 } } … }` and `verify true against D(c, true)` inside `f(c)`,
  the `return` is read as reading no parameter of the outer contract, so a
  `waive by` on the criterion that calls `f(c)` is refused at a traced
  `verify`.
- **A workflow whose check of 0.8 passes 500000 steps is refused with
  `MDT-E0105`.** The check unfolds a function or a contract once for each
  way to reach it, so its work doubles with each level of contracts that
  verify twice against the one below: a contract whose `require` and whose
  criterion each `verify` against the previous contract (`C1` against `C0`,
  `C2` against `C1`, and so on). With no bound the gate check of such a
  chain took 0.09 s at 12 levels, 1.5 s at 16 and 6.1 s at 18 on a
  development build. It counts a step for each piece of its work
  (spec/assurance.md, "The bound") and stops at the limit, so the chain is
  refused at 13 levels in a workflow that does nothing but verify, and at 12
  still checks (the test `a_chain_past_the_limit_stops_at_once` of
  `crates/mandate-check/tests/gates_0_8_rule.rs`). A chain of 30 or 60
  levels ends at once: the whole check takes about 0.3 s. The longest gate
  check under the limit we found, a workflow that verifies once against a
  contract whose `require` reads a list of 300000 items, takes about 1.3 s
  on top of the 6.8 s of the checks before it. The largest program of the
  repository not written for the bound takes 3992 steps (the row
  `until_nested`), a hundred and twenty-fifth of the limit. A refused
  program may be one the rule would pass: verify a contract once and hand
  on its value rather than verifying it again in each contract above, keep
  such chains short, or split the workflow. The same program as 0.7 has no
  such bound.
  `mandate explain E0105` prints the text of the released code, which names
  the limits of 0.1 and not this one: that text is frozen with the released
  codes. The message of the diagnostic itself names the limit.
- **No run-time monitor holds the rule.** The compiler checks the rule, and
  the runtime runs the same checks again when it loads a package
  (`load_verification_failed`); nothing watches the rule while a run goes
  on. A program that a defect of the checker lets through runs: the run
  does not stop at a checked effect that a model's decision reaches by a way
  without a gate. The run's other checks still apply to it. Where a
  person's approval must be mandatory whatever the checker
  says, the envelope's approval (`approve … by <role>`) is the means.
- **IR the checker cannot read.** In IR a person wrote, a parameter with no
  type or a type form the checker does not know, and an expression or a
  statement of a kind it does not know, is read as a model's output.
- **Languages 0.1 to 0.7.** A program with a header of 0.7 or earlier gives
  what the release 1.0.0 gives; "A model's own confidence can skip a
  question" above stays a limit there.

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
- **Two IPv6 forms that carry an IPv4 address are judged as ordinary
  IPv6.** The proxy judges an IPv4-mapped, an IPv4-translated
  (`::ffff:0:0:0/96`), a well-known NAT64 (`64:ff9b::/96`) and a 6to4
  address by the IPv4 address it carries. An address with an ISATAP
  interface identifier under a public prefix, and one under a
  network-specific NAT64 prefix (RFC 6052), are judged by their IPv6 prefix
  alone, so a name that resolves to one of them can reach a private IPv4
  address through a network that translates it. What you can do: do not run
  the proxy on a network with ISATAP or a network-specific NAT64 prefix
  without a filter below it. Reference:
  [`spec/egress.md`](../spec/egress.md#limits),
  `runtime/src/egress/addresses.ts`.
- **A repeated start is safe only under its run id, through the same kind
  of runtime.** The guarantee that a repeated `StartRun` writes the run
  once, reserves its budget once, gives it one driver and applies each
  external action once holds for a start that names its run id
  (`mandate run --run-id`), repeated through a runtime of the same kind as
  the first (inline, or with the scheduler). A start that names no run id
  gets a new one each time, so its repeat is another run. A repeat through
  the other kind can give the run two drivers. Reference:
  [`spec/runtime.md`](../spec/runtime.md#repeating-a-start).
- **A run whose hand-off was lost can stay `accepted`.** When a start that
  named no run id wrote its run and the hand-off to a worker was lost, no
  repeat can find the run, and `tick` takes over no `accepted` run, because
  the scheduler's first activity may only be late. What you can do: start the
  run under a run id of your own, so that a repeat hands it over. Reference:
  [`spec/runtime.md`](../spec/runtime.md#repeating-a-start).
- **A start that stops while it prepares working copies blocks them for ten
  minutes.** A start that stops between claiming the working copies and
  writing its run cannot give its claims back: until they are ten minutes old
  a repeat of the run id, and any other start that needs the same working
  copies, is refused with `workspace_busy`. A claim older than ten minutes
  is taken over by the next start that needs the copies, even while its own
  start is still preparing them: both preparations run, and neither is
  undone. Between two starts of the same run id, the first to write is the
  run; a start whose claim a start of another run id took over writes no run
  (it is refused with `workspace_busy`). In either case, the preparation of
  the start that does not write the run can still change the working copies
  after the run that took them over was written, so the copies may not be
  at the bases the run's manifest names. Each working copy is claimed on its
  own, so two starts of one run id whose requests name different working
  copies prepare at once; the first to write is the run. What you can do:
  after a start that stopped, wait ten minutes and start again; keep
  preparation under ten minutes; and do not repeat a start whose
  preparation may still be going on. Reference:
  [`spec/runtime.md`](../spec/runtime.md#repeating-a-start),
  `runtime/src/runtime.ts` (`CLAIM_STALE_MS`).
- **A repeated start meets the checks of a first start.** A repeat is
  checked before the run is looked up, so it can be refused (for example
  because the envelope approval it started under has been revoked, its scope
  has been halted, or a connector's tool schema has changed) although the run
  exists. The refusal changes nothing of the run. Reference:
  [`spec/runtime.md`](../spec/runtime.md#repeating-a-start).
- **A hand-off that arrives after its run ended adds an event to the run's
  journal.** With a scheduler, a repeated start that finds its run still
  `accepted` starts the run's workflow again. If the run ends before that
  start arrives, the workflow is started anyway: its worker takes a lease on
  the finished run and records `lease_acquired` in its journal, one event
  each time it takes the lease (an activity that is retried can add more
  than one), then finds the run ended and does nothing more. No action is
  repeated, and the journal still verifies: the late events are reported as
  an unanchored tail
  (`unanchored_tail`), which leaves the run `verified`. Reference:
  [`spec/runtime.md`](../spec/runtime.md#repeating-a-start),
  `runtime/src/temporal/index.ts` (`TemporalDriver.start`).
- **A pull request or a merge that is sent again and refused stays open for a
  person.** In a run of a package of 0.8, when the answer to `git.open_pr` or
  `git.merge` was lost and the request is sent again, a refusal of the second
  request leaves the action `unknown_outcome`, also when GitHub really refuses
  it, because the first request may have taken effect or may still be on its
  way. The same holds after a worker that stopped between the commit and the
  answer, even if it had sent nothing, and after a first request that the
  egress proxy denied, although that one never reached GitHub. Such an action
  does not close by itself. What you can do: look at the repository for a
  pull request from the operation's branch, then reconcile the action
  (`mandate reconcile`), or cancel the run. A reconciliation that finds the
  pull request, or the merge, confirms the action. One that finds nothing
  applied sends the request again, but only while the action's authorization
  is valid (the next entry). A run of a package of 0.1 to 0.7 still records
  such an action `rejected`, although the pull request or the merge can
  exist. The runtime tells an adapter that the operation was sent before, and
  does not check what the adapter makes of it: another adapter that answers
  `rejected` to a request sent again is recorded `rejected`, and a wrapper
  that does not pass the argument on brings the old behaviour back.
  Reference: [`spec/runtime.md`](../spec/runtime.md#gitopen_pr-on-github),
  `runtime/src/github.ts` (`outcomeOf`), `runtime/src/github-merge.ts`,
  `runtime/src/adapters.ts` (`ToolAdapter.execute`).
- **A reconciliation more than 15 minutes later can end the run `failed`
  although the pull request exists.** An authorization, given by policy or by
  a person, is valid for 15 minutes from when it was first given (code that
  starts a run can set another time, `authorizationTtlMs`), and a
  reconciliation does not renew it. When the answer to `git.open_pr` or
  `git.merge` was lost and a later reconciliation finds nothing applied, the
  request is not sent again: the run ends `failed` with
  `Rejected(authorization_expired)`, unless the program handles `Rejected`,
  and the action stays `prepared` with the
  detail `not_applied`. A change set with a member already applied stops as
  `changeset_partial` instead. GitHub's list can be behind, so the pull
  request or the merge can exist all the same. This holds in every language
  version. What you can do: look at the repository before you reconcile. When
  the pull request or the merge is there, reconcile once GitHub's list of
  pull requests shows it. Reference: `runtime/src/interp.ts`
  (`DEFAULT_AUTHORIZATION_TTL_MS`), `runtime/src/runtime.ts`
  (`decideAction`), `runtime/src/journal.ts` (`authorization_expired`).
- **A merge whose answer was lost can be made a second time.** When the
  answer to `git.merge` was lost, and both the reconciliation and the lookup
  of the request sent again are behind and show no pull request, the adapter
  puts a new commit on the operation's branch and asks for a new pull request.
  GitHub refuses a second one while the first is open, but the first is
  merged: where GitHub allows a new pull request from that branch, it is
  opened and merged too, and the journal names only the second. The fake
  GitHub of the repository's tests refuses it (422), so no test shows this.
  This holds in every language version. What you can do: before you reconcile
  a `git.merge`, check on GitHub that no pull request from the operation's
  branch was merged. When one was, wait until the list of pull requests shows
  it. Reference: `runtime/src/github-merge.ts` (`attempt`),
  `runtime/test/fake-github.ts`.
- **A cancel can record `cancelled` although the pull request or the merge
  exists.** To cancel an action whose outcome is unknown, the GitHub adapters
  look for the pull request of the operation, and take a lookup that does not
  show it, or shows it unmerged, as proof that nothing happened. GitHub's
  list can be behind, and the first request can still be on its way, so the
  journal can say `cancelled` of a pull request that is open or a change that
  is merged. This holds in every language version. What you can do: before
  and after a cancel, look at the repository for a branch that starts with
  `mandate/` and the pull request from it. Reference:
  `runtime/src/github.ts` and `runtime/src/github-merge.ts` (`cancel`).
- **A check that does not end outlives a runtime that is killed.** A lead's
  sub-program is checked in a worker process, which the runtime ends when
  the check passes its time limit. When the runtime's own process is killed
  in the middle of a check, nothing ends the worker: it ends when the check
  does, and a check that would never end keeps a processor busy until the
  worker is killed. A worker that is checking nothing ends with its
  runtime. What you can do: stop the runtime from the terminal or the
  service manager that started it, which signal the worker with it; after
  killing a runtime by hand, look for a `plan-worker.js` process it left.
  Reference: [`spec/envelope.md`](../spec/envelope.md#limits),
  `runtime/src/plan.ts` (`WorkerChecker`).
- **The Windows search helper follows links.** The `grep` helper that runs
  inside the Windows sandbox follows links to files and directories, and
  skips only a link back to a directory the search is already in. Linux's
  `grep -r` follows none, so a tree with links gives more matches on Windows
  than on Linux. An entry the helper cannot read, a dangling link among
  them, is reported on stderr and skipped, and the search goes on, as on
  Linux (`runtime/src/sandbox-helper.ts`, the `grep` branch).
- **The working copies do not look at hard links.** The copies a run works
  in leave symbolic links and junctions out, and a write refuses a path
  through one (`runtime/src/paths.ts`), but a hard link is a second name of
  the same file and is not told from a plain file. A copy holds a file of
  its own for each name, so a write to the copy does not reach the source.
  A write to a name that is a hard link changes the file under its other
  names too, wherever they are (`writeWithin`). A hard link from inside the
  sandbox to a file it is not shown, or from a path it may only read into
  one it may write, was tried with Bubblewrap and with AppContainer, and
  both refused it (`runtime/test/mxc.test.ts`,
  `runtime/test/mxc-windows.test.ts`; AppContainer refuses a hard link even
  within the path it may write). The container sandbox host
  (`runtime/src/container.ts`) was not tried.
- **Under Temporal, a workflow that failed with `unfit_host` is driven again
  only by starting the run again.** A signal does not do it, and the expiry
  activity does not treat a halted scope as the drive activity does
  (`runtime/src/temporal/index.ts`, `runtime/src/temporal/activities.ts`).
- **The journal gives limited evidence.** Someone who holds the database and
  the runtime's key can rewrite it, and the export carries no decision or
  evidence records. Reference:
  [`spec/journal.md`](../spec/journal.md#what-it-proves-and-what-it-does-not).
- **A report ties the checks of 0.1 to 0.5 to their items by arguments
  only.** Where one method checked a criterion more than once, the
  `evidence` lines of a run's report end with ` item <h>`, a digest of what
  each check was given: the contract's arguments and, from 0.6 on, the value
  checked. An evidence record of 0.1 to 0.5 holds no digest of the value, so
  checks of different values with the same contract arguments show the same
  `h` (`runtime/src/cli.ts`, `evidenceLines`).
- **The OpenTelemetry export sends no credential.** Its one header is
  `content-type`, so a collector that wants an API key cannot be reached
  directly (`runtime/src/otel.ts`).

## Diagnostics and checking

- **A role name that a parameter or binding also has is not refused in
  0.4 to 0.6.** From 0.7 a `role:`, `escalate_to:` or `distinct_from:`
  whose name something in scope also binds is E1501. In 0.4 to 0.6 the check
  accepts it when a role of that name exists. At run time only an approval
  reads the scope: a `human.approve` in a contract that has a parameter of
  that name asks the role the parameter's value names, for its `role:` and
  its `distinct_from:` (`runtime/src/interp.ts`, `approval` and
  `variable`). A `human.review` whose `role:` or `escalate_to:` is a
  name in scope stops the run with `bad_review` and asks nobody. The
  `role:` of `human.ask` and of an escalation is read as written, so a
  parameter of the same name changes nothing there. Languages 0.4 to 0.6 are
  not changed. What you can do: do not give a parameter or a binding the name
  of a role, or write the program in 0.7. Reference:
  `crates/mandate-check/src/asks.rs` (`role_not_bound`).
- **In 0.1 to 0.7 any `human.approve` of the same body meets E0405, one the
  run skips too.** `let a = human.approve(…)`, `true or human.approve(…)`
  and `false and human.approve(…)` meet it; one inside `if false { … }` does
  not. A `human.approve` outside a criterion is not a wait: the runtime hands
  it to a read adapter, and under `mandate run` the run stops with
  `no_adapter`. A program of 0.8 is held to the narrower rule. Reference:
  `crates/mandate-check/src/statics/expr.rs` (`frame.approved`),
  [`spec/assurance.md`](../spec/assurance.md#e0405-in-08).
- **In 0.1 to 0.7 E0405 does not ask that the verified value be among the
  contract's arguments, and does not hold a change set's members.**
  `verify a against C(b)` meets it. A program of 0.8 is held to both.
  Reference: [`spec/assurance.md`](../spec/assurance.md#e0405-in-08).
- **The run binds a contract's, an effect's and a tool's parameters
  from positional arguments only.** A named argument, as in
  `verify o against Approved(o: o)` or `effect shop.place_order(order: v)`,
  is not bound: the person asked to approve the contract is shown no value
  for that parameter. In 0.1 to 0.7 the check counts
  `verify o against Approved(o: o)` as the approval of `o`, and the run
  sends the effect after that approval; in 0.8 E0405 counts positional
  arguments only, of the contract and of the effect, tool or change set
  member alike. What you can do: give these arguments by position.
  Reference: `runtime/src/interp.ts` (`args`),
  [`spec/assurance.md`](../spec/assurance.md#e0405-in-08).
- **In 0.1 to 0.7 a parameter name given twice in a JSON IR is not
  refused.** The text syntax refuses it (E0121); an IR written by hand or by
  a tool may hold it, and the run binds the arguments by position. A program
  of 0.8 is refused with E0121 at the parameter, and at the `use` of a module
  whose reached definition holds it. Reference:
  `crates/mandate-check/src/resolve.rs` (`with_params`,
  `reached_duplicate_params`).
- **In 0.1 to 0.7 an `on error` handler is checked in another scope than the
  run's.** The checker reads the handler with the names the statement it
  handles binds, and a branch name after a failed `par` as the branch's
  value; the run evaluates the handler in the scope before that statement
  and binds no name of a failed `par`. A `let` or a `par` that binds a name
  again before a handler can so lend a later check a value the run does not
  give there, and a parameter of type `Verified<T>` can receive a value
  verified against another contract than the one the check saw. The same
  scope reads the handler of a pattern: in 0.6 and 0.7 a pattern whose
  handler names a role that its handled `let` binds as a variable is not
  E1302, and an argument of a slot used in that handler is E1306 for a name
  the handled `let` binds, though the run reads the handler before it. A
  handler spelled as a supervision strategy (`restart`, `restart(max: 2)` …)
  is read as the strategy, and its value dropped, even where a binding has
  that name and the run reads the binding; so `on error(UnknownOutcome) =>
  reconcile` is not E0712 though a binding is named `reconcile`. Languages
  0.1 to 0.7 are not changed. What you can do: write the program in 0.8,
  whose checker reads the handler in the run's scope
  ([`spec/assurance.md`](../spec/assurance.md#on-error-in-08)). Reference:
  `crates/mandate-check/src/resolve.rs` (`block`),
  `crates/mandate-check/src/statics/mod.rs` (`after_error`,
  `on_error_stmt`), `crates/mandate-check/src/expand/walk.rs` (`block`).
- **A 0.8 program does not report on the handlers of an older module's
  function.** A function of a module of 0.7 or earlier that a 0.8 program
  reaches is typed with the program's rules, its `on error` handlers in the
  scope the run evaluates them in, before the statement they handle. A name
  such a handler reads or calls that names nothing there, such as the name
  its own handled `let` binds, is not reported by the program's check: the
  module's own check, under its own language, judges the module, and that
  check reads the handler after the statement. The run stops there with
  `unbound`, so nothing the handler would compute is run. A diagnostic of
  0.8 about a strategy's name inside such a function, E0712 for an
  `on error(UnknownOutcome) => reconcile` where a binding is named
  `reconcile`, is not reported either. What you can do: move the module to
  0.8, whose own check reports both
  ([`spec/assurance.md`](../spec/assurance.md#on-error-in-08)). Reference:
  `crates/mandate-check/src/statics/mod.rs` (`after_error`,
  `on_error_stmt`, `reached_elsewhere`).
- **In 0.8 a branch name of a failed `par` that names nothing before it
  stops the run when it is read.** After the `par`'s handler the check types
  the name as the branch's value, but the run has bound nothing to it, and
  reading it stops the run with `unbound`. A name that a binding of the body
  or a definition of the module (such as a constant) has before the `par` is
  read as that, and the check joins it in. What you can do: bind the name
  before the `par`, or do not read it after a handler that lets the run go
  on. Reference: [`spec/assurance.md`](../spec/assurance.md#on-error-in-08).
- **An unknown name in an argument of a call of anything but a function of
  the program is not refused.** The name resolution reads the arguments of
  a built-in (`len`, `quote`, `peek` …), of a standard function and of a
  connector's tool symbolically, in every language, so `len(nope)` checks
  (seen in 0.7 and 0.8), in a body as in an `on error` handler, and the run
  stops with `unbound` when it reads the name. What you can do: name the value in
  a `let` before the call. Reference: `crates/mandate-check/src/resolve.rs`
  (`expr`, the arm of `call`).
- **A function's handler after a final `return` is not checked against the
  function's return type.** In `return verify c against NeedsApproval(c)`
  followed by `on error(e) => verify c against Automatic(c)`, in a function
  declared `-> Verified<Change, NeedsApproval>`, the check reads the
  function's value as declared, while the run gives the handler's value when
  the statement fails: a caller can so pass a value verified against
  `Automatic` to an irreversible effect without E0405. Seen in 0.7 and 0.8.
  What you can do: end the function with the `verify` alone, or give the
  handler a value of the declared type. Reference:
  `crates/mandate-check/src/statics/mod.rs` (`return_stmt`, `body_result`).
- **The comparison reads a tool of an imported connector as `not critical`
  unless a program of 0.8 marks it irreversible.** Its line of external
  effects reads the program's own definitions, as 1.0.0 did; in 0.8 a
  tool marked `irreversible`, or an imported declared effect that is
  irreversible, is read with the definitions the program imports and says
  `irreversible; a person authorizes by default`. The
  authority view reads every imported tool as declared. Languages 0.6 to
  0.8. Reference: `crates/mandate-check/src/diff.rs`
  (`semantic_diff_pinned`).
- **The comparison reads a declared effect that is no longer irreversible
  as `~ effect <name> changed` and `no authority added`.** The effect is no
  longer authorized by a person by default, which is authority handed to a
  policy. A connector's tool whose mark is taken away in 0.8 is read as
  `is no longer irreversible`, without `no authority added`. Languages 0.1
  to 0.8. Reference: `crates/mandate-check/src/diff.rs`
  (`semantic_diff_pinned`).
- **The lines of a change set's members do not say whether a member's
  effect is irreversible.** The workflow's line of external effects does.
  A member is a declared or a std effect, never a connector's tool, so the
  mark of 0.8 does not reach it. Languages 0.6 to 0.8. Reference:
  `crates/mandate-check/src/diff.rs`.
- **A connector's write tool cannot be a member of a change set, and the
  refusal names a capability, not the shape.** A member's use is scoped by
  its component's repository, so the tool's own `tool.call` capability does
  not cover it, and the check gives E0301 at the member, saying no
  capability authorizes the tool there. Languages 0.6 to 0.8. What you can
  do: call the tool as an `effect` in the workflow's body. Reference:
  `crates/mandate-check/src/statics/system.rs` (`changeset`), case
  `conformance/E0301e`.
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
  name.** The specification says a call may add its own
  ([`spec/mcp.md`](../spec/mcp.md)) and does not say what happens on a
  clash; `modules_for` in `crates/mandate-cli/src/mcp/tools.rs` spreads
  the call's modules over the server's. What you can do: give a call's module
  a name no server module has.
- **Small texts are wrong in places.** Two E0105 messages, the one for the
  number of definitions and the one for the statically expanded nodes of a
  workflow, say "the 0.1 limit" in every language version
  (`crates/mandate-ir/src/validate.rs`, `crates/mandate-check/src/statics/authority.rs`).
  A budget whose `spend` has negative `micros`, which the IR schema allows,
  is written in cost texts with the sign on both parts: -1.5 USD reads
  `-2.-5 USD`, because the whole units are rounded down and the remainder
  keeps its sign (`crates/mandate-check/src/cost.rs`, `micros_text`). The text
  form takes a positive amount in a budget, so this needs a program written
  as IR.
- **Some messages cite a document that is not public.** A few
  diagnostics and run-time messages end with a short citation of a numbered
  section of it, in parentheses
  (`crates/mandate-check/src/statics/authority.rs`,
  `crates/mandate-check/src/statics/system.rs`, `runtime/src/boundary.ts`, and the
  explanations of some codes in `crates/mandate-ir/src/codes.rs`). The
  description of the MCP tool `mandate.project` does too ("a view people
  review (§15)", in `tools.json` and `tools-0.7.json` under
  `crates/mandate-check/src/json_doors/`). The messages and descriptions are
  part of stored outputs and stay as they are. The citation needs no
  following: the rule is in the specification page for that diagnostic.
- **`mandate onboard` drafts the model in `mandate/0.3`.** Raise the header of
  the draft to use later features (`runtime/src/onboard.ts`).
- **The card, the views and the diagnostics are in English.** The card's
  fixed sentences have no other language.
- **The live kit's simulated answers are not marked.** With the simulated
  agent, the journal records the simulated answers as a model's output, and
  the store's history carries shifted times. Reference:
  [`spec/attention.md`](../spec/attention.md#known-limits-of-07).
