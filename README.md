# Mandate

Mandate is a language and a program for office work that is done with an AI
model but must be right. A person describes a job; a model writes the program;
the person reads a card that says what the program may read, write and ask,
and signs it. The program then runs on the person's own computer, with no
server.

- **No row is lost in silence.** Every row of every file is in a named set:
  matched, different, missing, unreadable. A set that is not used must be
  given up in words.
- **Nothing is guessed.** An amount or a date that can be read in two ways is
  refused by name. Amounts are exact.
- **An answer of a model is not a fact.** It cannot be used before a check
  accepts it or a person has answered on its row.
- **Only a person decides.** A signature covers one exact program. A changed
  program needs another.
- **What happened can be checked.** A run leaves a signed journal that another
  program, `verify-journal`, checks from the exported file.

This program compares the e-invoices in a folder with a payment list:

```
workflow MatchInvoices(month: Month) -> Receipt
  owner accounting
  caps [fs.read(invoices), fs.read(payments), fs.write_new(results)]
  budget { time: 10m }
{
  let i = read_efatura(invoices, currency: TRY)
  let p = read_sheet(payments, "Payments", as: Payment)
  let m = match_exact(i.rows, p.rows, left_key: x => x.invoice_no, right_key: x => x.no, accept: SameAmount)
  ...
}
```

The whole of it is in
[`match-invoices.mdt`](crates/mandate-app/src/example/match-invoices.mdt).

## Status

The language is `mandate @ 1.0`. It is not released yet: this tree still
carries the product version 1.0.0, but
[release 1.0.0](https://github.com/onurkoocc/mandate/releases/tag/v1.0.0) is
the older product, with the languages 0.1 to 0.7 and a runtime on Node.
Programs, locks and journals of that release do not work here. The four
formats of 1.0 (program, lock, decision, journal) are drafts until the project
owner approves them.

## Build

There is nothing to download yet. With [rustup](https://rustup.rs/) and a C
compiler:

```sh
rustup toolchain install
cargo build --release --locked -p mandate-app -p verify-journal
```

The programs are `target/release/mandate` and `target/release/verify-journal`.
The commands below need that folder on the `PATH`; in the folder of this
repository:

```sh
export PATH="$PWD/target/release:$PATH"
```

In PowerShell: `$env:Path = "$PWD\target\release;$env:Path"`.

## Quickstart

Every run is kept in a ledger, which is encrypted with a key in the key store of
the computer. macOS and a Linux without a desktop have none that Mandate can
use. There, and only there, make one first that is not encrypted:

```sh
mandate ledger new --plain
```

Then:

```sh
mandate new hello
cd hello
mandate run match-invoices.mdt --set month=2026-07 --in invoices=invoices --in payments=payments.xlsx
```

This is a test: it shows the workbook that would be written and writes
nothing. To write it, make a key, bind the program to its files, read and sign
its card, run it and approve the file, in an interactive terminal:

```sh
mandate key new me
mandate bind match-invoices.mdt --role accounting=me --in invoices=invoices --in payments=payments.xlsx --out results=results
mandate approve match-invoices.mdt --mode supervised
mandate run match-invoices.mdt --mode supervised --set month=2026-07
mandate decide RUN
```

Then hand over the proof, with the name of the run in place of `RUN`:

```sh
mandate export RUN --out run.ndjson --trust trust.json
verify-journal run.ndjson --trust trust.json
```

`mandate mcp FOLDER` lets a model write, check and test programs in a folder.
It has no tool that signs, approves or answers.

## Invariants

Only the product owner changes these.

1. An agent writes and edits programs, but no tool lets it sign, approve or promote; those are a person's, made with their own key ([`spec/mcp.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/mcp.md#07), [`spec/attention.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/attention.md#the-mcp-server)). That key is not always required today. Where the runtime's configuration turns on unsigned mode, in a run of a package whose program and every module packaged with it are written in 0.1 to 0.3, an approval, a decline or an answer at a wait and a raise of the run's limits may be taken unsigned, on the name the caller gives, and a reconciliation may be asked with neither key nor name ([`spec/envelope.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/envelope.md#signed-decisions)). A cancel needs no signature, in either mode and for any package: stopping a run needs nobody's authority. A decision taken unsigned stays unsigned, and where decisions are signed an approval that names no signed decision is not evidence.
2. Authority handed to a sub-agent only narrows: a program cannot create authority and nothing widens a capability ([`spec/core.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/core.md#4-capabilities)).
3. A review alone meets no criterion, and evidence is produced by the verifier, never by the agent ([`spec/core.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/core.md#6-contracts-and-evidence)).
4. An irreversible effect needs a person's approval, and no model or program can authorize an effect ([`spec/core.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/core.md#3-effects), [`spec/core.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/core.md#72-external-effects-prepare--authorize--commit)).
5. A person's approval is a signed decision bound to the hash of the package it was given for, so it does not hold for a changed package; a running run's package changes only by an amendment signed by the envelope's owner ([`spec/attention.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/attention.md#card-approval), [`spec/envelope.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/envelope.md#invariants)). An approval taken on the name the caller gives, as invariant 1 allows, is not signed; a card approval, an amendment and a promotion always are.
6. The system enforces the limits, not the model's cooperation: an unsupported security requirement is never dropped silently, and a host that cannot enforce a sandbox does not start the agent ([`spec/core.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/core.md#8-invariants), [`spec/sandbox.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/sandbox.md#running-agents-in-sandboxes)).
7. A run's journal is tamper-evident, and a verifier that reads only the export and public keys can check it ([`spec/journal.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/journal.md#verification)). One exception holds today: the journal events of a run begun before the chain carry no chain hashes and no anchor covers them ([`spec/journal.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/journal.md#which-runs-are-chained)), so its journal gives no tamper evidence, and the verifier reports it as `unchained`, which says nothing either way. The evidence has other limits, listed in [`spec/journal.md`](https://github.com/onurkoocc/mandate/blob/v1.0.0/spec/journal.md#what-it-proves-and-what-it-does-not).

The links in this list go to the pages of release 1.0.0, for which it was
written. The rules of 1.0 are in [`spec/v1/`](spec/v1/). This version has no
sub-agents, no agent sandbox, no amendments, no promotion and no unsigned
mode; what the list says of them does not apply to it.

## Known limits

[`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) lists them. The ones to know
first:

- No one outside the project has tried it.
- No real model service has been asked yet; the tests use made-up ones.
- A key is a file. A program of your own account can use it.
- A journal is evidence against someone who does not have the key of the
  ledger, not against someone who does.
- An adapter that you install is not isolated from your computer.

## Where to read next

- [`docs/cli-1.0.md`](docs/cli-1.0.md): the commands.
- [`docs/authoring-1.0.md`](docs/authoring-1.0.md): how to write a program,
  also the page that a model is given.
- [`docs/adapters-1.0.md`](docs/adapters-1.0.md): how files are read and
  written.
- [`spec/v1/`](spec/v1/): the rules of the formats, with
  [what proves each](spec/v1/proofs.md).
- [`conformance/run/`](conformance/run/README.md) and
  [`vectors/`](vectors/README.md): what any implementation is held to.
- [`CHANGELOG.md`](CHANGELOG.md): what changed.

## Contributing, security, licence

[`CONTRIBUTING.md`](CONTRIBUTING.md) says how to build and check a change, and
[`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) how people work here. Report a
vulnerability as [`SECURITY.md`](SECURITY.md) says, not in a public issue.
Apache License 2.0; see [`LICENSE`](LICENSE).
