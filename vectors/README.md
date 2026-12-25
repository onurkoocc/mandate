# Vectors

Stored inputs and results that tests are held to. The run cases of 1.0 are in
[`conformance/run/`](../conformance/run/README.md).

## v1/: the formats of 1.0

These vectors belong to the pages of `spec/v1/`. A case names the rule it holds a
reader to, and the page wins over the vector. The expected results come from the
JavaScript here, which shares no code with the Rust that is held to them.

| Directory | Page | Written and checked by |
|---|---|---|
| `v1/canonical/` | `canonical.md` | `v1/make-a.mjs` |
| `v1/ir/` | `ir.md`: programs, texts, the order of texts, templates, functions | `v1/make-a.mjs` |
| `v1/lock/` | `lock.md` | `v1/make-a.mjs` |
| `v1/decision/` | `decision.md` | `v1/make-b.mjs` |
| `v1/journal/` | `journal.md`: exports and the trust document to check them with | `v1/make-b.mjs` |
| `v1/values/` | `canonical.md` and `ir.md`: exact numbers, dates, texts, tables | `v1/values/make.mjs` |

```sh
node vectors/v1/make-a.mjs --check        # without --check it writes the files
node scripts/rules.mjs                    # what names each rule: spec/v1/proofs.md; --write writes it
node vectors/v1/make-b.mjs                # with --write it writes the files
node vectors/v1/values/make.mjs --check   # without --check it writes the files
```

CI runs all three, and `conformance/run/check.mjs` for the run cases of 1.0.
`v1/decision/browser.json` is the one file that no script writes: a real browser
made its signatures.

## run-traces/: what the TypeScript runtime did

Traces of the TypeScript runtime of release 1.0.0 as its own tests drove it, at the
commit `index.json` names. They are evidence for the runtime written in Rust: the twin of
a program, given the same answers from outside, must do the same, or the difference must
have a row in `deviations.json` (`crates/mandate-conformance/tests/twins/`). A trace is not a rule. Where a trace and the
specification differ, the specification holds.

| File | Holds |
|---|---|
| `<test file>/<case>.json` | one trace, `mandate/run-trace/0.1` |
| `sources/` | the programs, the libraries and the large inputs the traces name by digest |
| `index.json` | every trace: its test, class, phase, use, flags, SHA-256 and deviations |
| `EXCLUDED.json` | every test case without a trace, and why |
| `deviations.json` | the known differences: a defect of the TypeScript, a new format, or a feature that is cut |
| `coverage.json` | the event types and action transitions the traces reach, and those they do not |

A trace has `given` (the programs, the steps the test took, and what the adapters
answered, in order), `seen` (what each step gave, the calls made, and the runs, events,
actions and records at the end), `sites` (the names of the program's commands) and
`servers` (the addresses of the tool servers).
Identifiers, digests and keys are renamed in the order they appear (`run1`, `op1`,
`dig1`), and times are relative to the first clock. The files are canonical JSON
(RFC 8785) in ASCII, and a line feed.

- `given.runtimes`: every runtime of the test and how it was set up, and `runtime` in a
  step says which took it (`uses`: the runtimes a command made for itself). It holds how
  decisions are taken and whose the keys are (no `member`: no lock names the key), the
  evidence keys, the timers, the store of artifacts, the adapters there are and the
  class of each tool. `rate_limits`, `violation_limit`, `plan_check_ms`, `libraries`
  and `evidence.in_process_methods` are there only when they were set. `same_as` is one
  runtime whose settings the test changed.
- `P1#2`: a package with the digest of `P1` and another content.
- `use`: an `oracle` can be compared step by step. `evidence` cannot be replayed as
  it is, and its flags say why: the test wrote to the store (`tampered`), called below
  the runtime's doors (`driven_below_the_api`), replaced a part (`mocked`,
  `patched:*`), ran steps at once (`concurrent`), shares a setup, gave a function or an
  object the recorder cannot write down (`unrecorded_argument`), gave a value too large to
  keep (`given_cut`), or depends on something outside that is not recorded
  (`outside_not_recorded`, `adapter_not_recorded`): the egress proxy, or the host's own tools.
- `phase`: the phase of the main plan that needs the behaviour. `later` is a kept
  behaviour with no phase yet, the agent loop with tools among them.
- `order: partial`: branches of a `par` or a `map` are sorted by branch. Their order
  against each other means nothing.
- The counters `revision` and `fence` are left out of what is seen, and stay in a
  decision that was given. A twin takes the revision from its own run.
- `raw` holds the text of an error. It is never compared.
- `$source` names a file of `sources/`. `$large` is a value left out for its size: its
  length in characters, and its SHA-256. `$utf8` is a value of bytes, written as text; in
  `$latin1` each character is one byte.

The folder is frozen. The runtime and `runtime/harvest/run.mjs`, which wrote it, are not in
this tree any more: release 1.0.0 has the runtime, and the tag `ts-runtime-final` names the
last commit that holds both as the traces were made. The traces were recorded on Windows. A
case that skips itself there is in `EXCLUDED.json`.
