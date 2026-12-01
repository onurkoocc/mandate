# Mandate

Mandate is a language in which a person states what an AI agent may do and
what counts as proof. A compiler and a runtime enforce it. Agents write and
edit programs; people review them through generated views; the compiler
checks capabilities, effects, budgets, contracts and delegation before
anything runs.

## What it is, and why

Agents now act on real systems: they open pull requests, change customer
records, spend money. They work faster and at a larger volume than any
person can review. Most agent frameworks describe what an agent does. Few
can show, before the first token is spent, what it is allowed to do.

Mandate moves the person's part to a scale a person can keep. The person
writes and signs what they want, what they allow and what counts as proof,
in a few lines they can read. The system enforces that statement
independently of the agent's skill, and the result is checked by something
other than the agent. In short:

- Every write, command, network target and model call is declared, and
  budgets are reserved up front.
- Acceptance criteria are met by evidence bound to the exact bytes it
  checked, never by an agent's statement.
- People take part as typed steps with a role and a deadline; a missed
  deadline escalates, it never passes.
- Restricted data cannot reach a model that may not receive it (with one known
  exception, in languages 0.3 to 0.5; see Known limits).
- A journal and reconciliation of unknown outcomes replace blind retries.

A whole program, from [`examples/hello`](examples/hello/), that sends a
greeting only after a person has approved it:

```
mandate @ 0.7

module hello @ 0.1

use std.{human}

role reviewer "Reviewer"

type Greeting = { text: Text }

/// What must hold before a greeting goes out.
contract Approved(g: Greeting) {
  accept approved "The reviewer approved the greeting"
    by human.approve(role: reviewer, deadline: 1h)
}

/// Sends a greeting once the reviewer has approved it.
workflow Greet(g: Greeting) -> Text
  caps   []
  budget { time: 1h }
{
  let approved = verify g against Approved(g)
  "sent"
}
```

The workflow may touch nothing (`caps []`) and has an hour. It returns
`"sent"` only after the contract is met, and the contract is met only by the
signed approval of someone who holds the role `reviewer`. The program names a
role; a separate file, the lock, says which person holds it and with which
key.

The design target is one person, one agent, one job: the person delegates a
job to their own agent, understands from the card (a generated page of what
the program may touch, spend and ask) what authority they gave, and verifies
the result with evidence bound to the same contract.

## Install

Releases are made from a pushed tag. Each has these files, and nothing is
published to a registry:

- `mandate-1.0.0.tgz`: the `mandate` command for Node, with the runtime. This
  is the one that runs programs.
- `mandate-<version>-<target>.tar.gz` (Linux and macOS) and
  `mandate-<version>-<target>.zip` (Windows): the native `mandate` and
  `verify-journal` executables, for Linux x86-64, macOS arm64 and x86-64, and
  Windows x86-64 (the Linux ones are built on Ubuntu 22.04: glibc 2.35 or
  later). The native `mandate` checks, compiles and shows programs
  and serves the compiler over MCP, but runs nothing. `verify-journal` checks
  an exported run journal from the file and public keys alone.
- `SHA256SUMS`: the SHA-256 of each file above.

Download the files you want and `SHA256SUMS` from the release, and check them
(with GNU coreutils; elsewhere compare the digests by hand):

```
sha256sum --ignore-missing -c SHA256SUMS
```

Install the Node command with Node 22.23.4 or later 22, 24.22.1 or later 24,
or 26.12.1 or later:

```
npm install -g ./mandate-1.0.0.tgz
mandate --version
```

`mandate --version` prints `mandate 1.0.0`. An agent that must run in a sandbox
needs `@microsoft/mxc-sdk`, which the package does not install (it builds
native modules, needs Node 24 or later, and on Linux can need Python and a C++
compiler); without it such an agent is refused by name, and programs without
one, like the example below, are not affected. Add it with
`npm install -g @microsoft/mxc-sdk@1.0.0`. The package is not on the npm
registry, so a package named `mandate` there is not this project, and
`npm update -g` does not update it: a new version is a new release, installed
the same way. The macOS executables are not signed or notarized; the
[changelog](CHANGELOG.md) says what to do if macOS refuses one.

## Quickstart

[`examples/hello`](examples/hello/) needs no model, no API key and no network.
To run all of it at once, with a check of each result, use its `run.sh`: from
a checkout, `sh examples/hello/run.sh`; from the installed package,
`sh "$(npm root -g)/mandate/examples/hello/run.sh"`. Either works in a new
directory (or one you name as its argument). By hand, in a new directory that
holds `hello.mdt`, `lock.template.json` and `mandate.runtime.json` from the
example, these are its `mandate` commands:

- `mandate check hello.mdt`: compiles the program; prints `ok` and its hash, or the diagnostics.
- `mandate key new --out people/ana.key`: makes the reviewer's key; the lock names its id and the runtime trusts its public half.
- `mandate view hello.mdt --card --lock hello.lock.json`: shows what the program does, can touch, spends and asks.
- `mandate run hello.mdt --workflow Greet --input '{"g":{"text":"Hello, world"}}' --lock hello.lock.json --run-id hello-1`: starts a run, which stops at once and waits for the reviewer.
- `mandate status hello-1`: shows who it waits for and at which revision.
- `mandate approve hello-1 --revision 2 --key people/ana.key`: the reviewer's signed decision; the run succeeds with `"sent"`.
- `mandate journal key --out anchor.pem`: the public key the journal's anchors are signed with.
- `mandate journal export hello-1 --out export.json`: the run's journal as one file.
- `mandate journal verify export.json --key anchor.pem`: checks the chain and the signatures from the two files alone.

