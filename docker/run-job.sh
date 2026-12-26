#!/bin/bash
# The steps of the jobs of .github/workflows/ci.yml, run in the job container on
# the commit under test:
#
#   run-job.sh <job> <commit sha> [command...]
#
# docker/check.mjs fails when a step of ci.yml is not here, in the same order.
set -eu

job="${1:?usage: run-job.sh <job> <sha> [command...]}"
sha="${2:?usage: run-job.sh <job> <sha> [command...]}"
shift 2

started="$(date +%s)"
step() { echo; echo "=== [+$(($(date +%s) - started)) s] $*"; }

cd /ci/repo

job_checks() {
  rustup toolchain install
  step "cargo fmt"
  cargo fmt --check
  step "cargo clippy"
  cargo clippy --all-targets --locked -- -D warnings
  step "The Docker environment is what the workflow pins"
  node docker/check.mjs
  step "The vectors, the run cases and the pages of spec/v1 agree"
  node vectors/v1/make-a.mjs --check
  node vectors/v1/make-b.mjs
  node vectors/v1/values/make.mjs --check
  node conformance/run/check.mjs
  node scripts/rules.mjs
  node scripts/faults.mjs
  step "The links of the pages lead somewhere"
  node scripts/links.mjs
}

job_test() {
  rustup toolchain install
  step "cargo clippy"
  cargo clippy --all-targets --locked -- -D warnings
  step "All tests, with the run cases, the twins and the changed bytes"
  cargo test --locked --no-fail-fast
  step "The sealed ledger on a real key store"
  bash crates/mandate-app/tests/key-store.sh
  step "Build the commands"
  cargo build --locked -p mandate-app -p verify-journal
  step "The example from a new folder to a verified export"
  node scripts/hello.mjs target/debug
}

# What scripts/docker-ci.sh selfcheck asks from inside the container. Names
# only: no value of a variable is printed.
job_selfcheck() {
  fail=0
  ok() { echo "ok:   $*"; }
  bad() { echo "FAIL: $*"; fail=1; }

  found="$(find /ci /cache /home/ci -name .env 2>/dev/null || true)"
  if [ -z "$found" ]; then ok "no file named .env in /ci, /cache or the home directory"; else bad "a .env exists: $found"; fi
  for name in CLAUDE_API_KEY CLAUDE_WORKSPACE_ID MANDATE_GITHUB_TOKEN GITHUB_TOKEN GH_TOKEN ANTHROPIC_API_KEY; do
    if env | cut -d= -f1 | grep -qx "$name"; then bad "the variable $name is set"; else ok "the variable $name is not set"; fi
  done
  if [ "$(git rev-parse HEAD)" = "$sha" ] && [ -f .git/shallow ] && [ "$(git rev-list --count HEAD)" = 1 ]; then ok "HEAD is the tested commit $sha, of depth 1"; else bad "HEAD is not the tested commit, or not of depth 1"; fi
  setuid="$(find / -xdev \( -perm -4000 -o -perm -2000 \) -type f 2>/dev/null | head -n 5 || true)"
  if [ -z "$setuid" ]; then ok "no setuid or setgid file in the image"; else bad "setuid or setgid files: $setuid"; fi
  if [ -e /var/run/docker.sock ] || [ -e /run/docker.sock ]; then bad "a Docker socket is present"; else ok "no Docker socket"; fi
  if [ "$(id -u)" = 1000 ]; then ok "runs as uid 1000, not root"; else bad "runs as uid $(id -u)"; fi
  if [ -d /mnt/c ] || [ -d /c/Users ]; then bad "a Windows drive is visible"; else ok "no Windows drive visible"; fi
  [ "$fail" = 0 ]
}

case "$job" in
  checks) job_checks ;;
  test) job_test ;;
  selfcheck) job_selfcheck ;;
  quick) "$@" ;;
  *) echo "unknown job $job"; exit 2 ;;
esac
