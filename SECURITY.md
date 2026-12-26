# Security policy

## Reporting a vulnerability

Use GitHub's private vulnerability reporting for this repository: open the
repository's **Security** tab and choose **Report a vulnerability**. Do not
open a public issue or pull request for a vulnerability.

If **Report a vulnerability** is not offered, open an issue that asks for a
private contact and gives no details of the problem; the maintainer replies
with a way to send them.

Say what you did, what you expected and what happened, and give the
smallest program and command that show it. Do not include real
credentials or personal data. The maintainer answers through the same
report.

## Supported versions

Fixes go to the latest release, 1.0.0 today, and to `main`. The language
`mandate @ 1.0` in this tree is not released yet; report its defects the same
way.

## What counts as a vulnerability

A defect that lets one of these happen:

- a program reads, writes or sends what its card did not say;
- a run in `supervised` or `live` starts or writes without the approval it
  needs;
- anything is sent for a model before a card with this program and this binding
  is signed, to another address than the card shows, or of a higher class than
  `model_classes` in the settings lets go there. A model of an Ollama on this
  computer needs no signature in `test` and `dry_run`. `qualify` needs no card:
  it sends made-up questions and nothing of yours, after a `yes` in the terminal
  to the address that it shows;
- a decision is forged, or taken for another program, run or question than the
  one it was signed for;
- a change to an exported journal is not found by `verify-journal`;
- a tool of the MCP server signs, approves or answers, asks a live model, or
  shows data of a run;
- a secret is printed, stored outside the key store of the system, or given to
  another program than its adapter or another service than its model;
- a ledger is made without encryption when nobody asked for `ledger new --plain`,
  or its key or a value of a run can be read in the file of an encrypted ledger;
- a file of input makes a reader crash, hang, reach outside its folder or lose
  a row without saying so.

## What does not

The limits listed in [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) are known,
and are not vulnerabilities. A way to go beyond them is: for example, a bypass
of a protection that the page says holds.

A weakness in a dependency is handled by the repository's supply-chain
checks. Report it here only if Mandate's use of the dependency is what makes
it exploitable.
