#!/usr/bin/env node
// Holds the Docker environment of docker/ to what the repository pins and to its secret boundary:
//
//   node docker/check.mjs
//
// 1. The Rust toolchain and the Node release of the Dockerfile are those of rust-toolchain.toml and ci.yml.
// 2. compose.yml is exactly the closed service below, as text and as Compose resolves it; the Dockerfile copies three
//    files and takes nothing else of the host; every line of scripts/docker-ci.sh that reaches Docker is pinned here.
// 3. The jobs of docker/run-job.sh run the command lines of the jobs of ci.yml, all of them, in order and no other.
//
// It is a tripwire for an accidental edit. Whoever changes the scripts on purpose can change this file too: the review
// of that diff is the control. Where there is no `docker compose`, the resolved file is skipped and said so; in GitHub
// Actions that is a failure.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const read = (p) => readFileSync(join(root, p), "utf8").replace(/\r/g, "");
const problems = [];
const bad = (m) => problems.push(m);
const same = (what, got, want) => {
  if (want === undefined || got === undefined) bad(`${what}: not found`);
  else if (Array.isArray(got) && JSON.stringify(got) !== JSON.stringify(want)) {
    const at = [...got, null].findIndex((l, i) => JSON.stringify(l) !== JSON.stringify(want[i]));
    bad(`${what}: number ${at + 1} is ${JSON.stringify(got[at] ?? null)}, not ${JSON.stringify(want[at] ?? null)}`);
  } else if (JSON.stringify(got) !== JSON.stringify(want)) bad(`${what}: ${JSON.stringify(got)}, not ${JSON.stringify(want)}`);
};
const code = (text) => text.split("\n").map((l) => l.replace(/(^|\s)#.*$/, "").trimEnd()).filter((l) => l !== "");

const ci = read(".github/workflows/ci.yml");
const dockerfile = read("docker/Dockerfile");
const compose = read("docker/compose.yml");
const script = read("scripts/docker-ci.sh");
const runJob = read("docker/run-job.sh");

// ── 1. versions ─────────────────────────────────────────────────────────

const toolchain = read("rust-toolchain.toml");
const toml = (key) => toolchain.match(new RegExp(`^${key} = (.*)$`, "m"))?.[1];
const arg = (name) => dockerfile.match(new RegExp(`^ARG ${name}=(.*)$`, "m"))?.[1].replaceAll('"', "");
same("RUST_CHANNEL", arg("RUST_CHANNEL"), toml("channel")?.replaceAll('"', ""));
same("RUST_PROFILE", arg("RUST_PROFILE"), toml("profile")?.replaceAll('"', ""));
same("RUST_COMPONENTS", arg("RUST_COMPONENTS")?.split(" "), JSON.parse(toml("components") ?? "null"));
if (toml("targets") !== undefined) bad("rust-toolchain.toml names targets, which the Dockerfile does not install");
const nodes = [...ci.matchAll(/node-version: (\S+)/g)].map((m) => m[1]);
if (nodes.length === 0) bad("ci.yml names no Node release");
for (const node of nodes) same("NODE_VERSION", arg("NODE_VERSION"), node);
for (const name of ["NODE_SHA256", "RUSTUP_INIT_SHA256"]) if (!/^[0-9a-f]{64}$/.test(arg(name) ?? "")) bad(`${name} is not a sha256`);
if (!/^FROM \S+@sha256:[0-9a-f]{64}$/m.test(dockerfile)) bad("the base image is not pinned by digest");

// ── 2. the secret boundary ──────────────────────────────────────────────

const COMPOSE = `name: mandate-ci
services:
  runner:
    build:
      context: .
      dockerfile: Dockerfile
    image: mandate-ci-runner:local
    pull_policy: never
    init: true
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true"]
    volumes:
      - cargo-home:/cache/cargo
    profiles: [run]
volumes:
  cargo-home:`;
same("docker/compose.yml", code(compose), COMPOSE.split("\n"));
if (compose.includes("$")) bad("docker/compose.yml has a dollar sign");

const instructions = code(dockerfile);
const COPY = "COPY --chmod=0755 Dockerfile .dockerignore boot.sh /usr/local/lib/mandate-ci/";
same("the COPY lines of the Dockerfile", instructions.filter((l) => /^\s*COPY\b/i.test(l)), [COPY]);
same("the end of the Dockerfile", instructions.slice(-2), [COPY, "USER ci"]);
if (!instructions.some((l) => l.includes("-exec chmod a-s"))) bad("the Dockerfile leaves setuid and setgid bits");
for (const l of instructions) {
  if (/^\s*(ADD|VOLUME|ENTRYPOINT|HEALTHCHECK|ONBUILD)\b/i.test(l) || /--(mount|secret|ssh|network|from)\b/.test(l)) bad(`the Dockerfile has: ${l.trim()}`);
  if (/^\s*ARG\s+\w+\s*(=\s*)?$/.test(l)) bad(`the Dockerfile has an ARG without a value: ${l.trim()}`);
}
same("docker/.dockerignore", code(read("docker/.dockerignore")), ["*", "!Dockerfile", "!.dockerignore", "!boot.sh"]);
if (!existsSync(join(root, "docker/empty.env")) || statSync(join(root, "docker/empty.env")).size !== 0) bad("docker/empty.env is missing or not empty");

const PINNED = [
  'command -v docker >/dev/null 2>&1 || die "Docker is not on the PATH"',
  'dc() { docker compose --project-directory "$dd" --env-file "$dd/empty.env" -f "$dd/compose.yml" "$@"; }',
  'dcp() { docker compose --project-directory "$dd" --env-file "$dd/empty.env" -f "$dd/compose.yml" -f "$1" "${@:2}"; }',
  `control_loads_dotenv() { ( cd "$tmp" && docker compose --project-directory "$ntmp" --profile run -f "$dd/compose.yml" -f "$ntmp/probe.yml" config 2>/dev/null | grep -q 'made-up-plain-words' ); }`,
  'insp() { docker inspect --format "$2" "$1"; }',
  'rm_container() { docker rm -f "$1" >/dev/null 2>&1; }',
  'container_of() { docker ps -aq --filter "name=^$1\\$"; }',
  'pack_of_commit() { git --no-replace-objects -C "$root_native" rev-list --objects --no-walk "$1" | git --no-replace-objects -C "$root_native" pack-objects --stdout -q; }',
  'if ! dc --profile run build runner >"$log" 2>&1; then',
  '( set -o pipefail; pack_of_commit "$sha" | dc --profile run run --rm -T --no-deps --name "$job_container" -e "MANDATE_CI_IMAGE=$image_digest" runner bash /usr/local/lib/mandate-ci/boot.sh "$jobname" "$sha" "$@" ) &',
  'pack_of_commit "$sha" | docker exec -i -e "MANDATE_CI_IMAGE=$image_digest" "$1" bash /usr/local/lib/mandate-ci/boot.sh selfcheck "$sha"',
  'cid="$(dc --profile run run -d -T --no-deps runner sleep 900 | tail -n 1)" || die "could not start the container"',
  `out="$(cd "$tmp" && dcp "$ntmp/probe.yml" --profile run run --rm -T --no-deps runner sh -c 'printenv DECOY_PROBE; env | cut -d= -f1 | grep -c "^MANDATE_DECOY" || true' 2>/dev/null)"`,
  `out="$(MANDATE_DECOY_HOST=made-up-plain-words dc --profile run run --rm -T --no-deps runner sh -c 'env | cut -d= -f1 | grep -c "^MANDATE_DECOY" || true' 2>&1 | tail -n 1)"`,
  "dc --profile run build runner",
  "dc --profile run down -v --remove-orphans",
];
const lines = script.split("\n").map((l) => l.trim()).filter((l) => l !== "" && !l.startsWith("#"));
const reaches = (l) => {
  const t = l.replace(/""|''/g, "");
  return /(^|[^\w./$-])(docker|dc|dcp|pack_of_commit)(?![\w./-])/.test(t) || /(^|[^\w.-])(eval|source)(?![\w.-])/.test(t) || /(^|[;&|]|\b(then|else|do|exec|env|command|xargs|sudo)\s)\s*"?\$(?!\()/.test(t) || /`|\\$|\|\s*(ba|da|z)?sh\b/.test(t);
};
same("the lines of scripts/docker-ci.sh that reach Docker", lines.filter(reaches), PINNED);
for (const need of [`for v in $(compgen -e | grep '^COMPOSE_' || true); do unset "$v"; done`, 'docker_dir="$root/docker"', 'dd="$(native "$docker_dir")"']) {
  if (!lines.includes(need)) bad(`scripts/docker-ci.sh does not have the line ${need}`);
}

const MODEL = {
  name: "mandate-ci",
  networks: { default: { name: "mandate-ci_default", ipam: {} } },
  services: {
    runner: {
      profiles: ["run"],
      build: { context: "docker", dockerfile: "Dockerfile" },
      cap_drop: ["ALL"],
      command: null,
      entrypoint: null,
      image: "mandate-ci-runner:local",
      init: true,
      networks: { default: null },
      pull_policy: "never",
      security_opt: ["no-new-privileges:true"],
      volumes: [{ type: "volume", source: "cargo-home", target: "/cache/cargo", volume: {} }],
    },
  },
  volumes: { "cargo-home": { name: "mandate-ci_cargo-home" } },
};
const sorted = (v) => (Array.isArray(v) ? v.map(sorted) : v !== null && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted(v[k])])) : v);
const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith("COMPOSE_")));
let skipped = "";
try {
  execFileSync("docker", ["compose", "version"], { stdio: "ignore", env });
} catch {
  skipped = "; skipped what Compose resolves, as there is no `docker compose` here";
  if (process.env.GITHUB_ACTIONS === "true") bad("there is no docker compose in GitHub Actions");
}
if (skipped === "") {
  const dir = join(root, "docker");
  const model = JSON.parse(execFileSync("docker", ["compose", "--project-directory", dir, "--env-file", join(dir, "empty.env"), "-f", join(dir, "compose.yml"), "--profile", "run", "config", "--format", "json"], { encoding: "utf8", env }));
  const build = model.services?.runner?.build;
  const plain = (p) => String(p).replaceAll("\\", "/").toLowerCase();
  if (build && plain(build.context) === plain(resolve(dir))) build.context = "docker";
  same("compose.yml as Compose resolves it", sorted(model), sorted(MODEL));
}

