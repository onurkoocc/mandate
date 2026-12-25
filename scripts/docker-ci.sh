#!/usr/bin/env bash
# Runs a job of .github/workflows/ci.yml in Docker, on a commit of this repository (docker/README.md):
#
#   scripts/docker-ci.sh <checks|test> [<commit>]
#   scripts/docker-ci.sh quick [<commit>] -- <command...>     one command, e.g. cargo test --locked -p mandate-lang
#   scripts/docker-ci.sh build | selfcheck | clean
#
# It tests a commit, not the working tree: a pack of exactly that commit is piped into the container. Nothing of the
# host is mounted, no variable of the host reaches a container, and Compose reads no dotenv file. The exit status is
# the job's. At most MANDATE_CI_MAX_JOBS (default 2) jobs run at once across all worktrees; the others wait.
#
# Run it from Git Bash on Windows or from a shell on Linux. docker/check.mjs pins every line of this file that reaches
# Docker or feeds a container.
set -u

# Git Bash would rewrite every argument that looks like a path.
export MSYS_NO_PATHCONV=1
export MSYS2_ARG_CONV_EXCL='*'

# A COMPOSE_* variable of the host changes what Compose reads.
for v in $(compgen -e | grep '^COMPOSE_' || true); do unset "$v"; done

die() { echo "docker-ci: $*" >&2; exit 2; }

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(dirname "$here")"
docker_dir="$root/docker"
[ -f "$docker_dir/compose.yml" ] || die "no docker/compose.yml beside this script"

# The path as the Docker CLI wants it: C:/Users/... under Git Bash, unchanged on Linux.
native() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi; }

root_native="$(native "$root")"
command -v docker >/dev/null 2>&1 || die "Docker is not on the PATH"
dd="$(native "$docker_dir")"

# Compose, reading only the files named here. The empty env file stops it from loading a dotenv file.
dc() { docker compose --project-directory "$dd" --env-file "$dd/empty.env" -f "$dd/compose.yml" "$@"; }
# The same with one more compose file, for the selfcheck.
dcp() { docker compose --project-directory "$dd" --env-file "$dd/empty.env" -f "$dd/compose.yml" -f "$1" "${@:2}"; }
# The control of the selfcheck: a call that does let Compose read a dotenv file.
control_loads_dotenv() { ( cd "$tmp" && docker compose --project-directory "$ntmp" --profile run -f "$dd/compose.yml" -f "$ntmp/probe.yml" config 2>/dev/null | grep -q 'made-up-plain-words' ); }
insp() { docker inspect --format "$2" "$1"; }
rm_container() { docker rm -f "$1" >/dev/null 2>&1; }
container_of() { docker ps -aq --filter "name=^$1\$"; }
# One commit, its trees and its blobs, from git's objects with no conversion of any kind.
pack_of_commit() { git --no-replace-objects -C "$root_native" rev-list --objects --no-walk "$1" | git --no-replace-objects -C "$root_native" pack-objects --stdout -q; }

usage() {
  sed -n '2,6p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

job="${1:-}"
[ -n "$job" ] || usage
shift

commit_arg="HEAD"
cmd=()
if [ "$#" -gt 0 ] && [ "$1" != "--" ]; then
  commit_arg="$1"
  shift
fi
if [ "$#" -gt 0 ] && [ "$1" = "--" ]; then
  shift
  cmd=("$@")
elif [ "$#" -gt 0 ]; then
  die "unexpected arguments: $*"
fi

max_jobs="${MANDATE_CI_MAX_JOBS:-2}"
case "$max_jobs" in '' | *[!0-9]* | 0) die "MANDATE_CI_MAX_JOBS must be a whole number of at least 1" ;; esac

start="$(date +%s)"
finish() { # <label> <status>
  local took=$(($(date +%s) - start))
  if [ "$2" -eq 0 ]; then echo "docker-ci: $1 PASS (${took} s)"; else echo "docker-ci: $1 FAIL, exit $2 (${took} s)"; fi
  exit "$2"
}

resolve() {
  sha="$(git -C "$root_native" rev-parse --verify --quiet "$commit_arg^{commit}")" || die "no such commit: $commit_arg"
  # Which checkout built an image: boot.sh computes the same digest from its copies in the image.
  image_digest="$(cat "$docker_dir/Dockerfile" "$docker_dir/.dockerignore" "$docker_dir/boot.sh" | sha256sum | cut -d' ' -f1)"
  if [ "$commit_arg" = HEAD ]; then
    local dirty
    dirty="$(git -C "$root_native" status --porcelain)"
    if [ -n "$dirty" ]; then
      echo "docker-ci: WARNING: the working tree has uncommitted changes, which are NOT tested (the commit $sha is):" >&2
      printf '%s\n' "$dirty" | head -n 10 | sed 's/^/docker-ci:   /' >&2
    fi
  fi
}

