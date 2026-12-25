# The command line of Mandate 1.0

One program does everything on one computer: it checks and locks a program,
binds it to folders and people, shows its card, takes the signature of a
person, runs it, goes on after a crash and exports what happened. It has no
server and calls no model in this release. Until the older `mandate` is gone
its name is `mandate-1`; this page writes `mandate`.

`mandate new FOLDER` makes an example with a README that runs in five
commands. `mandate help` lists the commands.

## From a file to a result

| Step | Command |
|---|---|
| Find problems | `check PROGRAM` |
| Lock it to the readers and writers of this computer | `adapter pin PROGRAM` |
| Make the key of a member, once | `key new NAME` |
| Name the people, files and folders | `bind PROGRAM --role ROLE=MEMBER --in NAME=PATH --out NAME=PATH` |
| Read the card and sign it | `approve PROGRAM --mode supervised` |
| Run it | `run PROGRAM --mode supervised --set NAME=VALUE` |
| Answer what it asks | `waits`, then `decide RUN` |
| Hand over the proof | `export RUN --out FILE --trust FILE` |

A changed program is another package: it is locked, bound and approved again.
`--in` and `--out` of `run` count for that run only.

### Modes

| Mode | Needs | Writes files |
|---|---|---|
| `test`, the usual one | nothing but the inputs; no lock, binding or key | no |
| `dry_run` | a binding | no |
| `supervised` | a binding and an approval; a person approves each file | yes |
| `live` | an approval for `live`, and as many supervised runs that succeeded as the lock asks for, usually 1 | yes |

`test` and `dry_run` show the name of the file that would be written, how many
rows each sheet would have and the first five of them. Every run says how many
rows and files of an input it could not read, and why.

The built-in readers and writers do nothing outside this computer. An adapter
that you have installed yourself really runs in every mode, with its secret:
`test` and `dry_run` leave out the writes, not the reads. A run in
`supervised` or `live` starts it only when the approval is there. The `test`
of a model refuses a program whose installed adapter has a secret or a
destination.

In a `test` every member of this computer may answer every question.

### Parameters

`--set` gives a parameter of the workflow: a date as `2026-12-31`, a month as
`2026-12`, money as `"750.00 TRY"`, `true` or `false`, an enum as the name of
its value, and nothing at all for `None`. A list or a record is written as its
canonical JSON.

## Only a person decides

`approve`, `decide` and `erase` need an interactive terminal. They show the
whole card, page after page, and at its end a number that was not known
before; a decision is a word with that number, such as `yes 4821`. Anything
else decides nothing. There is no option, no pipe and no tool for a model that
approves, declines or answers. `card PROGRAM` shows the card of a program and
signs nothing.

The number stops a mistake and a simple script. It does not stop a program
that runs under your account and plays a terminal, or that reads your key:

- A key is a file that only your account can read. The protection of such a
  key is `software`, and every card says so.
- Whoever can run programs as you can sign as you.
- The real files and folders are shown beside the card, by `card`, `approve`
  and `decide`, but no signature covers them. Whoever has a shell on your
  account can start an approved program with `--in` and `--out` on other files
  and folders. The approval holds for what the program does, not for where.

When a person must be told apart from the programs on the computer, the key
belongs into an authenticator. That is not part of this release.

With more than one member who may decide, `--as MEMBER` says who you are.

A question may have a time limit. When it is over, `decide` refuses as
`expired` and shows no card. `tick` then closes the question, the run fails as
`answer_expired`, and you start it again.

## Erasing

`erase RUN PURPOSE` erases stored values of a run that has ended, for good. The
events stay, so the export still proves what was done. A purpose is one of:

| Purpose | Holds |
|---|---|
| `input` | the parameters it was started with |
| `manifest` | the paths of its files and folders |
| `request` | what readers, the model and people were asked |
| `result` | what readers and the model answered, and the result |
| `params` | what was to be written into files |
| `receipt` | the name, size and digest of written files |
| `detail` | what was found when something failed |
| `subject` | what a check or a person judged |
| `card` | the cards that people were shown |
| `decision_payload` | the answers of people |
| `file` | the digests of written files |
| `tariff` | the prices of the model |

## After a crash

A run goes on where it stopped: `resume RUN`, or `tick` for all of them.
Everything a run has read is kept, so it reads the files as they were when it
started, also when they have changed or are gone.

