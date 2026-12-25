# Contributing

Thank you for helping. This page says how to build the project, which checks
a change must pass, and what a change must not break. What Mandate is, and
the invariants no change may weaken, are in [`README.md`](README.md). The
rules of the formats are in [`spec/v1/`](spec/v1/). By taking part you agree
to the [code of conduct](CODE_OF_CONDUCT.md). Report a vulnerability as
[`SECURITY.md`](SECURITY.md) says, not as an issue.

## What you need

- **Rust.** Install [rustup](https://rustup.rs/), then run
  `rustup toolchain install` in the repository. It reads
  `rust-toolchain.toml`. SQLite is compiled from source, so a C compiler is
  needed too.
- **Node 24**, for the scripts that check the documents and the vectors. They
  have no dependencies.
- **Docker** (optional), to run the CI jobs on your machine.

## The crates

| Crate | Holds |
|---|---|
| `mandate-runtime` | the values of 1.0, exact numbers, canonical JSON, the library functions |
| `mandate-lang` | the reader, the checks, the printer and the formats of program and lock |
| `mandate-ledger` | the journal, the decisions and the exports, on SQLite |
| `mandate-files` | the readers and writers of files: bytes in, bytes out |
| `mandate-host` | the folders of a run, its adapters and their secrets |
| `mandate-card` | the texts that a person signs |
| `mandate-engine` | runs a program against a ledger |
| `mandate-app` | the program `mandate` |
| `verify-journal` | the program that checks an export; it uses no other crate of Mandate |
| `mandate-conformance`, `mandate-proof`, `mandate-testkit` | tests |

## Checks a pull request must pass

[`ci.yml`](.github/workflows/ci.yml) runs these on every pull request.

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --locked -p mandate-app -p verify-journal
node scripts/hello.mjs target/debug
```

They run on Linux, Windows and macOS. A test that needs what one system lacks
is left out there; [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) names what
Windows and macOS do not test. The checks of the documents, the vectors and the
workflows run on Linux:

```sh
node docker/check.mjs
node vectors/v1/make-a.mjs --check
node vectors/v1/make-b.mjs
node vectors/v1/values/make.mjs --check
node conformance/run/check.mjs
node scripts/rules.mjs
node scripts/faults.mjs
node scripts/links.mjs
```

`supply-chain.yml` adds `osv`, which looks up `Cargo.lock` in the known
advisories, and `zizmor`, which audits the workflows.

The workspace lints in `Cargo.toml` ask for code that cannot panic on
untrusted input: no `unwrap`, no unchecked indexing, no overflowing
arithmetic.

`scripts/docker-ci.sh checks` and `scripts/docker-ci.sh test` run the two jobs
on Linux in a container, on a commit
([`docker/README.md`](docker/README.md)).

## What a change must not break

- **The formats of 1.0.** A program, a lock, a decision and a journal keep
  their meaning. Open an issue before you change a rule of `spec/v1/` or an
  invariant; the maintainer decides.
- **A rule has a proof.** A new or changed rule comes with a vector in
  [`vectors/v1/`](vectors/README.md) or a case in
  [`conformance/run/`](conformance/run/README.md).
  [`spec/v1/proofs.md`](spec/v1/proofs.md) is written by `scripts/rules.mjs`.
- **Stored results do not change without a stated reason.** Say in the pull
  request which file changed and why the new bytes are right.
  `vectors/run-traces/` is frozen.
- **No secrets, and no test values that look like one.** Use a plain word such
  as `"made-up"`. Scanners read every commit of a pull request.
- **A red supply-chain check is not merged past.** Say so in the pull request
  and wait for the maintainer.

## Style

- Everything in the repository is in English, plain and short.
- Rust is formatted by `cargo fmt`. A document states what is, in the present
  tense.

## Commits and pull requests

- **A commit subject says in plain English what behaviour changed.**
- **A pull request names the rule it affects**, links its section, and lists
  the checks you ran with their results. The
  [template](.github/PULL_REQUEST_TEMPLATE.md) asks for this.
- Keep a pull request to one change. Add files to a commit by name.

## Releases

The version is stated once, in `[workspace.package]` of `Cargo.toml`. A
release is a pushed tag `v<version>` on a commit of `main` whose push runs of
`ci` and `supply-chain` succeeded; [`release.yml`](.github/workflows/release.yml)
checks both and builds the files.
