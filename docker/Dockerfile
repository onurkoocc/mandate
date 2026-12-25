# The image in which scripts/docker-ci.sh runs the jobs of ci.yml: the
# toolchain of rust-toolchain.toml and the Node of ci.yml, each pinned and
# checked against a sha256. docker/check.mjs fails when a value differs.
#
# The build context is this directory alone, so no file of the repository and
# no file of the host reaches the image.
FROM ubuntu:24.04@sha256:73b999393d07f2bf65a40373778a44dc9a6d54ad7718d29247d8ff9413c4d6a8

ARG DEBIAN_FRONTEND=noninteractive

# A C compiler for SQLite and the linker, and python3 for the tests that take
# the network away. The versions are those of the archive on the day of the build.
RUN apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends \
      ca-certificates curl git xz-utils build-essential pkg-config \
      procps diffutils findutils python3 \
 && rm -rf /var/lib/apt/lists/*

# The sha256 is the one that nodejs.org publishes in SHASUMS256.txt.
ARG NODE_VERSION=24.22.1
ARG NODE_SHA256=6c172a9ab6718f7b801fb5a7bd486af2ee5e32758086a04b84fcce2aa77095e6
RUN curl -fsSL --retry 3 -o /tmp/node.tar.xz "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" \
 && echo "${NODE_SHA256}  /tmp/node.tar.xz" | sha256sum -c - \
 && mkdir /opt/node \
 && tar -xJf /tmp/node.tar.xz -C /opt/node --strip-components=1 \
 && rm /tmp/node.tar.xz

# The user of the jobs, in place of the one that Ubuntu ships with uid 1000.
RUN userdel -r ubuntu 2>/dev/null || true; \
    useradd --uid 1000 --create-home --shell /bin/bash ci \
 && mkdir -p /opt/rustup /opt/cargo /cache/cargo /ci/repo \
 && chown -R ci:ci /opt/rustup /opt/cargo /cache /ci

USER ci
WORKDIR /ci

# rustup-init is checked against its published sha256; rustup checks what it
# downloads against the manifest of the channel. The registry of cargo is the
# volume at /cache/cargo, so that it outlives the container.
ARG RUSTUP_VERSION=1.28.2
ARG RUSTUP_INIT_SHA256=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c
ARG RUST_CHANNEL=1.100.0
ARG RUST_COMPONENTS="rustfmt clippy"
ARG RUST_PROFILE=minimal
ENV RUSTUP_HOME=/opt/rustup
RUN curl -fsSL --retry 3 -o /tmp/rustup-init "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" \
 && echo "${RUSTUP_INIT_SHA256}  /tmp/rustup-init" | sha256sum -c - \
 && chmod +x /tmp/rustup-init \
 && CARGO_HOME=/opt/cargo /tmp/rustup-init -y --no-modify-path \
      --default-toolchain "${RUST_CHANNEL}" --profile "${RUST_PROFILE}" \
      $(for c in ${RUST_COMPONENTS}; do printf -- '-c %s ' "$c"; done) \
 && rm /tmp/rustup-init \
 && CARGO_HOME=/opt/cargo /opt/cargo/bin/rustc --version

ENV PATH=/opt/node/bin:/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    CARGO_HOME=/cache/cargo \
    CARGO_TERM_COLOR=never \
    CI=true \
    HOME=/home/ci

# No setuid or setgid binary is left in the image.
USER root
RUN n="$(find / -xdev \( -perm -4000 -o -perm -2000 \) -type f | wc -l)" \
 && find / -xdev \( -perm -4000 -o -perm -2000 \) -type f -exec chmod a-s {} + \
 && echo "setuid or setgid bits removed from $n files" \
 && test -z "$(find / -xdev \( -perm -4000 -o -perm -2000 \) -type f)"

# The entry of the container comes last, so that a rebuild for another
# checkout's scripts is quick. boot.sh compares the copies of these files with
# those of the checkout that started the job.
COPY --chmod=0755 Dockerfile .dockerignore boot.sh /usr/local/lib/mandate-ci/

USER ci