ensure_image() {
  local log
  log="$(mktemp)"
  if ! dc --profile run build runner >"$log" 2>&1; then
    cat "$log"
    rm -f "$log"
    die "the image did not build"
  fi
  rm -f "$log"
}

# ── places for the jobs: lock directories in the common git directory, so that every worktree shares them ──────────

git_dir="$(git -C "$root_native" rev-parse --path-format=absolute --git-common-dir)" || die "not a git repository"
slot_dir=""

# Whether the holder of a lock is gone: no process and no job container of it is there. A lock without a process is
# stale after two minutes, any lock after six hours.
lock_stale() { # <dir>
  local d="$1" pid
  [ -d "$d" ] || return 1
  if [ -n "$(find "$d" -maxdepth 0 -mmin +360 2>/dev/null)" ]; then return 0; fi
  pid="$(cat "$d/pid" 2>/dev/null || true)"
  if [ -z "$pid" ]; then [ -n "$(find "$d" -maxdepth 0 -mmin +2 2>/dev/null)" ]; return; fi
  if kill -0 "$pid" 2>/dev/null; then return 1; fi
  if [ -n "$(container_of "mandate-ci-job-$pid")" ]; then return 1; fi
  return 0
}

# Takes the lock when it is free or stale. A second directory guards the recovery, and staleness is judged again under
# it, so that no waiter removes a lock that another has just taken.
try_lock() { # <dir>
  local d="$1"
  if mkdir "$d" 2>/dev/null; then printf '%s\n' "$$" >"$d/pid"; return 0; fi
  if lock_stale "$d"; then
    if mkdir "$d.recover" 2>/dev/null; then
      if lock_stale "$d"; then
        echo "docker-ci: recovering a stale lock ($(basename "$d"), holder $(cat "$d/pid" 2>/dev/null || echo unknown))"
        rm -rf "$d"
      fi
      rmdir "$d.recover"
    elif [ -n "$(find "$d.recover" -maxdepth 0 -mmin +2 2>/dev/null)" ]; then
      rmdir "$d.recover" 2>/dev/null || true
    fi
    if mkdir "$d" 2>/dev/null; then printf '%s\n' "$$" >"$d/pid"; return 0; fi
  fi
  return 1
}

lock_release() { # <dir>: only a lock this process holds
  if [ "$(cat "$1/pid" 2>/dev/null || true)" = "$$" ]; then rm -rf "$1"; fi
}

acquire_slot() {
  local waited=0 i held
  while :; do
    for i in $(seq 1 "$max_jobs"); do
      if try_lock "$git_dir/mandate-ci-slot.$i"; then
        slot_dir="$git_dir/mandate-ci-slot.$i"
        if [ "$waited" -gt 0 ]; then echo "docker-ci: a place for this job after ${waited} s"; fi
        return 0
      fi
    done
    if [ $((waited % 30)) -eq 0 ]; then
      held="$(for i in $(seq 1 "$max_jobs"); do cat "$git_dir/mandate-ci-slot.$i/pid" 2>/dev/null; done | tr '\n' ' ')"
      echo "docker-ci: $max_jobs jobs are running already (processes ${held:-unknown}); waiting for a place (${waited} s)"
    fi
    sleep 5
    waited=$((waited + 5))
  done
}

job_container=""
on_signal() {
  if [ -n "$job_container" ]; then rm_container "$job_container"; fi
  exit "$1"
}
release_slot() {
  if [ -n "$slot_dir" ]; then lock_release "$slot_dir"; slot_dir=""; fi
}
trap 'on_signal 130' INT
trap 'on_signal 143' TERM
trap 'on_signal 129' HUP
trap release_slot EXIT

# ── running a job ──────────────────────────────────────────────────────────────────────────────────────────────────

# In the background and waited for, so that a signal is handled at once and removes the container by its name.
run_once() { # <job> [command...]
  local jobname="$1"
  shift
  job_container="mandate-ci-job-$$"
  ( set -o pipefail; pack_of_commit "$sha" | dc --profile run run --rm -T --no-deps --name "$job_container" -e "MANDATE_CI_IMAGE=$image_digest" runner bash /usr/local/lib/mandate-ci/boot.sh "$jobname" "$sha" "$@" ) &
  local child=$!
  wait "$child"
  local rc=$?
  job_container=""
  return "$rc"
}

# The status 97 of boot.sh says that another checkout has built the image since. It is built again, up to five times.
run_in() { # <job> [command...]
  local attempt rc=0
  for attempt in 1 2 3 4 5; do
    rc=0
    run_once "$@" || rc=$?
    if [ "$rc" -ne 97 ]; then return "$rc"; fi
    echo "docker-ci: the image is another checkout's (attempt $attempt of 5); building it again"
    ensure_image
  done
  echo "docker-ci: another checkout changed the image each of five times; run the job again" >&2
  return 3
}

