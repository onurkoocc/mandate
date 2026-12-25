# Signed decisions, 1.0

A decision is what one person signed: an approval, a refusal, an answer. This
page fixes the record that is signed, the envelope that carries the signature
and the steps of whoever checks it.

Status: draft. The format is permanent once the project owner approves it.

Built on [`canonical.md`](canonical.md): bytes, digests, times, signatures and
the marks `vector` and `case` are defined there. Shapes:
[`decision.schema.json`](decision.schema.json). Vectors:
`vectors/v1/decision/`. Where a decision enters a run:
[`journal.md`](journal.md).

This page gives out the format names `decision` and `erasure`.

## What a decision proves

It proves that the holder of a listed key signed this record. It does not prove
more:

- That a key belongs to a person rests on how the key came onto the list. A
  program of the same account can register a key of its own, and a software
  authenticator can set the "present" and "verified" bits with nobody there.
- An `ed25519` key is a file. Any program that can read it can sign.
- The text the person saw is the text the page sent. The record binds that
  text; it cannot show what else was on the screen.
- `at` is the signer's clock. No rule trusts it.
- An approval cannot be taken back in 1.0. Without `expires` it holds as long as
  its key does. Whoever puts an older approved package and its old binding back
  can run it under its old approval. What ends it is `expires` or the `until`
  of the key.

## The record

| Member | Value |
|---|---|
| `format` | `"mandate/decision/1.0"` |
| `features` | names of features a reader must know; `[]` in 1.0 |
| `kind` | see "Kinds" |
| `ledger` | the ledger the decision is for |
| `package` | the package digest, or `null` |
| `binding` | the digest of the local binding, or `null` |
| `run`, `revision`, `command` | the run, the state it was in and the question, or all `null` |
| `subject` | digest of what is decided |
| `terms` | what the person set, in the clear, or `null`; see "Kinds" |
| `payload` | commitment to the answer that the person gave, or `null` |
| `shown` | `{"locale","template","text"}`: language of the card, digest of its template, commitment to the full text the person saw |
| `member`, `role` | who decides and in which role |
| `key` | id of the signing key |
| `nonce` | 32 random bytes in hex |
| `at` | when it was signed, by the signer's clock |
| `expires` | the deadline that the person was shown, or `null` |

- **DEC-1** (vector). The record is a document of format `decision`. Its digest
  under CAN-40 is the **decision id**.
- **DEC-2** (vector). A name in `features` that the reader does not know MUST
  be refused as `unsupported_feature`, before the shape is judged. A 1.0
  reader knows none.
- **DEC-3** (vector). A record or envelope that does not fit the schema or the
  table under "Kinds" MUST be refused as `shape`, `unknown_field`,
  `missing_field` or `time`.
- **DEC-4** (case). `member` MUST be a pseudonym. A person's name, address or
  number is never a member id, because ids are not erased.
- **DEC-5** (case). `payload` and `shown.text` MUST be commitments under CAN-43
  with the purposes `decision_payload` and `card`. A digest without a salt
  would let a reader guess "yes" or "no" after an erasure.
- **DEC-65** (vector). A mode, new limits and the answer to `reconcile` stand in
  `terms` and never behind a commitment. They hold nothing personal, and a
  reader must see them also when payloads are withheld or erased.
- **DEC-6** (case). `nonce` MUST come from the system's secure random source
  and be new for each decision.

### Kinds

"Run" says whether `run`, `revision` and `command` are set. "Package" says the
same of `package` and `binding`. A member that is not set is `null`.

| Kind | Meaning | Subject | Payload value | Terms | Run | Package |
|---|---|---|---|---|---|---|
| `approve` | yes to an action or to a criterion | hash of the `wait_opened` event | none | none | yes | yes |
| `decline` | no to an action, a criterion or a raise | same | none | none | yes | yes |
| `answer` | the answer to a question | same | the answer, a canonical value | none | yes | yes |
| `raise_limits` | new limits | same | none | `{"limits":…}`, the complete new limits | yes | yes |
| `reconcile` | what became of a send with no answer | same | none | `{"answer":"applied"}`, `"not_applied"` or `"unknown"` | yes | yes |
| `approve_package` | runs of this package with this binding may write in this mode, and in `test` and `dry_run`, too, data may leave for the models of the binding (LOCK-25 of [`lock.md`](lock.md)) | the package digest | none | `{"mode":"supervised"}` or `"live"` | no | yes |
| `erase` | erase these payloads | digest of the erasure statement | none | none | no | no |

`unknown` says that nobody can find out. What each answer does is JNL-83. Limits
have the shape `{"tokens","steps","asks","seconds","spend":{"USD":"2"}}`, each
member optional, with decimal text (CAN-22, CAN-23). They are an object of this
format and not a value of the language.

The hash of the `wait_opened` event covers the request, the action, the
deadline and every event before it. So one digest binds a decision to all that
led to the question.