A file is written whole or not at all, and never over another one: a name that
is taken ends the write as `output_exists`. When the computer died in the very
moment of a write, the run does not guess. It asks, and `decide` first says
whether the file is there and in which folder. You answer `applied`,
`not_applied` or `unknown`.

`tick` also closes questions whose time is over, erases what is past its
retention time and removes copies of inputs that no run needs. Let the
scheduler of your system call it, for example every ten minutes.

## The model

This release makes no live call. A program with `infer_each` runs with
recorded answers, in a `test` with `run --answers FILE` and otherwise with
`bind --answers FILE`:

```json
{"format": "mandate/recorded/1.0",
 "answers": [{"give": "the text the model is given", "answer": {"no": "A-1"}}]}
```

`give` is exactly what the program gives for a row. `answer` is what the model
says, a JSON value or its text; `prompt` may be added when one text is asked
about in two ways. A row without an answer stops the run as
`model_unavailable`. The card names the provider `recorded` and the digest of
the file, so other answers need another approval.

## Secrets

Only an installed adapter can ask for one. `bind --secret
ADAPTER.NAME=env:VARIABLE` or `=file:PATH` says where its value is. Only that
place is stored. The value is read when the adapter starts, given to it alone
and never printed. On Linux and macOS a file that other accounts can read is
refused. On Windows nobody checks that: look at the permissions of the file
yourself.

## Adapters

The readers and writers of [adapters-1.0.md](adapters-1.0.md) are built in.
Their manifests hold the digest of their source, so a release that reads
differently is another version for every program that is locked.

`adapter pin --manifest FILE --program FILE` installs a program of your own in
place of one of them. It speaks MCP over standard input and output as
`spec/v1/lock.md` says, runs without your environment, and ends with the
process that called it, also when that is killed. One limit: a program that the
adapter puts into a session of its own on purpose, with `setsid`, is not found
and lives on. An operation whose `input_schema`
has a member `path` is told where the copy of an input file, or the folder, is.

## The data folder

| | |
|---|---|
| Linux | `$XDG_DATA_HOME/mandate/1.0`, usually `~/.local/share/mandate/1.0` |
| macOS | `~/Library/Application Support/mandate/1.0` |
| Windows | `%LOCALAPPDATA%\mandate\1.0` |
| elsewhere | the folder in `MANDATE_HOME` |

On Linux and macOS it is made for your account alone, and a key or a ledger
that others can read is refused. On Windows a new folder gets such permissions,
but nobody checks them later. It holds the ledger with everything that ran,
the key of the ledger, the keys of the members, the bindings, copies of the
inputs of open runs, installed adapters and the places of the secrets. There
is one ledger for each account. If it is lost while its key is there, no
command makes an empty one in its place: a new one would not know which files
were written. Back up the whole folder while nothing runs.

`settings.json` in it is optional:

| Member | Meaning |
|---|---|
| `answer_within_hours` | how long a question waits; without it, without end |
| `retention_days` | how long the values of an ended run are kept; without it, always |
| `assurance` | `{"retest", "sample_rows", "supervised_runs"}`, the least protection for every program; a program can only be stricter |
| `language` | `en` or `tr`: the words that readers and writers add to files |

`adapter pin` locks a new program with 1 supervised run, no check of
sample rows and `stop` when the model changes, or stricter when `assurance`
says so.

## For programs: `--json` and exit codes

Every command takes `--json` and then prints one line of JSON. A refusal is
`{"error": {"message", "reason"}}`; `explain REASON` tells what it means, what to
do and which rule gives it. A run that failed also has `detail`: the input, the
file, the sheet and the columns, or the folder.
`decide`, `approve` and `erase` still need their terminal.

| Code | Meaning |
|---|---|
| 0 | done; a run has succeeded |
| 1 | the program has problems |
| 2 | the command line is wrong; nothing was done |
| 3 | refused, or left by the person; nothing was done |
| 4 | the run is not over: it waits for a person, or was left for one |
| 5 | the run has ended as failed or cancelled |
| 6 | the ledger, a file or the system failed |
| 7 | a replay came to something else than the journal |

`status` and `waits` end with 0 however the runs stand.

## A model that writes programs

`mandate mcp FOLDER` is an MCP server over standard input and output. A model
can write, check, save and test programs in that folder and start one that is
approved, with the files that a person has bound. It sees the state of runs
and never their data, and learns no name of a bound file or folder: a refusal
gives it the reason and a fixed sentence. See [authoring-1.0.md](authoring-1.0.md).
