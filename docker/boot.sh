#!/bin/bash
# The entry of the job container, in the image and started by scripts/docker-ci.sh:
#
#   boot.sh <job> <commit sha> [command...]
#
# The commit arrives on the standard input as a pack of its own objects. This
# makes a checkout of depth 1 from it, as actions/checkout does, and runs the
# commit's own docker/run-job.sh.
#
# The image must be the one that the calling checkout built: the host passes the
# digest of its Dockerfile, .dockerignore and boot.sh. When they differ, the
# status is 97 and the script builds the image again. A job's own 97 becomes 1.
set -eu

job="${1:?usage: boot.sh <job> <sha> [command...]}"
sha="${2:?usage: boot.sh <job> <sha> [command...]}"
shift 2

lib=/usr/local/lib/mandate-ci
have="$(cat "$lib/Dockerfile" "$lib/.dockerignore" "$lib/boot.sh" | sha256sum | cut -d' ' -f1)"
if [ "$have" != "${MANDATE_CI_IMAGE:-}" ]; then
  echo "boot: the image was built from another Dockerfile, .dockerignore or boot.sh than the checkout that started it" >&2
  exit 97
fi

cd /ci/repo
git init -q -b main .
echo "$sha" > .git/shallow
git unpack-objects --strict -q
git checkout -q --detach "$sha"
if [ "$(git rev-parse HEAD)" != "$sha" ]; then echo "boot: HEAD is not the tested commit $sha" >&2; exit 3; fi
status="$(git status --porcelain)"
if [ -n "$status" ]; then echo "boot: the checkout of $sha is not clean:" >&2; echo "$status" >&2; exit 3; fi
git fsck --connectivity-only --no-dangling
echo "tested commit: $sha"

rc=0
bash docker/run-job.sh "$job" "$sha" "$@" || rc=$?
if [ "$rc" -eq 97 ]; then rc=1; fi
exit "$rc"
