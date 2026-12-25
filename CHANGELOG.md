# Changelog

All notable changes to Mandate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the product's
version follows [Semantic Versioning](https://semver.org/). The product's
version is not the version of the language, which a program names in its first
line (`mandate @ 1.0`).

## Unreleased

The language `mandate @ 1.0` and one program for it, written in Rust, replace
the languages 0.1 to 0.8 and the runtime on Node. Nothing of release 1.0.0 is
carried over: its programs, locks, decisions and journals are not read. They
keep working with that release, which stays published.

### Added

- The language 1.0 for office work: tables, exact amounts, matching with named
  sets, contracts, questions to people and extraction by a model
  ([`spec/v1/ir.md`](spec/v1/ir.md)).
- `mandate`, one program that checks, locks, binds, approves, runs, resumes,
  replays and exports ([`docs/cli-1.0.md`](docs/cli-1.0.md)). It needs no Node
  and no server.
- Readers and writers for CSV, Excel, UBL e-invoices and the text of PDF files
  ([`docs/adapters-1.0.md`](docs/adapters-1.0.md)).
- A lock in two parts: the package, which a signature covers, and the binding
  to the files and people of one computer
  ([`spec/v1/lock.md`](spec/v1/lock.md)).
- Signed decisions and a signed journal of 1.0, and a `verify-journal` that
  reads them ([`spec/v1/decision.md`](spec/v1/decision.md),
  [`spec/v1/journal.md`](spec/v1/journal.md)).
- `mandate mcp`, with which a model writes, checks and tests programs and
  cannot approve them ([`docs/authoring-1.0.md`](docs/authoring-1.0.md)).

### Removed

- The languages 0.1 to 0.8, their compiler, views, libraries and diagnostics,
  and the WebAssembly module.
- The runtime and the command for Node, with what only they had: agents with
  tools and their sandboxes, connectors, live calls to models, the Temporal
  driver, the PostgreSQL store, amendments, promotion, the ACS/Rego target and
  the OpenTelemetry export. [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) says
  which are to come back. The tag `ts-runtime-final` holds that code.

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
- [`examples/hello`](https://github.com/onurkoocc/mandate/blob/v1.0.0/examples/hello/): a quickstart that needs no model, no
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
  ([`spec/runtime.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/runtime.md#repeating-a-start)).
- The card of a `mandate/0.7` program says that an action idempotent by its
  key is so "within this run": a retried or resumed action is one action, a
  separate run acts again. Cards of earlier language versions are unchanged.

### Fixed

- The egress guard judges an IPv4-translated address (`::ffff:0:0:0/96`) by
  the IPv4 address it carries, as it already did for IPv4-mapped and NAT64
  addresses.

### Not in 1.0

What this release does not do is listed in
[`docs/KNOWN-LIMITS.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/docs/KNOWN-LIMITS.md).