# ── selfcheck ──────────────────────────────────────────────────────────────────────────────────────────────────────

in_container() { # <container id>
  pack_of_commit "$sha" | docker exec -i -e "MANDATE_CI_IMAGE=$image_digest" "$1" bash /usr/local/lib/mandate-ci/boot.sh selfcheck "$sha"
}

cid="" tmp="" ntmp=""
cleanup_selfcheck() {
  if [ -n "$cid" ]; then rm_container "$cid"; fi
  if [ -n "$tmp" ]; then rm -rf "$tmp"; fi
}

selfcheck() {
  resolve
  ensure_image
  fail=0
  ok() { echo "ok:   $*"; }
  bad() { echo "FAIL: $*"; fail=1; }
  is() { # <what> <found> <wanted>
    if [ "$2" = "$3" ]; then ok "$1: ${2:-none}"; else bad "$1: '$2', not '$3'"; fi
  }
  trap cleanup_selfcheck EXIT

  echo "--- the container as Docker made it"
  cid="$(dc --profile run run -d -T --no-deps runner sleep 900 | tail -n 1)" || die "could not start the container"
  is "mounts" "$(insp "$cid" '{{range .Mounts}}{{.Type}} {{.Destination}};{{end}}')" "volume /cache/cargo;"
  is "privileged" "$(insp "$cid" '{{.HostConfig.Privileged}}')" false
  is "network" "$(insp "$cid" '{{.HostConfig.NetworkMode}}')" mandate-ci_default
  is "host PID, UTS and user namespaces" "$(insp "$cid" '{{.HostConfig.PidMode}}{{.HostConfig.UTSMode}}{{.HostConfig.UsernsMode}}')" ""
  is "published ports" "$(insp "$cid" '{{len .HostConfig.PortBindings}}')" 0
  is "added capabilities" "$(insp "$cid" '{{len .HostConfig.CapAdd}}')" 0
  is "dropped capabilities" "$(insp "$cid" '{{json .HostConfig.CapDrop}}')" '["ALL"]'
  is "security options" "$(insp "$cid" '{{json .HostConfig.SecurityOpt}}')" '["no-new-privileges:true"]'
  is "devices" "$(insp "$cid" '{{len .HostConfig.Devices}}')" 0
  echo "--- inside it, on the pack of $sha"
  in_container "$cid" || fail=1
  rm_container "$cid"
  cid=""

  echo "--- a dotenv file in the current directory does not reach a container"
  tmp="$(mktemp -d)"
  printf 'MANDATE_DECOY_PROBE=made-up-plain-words\n' >"$tmp/.env"
  cat >"$tmp/probe.yml" <<'EOF'
services:
  runner:
    environment:
      DECOY_PROBE: ${MANDATE_DECOY_PROBE:-absent}
EOF
  ntmp="$(native "$tmp")"
  if control_loads_dotenv; then ok "control: Compose does load the dotenv file of its project directory"; else bad "control: the decoy did not show, so the next test proves nothing"; fi
  local out
  out="$(cd "$tmp" && dcp "$ntmp/probe.yml" --profile run run --rm -T --no-deps runner sh -c 'printenv DECOY_PROBE; env | cut -d= -f1 | grep -c "^MANDATE_DECOY" || true' 2>/dev/null)"
  is "the decoy of the dotenv file in the container" "$(printf '%s' "$out" | tr '\n' ' ')" "absent 0"
  out="$(MANDATE_DECOY_HOST=made-up-plain-words dc --profile run run --rm -T --no-deps runner sh -c 'env | cut -d= -f1 | grep -c "^MANDATE_DECOY" || true' 2>&1 | tail -n 1)"
  is "variables of the host in the container" "$out" 0

  finish "selfcheck $sha" "$fail"
}

case "$job" in
  build)
    dc --profile run build runner
    finish "build" $?
    ;;
  clean)
    # This project's own containers, network and volume: nothing else.
    dc --profile run down -v --remove-orphans
    finish "clean" $?
    ;;
  selfcheck) selfcheck ;;
  checks | test | quick)
    resolve
    if [ "$job" = quick ] && [ "${#cmd[@]}" -eq 0 ]; then die "quick needs a command: quick [<commit>] -- <command...>"; fi
    if [ "$job" != quick ] && [ "${#cmd[@]}" -gt 0 ]; then die "only quick takes a command"; fi
    ensure_image
    acquire_slot
    echo "docker-ci: $job on commit $sha"
    rc=0
    run_in "$job" "${cmd[@]}" || rc=$?
    finish "$job $sha" "$rc"
    ;;
  *) usage ;;
esac
