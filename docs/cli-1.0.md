# The command line of Mandate 1.0

One program does everything on one computer: it checks and locks a program,
binds it to folders and people, shows its card, takes the signature of a
person, runs it, goes on after a crash and exports what happened. It has no
server. It asks a model only when a program has a step for one, and only the
model that a person bound.

`mandate new FOLDER` makes an example with a README that runs in five
commands. `new --pattern NAME FOLDER` makes a program to start from, with
made-up files; `NAME` is `invoice-payment`, `two-tables` or `question-list`.
`mandate help` lists the commands.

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
| Ask where a row comes from | `why RUN --row N` |
| Hand over the proof | `export RUN --out FILE --trust FILE` |

A changed program is another package: it is locked, bound and approved again.
`--in` and `--out` of `run` count for that run only.

### Why a row is there

`why RUN --row N` says of one row of a written file which rows of which input
it comes from, which rules it was held to, what people said about it and what
was not read. `N` is the number of the row in the spreadsheet, where the names
of the columns are row 1. `--file NAME` and `--sheet NAME` choose when the run
wrote more than one. It works in every mode, calls nothing and shows data of
the run, so no tool of a model has it. That a row was accepted by rules and that
no person looked at it is said only when every rule about it or a part of it held,
and nobody was asked about it, about a part of it, or a question that names no
row. When no rule about this row alone looked at all that it comes from, that is said.
A rule that did not hold is named. A rule or a question over more than this
row, such as a contract over the whole table, is shown and said to be one.

### Modes

| Mode | Needs | Writes files |
|---|---|---|
| `test`, the usual one | the inputs and the ledger, which the first command makes where there is a key store; no lock, binding or key of a member | no |
| `dry_run` | a binding | no |
| `test` and `dry_run` with a model that data may leave this computer for | besides, an approval of this program with this binding, for any mode | no |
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

A `test` of a program that is bound to a model asks that model, also without
`--answers`; with `--answers FILE` it asks none.

In a `test` every member of this computer may answer every question. That does
not hold when the test asks a model that is bound: then the real roles count,
as they do for the approval.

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
`expired` and shows no card. `tick` or `resume RUN` then closes the question, the run
fails as `answer_expired`, and you start it again.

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

A run goes on where it stopped: `resume RUN`, or `tick` for all of them. `tick`
says what came of each run. When it may not take one up, or one breaks off on
the way, it names that run and why, does the rest and ends with 4, or with 6 or 7
when that is the reason. When it cannot come to its end itself, for example
because the disk is full, it says so after the runs.
Everything a run has read is kept, so it reads the files as they were when it
started, also when they have changed or are gone.

A file is written whole or not at all, and never over another one: a name that
is taken ends the write as `output_exists`. When the computer died in the very
moment of a write, the run does not guess. It asks, and `decide` first says
whether the file is there and in which folder. You answer `applied`,
`not_applied` or `unknown`.

### A halt

`halt` stops everything until `lift`. A run that is at work ends as `cancelled`
before its next send, or waits for a person when nobody knows whether a file was
written. A run that waits stays as it is: `decide`, `resume` and `reconcile` are
refused as `halted`. `tick` says that everything is halted: it takes up no run and
closes no question. Values that are past their retention time are erased also
then. `cancel RUN` works during a halt.

When `cancel RUN` could not end the run, because `settings.json` was wrong or the
key store was locked, the run is only asked to stop. `status` and `waits` say so;
run `cancel RUN` again after that is mended.

### Time passes

`tick` also closes questions whose time is over, erases what is past its
retention time, says of how many runs, and removes copies of inputs that no run
needs. Let the
scheduler of your system call it, for example every ten minutes.

## The model

A program with `infer_each` needs a model, or a file with recorded answers. A
person binds it:

```
mandate secret set claude
mandate bind notes.mdt --role owner=me --in notes=notes --out results=results \
  --model anthropic/claude-haiku-5-5 --secret model.anthropic=vault:claude
```

