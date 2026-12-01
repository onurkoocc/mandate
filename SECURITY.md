# Security policy

## Reporting a vulnerability

Use GitHub's private vulnerability reporting for this repository: open the
repository's **Security** tab and choose **Report a vulnerability**. Do not
open a public issue or pull request for a vulnerability.

If **Report a vulnerability** is not offered, open an issue that asks for a
private contact and gives no details of the problem; the maintainer replies
with a way to send them.

Say what you did, what you expected and what happened, and give the
smallest program, lock and command that show it. Do not include real
credentials or personal data. The maintainer answers through the same
report.

## Supported versions

Fixes go to the latest 1.0.x release. Language versions 0.1 to 0.7 are part
of 1.0 and are covered by it.

## What counts as a vulnerability

A defect that lets one of these happen:

- an agent, or a program, acts outside the authority a person signed;
- a signed decision, or signed evidence, is forged or bypassed;
- the tamper evidence of the journal is broken, so that a change to a
  chained journal is not found by the verifier;
- restricted data reaches a model that may not receive it, other than by
  the known way in languages 0.3 to 0.5 that
  [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md#data-classes) lists.

## What does not

The limits listed in [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) and the
exceptions the invariants in [`README.md`](README.md#invariants) state are
known, and are not vulnerabilities. A way to go beyond them is: for example,
a bypass of a limit that the page says holds.

A weakness in a dependency is handled by the repository's supply-chain
checks. Report it here only if Mandate's use of the dependency is what makes
it exploitable.
