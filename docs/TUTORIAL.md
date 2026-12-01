# Tutorial: a greeting that waits for a person

This takes about fifteen minutes. You write nothing: you take a program that
sends a greeting only after a person has approved it, and you check it, give
the person a key, run it, approve it, and verify the record it leaves. Each of
the four steps teaches one thing:

1. A program states what must hold, and the checker refuses what does not.
2. A lock says who the program's roles are, and the card says what the program
   may do and whom it asks.
3. A run stops and waits for the person, and her decision is signed.
4. The record of the run can be verified by anyone from two files, and a
   changed result is found.

It needs no model, no API key and no network. The program and its two small
configuration files are in [`examples/hello/`](../examples/hello/); the
script that runs the same commands, with a check of each result, is
`examples/hello/run.sh`.

## Before you start

You need the `mandate` command (see "Install" in the [README](../README.md#install)).
Check it:

```
$ mandate --version
mandate 1.0.0
```

In a checkout of the repository, run `npm ci --ignore-scripts`, `npm run build`
and `npm run build:wasm` (which needs the pinned Rust toolchain; see the
prerequisites in [`CONTRIBUTING.md`](../CONTRIBUTING.md#prerequisites)), and
read `mandate` below as `node bridge/dist/cli.js`.
The outputs on this page were made that way, in a new directory outside the
checkout, from the three files of `examples/hello/` (`hello.mdt`,
`lock.template.json`, `mandate.runtime.json`) copied into it. Keys, hashes and
times are made fresh on each run, so yours will differ. Where a path of the
machine was in an output, it is shortened to `…`, and a long output is cut at
`…`.

The commands that control a run (`run`, `status`, `approve`, `journal`, …) are
the Node command's; the native `mandate` of the release files has the
compiler's commands only and does not run anything (see
[Known limits](KNOWN-LIMITS.md)). Use the Node command for this tutorial.

## The program

`hello.mdt` is the whole program:

```
mandate @ 0.7

module hello @ 0.1

use std.{human}

role reviewer "Reviewer"

type Greeting = { text: Text }

/// What must hold before a greeting goes out.
contract Approved(g: Greeting) {
  accept approved "The reviewer approved the greeting"
    by human.approve(role: reviewer, deadline: 1h)
}

/// Sends a greeting once the reviewer has approved it.
workflow Greet(g: Greeting) -> Text
  caps   []
  budget { time: 1h }
{
  let approved = verify g against Approved(g)
  "sent"
}
```

Read it from the bottom. The workflow `Greet` may touch nothing (`caps []`), has
one hour (`budget { time: 1h }`), and returns `"sent"`, but only after
`verify g against Approved(g)` has passed. The contract `Approved` has one
criterion, and the only thing that meets it is an approval by someone who
holds the role `reviewer`, given within an hour. The program names a role, not
a person: who the reviewer is lives in the lock, which comes in step 2.

## Step 1: the checker

```
$ mandate check hello.mdt
ok sha256:e0c7946b228eebcc8c1d18436b099bc057109ee452a0edb7a8064101fa7e2631
```

`ok` and the program's hash: the same text always gives the same hash, and a
changed program gives another. Now make a mistake on purpose. This copy names
a role `reviewr` that nobody defined:

```
$ sed 's/role: reviewer/role: reviewr/' hello.mdt > broken.mdt
$ mandate check broken.mdt
broken.mdt:14:28: error MDT-E1501: human.approve names the role 'reviewr', but 'reviewr' is not a role this module defines or imports. Define it: role reviewr "…" (spec/envelope.md). [/defs/Approved/accept/approved/by/call/args/0/value]
```

The command exits with status 1. A diagnostic has a place (`broken.mdt:14:28`),
a code (`MDT-E1501`), a message that says how to repair it, and the path of
the node in the program. Every code has an explanation:

```
$ mandate explain MDT-E1501
MDT-E1501 Role not declared

In a 0.4 module, every place that names a role names a `role` definition of the module or one imported with `use`: human.approve and human.ask, an escalation, a change set's approvers, a component's owner, an environment's authorization, and an envelope's owner and approvals. The text form `role: "code_owner"` resolves by the same name. The lock says who holds a role (spec/envelope.md "Roles").
```

What you learned: the checker runs before anything else does, and a program
that does not check does not run. The codes are listed in
[`spec/diagnostics.md`](../spec/diagnostics.md).

## Step 2: the lock and the card

A role is filled by people, and a person is known by a key. Make a key for
Ana, who will be the reviewer:

```
$ mandate key new --out people/ana.key
key sha256:4343780bf23e3cf9e9b887f62c7d88c2f1d590e415b2be003a6d51b68f8b8c72
private key: …/people/ana.key (keep it to yourself; it signs your decisions)
public key:  …/people/4343780bf23e3cf9e9b887f62c7d88c2f1d590e415b2be003a6d51b68f8b8c72.pem
-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAEe9cQA/+AU4EQbfxf8VNSGQr5by5AmjMjoQvUrUNdL8=
-----END PUBLIC KEY-----
to decide with it: list the key id under your name in the lock's "members", and put the public key file in the runtime's decisions.keys directory
```

Two things follow from that last line. The runtime trusts the public keys in
`.mandate/decision-keys/`, so copy the public file there. And the lock lists
the key id under Ana's name. `lock.template.json` has `KEY_ID` where the key
id goes:

```
$ mkdir -p .mandate/decision-keys
$ cp people/4343780bf23e3cf9e9b887f62c7d88c2f1d590e415b2be003a6d51b68f8b8c72.pem .mandate/decision-keys/
$ sed 's/KEY_ID/sha256:4343780bf23e3cf9e9b887f62c7d88c2f1d590e415b2be003a6d51b68f8b8c72/' lock.template.json > hello.lock.json
$ cat hello.lock.json
{
  "lock": "mandate/lock/0.7",
  "modules": {},
  "members": {
    "ana": { "keys": ["sha256:4343780bf23e3cf9e9b887f62c7d88c2f1d590e415b2be003a6d51b68f8b8c72"] }
  },
  "roles": {
    "reviewer": ["ana"]
  }
}
```

Now the card: what the program does, what it can touch, what it spends, and
whom it asks, written from the program and the lock alone, before anything
runs.

```
$ mandate view hello.mdt --card --lock hello.lock.json
# hello 0.1: Greet

- **Package:** ` sha256:e214ce02fff4ddf86fbf34e7044762ee519c14d76dcd65f48027bfdd15ec88ec `
- **Program:** ` sha256:e0c7946b228eebcc8c1d18436b099bc057109ee452a0edb7a8064101fa7e2631 `
- **Language:** ` mandate/0.7 `
- **View:** ` mandate/view/0.1 card, generated from the program and its lock `

Sends a greeting once the reviewer has approved it.

## What it does

- verify Approved

## What it can touch

| What | Scope |
|---|---|
| Read paths | — |
| Write paths | — |
| Network hosts | — |
| Commands | — |
| Model tiers | — |
| Pull requests in | — |
| Money | — |
| Unbounded | — |
| Highest data class a delegation receives | internal |
| Delegations in flight at once | 0 |

…

## When it asks whom

At most 1 question in all; no bound is declared (asks is not set).

…

| Role | Members | May be shown | When | What is asked | At most | Deadline | If no answer |
|---|---|---|---|---|---|---|---|
| reviewer | ana | up to internal | outside any stage | Approve the criterion approved of the contract Approved, which the workflow checks | once | 1 hour from when it is asked | Past the deadline the criterion is unmet |
| no role | no role is asked; with no owner, nobody is notified, and every role the lock binds can list it | — | only if the budget runs out, and again each time it runs out after an answer that does not raise the limits | Resume the run, which is paused | not bounded (once each time it runs out) | no deadline | The run waits for an answer |
…
```

Every row of "What it can touch" that grants something is empty (the two
others say that a delegation could receive data up to `internal`, and that none
is in flight): the program can read, write and spend nothing outside itself. The row that matters here is the question:
Ana, as `reviewer`, is asked once, and if she does not answer in an hour the
criterion is unmet. The card is the thing to read before you let a program
run; [`docs/REFERENCE.md`](REFERENCE.md) lists the other views.

What you learned: the program names roles, the lock binds them to people and
keys, and the card shows the result of both before a run.

## Step 3: a run that waits

Start a run of the workflow, with its input and a name of your choosing:

```
$ mandate run hello.mdt --workflow Greet --input '{"g":{"text":"Hello, world"}}' --lock hello.lock.json --run-id hello-1
run hello-1  Greet  waiting  revision 2
waiting for: reviewer to approve Approved.approved
  subject digest sha256:d85500bc21d54519a7c4cfd934c0aa41fe4071075203472d81b3eb0cd2625fe5, deadline 2026-12-01T02:15:30.877Z
  approve: mandate approve hello-1 --revision 2 --key <your key file>
  decline: mandate decline hello-1 --revision 2 --key <your key file>
```

The run did not send anything. It stopped at `verify`, because the criterion
needs the reviewer. The line `subject digest` is the digest of what she is
asked to approve, and the run is at revision 2. `mandate status hello-1`
prints the same again at any time, from another terminal or after a restart:
the run's state is in `.mandate/`, not in the process.

Ana approves, with her key, the thing at the revision she was shown:

```
$ mandate approve hello-1 --revision 2 --key people/ana.key
run hello-1  Greet  succeeded  revision 4
result: "sent"
evidence Approved.*: met (verify; signed)
evidence Approved.approved: met (human.approve; signed)
decision approve by ana as reviewer: signed (sha256:34c1fec69f25ed9677799b2a4945b02ce10566209539f4f84b5d2bbb0838ac29)
```

The run went on and returned `"sent"`. The last line is the decision itself:
Ana, as reviewer, signed with her key.

Two other things could have happened, and both were run too, on a second run
`hello-2` started the same way. A decision made on a revision other than the
one the run is at is refused, and the run stays as it was:

```
$ mandate approve hello-2 --revision 1 --key people/ana.key
mandate: stale_revision: The decision was given on revision 1; run hello-2 is at revision 2.
```

And Ana can decline. The criterion is then unmet and the run fails without
sending anything:

```
$ mandate decline hello-2 --revision 2 --key people/ana.key
run hello-2  Greet  failed  revision 4
error: Rejected({"contract":"Approved","unmet":["approved"]})
evidence Approved.*: not met (verify; signed)
evidence Approved.approved: not met (human.approve; signed)
decision decline by ana as reviewer: signed (sha256:d6dc09d172cb9034449d1d64b9c42b0960bcb96affe69eceb75ca57a7b4f08eb)
```

What you learned: the run's state is kept while it waits, and only the person
the lock names, with her own key, can let it go on. The wait is not without
limit: the program gives the reviewer an hour (`deadline: 1h`). Past it the
criterion is unmet and the run goes to its failure path, as with a decline. With
no scheduler running, nothing notices that the hour has passed until
`mandate tick` runs or someone answers late; either one finds the wait expired.

## Step 4: the record, and what changes it

Every step of the run went into a journal, a chain in which each event
contains the hash of the one before, with signed anchors. You can hand the
journal to someone as one file, with the public key its anchors are signed
with, and that someone can check it without your database, your runtime or
your word.

```
$ mandate journal key --out anchor.pem
1 key written to …/anchor.pem: sha256:cb91d60a3e4b74fb47d7e76d5396882c84ef0937256b604144243ecefce673fb (sha256:cb91d60a3e4b74fb47d7e76d5396882c84ef0937256b604144243ecefce673fb signs now)
$ mandate journal export hello-1 --out export.json
run hello-1: 10 events, 5 anchors, written to …/export.json
$ mandate journal verify export.json --key anchor.pem
verified: run hello-1, 10 events
  signed through seq 10 by sha256:cb91d60a3e4b74fb47d7e76d5396882c84ef0937256b604144243ecefce673fb; 0 events after it covered by no signature
```

Now change the run's result in a copy, from `sent` to `Sent`, and verify it
again:

```
$ sed 's/"result": "sent"/"result": "Sent"/' export.json > tampered.json
$ mandate journal verify tampered.json --key anchor.pem
broken: run hello-1, 10 events
  chain_broken at seq 10: the event's hash is not the hash of its contents and of the hash before it
```

The command exits with status 1 and says where. The release files also hold
`verify-journal`, a separate verifier written from the specification alone:
`verify-journal export.json --key anchor.pem` gives the same verdict without
Node, with the report printed as JSON on standard output and the sentence for
a person on standard error. The check covers what the journal says, not how the
file is laid out: added white space does not change its result.

This proves less than it may sound, and the specification says exactly what:
a person who holds both the database and the runtime's signing key can
rewrite the journal, and the events after the last signed anchor are covered
by no signature (the report above says how many there are: here, none). Read
"What it proves, and what it does not" in
[`spec/journal.md`](../spec/journal.md#what-it-proves-and-what-it-does-not)
before you rely on it.

## Where to go next

- Run all of it at once, with a check of each result: from a checkout
  `sh examples/hello/run.sh`, from the installed package
  `sh "$(npm root -g)/mandate/examples/hello/run.sh"`.
- [`README.md`](../README.md) says what the project holds to, in its
  invariants.
- [`docs/REFERENCE.md`](REFERENCE.md) lists every command and the files the
  runtime keeps.
- The language is specified in [`spec/`](../spec/): the
  [core](../spec/core.md), and the pages of the later versions.
- [`docs/KNOWN-LIMITS.md`](KNOWN-LIMITS.md) lists what 1.0 does not do.
