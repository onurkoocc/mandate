#!/bin/bash
# Runs the ignored tests of keys.rs on a real Secret Service, GNOME Keyring, on
# a D-Bus of its own, and then the tests of the exams, the models and the
# rehearsals with the ledger that is made there, which is sealed. It is a step of
# the job `test` on Linux. Alone, in the container of scripts/docker-ci.sh:
#
#   scripts/docker-ci.sh quick HEAD -- bash crates/mandate-app/tests/key-store.sh
#
# The packages come from the archive that the image was built from; they are
# unpacked into a new folder, so nothing is installed and no root is needed.
set -euo pipefail

work="$(mktemp -d)"
bus_pid= ring_pid=
stop() {
  if [ -n "$ring_pid" ]; then kill "$ring_pid" 2>/dev/null || true; wait "$ring_pid" 2>/dev/null || true; ring_pid=; fi
}
trap 'stop; [ -z "$bus_pid" ] || kill "$bus_pid"; rm -rf "$work"' EXIT

mkdir -p "$work"/{lists/partial,cache/archives/partial,root,home,run}
chmod 700 "$work/run"
apt=(apt-get -qq -o "Dir::State::Lists=$work/lists" -o "Dir::Cache=$work/cache" -o Debug::NoLocking=1)
"${apt[@]}" update
"${apt[@]}" install -y --no-install-recommends --download-only --reinstall dbus-bin dbus-daemon gnome-keyring
for deb in "$work"/cache/archives/*.deb; do dpkg-deb -x "$deb" "$work/root"; done

suites=(qualify models rehearse)
built=(cargo test --locked -p mandate-app --no-run --test keys)
for suite in "${suites[@]}"; do built+=(--test "$suite"); done
"${built[@]}"
"${built[@]}" --message-format=json 2>/dev/null >"$work/built"
program() { # <name of a test file>
  sed -n "s/.*\"executable\":\"\([^\"]*\/$1-[^\"]*\)\".*/\1/p" "$work/built" | tail -n 1
}
tests="$(program keys)"

libs="$work/root/usr/lib/x86_64-linux-gnu:$work/root/lib/x86_64-linux-gnu"
export HOME="$work/home" XDG_RUNTIME_DIR="$work/run" XDG_DATA_HOME="$work/home/data"
export GSETTINGS_BACKEND=memory
cat >"$work/bus.conf" <<XML
<busconfig>
  <type>session</type>
  <listen>unix:path=$work/run/bus</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
XML
LD_LIBRARY_PATH="$libs" "$work/root/usr/bin/dbus-daemon" --config-file="$work/bus.conf" --nofork &
bus_pid=$!
until [ -S "$work/run/bus" ]; do kill -0 "$bus_pid"; sleep 0.1; done
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/run/bus"

owned() {
  LD_LIBRARY_PATH="$libs" "$work/root/usr/bin/dbus-send" --session --print-reply=literal --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner string:org.freedesktop.secrets | grep -q true
}
start() { # [--unlock], with the password in $work/word
  stop
  while owned; do sleep 0.1; done
  LD_LIBRARY_PATH="$libs" "$work/root/usr/bin/gnome-keyring-daemon" --foreground --components=secrets \
    --control-directory="$work/run/ring" "$@" <"$work/word" &
  ring_pid=$!
  until owned; do kill -0 "$ring_pid"; sleep 0.1; done
}
printf made-up >"$work/word"
ran=0
check() {
  timeout 300 "$tests" --ignored --exact "$1" | tee "$work/out"
  grep -q '1 passed' "$work/out"
  ran=$((ran + 1))
}

echo "--- unlocked"
start --unlock
check with_a_key_store_the_ledger_is_sealed_and_a_lost_key_loses_no_event
check with_a_key_store_a_typed_secret_is_kept_there_alone
check with_a_key_store_that_is_away_or_lost_its_key_runs_are_seen_and_stopped
# One test after the other: GNOME Keyring can end itself when many programs open
# a session at once (`gkd_secret_service_get_pkcs11_session`).
echo "--- the exams, the models and the rehearsals with a sealed ledger"
for suite in "${suites[@]}"; do
  MANDATE_TEST_SEALED=1 timeout 1200 "$(program "$suite")" --test-threads=1 | tee "$work/out"
  grep -q 'test result: ok. [1-9]' "$work/out"
done
echo "--- started again, locked"
start
check with_a_locked_key_store_no_ledger_is_made
echo "real key store: $ran of 4 passed, and ${#suites[@]} suites with a sealed ledger"
