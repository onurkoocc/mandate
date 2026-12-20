# Changelog

All notable changes to Mandate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the product's
version follows [Semantic Versioning](https://semver.org/). The product's
version is not a language version: a program names its language version in
its first line (`mandate @ 0.7`), and languages `mandate/0.1` to
`mandate/0.7` are versioned separately, in [`spec/`](spec/).

## Unreleased

### Added

- `mandate init [--dir DIR] [--member NAME]` prepares an empty folder for a
  first signed run: it writes `hello.mdt` (the hello example in language
  0.8), a lock of `mandate/lock/0.7` that names the member (`me` unless
  `--member` says otherwise) as reviewer, `mandate.runtime.json`, the
  member's key in `.mandate/keys/` with its public half in
  `.mandate/decision-keys/` (on Linux and macOS it makes `.mandate` and
  `.mandate/keys` readable by their owner only, mode 0700, when it creates
  them, and the key with mode 0600; on Windows it makes `.mandate/keys`, when
  it creates it, and the key accessible to the user alone, before the key is
  written, and leaves no key where it cannot), and the
  `.gitignore` lines that keep them out of git, then says which file is
  the private key, never to be shared or committed, and prints the seven
  commands from `mandate check` to a `mandate journal verify` that verifies.
  It refuses, writing nothing, when one of seven paths exists (`hello.mdt`,
  `mandate.lock.json`, `mandate.runtime.json`, the member's key, its public
  half, `anchor.pem` and `export.json`, a link included), when `.mandate`,
  `.mandate/keys` or `.mandate/decision-keys` is a link, or when `.gitignore`
  is not a regular file; on a write error it removes what it created,
  `.gitignore` aside.
  `scripts/quickstart.sh` runs that path from the installed tarball, takes an
  optional third argument, a `verify-journal` executable to verify init's
  export with, and fails when the install, the first signed run and the
  verification take 300 seconds or more
  ([`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md#mandate-init)).
- In language 0.8, a connector's write tool may be marked `irreversible`, and
  `MDT-E0405` asks more of every irreversible effect, a marked tool and a
  member of a change set included: it needs a positional argument, at a
  `Verified` parameter, that may not rest on a waiver, whose contract has an
  `accept` criterion a person approves, and that is the value `verify` gave,
  with its variable among the contract's positional arguments. A
  `human.approve` that stands only in an `invariant` does not count. A
  person of the role `owner` authorizes a marked tool by default; the
  authority view, the program document and the comparison say that a person
  authorizes by default, and the card shows the mark and notes that the
  classes are declared, not proven. Marking a tool or taking the mark away
  widens a library's signature. Within a connector declaration the word is a
  flag only in a program of 0.8, no diagnostic code is added, and a tool
  that carries it in an IR of 0.6 or 0.7 is `MDT-E0104`. Programs, runs and
  cards of 0.1 to 0.7 are unchanged
  ([`spec/assurance.md`](spec/assurance.md#a-connectors-irreversible-write-tool)).
- In language 0.8, a model's own output cannot open the way to a critical
  effect: a checked effect that a model's decision reaches by a way without
  a gate is `MDT-E0240` at the effect, with the fact `reason` `branch`,
  `loop` or `early_return`. `MDT-E0240` also refuses a traced `verify`
  against a criterion a person may waive that is not independent
  (`waivable_criterion`), an argument of a critical effect read with `peek`
  (`peeked_argument`) and a traced `verify` with no independent criterion
  whose "not met" asks a person (`ungrounded_verify`). The check runs once
  the checks before it pass. `Confident(x)` binds `x` as `Inferred<T>`. A
  workflow whose gate check passes 500000 steps is `MDT-E0105`, with no
  `MDT-E0240` of its own. A 0.8 program must put a person's answer on every
  way from such a decision to a checked effect, or decide on data that is
  not a model's. The check is made by the compiler and again when a package
  is loaded; no monitor watches the rule during a run. Programs and runs of
  0.1 to 0.7 are unchanged
  ([`spec/assurance.md`](spec/assurance.md#a-models-output-and-critical-effects),
  [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md#a-models-decision-and-critical-effects-08)).
- In language 0.8, the `idempotent_by` key of a critical write may hold no
  model's output and no value from outside (`MDT-E0210`), and none read with
  `peek` (`MDT-E0240`, `peeked_argument`): whoever chooses the key decides
  whether the write is sent again. A value that holds such a value and whose
  type does not say so, `"{k}"` or `"note: " + [k]` for one, is refused at an
  argument of a critical effect as the value itself is (`MDT-E0210`,
  `MDT-E0211`), through names, records and functions; verify the value or the
  text first. So is a model's output or an outside value given to a critical
  effect's parameter that has no type (`git.revert`, `git.close_pr`, what
  `git.comment` comments on, the environment of `deploy` and `migrate`). A
  critical effect or write tool with a parameter whose type holds
  `Inferred<…>` or `Untrusted<…>` anywhere in it, a list or a record's field
  for one, is `MDT-E0210` at that parameter. A key that
  a model's output only picks (`"{id}-{len(k)}"`) is accepted, a known limit.
  The handler of a `verify` whose criterion has a `review()` beside other parts gives a model's value, as `on unmet`
  does. `MDT-E0405` says which of its conditions is missing. Programs of 0.1
  to 0.7 are unchanged
  ([`spec/assurance.md`](spec/assurance.md#where-a-key-and-a-template-come-from)).
- In language 0.8, a keyed connector write is idempotent by its key across
  runs of 0.8 of the same tenant that call the same tool on the same server
  with the same credential: a later run uses the first run's result when its
  arguments are the same, fails with `Rejected(idempotency_conflict)` when
  they differ, and stops for a person (`operation_held`) while the first
  run's write may have left and has not settled, asking the first run's
  operation key when both runs reconcile alike. A receipt obtained through a
  connector of a higher data class than the later run's is held for a person
  (`receipt_incompatible`), not used. The store gains the table
  `operations` and the column `runs.operation_scheme`; the journal gains
  eight events `operation_*` and the command kind `reuse`, written only in
  a run of 0.8. A 0.8 run stops on an open action of the same effect left by
  a run of an earlier language (`legacy_open`). In a run of 0.8,
  `ReconcileAction` asks only an `unknown_outcome` action and an answer is
  written only from the state it was asked in. The card of a 0.8 program says
  "across runs of 0.8" where 0.7 says "within this run", and adds a
  paragraph after its connector tools. Runs and cards of 0.1 to 0.7 are
  unchanged ([`spec/assurance.md`](spec/assurance.md#idempotency-across-runs-rule-g3)).

### Changed

- `mandate promote`, and the text of `mandate shadow-diff` when its first
  run is a `design` run, count the design run's simulated sends against the
  other run's actions: the same node, effect and positional arguments,
  another effect or arguments, or no action at that node. The counts are
  shown only; the value of `shadowDiff`, `shadow-diff --json` and what a
  promotion signs are unchanged, and a promotion signed under 1.0.0 holds.
- The text report of a run that has ended (`status`, and the report `run`,
  `answer`, `approve` and the other decision commands print) shows the
  `asks` it reserved and did not use as `unused n (run ended)` in place of
  `reserved n`. The stored reservation and `status --json` are unchanged.
- In the text report of a run, the `evidence` lines of a criterion that one
  method checked more than once (the items of a batch, a loop that checks
  again) end with ` item <h>`, a digest of what the check was given, and are
  ordered by it, so that a line can be tied to its item and two runs list
  them alike; a waiver has the `h` of the check it waives. Every other line,
  and `--json`, are unchanged.
- A review escalated to another role shows when and from whom: `ListWaits`
  items carry `escalated: {from, at}` after `since`, `mandate waits` and
  `mandate decide` print `escalated <time> from <role>` under `since`, and
  the member's `index.html` adds it to the Since cell. `since` is still when
  the wait was first asked and still orders the lists; a wait that was not
  escalated prints as before.
- The control commands refuse a flag they do not take, with
  `unknown flag <flag> for <command>` and exit 2, before any configuration
  is read or anything is done: a misspelt flag, `--help`, `--dry-run`, a
  `--flag=value` word, a lone `--`, another command's flag, and `--key`,
  `--member` or `--by` on a command that takes no decision. Each command
  takes the flags its usage lines show, `--config`, `--json` and
  `--message-id`, and a command that decides also `--key`, `--member`,
  `--by` and `--revision`; `journal` takes them per operation. A flag that
  takes a value no longer takes a word that starts with `--` as its value
  (`--run-id needs a value, not the flag --dry-run`); `-1` is still a value.
  1.0.0 passed over an unknown flag and ran the command.

### Fixed

- An agent granted `fs.read(P)` and `fs.write(P)` for the same path could
  not write there in the Linux sandbox: the host passed P to MXC as both
  read-only and read-write, and Bubblewrap bound it read-only, so a write
  failed with EROFS. The container host, likewise, mounted a read grant
  under a write path read-only over the writable mount, so a write there
  failed. A write grant now covers reading: the Linux, Windows and
  container hosts mount a read grant that is a write path, or lies under
  one, writable, and keep a read grant above a write path read-only, as
  before ([`spec/sandbox.md`](spec/sandbox.md)). An operator's `baseline`
  is not a grant and stays read-only wherever it lies. The policy is
  unchanged.
- A start repeated under a run id, which looked for the run before another
  start of that id wrote it and reached its claim of the working copies only
  after that run had ended, prepared the working copies again. It now finds
  the run when it claims, gives the claim back and returns the run, as any
  repeated start does.
- The `grep` helper of the Windows sandbox went on into a link back to a
  directory it was in until the path grew too long, ended the whole search
  at the first entry it could not stat, and at a file or directory it could
  not read ended with a stack trace and exit 1, the code of no match. It now
  skips a link back into the path, reports an unreadable entry on stderr as
  `grep: <path>: <reason>`, goes on, prints every match and exits 2.
- The memory limit of a lead's sub-program check (N10) holds whatever V8
  heap flag the runtime's Node process carries. The check ran in a worker
  thread, whose limit a `--max-old-space-size`, `--max-heap-size` or
  `--max-semi-space-size` in `NODE_OPTIONS` or on the command line
  replaced without a word. It now runs in a worker process that the runtime
  starts with the limit on its command line and without its own
  `NODE_OPTIONS`, and that reports the limit V8 gives it before it is sent
  anything to check; one with a higher limit checks nothing and stops the
  run for a person (`unbounded_checker`)
  ([`spec/envelope.md`](spec/envelope.md#limits)). A worker whose first
  message states no limit, or whose answer does not read as one, is stopped,
  and nothing it said is used. An answer that reads but does not fit what was
  asked (it names another running program, or lacks the facts of its
  questions) is refused, and the worker is kept.
- A host that changed the input, the limits or the authorizations it had
  handed to `startRun` while the start was under way could have a run of the
  new values under a manifest that names the old ones. A start now works on a
  copy taken before it waits for anything.
- The text `mandate replay`, `shadow-diff`, `test`, `drift`,
  `verify-decision`, `journal verify`, `halt` (`--list` and `--lift` too)
  and `otel export` print of a run escapes control characters, as the
  decision screens do, so that a value from a model or a server cannot steer
  the terminal. `--json` is unchanged, and `journal export` writes the
  journal as it is.
- `mandate key new` on Windows wrote a member's private key with the
  permissions of its folder, so others than the user could read it there. It
  now makes the file accessible to the user alone before the key is written,
  and leaves no key where it cannot (`key_not_private`).

## 1.0.0 - 2026-12-01

The first public release.

### Added

- One implementation of the language: the Rust compiler under `crates/`. It
  checks, compiles, locks and shows programs of languages `mandate/0.1` to
  `mandate/0.7`.
- The `mandate` command for Node runs the Rust command line and the MCP
  server inside a WebAssembly module; the commands that control a run go to
  the runtime, which stays in TypeScript.
- `mandate --version` prints `mandate 1.0.0`, natively and through Node. It
  is the product's version, which `Cargo.toml` states and every
  `package.json` repeats.
- Release files to install from, with `SHA256SUMS` over all of them:
  - `mandate-1.0.0.tgz`, the `mandate` command for Node, installed with
    `npm install -g ./mandate-1.0.0.tgz`. It carries the command line and
    the runtime, which schedules runs itself; the Temporal driver is not in
    it and is used from a checkout of the repository. It does not install
    `@microsoft/mxc-sdk`, which the sandbox hosts on Linux and Windows load
    when they run and which builds native modules when it is installed:
    without it every agent that must run in a sandbox is refused by name.
    Add it with `npm install -g @microsoft/mxc-sdk@1.0.0` (it needs Node 24
    or later).
  - The native `mandate` and `verify-journal` executables for Linux x86-64
    (built on Ubuntu 22.04, glibc 2.35 or later), macOS arm64 and x86-64,
    and Windows x86-64. The native `mandate` checks, compiles and shows
    programs, adds and upgrades their libraries and serves the compiler over
    MCP, but runs nothing: the commands that control a run are the Node
    command's. The macOS executables are not signed with a developer
    certificate or notarized; if macOS refuses one that came through a
    browser, remove its quarantine attribute
    (`xattr -d com.apple.quarantine mandate verify-journal`) or allow it
    under System Settings, Privacy & Security.
- Mandate is not published to npm or crates.io. A package named `mandate` on
  the npm registry is not this project, so `npm update -g` must not be
  relied on for it: new versions come from the releases page.
- [`examples/hello`](examples/hello/): a quickstart that needs no model, no
  API key and no network. Its `run.sh` checks a program with one contract a
  person must approve, runs it, approves it with a signed decision, exports
  the run's journal and verifies it against the journal's key. It then changes
  the run's result in a copy and shows that the check finds the change; the
  check covers what the journal says, not how the file is laid out.

### Changed

- The TypeScript reference compiler is retired. Its last state is the commit
  tagged `ts-reference-final`.
- A start repeated under a run id the caller gave returns the same run; a
  different request under that id is refused with `run_id_taken`, which
  names what differs, and a repeat is held to every check of a first start,
  a halt of its scope and the connectors' tool schemas among them
  ([`spec/runtime.md`](spec/runtime.md#repeating-a-start)).
- The card of a `mandate/0.7` program says that an action idempotent by its
  key is so "within this run": a retried or resumed action is one action, a
  separate run acts again. Cards of earlier language versions are unchanged.

### Fixed

- The egress guard judges an IPv4-translated address (`::ffff:0:0:0/96`) by
  the IPv4 address it carries, as it already did for IPv4-mapped and NAT64
  addresses.

### Not in 1.0

What this release does not do is listed in
[`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md).
