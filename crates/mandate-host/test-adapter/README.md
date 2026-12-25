# The reference test adapter

A small program that speaks MCP over standard input and output and keeps a record
in a file, one JSON object on a line. The tests of `mandate-host` start it; no
release holds it. It reaches nothing outside its record.

It has one operation of each retry class:

| Operation | `effect` | `retry` | What it does |
|---|---|---|---|
| `echo` | `read_only` | `read_only` | answers what it got |
| `find` | `read_only` | `read_only` | says whether a key is in the record |
| `put` | `write` | `idempotent` | writes once for each key, and answers the same line again |
| `book` | `write` | `reconcilable` | writes each time; `find` tells whether it did |
| `pay` | `irreversible` | `non_retryable` | writes each time |

`operations.json` is the member `operations` of its manifest and what it answers to
`tools/list`. The name of the record's folder is its secret `RECORD_FOLDER`.

The optional input `do` makes it misbehave: `refuse` answers the typed refusal,
and `refuse_unknown`, `refuse_and_more` and `refuse_in_words` one that is not exactly
that: another status, a member more, a fault that is no name;
`error_before` and `error_after` answer an error of the protocol, before or after the
write; `die_before` and `die_after` end the program; `silent` never answers; `flood`
answers without end; `chatter` sends notifications without end; `garbage` writes a line that is no JSON; `fraction` answers a number
with a fraction; `other_id` answers another request; `asks` sends a request of its own;
`twice` answers twice; `says` sends a notification first; `ends` answers and ends;
`deaf` answers and reads no more; `child` leaves a process behind that writes to
`alive` in the folder; `environment` answers what it was started with.
