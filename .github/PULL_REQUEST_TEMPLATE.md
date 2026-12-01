## Rule or behaviour affected

What the change does, in plain English: the rule, command or behaviour that
differs after it.

## Specification

The section of `spec/` that states it, linked. If the specification changes,
say how.

## Checks run

- [ ] `npm run typecheck`
- [ ] `npm test`
- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets --locked -- -D warnings`
- [ ] `cargo test --locked`
- [ ] A new diagnostic has a case under `conformance/`

List anything else you ran, and anything you could not run.

## Stored outputs

- [ ] No file under `vectors/` changed.
- [ ] Files under `vectors/` changed. Which ones, and why the new bytes are
      right:

## Other

- [ ] No secrets, and no credential-shaped test values (use plain words such
      as `"made-up"`).
