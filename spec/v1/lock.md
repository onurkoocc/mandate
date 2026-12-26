# Split lock 1.0

What a program needs is split by who may see it and what changes it.

| Part | Holds | Lives | Digest |
|---|---|---|---|
| program | the IR | the `.mdt` file | P |
| portable part | libraries, adapters, protection, isolation | the end of the `.mdt` file | in K |
| local binding | model, secrets by name, who holds a role | this computer | B |
| tariff | prices | this computer | T, in neither |
| run | files, folders, parameters | the journal of the run | in neither |

A person approves K and B. The same file has the same K on every computer.

Status: draft. The format is permanent once the project owner approves it.

It follows [`canonical.md`](canonical.md), whose page also says how rules are
marked. Its shapes are the definitions of [`lock.schema.json`](lock.schema.json),
its vectors are in `vectors/v1/lock/`.

## The end of the `.mdt` file

```text
mandate @ 1.0
…
--- mandate portable 1.0
{"adapters":{…},"assurance":{…},"format":"mandate/portable/1.0",…}
```

- **LOCK-1** (vector). The portable part starts at the first line that is
  exactly `--- mandate portable 1.0`. The text before that line is the
  program. The line is part of the syntax, not a comment, so a formatter keeps
  it.
- **LOCK-2** (vector). After that line stands one JSON object in canonical form
  (CAN-13) on one line, then at most one line end (LF or CRLF), then nothing.
  Refused as `not_canonical` or `trailer`.
- **LOCK-3** (vector). A line that starts with `--- mandate` and is not the line
  of LOCK-1 is refused as `unsupported_trailer`.
- **LOCK-4** (vector). A file without a portable part is a program, not a
  package. It has a P and no K. It MUST NOT run (`not_locked`).
- **LOCK-5** (vector). As JSON the same two parts travel as
  `{"format":"mandate/source/1.0","portable":…,"program":…}`. Both ways give
  the same P and K. The limit of 1 MiB holds for the program and for the
  portable part, each alone.
- **LOCK-6** (vector). The portable part MUST NOT be deeper than 60 (CAN-7).
  Refused as `depth`.

## Portable part

| Member | Meaning |
|---|---|
| `libraries` | name → `version`, `digest` |
| `adapters` | name → `version`, `manifest` |
| `assurance` | protection settings |
| `isolation` | `defined` |
| `lineage` | K of the version before this one, or `null` |
| `signatures` | signatures of those who prepared the file |

- **LOCK-10** (vector). The shape is closed, as in CAN-8. A name of a later
  phase is refused as `unsupported_feature`: `shadow`, `question_rate`
  and the value `ask` of `retest` in `assurance`.
- **LOCK-11** (vector). `libraries` and `adapters` MUST pin exactly what the
  program's `uses` name, and what those libraries require in turn. A name that
  starts with `adapters.` is an adapter, any other a library. Refused as
  `pin_missing` or `pin_unused`.
- **LOCK-12** (vector). `isolation` says what the package needs. `defined` is
  the only step that 1.0 has. `isolated` is a known word and is refused as
  `unavailable_isolation`: a computer that cannot give it does not start.

### Protection

| Setting | Meaning | Stricter |
|---|---|---|
| `supervised_runs` | how many first runs show every result to a person before writing | higher |
| `sample_rows` | how many rows decided without a person are shown for a check in each run, 0 to 1000 | higher |
| `retest` | when the model changes: both end the run in 1.0. `auto` allows a later release to start the saved tests by itself, `stop` does not. Going on with another model needs a new approval in every release | `stop` |

- **LOCK-13** (vector). The three settings are always written. They are part of
  K, so loosening one needs a new approval.
- **LOCK-14** (vector). A setting of the user or of the computer applies only
  where it is stricter. The effective value is the strictest of the three. It
  is worked out when the run starts and recorded as `assurance` in the event
  `run_accepted`; it changes neither K nor B.
- **LOCK-16** (case). The check of `sample_rows` is a question of kind `answer`
  to the program's owner, and the answer is `true` or `false`. After `false` the
  run writes nothing and does not succeed; a verifier refuses a run that does
  (JNL-96).