// ── 3. the steps of ci.yml ──────────────────────────────────────────────

/** The command lines of a job of ci.yml, in order. */
function commands(job) {
  const all = ci.split("\n");
  const from = all.indexOf(`  ${job}:`);
  const found = [];
  let block = false;
  for (const l of from < 0 ? [] : all.slice(from + 1)) {
    if (/^ {0,2}\S/.test(l)) break;
    const run = l.match(/^ {6}(?:- |  )run: (.*)$/)?.[1];
    if (run !== undefined) {
      block = run === "|";
      if (!block) found.push(run);
    } else if (block && /^ {10}\S/.test(l)) found.push(l.trim());
    else block = false;
  }
  return found;
}
for (const job of ["checks", "test"]) {
  const body = runJob.match(new RegExp(`^job_${job}\\(\\) \\{\\n([\\s\\S]*?)\\n\\}$`, "m"))?.[1] ?? "";
  const ours = body.split("\n").map((l) => l.trim()).filter((l) => !/^step "[^"$`\\]*"$/.test(l));
  same(`the commands of job_${job} in docker/run-job.sh`, ours, commands(job));
}
const jobs = [...ci.slice(ci.indexOf("\njobs:")).matchAll(/^ {2}(\w+):$/gm)].map((m) => m[1]);
same("the jobs of ci.yml", jobs, ["checks", "test"]);
if (!commands("checks").includes("node docker/check.mjs")) bad("ci.yml does not run this check");
for (const [file, text] of [["docker/run-job.sh", runJob], ["docker/boot.sh", read("docker/boot.sh")]]) {
  const first = text.split("\n").find((l) => l !== "" && !l.startsWith("#"));
  same(`the first line of ${file}`, first, "set -eu");
  if (/\bset \+|\btrap\b/.test(text)) bad(`${file} turns an option off or has a trap`);
}

if (problems.length > 0) {
  console.error(`docker/check.mjs: ${problems.length} problems:`);
  for (const p of problems) console.error(`  - ${p}`);
  process.exit(1);
}
console.log(`docker/check.mjs: ok (Rust ${arg("RUST_CHANNEL")}, Node ${arg("NODE_VERSION")}, the steps of ${jobs.length} jobs, no path from the host into a container${skipped})`);
