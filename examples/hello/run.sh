#!/bin/sh
# The hello example from start to end, with the `mandate` on the path:
#
#   sh run.sh [<directory>]
#
# It works in <directory> (made if missing, refused if it holds anything; default: a new temporary directory, which is
# kept so that you can look at it), copies the example's files there, and runs each command of README.md in turn. It
# stops with exit status 1 at the first command whose result is not the expected one. It needs no model, no API key and
# no network: the person's key is made while it runs, and the runtime keeps its state in <directory>/.mandate.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
if [ "$#" -gt 0 ]; then
  work="$1"
  if [ -d "$work" ] && [ -n "$(ls -A "$work")" ]; then
    printf 'run.sh: %s is not empty (an earlier run?): name a new or empty directory, or none\n' "$work" >&2
    exit 2
  fi
  mkdir -p "$work"
else
  work="$(mktemp -d)"
fi
cp "$here/hello.mdt" "$here/mandate.runtime.json" "$here/lock.template.json" "$work/"
cd "$work"

step() { printf '\n== %s\n' "$*"; }
fail() {
  printf 'run.sh: %s\n' "$*" >&2
  exit 1
}
# expect <output> <text>: the output holds the text, or the example stops.
expect() {
  case "$1" in
    *"$2"*) ;;
    *) fail "expected the output to contain: $2" ;;
  esac
}

step "mandate --version"
out="$(mandate --version)"
echo "$out"
expect "$out" "mandate "

step "Check the program"
out="$(mandate check hello.mdt)"
echo "$out"
expect "$out" "ok sha256:"

step "Make the reviewer's key, and the lock that names her"
out="$(mandate key new --out people/ana.key)"
echo "$out"
key_id="$(printf '%s\n' "$out" | sed -n 's/^key \(sha256:[0-9a-f]*\)$/\1/p')"
[ -n "$key_id" ] || fail "mandate key new printed no key id"
mkdir -p .mandate/decision-keys
cp "people/${key_id#sha256:}.pem" .mandate/decision-keys/
sed "s/KEY_ID/$key_id/" lock.template.json > hello.lock.json
cat hello.lock.json

step "Show the program's card"
out="$(mandate view hello.mdt --card --lock hello.lock.json)"
echo "$out"
expect "$out" "# hello 0.1: Greet"
expect "$out" "| reviewer | ana |"

step "Start a run"
out="$(mandate run hello.mdt --workflow Greet --input '{"g":{"text":"Hello, world"}}' --lock hello.lock.json --run-id hello-1)"
echo "$out"
expect "$out" "run hello-1  Greet  waiting"

step "The run waits for the reviewer"
out="$(mandate status hello-1)"
echo "$out"
expect "$out" "waiting for: reviewer to approve Approved.approved"
revision="$(printf '%s\n' "$out" | sed -n 's/^run hello-1  Greet  waiting  revision \([0-9]*\)$/\1/p')"
[ -n "$revision" ] || fail "mandate status printed no revision"

step "Approve as the reviewer"
out="$(mandate approve hello-1 --revision "$revision" --key people/ana.key)"
echo "$out"
expect "$out" "succeeded"

step "The run has finished"
out="$(mandate status hello-1)"
echo "$out"
expect "$out" "run hello-1  Greet  succeeded"
expect "$out" 'result: "sent"'
expect "$out" "decision approve by ana as reviewer: signed"

step "Export the journal, and the public key its anchors are signed with"
mandate journal key --out anchor.pem
mandate journal export hello-1 --out export.json

step "Verify the export"
out="$(mandate journal verify export.json --key anchor.pem)"
echo "$out"
expect "$out" "verified: run hello-1"

step "A copy with its result changed is refused"
sed 's/"result": "sent"/"result": "Sent"/' export.json > tampered.json
code=0
out="$(mandate journal verify tampered.json --key anchor.pem)" || code=$?
echo "$out"
[ "$code" -eq 1 ] || fail "the changed copy: exit status $code, not 1"
expect "$out" "chain_broken"

printf '\nThe example ran to the end. Its files are in %s\n' "$work"