- **LOCK-17** (case). The check of `sample_rows` is asked when the body has
  ended and before the run writes anything (IR-65). It shows rows that a
  contract accepted and no person decided, as many as the setting says or all of
  them when there are fewer. LOCK-18 says which. A run that writes no file asks,
  too, because its result is used. A run without such a row does
  not ask. The question is not the program's, so it does not count against
  `asks`. After `false` the run fails as `sample_refused`.
- **LOCK-18** (vector). The rows of the check are spread over the run and are not
  known before it starts. The rows that a contract accepted and no person
  decided have the places 0, 1, 2 and so on, in the order of the run. The rank
  of a place is the digest of
  `{"format":"mandate/sample/1.0","row":place,"run":run}`, where `run` is the
  `run` of the journal. The rows with the lowest ranks are shown, in the
  order of the run. So a replay shows the same rows, and a stricter setting shows
  more rows and never others.
- **LOCK-15** (case). While fewer than `supervised_runs` runs of a package have
  succeeded in the mode `supervised` on this computer, the runtime MUST NOT
  start it in the mode `live`. One export cannot show this count.

## Digests

```text
P = digest(program)
K = digest({"format":"mandate/package/1.0","program":P,
            "libraries":…,"adapters":…,"assurance":…,"isolation":…})
B = digest(binding)            and the binding holds K
T = digest(tariff)
```

- **LOCK-20** (vector). K covers the program, every library, every adapter, the
  protection and the isolation. It does not cover `lineage`, `signatures`, the
  binding or a tariff.
- **LOCK-21** (vector). A change to any member that K covers MUST give another
  K, and the old approval no longer holds.
- **LOCK-22** (vector). The same content MUST give the same K, whoever signed it
  and whatever version came before.
- **LOCK-23** (case). A decision carries K and B in separate members. A run in
  the mode `supervised` or `live` starts only on a valid approval of its K and
  its B that covers the mode; one for `live` covers `supervised`, too. Refused
  as `package_not_approved`. A run in the mode `test` or `dry_run` starts
  without one, but for LOCK-25. In every mode LOCK-25 is judged first.
- **LOCK-25** (case). Data leaves the computer for a model that has a
  `destination`, and for one of which the runtime cannot tell that it answers
  on this computer. A run whose binding names such a model needs a valid
  approval of its K and its B in all four modes. When there is none, for either
  mode, the run does not start, refused as `egress_not_approved`. In `test` and
  `dry_run` one for either mode is enough. In `supervised` and `live` it must
  cover the mode: when one is there and does not, the run is refused as
  `package_not_approved` (LOCK-23). The runtime MUST look for the approval
  again before each request to such a model. When none counts any more, or none
  covers the mode of a `supervised` or `live` run, the request is not sent and
  the run needs attention as `egress_not_approved`. The journal names each
  approval on which data leaves (JNL-93).
- **LOCK-24** (case). No path, person's name or secret may stand in a portable
  part. A path stands in neither B nor K; it belongs to the run.

## Libraries

A library is `{"format":"mandate/library/1.0","name","version","requires",
"intrinsics","modules"}`. `requires` maps a library to its digest, `modules` a
module's name to its P, and `intrinsics` lists functions that the language
itself carries out.

- **LOCK-30** (vector). The digest of a library is the digest of this document.
  A library whose digest or version is not the pinned one, or that the reader
  does not have, is refused as `library_mismatch` with its name.
- **LOCK-31** (vector). Only `std.table` has `intrinsics`: the functions that
  [`ir.md`](ir.md) lists for it, sorted. Refused as `intrinsics`. So a change
  of its meaning is a change of its digest.
- **LOCK-32** (vector). A library that is required MUST be pinned with the
  digest that `requires` names. Refused as `pin_missing` or
  `library_mismatch`.

## Adapters

An adapter is a program of its own that speaks MCP over standard input and
output. Its manifest is a document, and the package pins the digest of it.

| Member | Meaning |
|---|---|
| `name`, `version` | which adapter |
| `targets` | for each system the `digest` and `bytes` of its program |
| `operations` | name → `effect`, `retry`, `key`, `reconcile`, `touches`, `input_schema`, `output_schema`, `time_ms`, `output_bytes` |
| `destinations` | outside parties that data goes to: `host`, `company`, `country` |
| `secrets` | names of the secrets it needs |
| `isolation` | `defined` |

