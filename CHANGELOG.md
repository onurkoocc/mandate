# Changelog

All notable changes to Mandate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the product's
version follows [Semantic Versioning](https://semver.org/). The product's
version is not a language version: a program names its language version in
its first line (`mandate @ 0.7`), and languages `mandate/0.1` to
`mandate/0.7` are versioned separately, in [`spec/`](spec/).

## [1.0.0] - 2026-12-01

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
- Release files to install from: `mandate-1.0.0.tgz`, the `mandate` command
  for Node, installed with `npm install -g ./mandate-1.0.0.tgz`; the native
  `mandate` and `verify-journal` executables for Linux x86-64, macOS arm64
  and x86-64, and Windows x86-64; and `SHA256SUMS` over all of them. Nothing
  is published to npm or crates.io.
- [`examples/hello`](examples/hello/): a quickstart that needs no model, no
  API key and no network. Its `run.sh` checks a program with one contract a
  person must approve, runs it, approves it with a signed decision, exports
  the run's journal and verifies it against the journal's key.

### Changed

- The TypeScript reference compiler is retired. Its last state is the commit
  tagged `ts-reference-final`.
- A start repeated under a run id the caller gave returns the same run; a
  different request under that id is refused with `run_id_taken`, which
  names what differs ([`spec/runtime.md`](spec/runtime.md#repeating-a-start)).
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
