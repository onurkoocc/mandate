# hello

A program that sends a greeting only after a person has approved it. It shows what Mandate is for: the program states
what must hold before its work counts, the runtime stops and asks the person named for it, the person's decision is
signed with their own key, and every step goes into a journal that anyone can verify from the file and a public key.

It needs no model, no API key and no network.

## The files

- `hello.mdt`: the program, in language `mandate/0.7`. The contract `Approved` has one criterion, met only by the
  approval of someone who holds the role `reviewer`. The workflow `Greet` verifies its input against that contract and
  returns `"sent"`. It has no capabilities (`caps []`): it may touch nothing.
- `lock.template.json`: the lock, which binds the program's roles to people and people to their keys. `KEY_ID` is
  replaced with the reviewer's key id once her key exists.
- `mandate.runtime.json`: the runtime's configuration. Its database is a PGlite directory, `.mandate/db`; the
  runtime keeps everything else in `.mandate/` too.
- `run.sh`: every command below, in order, with a check of each result.

## Run it

    sh run.sh            # in a new temporary directory
    sh run.sh hello-run  # or in a directory you name

The directory you name must be new or empty: `run.sh` stops with exit status 2 and touches nothing when it holds
anything, such as the files of an earlier run.

## The commands

Each command is run in the directory that holds the files, which is where `mandate.runtime.json` is read from.

    mandate --version

The version of the installed command.

    mandate check hello.mdt

Compiles the program and prints `ok` and its hash, or the diagnostics that stop it.

    mandate key new --out people/ana.key

Makes a key for Ana, the reviewer. The private half stays in `people/ana.key`; the public half is written beside it as
`<key id>.pem`. The script copies that public file into `.mandate/decision-keys/`, the keys the runtime trusts, and
writes `hello.lock.json` from the template with Ana's key id.

    mandate view hello.mdt --card --lock hello.lock.json

The program's card: what it does, what it can touch, the most it spends and whom it asks, here Ana as `reviewer`.

    mandate run hello.mdt --workflow Greet --input '{"g":{"text":"Hello, world"}}' --lock hello.lock.json --run-id hello-1

Starts a run. It stops at once: the contract needs the reviewer's approval.

    mandate status hello-1

Shows that the run waits for the reviewer, the digest of what she is asked to approve, and its revision.

    mandate approve hello-1 --revision 2 --key people/ana.key

Ana approves what she was shown at that revision, signed with her key. The run goes on and succeeds with `"sent"`. The
script reads the revision from `status` rather than assuming it.

    mandate journal key --out anchor.pem
    mandate journal export hello-1 --out export.json
    mandate journal verify export.json --key anchor.pem

The public key the runtime signs its journal anchors with, the run's journal as one file, and the check of that file:
every event's hash chain and every signed anchor. The check needs nothing but the two files.

The script ends by changing the run's result in a copy of the export (`sent` to `Sent`, one byte) and verifying the
copy: it is refused with `chain_broken`. The check covers what the journal says, not how the file is laid out: added
white space does not change its result. The same export can be checked by `verify-journal`, the separate verifier of the release's native
files: `verify-journal export.json --key anchor.pem`.