- **LOCK-40** (vector). Every member MUST be present, refused as `missing_field`.
  An empty list says "none". `secrets` is sorted, and `destinations` by the
  canonical text of each, both without repeats. Refused as `not_sorted` or
  `duplicate_item`.
- **LOCK-41** (vector). `targets` maps `<system>-<machine>` (`windows-x86_64`,
  `linux-x86_64`, `linux-aarch64`, `macos-x86_64`, `macos-aarch64`) to the raw
  digest and size of the program's file. Adding a system changes the manifest,
  so all systems of one version are published together, and K stays the same
  on each of them.
- **LOCK-42** (case). Before each start the host MUST compare the manifest with
  the pin, and the size and digest of the file it starts with the target of
  this computer. Refused as `adapter_mismatch` or `adapter_target` with the
  adapter's name.
- **LOCK-43** (case). The tools the adapter lists MUST be the manifest's
  operations with canonically equal schemas. Refused as `adapter_tools`.
- **LOCK-44** (vector). `effect` is `read_only`, `write` or `irreversible`.
  `retry` is `read_only`, `idempotent`, `reconcilable` or `non_retryable`, and
  `read_only` exactly when `effect` is. `key` names the member of the input
  that carries the business key; it MUST be set for `idempotent` and
  `reconcilable`. `reconcile` names a `read_only` operation of the same
  manifest exactly for `reconcilable`. Otherwise both are `null`. Refused as
  `operation`.
- **LOCK-45** (vector). `touches` lists, sorted, what kinds of place the
  operation is given: `input`, `output`. Another order is refused as
  `not_sorted`, a repeat as `duplicate_item`. A `read_only` operation MUST NOT
  touch an output. Refused as `operation`.
- **LOCK-46** (vector). A schema is an object with these words of JSON Schema and
  no other, at any depth:

  | Word | Value |
  |---|---|
  | `type` | one of `array`, `boolean`, `integer`, `null`, `object`, `string` |
  | `properties` | name → schema |
  | `required` | a list of names |
  | `additionalProperties` | `true` or `false` |
  | `items` | a schema |
  | `enum` | a list with at least one value; not beside `const` |
  | `const` | one value |
  | `minimum`, `maximum` | an integer |
  | `minLength`, `maxLength`, `minItems`, `maxItems` | an integer, not negative |
  | `title`, `description` | a text, for people |

  Any other word or value is refused as `adapter_schema`, with the word. So a
  schema holds only integers: amounts, decimals and dates travel as text, in the
  forms of CAN-22 to CAN-26.

## Local binding

| Member | Meaning |
|---|---|
| `package` | K |
| `model` | `null`, or `provider`, `endpoint`, `model`, `revision`, `effort`, `max_output_tokens`, `secret`, `destination` |
| `models_by_step` | may be left out: step → a model like `model`, for that step alone |
| `roles` | role → key ids of those who hold it |
| `secrets` | adapter → its secret's name → the name of the entry in this computer's safe |

- **LOCK-50** (vector). B is the digest of this document. Another model, another
  holder of a role or another package gives another B; the file and K stay as
  they are.
- **LOCK-51** (vector). `model` MUST be set exactly when the program has the
  feature `infer`. Refused as `binding`. `endpoint` is an `https` address, or
  `http` on `localhost`, `127.0.0.1` or `[::1]`, without a user name, query or
  fragment. `revision`, `effort` and `secret` may be `null`.
  `destination` is `null` for a model on this computer and otherwise names the
  company and the country the data goes to.
- **LOCK-57** (vector). A step that calls a model has the name that its `let`
  gives it. `models_by_step` MUST name at least one step of the program, each by
  a name that no other such step has, and it MUST leave at least one to `model`.
  Refused as `binding`. Each model in it keeps the rules of `model`. The
  `max_class` of the capability `model.infer` holds for every one of them.
- **LOCK-56** (case). `revision` is the most exact name that the service gives of
  what answers: the digest of the weights, or else the model name that its
  answers carry. The service may give it in its answers or in its own list of
  models. It is read when the binding is made and compared with what the
  service says at each answer; another one ends the run as `model_changed`,
  whatever `retest` says. `null` says that the service gives none. Then a change
  behind the same name is not noticed, and the card says so.