`run.sh` also does two steps that are not `mandate` commands: it copies the
public key file `<key id>.pem` into `.mandate/decision-keys/`, and writes
`hello.lock.json` from `lock.template.json` with the key id. The
[tutorial](docs/TUTORIAL.md) shows both, and walks through these steps with
their real output.

Change the run's result in `export.json` (`run.sh` changes `sent` to `Sent`)
and the check fails with `chain_broken`. The check covers what the journal
says, not how the file is laid out: added white space does not change its
result.

## Status

Languages `mandate/0.1` to `mandate/0.7` are implemented by one compiler,
written in Rust (`crates/`), with a runtime in TypeScript (`runtime/`) that
runs the programs, asks people for their decisions and keeps a signed
journal. The product's version, `1.0.0`, is numbered separately from the
language versions: a program names its language in its first line
(`mandate @ 0.7`), and a language version changes only when its contract
does. [`docs/REFERENCE.md`](docs/REFERENCE.md#status) says what each version
delivers.

## Invariants

Only the product owner changes these.

1. An agent writes and edits programs, but no tool lets it sign, approve or promote; those are a person's, made with their own key ([`spec/mcp.md`](spec/mcp.md#07), [`spec/attention.md`](spec/attention.md#the-mcp-server)). That key is not always required today. Where the runtime's configuration turns on unsigned mode, in a run of a package whose program and every module packaged with it are written in 0.1 to 0.3, an approval, a decline or an answer at a wait and a raise of the run's limits may be taken unsigned, on the name the caller gives, and a reconciliation may be asked with neither key nor name ([`spec/envelope.md`](spec/envelope.md#signed-decisions)). A cancel needs no signature, in either mode and for any package: stopping a run needs nobody's authority. A decision taken unsigned stays unsigned, and where decisions are signed an approval that names no signed decision is not evidence.
2. Authority handed to a sub-agent only narrows: a program cannot create authority and nothing widens a capability ([`spec/core.md`](spec/core.md#4-capabilities)).
3. A review alone meets no criterion, and evidence is produced by the verifier, never by the agent ([`spec/core.md`](spec/core.md#6-contracts-and-evidence)).
4. An irreversible effect needs a person's approval, and no model or program can authorize an effect ([`spec/core.md`](spec/core.md#3-effects), [`spec/core.md`](spec/core.md#72-external-effects-prepare--authorize--commit)).
5. A person's approval is a signed decision bound to the hash of the package it was given for, so it does not hold for a changed package; a running run's package changes only by an amendment signed by the envelope's owner ([`spec/attention.md`](spec/attention.md#card-approval), [`spec/envelope.md`](spec/envelope.md#invariants)). An approval taken on the name the caller gives, as invariant 1 allows, is not signed; a card approval, an amendment and a promotion always are.
6. The system enforces the limits, not the model's cooperation: an unsupported security requirement is never dropped silently, and a host that cannot enforce a sandbox does not start the agent ([`spec/core.md`](spec/core.md#8-invariants), [`spec/sandbox.md`](spec/sandbox.md#running-agents-in-sandboxes)).
7. A run's journal is tamper-evident, and a verifier that reads only the export and public keys can check it ([`spec/journal.md`](spec/journal.md#verification)). One exception holds today: the journal events of a run begun before the chain carry no chain hashes and no anchor covers them ([`spec/journal.md`](spec/journal.md#which-runs-are-chained)), so its journal gives no tamper evidence, and the verifier reports it as `unchained`, which says nothing either way. The evidence has other limits, listed in [`spec/journal.md`](spec/journal.md#what-it-proves-and-what-it-does-not).

## Known limits

[`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) lists them all, each with what
you can do about it. The ones to know first:

- No one outside the project has tried it, and the live session of its last
  language version is recorded in part.
- The runtime is TypeScript on Node, which the native executables do not
  contain: only the Node command runs programs.
- The systems a run touches are simulated in the tests, not real ones.
- A run's journal is evidence against someone who cannot write the signing
  key, not against someone who can.
- There is no server, no separation of duties between the author of a
  program and its approver, and reading a run's state is not authenticated.
- Nothing is on a registry, the tarball has no Temporal driver and does not
  install the SDK that sandboxed agents need, and the macOS executables are
  unsigned.

## After 1.0

These are ideas, not promises, and none has a date:

- Port the runtime to Rust, so that the native `mandate` runs programs too.
- A trial by people outside the project.
- Close the known limits above and the others on the page.
- One implementation of the checks on library names, versions and paths. The
  bridge still repeats the Rust checks in TypeScript (`bridge/src/libraries.ts`)
  when it reads a libraries directory; they should call the Rust ones.
- Registries for the packages and the executables, signed executables, and
  transitive dependencies pinned in the tarball.

## Where to read next

- [`docs/TUTORIAL.md`](docs/TUTORIAL.md): the quickstart, step by step, in
  fifteen minutes.
- [`docs/REFERENCE.md`](docs/REFERENCE.md): the commands, the repository and
  the runtime's files.
- [`spec/`](spec/): the normative language and runtime specification.
- [`conformance/`](conformance/): language-independent rules, one case per
  rule. [`vectors/`](vectors/): stored expected outputs.
- [`CHANGELOG.md`](CHANGELOG.md): what each release changed.

## Contributing, security, licence

[`CONTRIBUTING.md`](CONTRIBUTING.md) says how to build and check a change, and
[`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) how people work here. Report a
vulnerability as [`SECURITY.md`](SECURITY.md) says, not in a public issue.
Apache License 2.0; see [`LICENSE`](LICENSE).
