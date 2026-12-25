#!/bin/bash
# Runs the ignored tests of linux.rs on a real Secret Service, GNOME Keyring, on
# a D-Bus of its own, in the container of scripts/docker-ci.sh:
#
#   scripts/docker-ci.sh quick HEAD -- bash crates/mandate-vault/tests/secret-service.sh
#
# The packages come from the archive that the image was built from; they are
# unpacked into a new folder, so nothing is installed and no root is needed.
set -euo pipefail

work="$(mktemp -d)"
bus_pid= ring_pid=
stop() {
  if [ -n "$ring_pid" ]; then kill -CONT "$ring_pid" 2>/dev/null || true; kill "$ring_pid" 2>/dev/null || true; wait "$ring_pid" 2>/dev/null || true; ring_pid=; fi
}
trap 'stop; [ -z "$bus_pid" ] || kill "$bus_pid"; rm -rf "$work"' EXIT

mkdir -p "$work"/{lists/partial,cache/archives/partial,root,home,run}
chmod 700 "$work/run"
apt=(apt-get -qq -o "Dir::State::Lists=$work/lists" -o "Dir::Cache=$work/cache" -o Debug::NoLocking=1)
"${apt[@]}" update
"${apt[@]}" install -y --no-install-recommends --download-only dbus-daemon gnome-keyring
for deb in "$work"/cache/archives/*.deb; do dpkg-deb -x "$deb" "$work/root"; done

cargo test --locked -p mandate-vault --test linux --no-run
tests="$(cargo test --locked -p mandate-vault --test linux --no-run --message-format=json 2>/dev/null \
  | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -n 1)"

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
  timeout 60 "$tests" --ignored --exact "$1" | tee "$work/out"
  grep -q '1 passed' "$work/out"
  ran=$((ran + 1))
}

echo "--- a bus without a Secret Service"
check it_is_unavailable
echo "--- a Secret Service without a default collection"
start
check it_is_unavailable
echo "--- unlocked"
start --unlock
check the_contract_holds
check an_entry_that_is_there_twice_is_refused
check another_program_may_set_and_remove_at_the_same_time
check keep_an_entry
echo "--- stopped, and going on"
kill -STOP "$ring_pid"
check it_is_unavailable
kill -CONT "$ring_pid"
check the_contract_holds
echo "--- started again, locked"
start
check it_is_locked
echo "--- started again, unlocked"
start --unlock
check the_entry_is_still_there
echo "real Secret Service: $ran of 10 passed"
