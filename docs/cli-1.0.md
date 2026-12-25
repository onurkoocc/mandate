# The command line of Mandate 1.0

One program does everything on one computer: it checks and locks a program,
binds it to folders and people, shows its card, takes the signature of a
person, runs it, goes on after a crash and exports what happened. It has no
server and calls no model in this release.

`mandate new FOLDER` makes an example with a README that runs in five
commands. `mandate help` lists the commands.

## From a file to a result

| Step | Command |
|---|---|
| Find problems | `check PROGRAM` |
| Lock it to the readers and writers of this computer | `adapter pin PROGRAM` |
| Make the ledger, once and only where there is no key store | `ledger new --plain` |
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

Only an installed adapter can ask for one. `bind --secret ADAPTER.NAME=PLACE`
says where its value is, and only that place is stored:

| Place | The value is |
|---|---|
| `vault:NAME` | in the key store of this computer, where `secret set NAME` put it |
| `env:VARIABLE` | in a variable of the environment |
| `file:PATH` | in a file that only your account can read |

`secret set NAME` asks for the value in an interactive terminal and does not
show it. The value is one line; it is no argument, since other programs can see
those. It replaces the value that was there, and it is read back before the
command says that it is stored. To remove one, use the program of your system
that shows the key store; the entry is called `mandate/secret/NAME`.

The value is read when the adapter starts, given to it alone and never printed.
A file that other accounts can read is refused, and the refusal says what to
type to change that.

## The key store

| System | Key store |
|---|---|
| Windows | Credential Manager, for this computer alone |
| Linux | the Secret Service of the desktop, such as GNOME Keyring; its default collection |
| macOS | none yet |

Nothing else is taken in its place. When it does not give what is needed, the
command stops with one of these names, and `explain` tells what to do:

| Name | Meaning |
|---|---|
| `vault_unavailable` | there is none, or it does not answer |
| `vault_locked` | it is locked; a command in a terminal opens its window |
| `vault_entry_locked` | it asks before it gives this entry |
| `vault_denied` | it refused, or somebody said no in its window |
| `vault_bus_refused` | `DBUS_SESSION_BUS_ADDRESS` is not one Unix socket |
| `vault_twice` | it holds the entry more than once |
| `vault_name`, `vault_value` | it cannot hold this name or this value |
| `secret_not_kept`, `payload_key_not_kept` | it took a value and did not give it back |

The key store protects from other accounts, from a copy of the disk and from
whoever finds a backup. It does not protect from a program that runs under your
account.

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

It is made for your account alone. When others can read the folder, a key or
the ledger, it is refused, and so is a folder in `MANDATE_HOME` that was there
before and that others can read. On Windows the permissions are read with
`icacls`; the system and the administrators do not count as others. It holds the ledger with everything that ran,
the key of the ledger, the keys of the members, the bindings, copies of the
inputs of open runs, installed adapters and the places of the secrets. There
is one ledger for each account. If it is lost while its key is there, no
command makes an empty one in its place: a new one would not know which files
were written. Back up the whole folder while nothing runs.

### The ledger is encrypted

The first command that needs the ledger makes it. What the runs read, asked,
answered and wrote is encrypted in it. The key is in the key store of this
computer, as `mandate/ledger/ID`, and nowhere else: Mandate makes no copy of
it. The events, the programs and the bindings in the ledger stay readable, and
so do the other files of the data folder: `inputs/`, `answers/`, `bindings/`,
`ledger.key` and the keys of the members.

- **A backup** of the data folder can be read again only while the key store
  still has the key. Back up the key store too, in the way of your system.
- **When the key is lost**, every command says `payload_key_lost`. `status`
  still shows the runs, and `export` writes a file that verifies and says of
  every value that it is withheld. Nothing new can be written, and nothing
  counts as erased.
- **Where there is no key store**, no ledger is made. `ledger new --plain`
  makes one that is not encrypted: whoever can read the data folder can read
  what is in it. That cannot be changed later.

An export is not encrypted, so that its reader can check it.

### Settings

`settings.json` in the data folder is optional:

| Member | Meaning |
|---|---|
| `answer_within_hours` | how long a question waits; without it, without end |
| `retention_days` | how long the values of an ended run are kept; without it, always |
| `assurance` | `{"retest", "sample_rows", "supervised_runs"}`, the least protection for every program; a program can only be stricter |
| `language` | `en` or `tr`: the words that readers and writers add to files |
| `network` | how a request to a model leaves this computer; see below |

A wrong setting stops every command that needs the ledger, as `settings`.

`network` has these members, all optional:

| Member | Meaning |
|---|---|
| `proxy` | `"http://HOST:PORT"`, a proxy that takes `CONNECT`, without a password; or `"script"` when this computer knows its proxy only from a script (PAC, WPAD), and then nothing is sent, as `proxy_unsupported` |
| `roots` | `[{"digest": "sha256:...", "certificate": "PATH"}]`: certificates that are trusted beside the public ones. The digest is the SHA-256 of the certificate in DER. `certificate` is the whole path of its file, in DER or PEM, for a server that does not send it |
| `private_hosts` | the names of hosts that may have an address of your company's own network |
| `limits` | `reach_seconds` (usually 20) and `answer_seconds` (600), from 1 to 3600; `request_bytes` (1048576) and `answer_bytes` (8388608), from 1024 to 67108864 |

```json
{"network": {"proxy": "http://proxy.example:8080",
             "private_hosts": ["models.example"],
             "limits": {"answer_seconds": 300}}}
```

A proxy in the environment, such as `HTTPS_PROXY`, is not used. A root of your
company means that a device of the company may read what is sent. This release
sends nothing yet: the settings are read and checked, and count from the first
live call to a model.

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
| 6 | the ledger, the key store, a file or the system failed |
| 7 | a replay came to something else than the journal |

`status` and `waits` end with 0 however the runs stand.

## A model that writes programs

`mandate mcp FOLDER` is an MCP server over standard input and output. A model
can write, check, save and test programs in that folder and start one that is
approved, with the files that a person has bound. It sees the state of runs
and never their data, and learns no name of a bound file or folder: a refusal
gives it the reason and a fixed sentence. See [authoring-1.0.md](authoring-1.0.md).
