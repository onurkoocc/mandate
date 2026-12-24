# The languages before 0.8

What the languages `mandate/0.1` to `mandate/0.7` did, as this repository held
it before it kept language 0.8 alone: the conformance cases, the files they
read, the stored results (vectors), and the schemas of the program and the
lock. It is a record. The compiler still reads these languages, and until
it does not, the tests of how it reads them take the cases from here
(for example through `cases_before_0_8` in
`crates/mandate-testkit/src/lib.rs` and in `bridge/test/facade-calls.ts`).
Nothing but tests reads it, and the packages and archives the project builds
for a release do not hold it. The source archives that GitHub makes of a release by itself are
the whole tree, and so hold it.

Every file is a byte-for-byte copy from commit
`4b8d4bfcb95abd2cb77e62852890d97c617a6ea8`. The tag `history/pre-0.8` is
for the last commit whose compiler reads all these versions: it is set before
the change that leaves one version is merged. It has the name of this
directory, so from the root of the repository `git log`, `git show` and
`git diff` refuse the short name as ambiguous. Write it in full:

```sh
git log refs/tags/history/pre-0.8
```

## What is here

The paths are those of the commit, so that `../E1602/types.mdt` or
`../../fixtures/…` in a `case.json` leads to its file here too.

| Directory | Holds |
|---|---|
| `conformance/` | the 555 cases of 0.1 to 0.7, and four more (below) |
| `fixtures/`, `lib/` | the programs, modules, locks and libraries that the cases and the vectors name |
| `spec/` | the JSON Schemas of the program and the lock, up to 0.7 |
| `vectors/` | the stored results for 0.1 to 0.7; `vectors/README.md` says what each file is |

Left out: the cases and the vectors of 0.8 alone, `vectors/tool-digest/` (which
no language version changes), the three cases of text that does not read
(`E0108`, `S02b`, `S11j`), `fixtures/fixbug-target/seed/` and
`fixtures/attention/live/` (a sample project and a kit for a live session).

Also not here, and to be read at commit `4b8d4bfc`, which the history of the
tag contains (a later commit may already have changed them):

- the normative text of the old languages, `spec/*.md`;
- the test data of the Rust crates, under `crates/*/tests/` (`data`, `doors`,
  `front`, `gates`, `json_doors`, `lock` and others). Part of it was recorded
  from the retired TypeScript compiler, so a later tree cannot make it again;
- the recorded states, views and calls of the TypeScript tests:
  `runtime/test/fixtures/upgrade-1.0.0*.json`,
  `runtime/test/fixtures/default-views.json` and `bridge/test/*.json`.

The four more are `S02a` (an unknown version, 0.9) and `E1603c`, `E1609d` and
`E1609e` (programs of 0.8 that read older modules).

## The manifest

`manifest.tsv` has one line for each file but itself, this one and
`.gitattributes`, with these columns, separated by tabs:

- `path`: from this directory; `original`: from the root of the repository, in
  the commit above.
- `sha256` and `size` (bytes) of the file.
- `language`: the version the file declares (`0.1` for Mandate text without a
  header, `lock/0.6` for a lock); for a file of a case that declares none, the
  versions of the case; for a vector or a schema, the versions it is about; `-`
  where there is none.
- `planned`: for a file of a case, what was planned for the case on 2026-12-24.
  `translate`: rewritten in 0.8 in `conformance/`. `corpus`: only here, because
  one version cannot state it (most show an older program meeting a newer
  feature). `delete`: removed from `conformance/`, because another case states
  the same. `corpus+conformance`: the journal cases, here and in
  `conformance/`. `undecided`: the four more. A case that did not translate as
  planned is not marked here.

## Checking it

`bridge/test/history.test.ts` runs with the tests and fails when a file is
changed, missing or not in the manifest, or when the manifest itself is not the
one whose digest the test holds. A deliberate correction of the manifest, of
`planned` too, changes that digest in the same commit. By hand, in this
directory:

```sh
tail -n +2 manifest.tsv | awk -F'\t' '{print $2 "  " $1}' | sha256sum --check --quiet
```

And one file against the commit, from the root of the repository:

```sh
git show 4b8d4bfcb95abd2cb77e62852890d97c617a6ea8:conformance/E1804/case.json | cmp - history/pre-0.8/conformance/E1804/case.json
```

## Running an old program

Release [v1.0.0](https://github.com/onurkoocc/mandate/releases/tag/v1.0.0)
reads 0.1 to 0.7. Its native `mandate` checks and shows programs and
`verify-journal` verifies a run's journal; to run a program, install its
`mandate-1.0.0.tgz` as the release says. These files are those of v1.0.0, except:

- changed since, because they name the versions a compiler reads and 0.8 is now
  one: `conformance/S02h/case.json`, its result in
  `vectors/diagnostics-0.6/conformance-1.json`, `vectors/mcp/apply-patch.json`
  and `vectors/mcp/limits.json`;
- changed since, as documents: `conformance/README.md` and `vectors/README.md`;
- not in v1.0.0: the cases `E1603c`, `E1609d` and `E1609e`, and
  `fixtures/assurance/minimal.mdt` and `shop.mdt`.

A sample, run on 2026-12-24 in this directory with the Linux archive of the
release (sha256 `23879ad6a46ae3aad46d91026079fa5ca71c4bbcb117ee0563f053d1ee3c37dc`,
as its `SHA256SUMS` says), in the container image `node:24-slim` without a
network. Left out: the warnings `MDT-W0601`, the end of the message of
`MDT-E1804`, the JSON report that `verify-journal` prints first, and for `J01`
its last line, "signed through seq 10 by …":

```text
$ mandate --version
mandate 1.0.0
$ mandate check fixtures/fixbug/fixbug.mdt --lock fixtures/fixbug/mandate.lock.json          # 0.2
ok sha256:26fbf016d9a2204b567f367f84eef5ab8cc5193ad04ea2e4f7d6d88ad21cbb5a
$ mandate check fixtures/envelope/migrate-all.mdt --module fixtures/envelope/domain.mdt      # 0.4
ok sha256:7c9c2702362efca6e0a4d861f4c855b845e9c013d0768410e944683d7cc778a4
$ mandate check fixtures/boundary/fetch.mdt --lock fixtures/boundary/mandate.lock.json       # 0.5
ok sha256:781a61284d6508f07ad8381299fad87900978dc773eb3a1081f9d302dfd8ea61
$ mandate check fixtures/attention/reports.mdt                                               # 0.7
ok sha256:e79e046095bb80e89b057fbff333b74f8097e41efe534b153b5e4d01bff84ad4
$ mandate check conformance/E1804/program.mdt --module conformance/E1804/github.mdt          # 0.4 with 0.5; exit 1
conformance/E1804/program.mdt:6:1: error MDT-E1804: GitHubRead, imported from example.github, holds a net.https
capability that allows only some methods, as mandate/0.5 reads it. […]
$ verify-journal conformance/J01/export.json --key conformance/J01/key.pem
verified: run j01, 10 events
$ verify-journal conformance/J02/export.json --key conformance/J02/key.pem                   # exit 1
broken: run j02, 9 events
  chain_broken at seq 6: the event's hash is not the hash of its contents and of the hash before it
```
