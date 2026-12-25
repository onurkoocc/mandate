# Known limits

What Mandate 1.0 does not do, or has not shown, for a reader who decides
whether to trust it.

## What has been shown

- **No one outside the project has tried it.** The whole path from an empty
  folder to a verified export is run by automated tests.
- **It is not released.** You build it yourself. The formats are drafts until
  the project owner approves them.
- **Windows and macOS.** `ci.yml` builds and tests there, with these gaps.
  - The tests that play a person at a terminal
    ([`signed.rs`](../crates/mandate-app/tests/signed.rs) and
    [`whole.rs`](../crates/mandate-app/tests/whole.rs)) do not run on Windows.
    So the program itself is not tested there where it approves, answers,
    erases, writes a file in a supervised or live run, or goes on after its
    process was killed.
  - Some of what those tests do runs on Linux only: a question whose time is
    over, a death in the middle of a write, and an installed adapter that has
    a secret and ends with its worker.
- **A power cut has not been tried.** Tests end the process at every write and
  sync of the ledger on Linux, not the machine.
- **The tests use made-up files.** A month of 300 invoices is compared with a
  separate answer key
  ([`crates/mandate-proof`](../crates/mandate-proof/README.md)).

## What is not there yet

- **No live call to a model.** `infer_each` runs with recorded answers.
- **No window.** Everything is done in a terminal. `approve`, `decide` and
  `erase` need an interactive one.
- **No scheduler.** `mandate tick` closes questions, goes on with runs and
  erases what is due; your system has to call it.
- **No agents with tools, no connectors to services, no writes to outside
  systems but through an adapter you install.** Their names are reserved
  ([`spec/v1/ir.md`](../spec/v1/ir.md)).
- **No ACS/Rego target and no OpenTelemetry export.** Release 1.0.0 had both.
  They come later as separate packages, not as a part of `mandate`.
- **One computer, one account.** There is one ledger for each account, and no
  way to share a run or a question with another computer.
- **Nothing of the languages 0.1 to 0.8 is read.** Release 1.0.0 reads its own
  programs and journals.

## Keys and approvals

- **A key is a file, and its protection is `software`.** A program of your own
  account can read it and sign as you, or play a terminal. Every card says so.
- **A decision proves that a key signed, not that a person looked.** See
  [`spec/v1/decision.md`](../spec/v1/decision.md).
- **An approval cannot be taken back.** It ends with its time limit or with the
  key's.
- **No separation of duties.** The author of a program may approve it.
- **The approval holds for what a program does, not for where.** The real
  files and folders are shown beside the card and no signature covers them;
  `run --in` and `--out` can name others.
- **In a `test`, every member of the computer may answer every question.**

## The journal

- **Whoever has the key of the ledger can write another history.** It lies on
  the same computer. Only an export kept elsewhere shows the difference.
- **The newest events can be cut off** together with their signatures, and the
  shorter run verifies.
- **Times come from the computer's clock.**
- **The values are not encrypted.** Who can read the data folder can read them.
- **A business key can be guessed after an erasure** by someone who has the
  ledger with its secret.

[`spec/v1/journal.md`](../spec/v1/journal.md) has the whole list.

## Files, adapters and secrets

- **An installed adapter is not isolated.** It runs as you, without your
  environment, but it can read your files and use the network. A process that it
  puts into a session of its own, with `setsid`, outlives it.
- **`test` and `dry_run` start installed adapters** and leave out only the
  writes.
- **On Windows permissions are set once.** A new data folder is made for your
  account alone; nobody checks it later, nor who can read a file with a secret.
- **A write that was cut off is not guessed.** When the computer dies during
  one, a person has to say whether the file is there.
- **An instruction hidden in an invoice** is noted by the reader, but a program
  sees the note only where the language has a field for it.

[`docs/adapters-1.0.md`](adapters-1.0.md) says what each reader refuses or
leaves out.

## The files of a release

- The executables are not signed with a developer certificate, so macOS and
  Windows may refuse or warn about a downloaded one.
- Nothing is on a package registry. A package named `mandate` on npm or
  crates.io is not this project.
