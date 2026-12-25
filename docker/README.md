# The CI jobs in Docker

`scripts/docker-ci.sh` runs a job of [`ci.yml`](../.github/workflows/ci.yml) on Linux in a container, on a commit:

    scripts/docker-ci.sh checks [<commit>]
    scripts/docker-ci.sh test [<commit>]
    scripts/docker-ci.sh quick [<commit>] -- <command...>     one command, e.g. cargo test --locked -p mandate-lang
    scripts/docker-ci.sh build | selfcheck | clean

Run it from Git Bash on Windows or from a shell on Linux. The commit defaults to `HEAD`. The commit is tested, not the
working tree. The exit status is the job's.

## What reaches the container

- A pack of exactly the commit, its trees and its blobs, on standard input. Nothing of the host is mounted, so no
  ignored file (a dotenv file, say) can be there.
- The arguments of the command and `MANDATE_CI_IMAGE`, the digest of the files the image is built from. No other
  variable of the host. Compose reads `docker/empty.env` in place of a dotenv file.
- The volume `cargo-home`: crates and toolchains that were downloaded. The build folder goes with the container.

The container runs as a user without privileges, without capabilities, with an open network.

The files: `Dockerfile` (the image: Rust as in `rust-toolchain.toml`, Node as in `ci.yml`), `compose.yml`, `boot.sh`
(checks out the pack, then starts the commit's own `run-job.sh`), `run-job.sh` (the steps of the jobs), `empty.env`.
`node docker/check.mjs` holds them to `ci.yml` and to the list above, and `scripts/docker-ci.sh selfcheck` looks at a
real container.

## Several at once

At most two jobs run at once on a machine, over all worktrees (`MANDATE_CI_MAX_JOBS`); the others wait. The places are
folders in git's common directory. One whose process is gone is taken over.

## Not here

Windows and macOS. `scripts/docker-ci.sh quick HEAD -- sh scripts/cross-clippy.sh` runs clippy on the code for them
without linking; only CI builds and tests there.