| Option of `bind` | Meaning |
|---|---|
| `--model PROVIDER/MODEL` | the providers are `anthropic`, `openai`, `gemini`, `kimi`, `deepseek`, `qwen`, `muse`, and on this computer `ollama` and `lmstudio` |
| `--endpoint ADDRESS` | the address, which is also the region. It is needed where a provider has more than one; the refusal lists them |
| `--country CC` | where the data is kept, as your contract says. It is needed, and taken, only where the pages of the provider do not say |
| `--effort EFFORT` | how hard the model works; without it, the usual effort of the service |
| `--max-output TOKENS` | the most tokens of one answer, usually 4096 |
| `--secret model.PROVIDER=PLACE` | where the key is; see [Secrets](#secrets) |

Each but the last also takes `STEP=` before the value, for one step of the
program: `--model again=ollama/small:1`. `STEP` is the name that `let` gives
to the `infer_each`. The step has all of its own: the usual address, effort and
length are not taken over. At least one step has to be left to `--model`
without a name.

### The exam of a model

No model is bound or asked before it passed an exam on this computer. A person
puts it to the model, in a terminal:

```
mandate qualify ollama/small:1
mandate qualify anthropic/claude-haiku-5-5 --secret model.anthropic=vault:claude \
  --limit "5.00 USD"
```

The questions are made up and come with this program: 12 about what every model
has to do, and 60 invoices. No document of yours is sent, so neither
`model_classes` nor an approval is needed. The screen shows where the questions
go and what they can cost, and asks for a `yes` with a number. There are 72
requests as a rule. A service that is busy is asked again, and more than 432
are never sent. A service that is not on this computer needs `--limit`; without
it the refusal says the most that the exam can cost.

`--endpoint`, `--effort`, `--max-output` and `--country` mean the same as for
`bind`. The exam counts only for the model that is bound with the same ones, and
for a model without a name for its version only 30 days. `bind` takes the
version that sat the exam where the service names one.

`qualify` ends with 0 when the model passed and with 5 when it did not, or when the
exam came to no result. An exam without a result is counted and may have cost
something. When the model did not pass, it
names each fault, and `explain NAME` says what to do. `bind` and `run` refuse a
model without a passed exam as `model_not_qualified`, in every mode. So do
`resume`, `decide`, `reconcile` and `tick` for a run that began before: a newer
exam may have failed, or the old one no longer counts. The run stays as it is
and goes on after a passed exam; `cancel` always works, and `tick` and `resume`
still close a question whose time is over. How often a
model failed before it passed, and how many exams came to no result, is said by
`bind`, by `run` and beside the card: whoever tries often enough passes by luck.

### What has to be there before data leaves

1. **The settings let the class go there.** A program says up to which class it
   gives data to a model, such as `model.infer(max_class: confidential)`.
   `model_classes` in `settings.json` says up to which class each provider may
   get data. Nothing is allowed until a person writes it. It is looked at when
   the program is bound, when a run starts and before each request.
2. **A person read where the data goes.** `bind` shows the company, the
   country, the address and what the pages of the service say about training
   and keeping, in a terminal, and asks for a `yes` with a number.
3. **A person signed the card.** It shows each step's model, address, company,
   country, effort, length and the name of its secret. Without an approval of
   exactly this program with exactly this binding nothing is sent in any mode,
   not even to count tokens: `egress_not_approved`. Another model, address or
   program needs another approval. A new price does not. The member who signed
must still have the key and the role before each request. The journal names the
approval that each request rests on.

A run that is refused by the service or the network waits as
`attention_required` and names the reason; `resume` goes on after it is mended.
`cancel RUN` in another terminal also ends a run that waits for a busy service.

A run keeps the binding that it started with. After `bind` with another model an
older run sends nothing more to a model that data leaves for. End it with
`cancel RUN` and start a new one. The same holds when only another binding helps,
as after `model_changed` or `model_redirected`.

### Models on this computer

- **Ollama.** `--model ollama/NAME` asks the Ollama at
  `http://localhost:11434/v1`, or at the port in `--endpoint`. `bind` reads the
  digest of the model there and binds it; another digest is another model. No
  setting and no approval is needed for `test` and `dry_run`, because before and
  after each answer the list of Ollama has to say that the model is here. A
  model that Ollama hands on to its cloud is refused, as `model_not_local`.

  The exam holds one page of about 40,000 tokens. Ollama gives a model far less
  by itself: 4096 tokens on a computer without a large graphics card. Start it
  with `OLLAMA_CONTEXT_LENGTH=65536`, which needs more memory. Without a graphics
  card that one answer can take longer than the usual 600 seconds: set
  `answer_seconds`, under `limits` of [`network`](#settings), to 3600 before
  `mandate qualify`. On one such computer it took 758 seconds.
  `OLLAMA_NO_CLOUD=1` keeps Ollama itself from asking its cloud.
- **LM Studio.** Nobody can see from outside whether it runs the model here or
  hands the question to another computer. So it needs all that a service
  outside needs: the class, the person and the approval. An Ollama that is bound
  under this name is refused.

### What it costs

The limit `spend` of a program is kept with the prices of a table that is part
of the release. A run writes the prices that it counts with into its journal
and keeps them to its end. When the table is more than 45 days old, `bind`,
`card`, `approve` and `run` say so.

The prices are in dollars. For a limit in `TRY` give the lira for one dollar,
at most seven days old:

```
mandate rate 43.10 --day 2026-12-25 --from "TCMB 2026/245"
mandate rate today.xml
```

The second form reads a bulletin of the Turkish central bank that you saved;
Mandate does not fetch it. Write the lira with a point, `43.10` and not `43,10`.
5% are added for the rate of the day on which you
pay. The limit is an estimate: the service sends its bill in dollars, and it
alone counts. For another currency than `USD` and `TRY` a run with a service
outside does not start.

### Recorded answers

`run --answers FILE` in a `test`, and `bind --answers FILE` otherwise, ask no
model:

```json
{"format": "mandate/recorded/1.0",
 "answers": [{"give": "the text the model is given", "answer": {"no": "A-1"}}]}
```

`give` is exactly what the program gives for a row. `answer` is what the model
says, a JSON value or its text; `prompt` may be added when one text is asked
about in two ways. A row without an answer stops the run as
`model_unavailable`. The card says that the answers come from a file and shows
its digest, so other answers need another approval.

## A month that people have finished

`rehearse` does a month again of which people have finished the table, and
shows how the result lies beside theirs:

```
mandate rehearse office.mdt --key finished.xlsx --map map.json --set month=2026-07
```

- The run is a `test` in a process of its own. It is not told that there is a
  finished table or where it is. A table that lies among the inputs, or of which
  a copy with the same bytes does under any name, is refused as `key_in_input`
  before the run starts. It is compared after the run has ended.
- `--in`, `--set` and `--answers` mean the same as for `run`. When a program
  writes more than one file, `--output` says which is compared: the name of the
  output, of the file, or `OUTPUT/FILE`. The month remembers it. The other files
  are not compared.
- When the run asks a person, answer it with `decide RUN`, and then lay it
  beside the table:
  `rehearse PROGRAM --key FILE --map FILE --run RUN`, without `--set`, `--in` and
  `--answers`. The screen shows the whole command, as `sh` or, on Windows,
  PowerShell takes it.
- When the run has succeeded and cannot be compared, for example because the map
  names a wrong column, the command ends with 5 and names the run. Mend the map
  and give the command with `--run RUN` that it shows: the model is not asked
  again.
- When the process of the run is cut off, the command ends with 6 and names the
  run that it had started, if any, and the way on.
- When you leave before you have said `yes`, the command ends with 4 and names the
  run and the command that shows it again. That asks no model either.
- What differs is shown only in a terminal. Without one, and with `--json`,
  there are only numbers, and the command ends with 4. No tool of a model that
  writes programs can rehearse or read a difference.

The person reads the map once, the numbers, each difference and what could not
be compared, and then types one of these with the number on the screen:

| Word | Meaning |
|---|---|
| `yes` | I have read this. It is no signature |
| `key` | one of the differences is a mistake in our table. It is counted, and changes no number: mend the table and rehearse again |
| `share` | whoever writes the program gets to know the differences. From then on the month is marked as not blind |

Every comparison of the same month counts as an attempt, also with a changed
program, and the attempt is shown beside the numbers and beside the card: a
program that was mended five times until it fits is weaker evidence than one that
fits at once. An upper limit for the errors is given only when there is no
error and every unit could be compared. Rows that name no unit, such as a total,
are not compared. Their number stands beside the others, and no limit counts them.

### Beside the work, without writing

A shadow is a `dry_run` over the month that people are working on, which writes
nothing, and a comparison when their table is finished:

```
mandate run office.mdt --mode dry_run --set month=2026-08
mandate rehearse office.mdt --key finished.xlsx --map map.json --run RUN
```

`--run` takes every run of the program that has succeeded, in any mode.

### When the model changes

A rehearsed month is kept with its input files, the finished table, the map and
the result, in `samples/` of the data folder. `sample list` shows the kept
months in numbers, and `sample forget MONTH` deletes one.

A model is another one as soon as its version, its address, its effort or its
length differs. Then nothing is written with it, in `supervised` or in `live`,
before all of this is done. It holds for each version of the program: what one
version does with the new model says nothing of another that was used with the
old one. The version that already works with a model goes on with it.

1. End or finish the runs with the old model. They never go on with the new one.
2. `qualify` the new model, and `bind` the program to it. When the program was
   used with another model and no month is kept, `bind` refuses as
   `sample_missing` and the old binding stays. A run that has ended gives a month:
   `rehearse PROGRAM --key FILE --map FILE --run RUN`.
3. `rehearse PROGRAM` does every kept month again and shows what the new model
   does differently, beside the last result of the old model and the finished
   table. When the old model never did a month, the screen says so. Until a
   person has read every month, a run is refused as `retest_needed`.
4. `approve PROGRAM`, for live runs with `--mode live`. An approval from before
   the difference was read does not count, whatever binding, version or mode it
   is for: `sign_again`. That holds for a run that has started, too: `resume` and
   `decide` take it up only after a new approval, and `cancel` ends it.

While a run goes on, its approval is looked for again only before a request to a
model that needs one in every mode: any but an Ollama of this computer. When that
approval has ended and no other counts, the run stops as
`egress_not_approved`. A run on an Ollama of this computer goes on when its
approval expires after the start.

A rehearsal with `--answers` counts as an attempt and is no model: it neither
opens the way for one nor closes it.

A model that data leaves for needs an approval before the months can go to it.
`approve` gives one for `supervised`, says that it only opens the way for the
months, and is needed once more after step 3.

With `"retest": "auto"` in the lock, `bind` does step 3 by itself, or `approve`
where the months leave this computer. It shows only numbers. Reading the
difference and signing stay with the person.

### The map

The map says where the two tables name the same things. A model may propose it.
A person reads it, because a wrong map hides errors.

```json
{
  "mandate_map": "1",
  "units": { "bill": { "form": "file", "endings": [".txt"], "counts": true } },
  "sets": { "done": "match", "open": "ask" },
  "links": false,
  "key": {
    "sets": { "OK": "done", "ASK": "open" },
    "tables": [{
      "set_column": "Set",
      "units": [{ "column": "Bill", "of": ["bill"] }],
      "values": [{ "name": "total", "unit": "bill", "column": "Amount", "as": "money", "currency": "Currency" }]
    }]
  },
  "result": {
    "tables": [{
      "set": "done",
      "units": [{ "column": "File", "of": ["bill"] }],
      "values": [{ "name": "total", "unit": "bill", "column": "Total", "as": "money", "currency": "Currency" }]
    }]
  }
}
```

| Member | Meaning |
|---|---|
| `units` | what a row is about. `form` is `file` with its `endings`, `row` of a list with `first_row` and, when there are two lists, `file` or `sheet`, or `text`, the whole cell. `counts` marks the documents that the upper limit counts |
| `sets` | the groups of the result: `match` found to agree, `ask` left to a person, `alone` without a partner, `open` not judged, of which only the number is told |
| `links` | whether a unit has a partner that is compared |
| `key`, `result` | the finished table and the file of the program |
| `tables` | each with its `sheet`, the `set` of all its rows or the `set_column`, the `units`, the `values`, a `reason_column`, and `join` when one question stands in several rows |
| `values` | `as` is `money`, `number`, `date` or `text`. `currency` names the column of the currency when the cell does not show it, as in a CSV file |
| `sets` of `key` | what the words of its set column mean |
| `reasons`, `reason_separator` | which reasons mean the same, and what stands between two |
| `ignore` | sheets that are not compared: a list of names inside `key` or inside `result`, beside `tables` |

An unknown member is refused. So is a table that names no unit of the map.

## Secrets

An installed adapter can ask for one, and a model needs its key.
`bind --secret ADAPTER.NAME=PLACE` and `bind --secret model.PROVIDER=PLACE` say
where the value is, and only that place is stored. It counts for every program
that is bound to the same adapter or provider. Ollama needs no key, and a place
for one is refused:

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

The value is read when the adapter starts, or before a request to the model,
given to that one alone and never printed. Mandate writes it into no ledger and
no export. When an answer of a model holds the key that was sent for it, the
answer is not used and not stored. The key of a model has no space in it; one
with a space is refused before anything is sent.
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

`halt` and `cancel RUN` ask every run or one run to stop also when the key store
is locked, away or has lost the key of the ledger. `status` and `waits` then
show the runs without their content. `lift` needs the key.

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
were written. Put `ledger.db` back from a backup. Without one, move the whole data
folder to another place and keep it there; then make a new ledger, the keys of the
members, the bindings and the approvals again, and look into the output folders
before the next run. Back up the whole folder while nothing runs.

### The ledger is encrypted

The first command that needs the ledger makes it. What the runs read, asked,
answered and wrote is encrypted in it. The key is in the key store of this
computer, as `mandate/ledger/ID`, and nowhere else: Mandate makes no copy of
it. The events, the programs and the bindings in the ledger stay readable, and
so do the other files of the data folder: `inputs/`, `answers/`, `bindings/`,
`samples/` with the kept months, `exams/`, `ledger.key` and the keys of the members.

- **A backup** of the data folder can be read again only while the key store
  still has the key. Back up the key store too, in the way of your system.
- **When the key is lost**, every command says `payload_key_lost`. `status`
  still shows the runs, and `export` writes a file that verifies and says of
  every value that it is withheld. `halt` and `cancel` still ask runs to stop;
  nothing else can be written, and nothing counts as erased.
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
| `model_classes` | up to which class of data each provider may get: `public`, `internal` or `confidential`. A provider that is not named gets nothing |
| `network` | how a request to a model leaves this computer; see below |

A wrong setting stops every command that starts or changes a run, as `settings`;
the message names the file, and the line when it is no valid JSON.

`network` has these members, all optional:

| Member | Meaning |
|---|---|
| `proxy` | `"http://HOST:PORT"`, a proxy that takes `CONNECT`, without a password; or `"script"` when this computer knows its proxy only from a script (PAC, WPAD), and then nothing is sent, as `proxy_unsupported` |
| `roots` | `[{"digest": "sha256:...", "certificate": "PATH"}]`: certificates that are trusted beside the public ones. The digest is the SHA-256 of the certificate in DER. `certificate` is the whole path of its file, in DER or PEM, for a server that does not send it |
| `private_hosts` | the names of hosts that may have an address of your company's own network |
| `limits` | `reach_seconds` (usually 20) and `answer_seconds` (600), from 1 to 3600; `request_bytes` (1048576) and `answer_bytes` (8388608), from 1024 to 67108864 |

```json
{"model_classes": {"anthropic": "internal", "lmstudio": "confidential"},
 "network": {"proxy": "http://proxy.example:8080",
             "private_hosts": ["models.example"],
             "limits": {"answer_seconds": 300}}}
```

A proxy in the environment, such as `HTTPS_PROXY`, is not used. A root of your
company means that a device of the company may read what is sent, and a run
over one says so. When a service shows a root that is not trusted, the run
stops as `tls_private_root` before anything is sent, and names its digest;
`resume` names it again.

`adapter pin` locks a new program with 1 supervised run, no check of
sample rows and `stop` when the model changes, or stricter when `assurance`
says so.

## For programs: `--json` and exit codes

Every command takes `--json` and then prints one line of JSON. A refusal is
`{"error": {"message", "reason"}}`; one of `tick` stands beside what came of the
runs before it. `explain REASON` tells what it means, what to
do and which rule gives it. A run that failed also has `detail`: the input, the
file, the sheet and the columns, or the folder.
`decide`, `approve`, `erase`, `qualify` and `sample forget` still need their
terminal, and `rehearse` shows no difference with `--json`.

| Code | Meaning |
|---|---|
| 0 | done; a run has succeeded |
| 1 | the program has problems |
| 2 | the command line is wrong; nothing was done |
| 3 | refused, or left by the person; nothing was done, and no file was written |
| 4 | the run is not over: it waits for a person, or was left for one; or a person has not read yet what a rehearsal shows; or `tick` did what was due, but for a run that it names |
| 5 | the run has ended as failed or cancelled, or the model did not pass its exam, or the exam came to no result, or the run of a rehearsal cannot be compared |
| 6 | the ledger, the key store, a file or the system failed |
| 7 | a replay came to something else than the journal |

`status` and `waits` end with 0 however the runs stand, and so does `tick` during a
halt. When `rehearse` does several kept months, it ends with the highest code that
came of one of them.

## Checking an export

`export RUN --out FILE --trust FILE` writes two files. Hand the second one over by
another way: it holds the keys to trust. Whoever gets them needs only
`verify-journal`:

```sh
verify-journal run.ndjson --trust trust.json
```

It prints the report as one line of JSON, and one sentence for a person to the
standard error. `result` is one of these:

| `result` | Code | Meaning |
|---|---|---|
| `verified` | 0 | nothing in the file was changed after the ledger signed it |
| `broken` | 1 | the file was changed, cut or damaged, or the trust document belongs to another ledger. Do not rely on the file; ask for a new one |
| `unreadable` | 2 | nothing could be checked: the file or the trust document is something else, cut or damaged |
| `unsupported` | 2 | nothing could be checked: another version made the file |

Only `verified` is good news. Otherwise `reason` names what does not hold,
`line` or `seq` says where, and `mandate explain REASON` gives the rule. What a
verified file does not prove is in [KNOWN-LIMITS.md](KNOWN-LIMITS.md#the-journal).

## A model that writes programs

`mandate mcp FOLDER` is an MCP server over standard input and output. A model
can write, check, save and test programs in that folder and start one that is
approved, with the files that a person has bound. It never reaches a live model:
a program that is bound to one is refused as `model_outside`, but for a test with
recorded answers. It sees the state of runs
and never their data, and learns no name of a bound file or folder: a refusal
gives it the reason and a fixed sentence. See [authoring-1.0.md](authoring-1.0.md).
