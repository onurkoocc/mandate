#!/bin/sh
# The install its README gives, tried on the tarball of scripts/pack.mjs, and the hello example run from the copy it
# installed:
#
#   sh scripts/quickstart.sh <mandate-<version>.tgz> <new directory>
#
# It installs the tarball globally (`npm install -g`, into the prefix <directory>/global, with its cache in
# <directory>/npm-cache) with no registry for the @mandate scope, which is not ours on npm: the install succeeds only
# if @mandate/bridge and @mandate/runtime come from the tarball, bundled. It checks that no optional package was
# installed (the tarball lists none), then runs `mandate --version` and examples/hello/run.sh of the installed copy,
# in <directory>/hello. The install and every command after it run in <directory> with an environment of HOME
# (<directory>; USERPROFILE too, which Node reads for the home on Windows) and PATH alone (so no MANDATE_WASM and no
# npm settings of the caller; PATH is Node's and the system's, and after the install the install's bin directory
# first). The quickstart job of ci.yml and the release workflow run it.
set -eu

[ "$#" -eq 2 ] || { echo "usage: sh scripts/quickstart.sh <tarball> <new directory>" >&2; exit 2; }
tarball="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
work="$2"
version="$(node "$(dirname "$0")/version.mjs")"
if [ -d "$work" ] && [ -n "$(ls -A "$work")" ]; then echo "quickstart: $work is not empty" >&2; exit 2; fi
mkdir -p "$work"
work="$(cd "$work" && pwd)"
prefix="$work/global"

path="$(dirname "$(command -v node)"):/usr/bin:/bin"
# On Windows, Node needs SYSTEMROOT and a temporary directory; elsewhere these are unset and nothing is added.
clean() { (cd "$work" && env -i HOME="$work" USERPROFILE="$work" PATH="$path" ${SYSTEMROOT:+SYSTEMROOT="$SYSTEMROOT"} ${TEMP:+TEMP="$TEMP"} ${TMP:+TMP="$TMP"} "$@"); }

echo "== npm install -g $tarball"
clean npm install --global --prefix "$prefix" --cache "$work/npm-cache" --no-audit --no-fund --@mandate:registry=http://127.0.0.1:9/ "$tarball"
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