- **DEC-7** (vector). The erasure statement is
  `{"commits":[…],"format":"mandate/erasure/1.0","ledger":…}`, where `commits`
  is the complete list, sorted, without repeats.

## The envelope

`{"record": …, "signature": …}`. All binary members are base64url (CAN-51).

| `alg` | Key | Signed bytes | Signature |
|---|---|---|---|
| `ed25519` | Ed25519 | the bytes of CAN-50 for the record | 64 bytes |
| `webauthn-es256` | P-256 | `authenticator_data ‖ SHA-256(client_data_json)` | ECDSA with SHA-256, DER |
| `webauthn-rs256` | RSA, 2048 to 4096 bits, exponent 65537 | same | RSASSA-PKCS1-v1_5 with SHA-256 |
| `webauthn-ed25519` | Ed25519 | same | 64 bytes |

A `webauthn-…` signature also carries `authenticator_data` and
`client_data_json`.

- **DEC-10** (vector). The WebAuthn challenge MUST be the 32 raw bytes of the
  decision id.
- **DEC-11** (vector). `authenticator_data` and `client_data_json` MUST be the
  bytes the browser gave. They are never written again.
- **DEC-12** (vector). An ECDSA signature with a high S is valid. A verifier
  MUST accept it.
- **DEC-13** (vector). A verifier MUST NOT compare the client data with a
  template and MUST accept members in it that it does not know. Browsers add
  some.

## The key record

A reader is given the keys it trusts; an envelope never brings its own.

`{"key","member","roles","alg","public_key","protection","rp_id","until"}`

- **DEC-20** (vector). `public_key` is SPKI DER whose raw digest is `key`. It
  MUST be the one DER form of a key that fits the table above. Refused as
  `bad_key`, or as `alg_mismatch` when it is a key for another `alg`.
- **DEC-21** (vector). For `ed25519`, `protection` is `software` and `rp_id` is
  `null`. For the others they are `authenticator` and `"localhost"`. Anything
  else is refused as `bad_key`.
- **DEC-61** (vector). `until` is the last moment at which a decision under this
  key counts, or `null`. It is compared with the time at which the decision is
  received or used, not with the signer's `at`. A lost key or one of a member
  who left gets an `until` and stays on the list, so that older exports still
  verify. Refused as `key_ended`.
- **DEC-22** (case). `authenticator` says that the key was registered through
  WebAuthn. A card or report MUST NOT call such a key hardware, because nothing
  here proves it.
- **DEC-23** (case). A registration page MUST ask for ES256, RS256 and Ed25519,
  in that order, and MUST keep RS256. It MUST ask for user verification.
- **DEC-24** (case). Pages MUST be opened as `http://localhost:<port>`. A
  browser refuses WebAuthn on `http://127.0.0.1`.

## Checking a decision

The checker holds the key records and the **context**: what the runtime asked,
or what the journal says it asked. The steps run in this order and the first
that fails names the refusal.

| Step | MUST hold | Refused as |
|---|---|---|
| **DEC-30** (vector) | features known, shape fits | see DEC-2, DEC-3 |
| **DEC-31** (vector) | `record.key` is on the list | `unknown_key` |
| **DEC-61** | the time is not later than the key's `until` | `key_ended` |
| **DEC-32** (vector) | the key's member is `record.member` | `wrong_member` |
| **DEC-33** (vector) | that member holds `record.role` | `role_not_held` |
| **DEC-64** (vector) | the binding lists `record.key` under `record.role`; see below | `key_not_bound` |
| **DEC-34** (vector) | `signature.alg` is the `alg` of the key record, and the key record is sound | `alg_mismatch`, `bad_key` |
| **DEC-35** (vector) | WebAuthn: client data is UTF-8, one JSON object, no name twice | `bad_client_data` |
| **DEC-36** (vector) | WebAuthn: `type` is `webauthn.get` | `wrong_ceremony` |
| **DEC-37** (vector) | WebAuthn: `challenge` is that of DEC-10 | `challenge_mismatch` |
| **DEC-38** (vector) | `origin` is the origin the page was served from, port included; for `ed25519` the context has none | `origin_mismatch` |
| **DEC-39** (vector) | WebAuthn: `crossOrigin` is absent or `false` | `cross_origin` |
| **DEC-40** (vector) | WebAuthn: authenticator data has at least 37 bytes | `bad_authenticator_data` |
| **DEC-41** (vector) | WebAuthn: its first 32 bytes are the SHA-256 of `rp_id` | `rp_mismatch` |
| **DEC-42** (vector) | WebAuthn: bit 0 of byte 32, the person was present | `user_not_present` |
| **DEC-43** (vector) | WebAuthn: bit 2 of byte 32, the person was verified | `user_not_verified` |
| **DEC-44** (vector) | the signature is valid over the signed bytes | `signature_invalid` |
| **DEC-45** (vector) | `ledger` is this ledger | `foreign_ledger` |
| **DEC-46** (vector) | the question allows `kind` | `wrong_kind` |
| **DEC-47** (vector) | `role` is the role that was asked | `wrong_role` |
| **DEC-48** (vector) | `package`, `binding`, `run`, `command` are those of the question | `wrong_package`, `wrong_binding`, `wrong_run`, `wrong_command` |
| **DEC-49** (vector) | `revision` is that of the run now | `stale_revision` |
| **DEC-50** (vector) | `subject` is what was asked | `wrong_subject` |
| **DEC-51** (vector) | `payload` commits to the value that came with it | `payload_mismatch` |
| **DEC-52** (vector) | `expires` is the deadline of the question | `wrong_deadline` |
| **DEC-53** (vector) | `shown` is a card that was shown for this question | `shown_mismatch` |
| **DEC-54** (vector) | that card hid nothing from the role | `not_visible_to_role` |
| **DEC-55** (vector) | the decision arrived no later than `expires` | `expired` |

