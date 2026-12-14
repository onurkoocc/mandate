#!/bin/sh
# The install its README gives, tried on the tarball of scripts/pack.mjs, the hello example run from the copy it
# installed, and the path `mandate init` gives a person from an empty folder to an export that verifies, timed:
#
#   sh scripts/quickstart.sh <mandate-<version>.tgz> <new directory> [<verify-journal executable>]
#
# It installs the tarball globally (`npm install -g`, into the prefix <directory>/global, with its cache in
# <directory>/npm-cache) with no registry for the @mandate scope, which is not ours on npm: the install succeeds only
# if @mandate/bridge and @mandate/runtime come from the tarball, bundled. It checks that no optional package was
# installed (the tarball lists none), then runs `mandate --version` and examples/hello/run.sh of the installed copy,
# in <directory>/hello. Then it runs `mandate init` in the empty <directory>/init and the seven commands init prints,
# as printed and in order (spec 0.8, G4). The install and every command after it run in <directory> with an
# environment of HOME (<directory>; USERPROFILE too, which Node reads for the home on Windows) and PATH alone (so no
# MANDATE_WASM and no npm settings of the caller; PATH is Node's and the system's, and after the install the install's
# bin directory first). The quickstart job of ci.yml and the release workflow run it; the release workflow gives no
# third argument.
#
# With a verify-journal executable (a separate Rust executable, not in the npm package), it verifies init's export
# with it into <directory>/init/native-report.json, and checks that a copy with one byte changed is refused, into
# <directory>/init/native-tampered.json. Without one, it says those steps were not run.
#
# Time: three intervals, each read from the clock and summed in whole nanoseconds: the install (`npm install -g`), the
# first signed run (`mandate init` and the commands it prints up to `approve`, which ends the run as succeeded) and the
# verification (`journal key`, `journal export` and `journal verify`). Nothing else is timed: not `npm ci`, the
# build, the packing or the build of verify-journal (done before this script), not the hello example, and not the
# steps with verify-journal. Their sum must be less than 300 seconds: 300 s or more ends the script with 1. The clock
# is the command QUICKSTART_CLOCK names (default `date +%s%N`), read exactly six times; what it prints must be digits.
set -eu

usage() { echo "usage: sh scripts/quickstart.sh <tarball> <new directory> [<verify-journal executable>]" >&2; exit 2; }
[ "$#" -eq 2 ] || [ "$#" -eq 3 ] || usage
verifier=""
if [ "$#" -eq 3 ]; then
  if [ ! -f "$3" ] || [ ! -x "$3" ]; then echo "quickstart: $3 is not an executable file" >&2; exit 2; fi
  verifier="$(cd "$(dirname "$3")" && pwd)/$(basename "$3")"
fi
tarball="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
work="$2"
version="$(node "$(dirname "$0")/version.mjs")"
if [ -d "$work" ] && [ -n "$(ls -A "$work")" ]; then echo "quickstart: $work is not empty" >&2; exit 2; fi
mkdir -p "$work"
work="$(cd "$work" && pwd)"
prefix="$work/global"

# One reading of the clock, in nanoseconds. Shell arithmetic is done in the shell's intmax_t, 64 bits in dash and in
# bash, which holds 9223372036854775807: a reading of at most 19 digits that does not start with 9 (a reading of date +%s%N
# starts with 9 from the year 2255) fits, and so does the difference of two readings, but the sum of three differences need
# not: it is taken only when each difference is under the limit (see the end of the script). Leading zeros are taken off,
# so that no reading is read as octal.
clock() {
  reading="$(sh -c "${QUICKSTART_CLOCK:-date +%s%N}")" || { echo "quickstart: the clock (${QUICKSTART_CLOCK:-date +%s%N}) failed" >&2; exit 2; }
  case "$reading" in
    '' | *[!0-9]*) echo "quickstart: the clock printed \"$reading\", which is not a number of nanoseconds" >&2; exit 2 ;;
  esac
  case "${#reading}:$reading" in
    19:9*) echo "quickstart: the clock printed $reading, more than the shell's arithmetic is taken to hold" >&2; exit 2 ;;
  esac
  if [ "${#reading}" -gt 19 ]; then echo "quickstart: the clock printed $reading, more digits than the shell's arithmetic holds" >&2; exit 2; fi
  reading="${reading#"${reading%%[!0]*}"}"
  echo "${reading:-0}"
}
# Nanoseconds as seconds with three decimals, the rest cut (not rounded).
seconds() { printf '%d.%03d' "$(($1 / 1000000000))" "$(($1 / 1000000 % 1000))"; }

path="$(dirname "$(command -v node)"):/usr/bin:/bin"
# On Windows, Node needs SYSTEMROOT and a temporary directory; elsewhere these are unset and nothing is added.
clean_in() {
  at="$1"
  shift
  (cd "$at" && env -i HOME="$work" USERPROFILE="$work" PATH="$path" ${SYSTEMROOT:+SYSTEMROOT="$SYSTEMROOT"} ${TEMP:+TEMP="$TEMP"} ${TMP:+TMP="$TMP"} "$@")
}
clean() { clean_in "$work" "$@"; }

