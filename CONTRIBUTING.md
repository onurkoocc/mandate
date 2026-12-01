# Contributing

Thank you for helping. This page says how to build the project, which checks
a change must pass, and what a change must not break. What Mandate is, and
the invariants no change may weaken, are in [`README.md`](README.md). The
rules of the language are in [`spec/`](spec/). By taking part you agree to
the [code of conduct](CODE_OF_CONDUCT.md). Report a vulnerability as
[`SECURITY.md`](SECURITY.md) says, not as an issue.

## Prerequisites

- **Node.** The versions in `engines.node` of `package.json`. CI runs 22 and
  24.
- **Rust.** Install [rustup](https://rustup.rs/), then run
  `rustup toolchain install` in the repository. It reads
  `rust-toolchain.toml` and installs the pinned toolchain with `rustfmt`,
  `clippy` and the `wasm32-wasip1` target.
- **Docker** (optional). It runs CI jobs on your machine, see below.

## Build

```sh
npm ci --ignore-scripts
npm run build
npm run build:wasm
```

`npm run build` builds the TypeScript workspaces. `npm run build:wasm`
builds the Rust compiler as the WebAssembly module that the bridge and the
runtime call; the tests of both need it. Then `node bridge/dist/cli.js` is the
Node `mandate` command: it runs the Rust command line inside that module and
hands the commands that control a run to the runtime.

The product's version, `1.0.0` today, is stated once, in `[workspace.package]`
of `Cargo.toml`. `node scripts/version.mjs` prints it and fails, naming each
file, when a `package.json`, `package-lock.json` or `Cargo.lock` states
another. A release is a pushed tag `v<version>`, whose files
(`.github/workflows/release.yml`) are built from that commit; the tag must be
`v` plus the version every file states. Push the tag only on a commit of
`main` whose push runs of `ci` and `supply-chain` have both completed
successfully: the release workflow checks both and stops otherwise, and can be
run again once they are green. If it fails after it has made a draft release,
delete that draft before running it again. The product's version is not a
language version: languages `mandate/0.1` to `mandate/0.7` are versioned
separately, in [`spec/`](spec/).

## Checks a pull request must pass

CI runs these on every pull request. Run them before you push.

```sh
npm run typecheck
npm test
node scripts/version.mjs
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

- `npm test` runs the vitest suites of every workspace. The runtime tests use
  an in-process PostgreSQL (PGlite). CI also runs them against a PostgreSQL
  server: set `MANDATE_TEST_DATABASE_URL` to a database to do the same. A
  runtime test that times out while the machine is busy is rerun alone once
  before it counts as a failure. `npm test -w bridge` runs the bridge's
  tests, among them `cli-replay.test.ts` (the Node command against the stored
  outputs), `mcp-replay.test.ts` (the recorded MCP conversations through
  `mandate mcp`) and `session.test.ts` (the host that runs the Rust command
  line in the module); they need the module built by `npm run build:wasm`.
- Clippy covers the test files too. The workspace lints in `Cargo.toml` ask
  for code that cannot panic on untrusted input: no `unwrap`, no unchecked
  indexing, no overflowing arithmetic.
- If your machine does not run freshly built native test programs, run a
  crate's tests under Node's WASI:
  `node scripts/wasi-test.mjs -p mandate-ir`. Tests that start processes
  (`verify-journal`, `mandate-cli`) need a native run.
- Conformance cases are run by the Rust tests and by the journal tests:

  ```sh
  cargo test -p mandate-testkit --test conformance -- --nocapture
  cargo test -p verify-journal --test conformance
  (cd runtime && npx vitest run test/journal-cases.test.ts)
  ```

  [`conformance/README.md`](conformance/README.md) describes a case.
- Two more checks run in CI on every pull request, from
  `.github/workflows/supply-chain.yml`: `osv`, which scans `package-lock.json`
  and `Cargo.lock` for known advisories, and `zizmor`, which audits the
  workflows. Other CI jobs run the sandbox tests on Linux and Windows.

## Run a CI job locally in Docker

`scripts/docker-ci.sh` runs a job of `.github/workflows/ci.yml` in a
container, on a commit:

```sh
scripts/docker-ci.sh rust [<commit>]
scripts/docker-ci.sh test [<commit>]
scripts/docker-ci.sh sandbox [<commit>]
scripts/docker-ci.sh quickstart [<commit>]
scripts/docker-ci.sh quick [<commit>] -- <command...>
```

Run it from a shell on Linux, or from Git Bash on Windows, with Docker
running. The commit defaults to `HEAD`. It tests that commit, not your
working tree, so commit first. Nothing of your machine is mounted into the
container. The `quickstart` job packs the release tarball, installs it and
runs [`examples/hello`](examples/hello/) from the installed copy.
[`docker/README.md`](docker/README.md) has the details.

## What a change must not break

- **Stored outputs do not change without a stated reason.** The files under
  [`vectors/`](vectors/) are the exact bytes the implementation gives.
  Another implementation is held to them. If your change must alter one,
  say which file and why the new bytes are right, in the pull request.
  [`vectors/README.md`](vectors/README.md) says what each file holds.
- **Existing language versions keep their behaviour.** A program of 0.1 to
  0.7 compiles and runs as before. A rule that changes meaning needs a new
  language version, and a version gate for the new behaviour.
- **A new diagnostic gets a conformance case.** Add `conformance/<id>/` with
  a `case.json` that names the specification section and the expected
  diagnostics, and list the code in
  [`spec/diagnostics.md`](spec/diagnostics.md).
- **The specification changes with the behaviour.** The pages in `spec/` are
  normative. A change to a rule changes its page in the same pull request.
- **No secrets, and no credential-shaped test values.** A test value that
  stands in for a credential is a plain word such as `"made-up"`. Secret
  scanners read every commit of a pull request, and a later fix does not
  clear a finding.
- **A red supply-chain check is not merged past.** If `osv` or `zizmor`
  fails, say so in the pull request and wait for the maintainer.

## Style

- Everything that enters the repository is in English: code, comments,
  specification, commit messages and pull request text.
- TypeScript: two-space indentation, camelCase functions, PascalCase types,
  `.js` on relative imports. Tests are `<workspace>/test/<behaviour>.test.ts`.
- Rust: snake_case functions and modules, formatted by `cargo fmt`.
- A document states what is, in the present tense.

## Commits and pull requests

- **A commit subject says in plain English what behaviour changed**, and
  names the diagnostic or the language version where that helps. For
  example: "Refuse a restart count above five in language 0.7 (E0713)".
- **A pull request explains the rule or behaviour it affects**, links the
  specification section, and lists the checks you ran and the result of
  each. If a check failed for a reason outside your change, say which. The
  [template](.github/PULL_REQUEST_TEMPLATE.md) asks for this.
- Keep a pull request to one change. Add files to a commit by name, not with
  `git add -A`.
- Open an issue first for a change to the language or to an invariant. The
  maintainer decides those.