For DEC-64 the runtime takes the binding whose digest is `record.binding`. For
`erase` and `reconcile` it takes the one that the latest `approve_package` in the
ledger names for the package of the run, also when that approval has expired
since, and that of the run when there is none. An owner who lost a key approves
the package with a binding that names a new one, and can then still erase and
settle an open send. The `binding` in a `reconcile` record stays that of the run.
When an erasure touches several runs, the step is done for each of them. An
export holds
only the digest of the binding: its reader cannot do this step, skips it and
relies on the roles of its own trust document.

For `approve_package` the binding of this step is the one that is being approved.
So the step alone does not keep out a key that a program added to the local list:
such a key could approve a binding that names it. This is the rule for it:
**Only an accepted key accepts a new key. When every accepted key is lost, the
list of keys is reset, and the approvals from before the reset lapse.** This
sentence is a draft and is ahead of the code: `mandate` does not do it yet. Until
it does, whoever can write to the local list can approve, as "What a decision
proves" says.

- **DEC-56** (vector). A base64url member with unused bits set is refused as
  `base64url` when it is decoded.
- **DEC-57** (case). The runtime MUST do all steps, and store the decision with
  its effect, in one transaction. A second copy of a stored decision changes
  nothing.
- **DEC-58** (case). A person's approval holds until `expires` and is never
  renewed by the runtime. After it, the person is asked again.
- **DEC-59** (case). The counter in the authenticator data MUST NOT be a reason
  to refuse. Many authenticators leave it at zero.
- **DEC-62** (case). The runtime, not the page, MUST make the text of a card. It
  makes it from the stored request (for `approve_package` the package and the
  binding, for `erase` the list of payloads), the locale, the `protection` of
  the key that will sign, which the text names, and a template that it holds
  under the digest `template`. The same input gives the same text. A page shows
  this text and adds none of its own to it. A decision over another text or an
  unknown template is `shown_mismatch`. A replay makes each text again and
  compares it (JNL-39).
- **DEC-63** (case). In a value on a card, each character that IR-5 refuses MUST
  be shown as its code, such as `[U+202E]`, in the text that is signed and on
  the page. A page MUST isolate the writing direction of each value from the
  text around it.
- **DEC-66** (case). A text, number, amount, date, month, currency or enum value
  stands on a card as IR-77 of [`ir.md`](ir.md) writes it, in every locale, with the
  codes of DEC-63. Only the words that the template adds follow the locale, among
  them those for `true`, `false` and `None`.
- **DEC-67** (case). The card for `approve_package` shows every member of the
  package document and of the binding, with its value, or, for the digest of
  the program or of the package, what it is the digest of. They are what K and
  B cover. Only `format` is not shown: it has one value. A holder of a role is
  shown with the name of the role beside its label, because two roles may have
  one label. There is no card, and the package is not offered for signing, when
  a document breaks a rule of [`lock.md`](lock.md), when one is not that of the
  program shown, or when the template cannot show a member.
- **DEC-60** (case). A page MUST NOT offer to sign a card that hides a field
  from the role.

For `approve_package` and `erase` no question exists; the context takes
`expires` from the record, and `kind`, `role` (the program's `owner`),
`subject` and the card from the event that uses the decision.

## Reserved

These feature names are given out now and have no meaning yet. A 1.0 reader
refuses each under DEC-2.

| Name | For |
|---|---|
| `decision.schedule` | approving a schedule |
| `decision.revoke` | taking back an approval |
| `decision.delegate` | deciding for another member |
| `decision.cancel` | signing a cancellation; in 1.0 stopping a run needs no signature |
| `decision.remote` | a page served over HTTPS from another machine |
| `decision.attestation` | proof that a key lives in hardware |

## Vectors

`cases.json` holds one envelope per case with its key list, its context and
what the checker says. `browser.json` holds three signatures that a real
browser made with a virtual authenticator, over a probe's statement: they test
DEC-13 and DEC-44 only. A signature from real Windows Hello hardware is not
among them. `bindings.json` says for DEC-64 whose keys count.