echo "== npm install -g $tarball"
install_start="$(clock)"
clean npm install --global --prefix "$prefix" --cache "$work/npm-cache" --no-audit --no-fund --@mandate:registry=http://127.0.0.1:9/ "$tarball"
install_end="$(clock)"
root="$(clean npm root --global --prefix "$prefix")"
# npm puts a global command in <prefix>/bin, and on Windows in <prefix> itself.
if [ -d "$prefix/bin" ]; then bin="$prefix/bin"; else bin="$prefix"; fi
for p in @microsoft @temporalio; do
  if [ -e "$root/mandate/node_modules/$p" ] || [ -e "$root/$p" ]; then echo "quickstart: $p was installed, and the tarball lists no optional package" >&2; exit 1; fi
done
path="$bin:$path"

echo "== mandate --version"
out="$(clean mandate --version)"
echo "$out"
if [ "$out" != "mandate $version" ]; then echo "quickstart: mandate --version printed $out, not mandate $version" >&2; exit 1; fi

echo "== examples/hello/run.sh of the installed copy"
clean sh "$root/mandate/examples/hello/run.sh" "$work/hello"

# The commands init prints, each run as printed, with `sh -c`, in <directory>/init.
init="$work/init"
mkdir "$init"
expect() {
  case "$1" in
    *"$2"*) ;;
    *) echo "quickstart: expected the output of $3 to contain: $2" >&2; exit 1 ;;
  esac
}
printed() { printf '%s\n' "$commands" | sed -n "$1p"; }
run_printed() {
  line="$(printed "$1")"
  echo "\$ $line"
  out="$(clean_in "$init" sh -c "$line")"
  echo "$out"
}

echo "== mandate init, and the commands it prints, in $init"
first_start="$(clock)"
out="$(clean_in "$init" mandate init)"
echo "$out"
commands="$(printf '%s\n' "$out" | sed -n '/^next:$/,$ s/^  //p')"
if [ "$(printf '%s\n' "$commands" | wc -l)" -ne 7 ]; then echo "quickstart: mandate init printed $(printf '%s\n' "$commands" | wc -l) commands, not 7" >&2; exit 1; fi
run_printed 1
expect "$out" "ok sha256:" "$line"
run_printed 2
expect "$out" "run hello-1  Greet  waiting" "$line"
run_printed 3
expect "$out" "revision 2" "$line"
run_printed 4
expect "$out" "succeeded" "$line"
first_end="$(clock)"

verify_start="$(clock)"
run_printed 5
run_printed 6
run_printed 7
expect "$out" "verified: run hello-1" "$line"
verify_end="$(clock)"

if [ -n "$verifier" ]; then
  echo "== $verifier verifies init's export, and refuses the copy with one byte changed"
  code=0
  "$verifier" "$init/export.json" --key "$init/anchor.pem" > "$init/native-report.json" || code=$?
  cat "$init/native-report.json"
  if [ "$code" -ne 0 ]; then echo "quickstart: verify-journal on the export: exit $code, not 0" >&2; exit 1; fi
  if ! grep -q '^  "status": "verified",$' "$init/native-report.json"; then echo "quickstart: verify-journal did not report the export verified" >&2; exit 1; fi
  sed 's/"result": "sent"/"result": "Sent"/' "$init/export.json" > "$init/tampered.json"
  if [ "$(cmp -l "$init/export.json" "$init/tampered.json" | wc -l)" -ne 1 ]; then echo "quickstart: tampered.json is not the export with one byte changed" >&2; exit 1; fi
  code=0
  "$verifier" "$init/tampered.json" --key "$init/anchor.pem" > "$init/native-tampered.json" || code=$?
  cat "$init/native-tampered.json"
  if [ "$code" -ne 1 ]; then echo "quickstart: verify-journal on the copy with one byte changed: exit $code, not 1" >&2; exit 1; fi
  if ! grep -q '"code": "chain_broken",' "$init/native-tampered.json"; then echo "quickstart: verify-journal did not report the changed copy as chain_broken" >&2; exit 1; fi
  condition="with a prebuilt verify-journal executable; it is a separate Rust executable and is not in the npm package"
else
  condition="the native verifier steps were not run: no verify-journal path was given"
fi

if [ "$install_end" -lt "$install_start" ] || [ "$first_end" -lt "$first_start" ] || [ "$verify_end" -lt "$verify_start" ]; then
  echo "quickstart: the clock went backwards: an end reading is below its start reading, so no time can be told" >&2
  exit 2
fi
install_ns=$((install_end - install_start))
first_ns=$((first_end - first_start))
verify_ns=$((verify_end - verify_start))
limit_ns=300000000000
# Each interval fits (the difference of two readings of at most 19 digits that do not start with 9), the sum of three
# might not: an interval at or over the limit ends the script before they are added, and the total is not printed.
if [ "$install_ns" -ge "$limit_ns" ] || [ "$first_ns" -ge "$limit_ns" ] || [ "$verify_ns" -ge "$limit_ns" ]; then
  echo "quickstart: install $(seconds "$install_ns") s, first signed run $(seconds "$first_ns") s, verification $(seconds "$verify_ns") s; one of them alone is at or over the limit of 300 s (exclusive), and the total is not added" >&2
  exit 1
fi
total_ns=$((install_ns + first_ns + verify_ns))
if [ -n "$verifier" ]; then sep=","; else sep=";"; fi
echo "quickstart: install $(seconds "$install_ns") s, first signed run $(seconds "$first_ns") s, verification $(seconds "$verify_ns") s, total $(seconds "$total_ns") s (limit 300 s, exclusive)$sep $condition"
if [ "$total_ns" -ge "$limit_ns" ]; then echo "quickstart: the path took $(seconds "$total_ns") s, and must take less than 300 s" >&2; exit 1; fi
