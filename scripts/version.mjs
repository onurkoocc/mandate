#!/usr/bin/env node
// The product's version, and the check that every file that states it states the same one:
//
//   node scripts/version.mjs
//
// The source is `[workspace.package] version` of the root Cargo.toml, which every crate takes and which
// `mandate --version` prints. The root, bridge and runtime package.json, the runtime's dependency on @mandate/bridge,
// each crate's manifest (it must take the workspace's version), the crates of Cargo.lock and the workspaces of package-lock.json must say the same. It prints the version alone on
// standard output when they agree (scripts/pack.mjs and the release workflow read it), and exits 1 naming each file
// that disagrees. Language versions (mandate/0.1 to mandate/0.7) are not the product's and are not read here.
// No dependency: Node's own modules.

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const text = (rel) => readFileSync(join(root, rel), "utf8");
const json = (rel) => JSON.parse(text(rel));

const WORKSPACE = Symbol("version.workspace");

/** A crate manifest's own version in its [package] section: WORKSPACE when it takes the workspace's, else its value. */
function crateVersion(source) {
  let inPackage = false;
  for (const line of source.split(/\r?\n/)) {
    if (line.startsWith("[")) inPackage = /^\[package\]\s*(?:#.*)?$/.test(line.trim());
    else if (inPackage && /^version(?:\.workspace\s*=\s*true|\s*=\s*\{\s*workspace\s*=\s*true\s*\})\s*(?:#.*)?$/.test(line)) return WORKSPACE;
    else if (inPackage && /^version\s*=/.test(line)) return /^version\s*=\s*"([^"]*)"/.exec(line)?.[1] ?? line.trim();
  }
  return undefined;
}

/** The version, from Cargo.toml; throws with every file that states another. */
export function productVersion() {
  const version = /^\[workspace\.package\]\r?\n(?:[^\[\r\n].*\r?\n)*?version = "([^"]+)"/m.exec(text("Cargo.toml"))?.[1];
  if (!version) throw new Error("Cargo.toml has no version in [workspace.package]");
  const stated = [];
  for (const rel of ["package.json", "bridge/package.json", "runtime/package.json"]) stated.push([rel, json(rel).version]);
  stated.push(["runtime/package.json dependencies @mandate/bridge", json("runtime/package.json").dependencies?.["@mandate/bridge"]]);

  const lock = json("package-lock.json");
  for (const at of ["", "bridge", "runtime"]) stated.push([`package-lock.json packages["${at}"]`, lock.packages?.[at]?.version]);
  stated.push(['package-lock.json packages["runtime"] dependencies @mandate/bridge', lock.packages?.runtime?.dependencies?.["@mandate/bridge"]]);

  // Every crate of crates/ takes the workspace's version (`version.workspace = true` in its [package]), and its row of
  // Cargo.lock (`name = "<crate>"` and the version on the next line) says the same.
  const cargoLock = text("Cargo.lock").replaceAll("\r\n", "\n");
  for (const dir of readdirSync(join(root, "crates"))) {
    const manifest = `crates/${dir}/Cargo.toml`;
    const source = text(manifest);
    const name = /^name = "([^"]+)"$/m.exec(source)?.[1];
    if (!name) continue;
    const own = crateVersion(source);
    stated.push([manifest, own === WORKSPACE ? version : `${own ?? "none"} instead of version.workspace = true`]);
    stated.push([`Cargo.lock ${name}`, new RegExp(`^\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]+)"$`, "m").exec(cargoLock)?.[1]]);
  }

  const wrong = stated.filter(([, v]) => v !== version);
  if (wrong.length) throw new Error(`Cargo.toml says ${version}, and these do not:\n${wrong.map(([where, v]) => `  ${where}: ${v === undefined ? "none" : v}`).join("\n")}`);
  return version;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    process.stdout.write(`${productVersion()}\n`);
  } catch (e) {
    process.stderr.write(`version: ${e.message}\n`);
    process.exit(1);
  }
}