- **LOCK-52** (vector). `roles` MUST name exactly the roles of the program, each
  with at least one key id (CAN-52), sorted. Refused as `binding`.
- **LOCK-53** (vector). `secrets` MUST name exactly the adapters that need
  secrets, and all of their names. Refused as `binding`.
- **LOCK-54** (case). A binding holds the name of a secret and never its value.
- **LOCK-55** (vector). `package` MUST be the K of the package it is used with.
  Refused as `binding_package`.

## Tariff

A tariff gives the prices of one model: `provider`, `model`, `currency`,
`source` (`kind` `endpoint` or `table`, and `ref`), `as_of` (a time of CAN-29)
and `bands`. A band has `from` and `to` as minutes of the UTC day and prices for a
million tokens: `input`, `output`, `cache_read`, `cache_write`.

- **LOCK-60** (vector). Prices are decimal text (CAN-22, CAN-23), not negative,
  and may be finer than the smallest unit of the currency. The bands MUST cover
  0 to 1440 in order, without a gap or an overlap. Refused as `tariff`.
- **LOCK-61** (vector). A new tariff MUST NOT change K or B. The approval signs
  the limit, not the price.
- **LOCK-62** (vector). Two amounts are worked out from a tariff, each in
  millionths of the currency, exactly and rounded up once. Before a call the
  runtime **reserves** the most that it can cost:
  `ceil(tokens_in × high_in + tokens_out × high_out)`. `tokens_in` and
  `tokens_out` are the most tokens that the call can use, `high_in` is the
  highest of `input`, `cache_read` and `cache_write` in any band and `high_out`
  the highest `output` in any band. After it the call **costs**
  `ceil(n_input × input + n_cache_read × cache_read + n_cache_write × cache_write + n_output × output)`:
  the count that the service gives for each kind of token, at the price of that
  kind in one band. It is the band of the UTC minute in which the call was sent,
  also when its cost becomes known later. This is what Mandate works out from its
  own tariff, not the bill of the service, which may differ.
- **LOCK-63** (case). A run with a model and a `spend` limit MUST NOT start
  without a tariff for that model in the currency of the limit
  (`no_tariff`). The same holds for each model of `models_by_step`. Each tariff
  that it uses is recorded in its journal, one for each model.
- **LOCK-64** (case). The request of a call to a model, which its
  `command_dispatched` commits to, is
  `{"give","model","prompt","provider","schema","step"}`: what the model is
  asked (`give`, `prompt` and `schema`), the `provider` and the `model` that
  the binding names for this step, and the name of the step (LOCK-57). These
  three are texts and not empty, and there is no other member. They
  are for the reader of the journal, not for the model. So a reader finds for
  each call the one tariff with the same `provider` and `model`. The `cost` of
  the call holds the four counts of LOCK-62 (JNL-94), so the reader computes it
  again.

## Signature of the preparer

An entry of `signatures` is `{"at","public_key","scheme","signature"}`. It
signs the statement

```text
{"format":"mandate/preparer/1.0","at":at,"key":key id,"lineage":lineage,"package":K}
```

- **LOCK-70** (vector). The statement is not stored: a reader builds it from the
  file. So a changed program, pin, protection, lineage or time MUST fail as
  `signature_invalid` (CAN-53).
- **LOCK-71** (vector). `scheme` is `ed25519`. `webauthn` is kept and refused as
  `unsupported_feature`; any other is `unknown_scheme`.
- **LOCK-72** (vector). One key signs once, and entries are sorted by key id.
  Refused as `duplicate_item` or `not_sorted`.
- **LOCK-73** (vector). Adding or removing a signature MUST NOT change K.
- **LOCK-74** (case). A signature says who prepared the file. It is never an
  approval to run it.
- **LOCK-75** (case). The signature covers the program, not its comments. A tool
  that shows a signed file to a person shows the text printed from the IR, and
  marks comments as not signed.

A record that withdraws a version is a document of its own, not a member of the
file. Its name `mandate/revocation/1.0` is kept. So 1.0 cannot withdraw a
version or an approval: an older file that is put back together with its old
binding runs under its old approval until that expires or its key ends
([`decision.md`](decision.md), "What a decision proves").
