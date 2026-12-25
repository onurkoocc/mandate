#!/bin/sh
# Clippy on the code for Windows and macOS, from Linux:
#
#   scripts/docker-ci.sh quick HEAD -- sh scripts/cross-clippy.sh
#
# Nothing is linked and nothing runs: a stand-in for the C compiler makes empty
# files, so SQLite is not compiled. Only ci.yml builds and tests on those systems.
set -eu

targets="x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-apple-darwin"
rustup target add $targets

tools="$(mktemp -d)"
cat > "$tools/cc" <<'EOF'
#!/bin/sh
before=
out=
for word in "$@"; do
  if [ "$before" = -o ]; then out="$word"; fi
  case "$word" in
    -Fo*) out="${word#-Fo}" ;;
    -out:*) out="${word#-out:}" ;;
    *.a) out="$word" ;;
  esac
  before="$word"
done
if [ -n "$out" ]; then : > "$out"; fi
EOF
chmod +x "$tools/cc"

export SDKROOT="$tools"
for target in $targets; do
  name="$(echo "$target" | tr - _)"
  export "CC_$name=$tools/cc" "AR_$name=$tools/cc"
done

failed=
for target in $targets; do
  echo "=== $target"
  cargo clippy --all-targets --locked --keep-going --target "$target" -- -D warnings || failed="$failed $target"
done
rm -r "$tools"
if [ -n "$failed" ]; then echo "failed:$failed"; exit 1; fi
