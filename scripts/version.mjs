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

/**
 * A crate manifest's [package] section: whether it has one, its name, and its own version (WORKSPACE when it takes
 * the workspace's, else its value). A line may end in a comment.
 */
function crateFacts(source) {
  let inPackage = false;
  let found = false;
  let name;
  let version;
  for (const line of source.split(/\r?\n/)) {
    if (line.startsWith("[")) {
      inPackage = /^\[package\]\s*(?:#.*)?$/.test(line.trim());
      found ||= inPackage;
    } else if (inPackage && name === undefined && /^name\s*=/.test(line)) name = /^name\s*=\s*"([^"]+)"\s*(?:#.*)?$/.exec(line)?.[1] ?? null;
    else if (version !== undefined || !inPackage) continue;
    else if (/^version(?:\.workspace\s*=\s*true|\s*=\s*\{\s*workspace\s*=\s*true\s*\})\s*(?:#.*)?$/.test(line)) version = WORKSPACE;
    else if (/^version\s*=/.test(line)) version = /^version\s*=\s*"([^"]*)"/.exec(line)?.[1] ?? line.trim();
  }
  return { found, name: name ?? undefined, version };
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
    const { found, name, version: own } = crateFacts(text(manifest));
    if (!found) continue;
    if (!name) {
      stated.push([manifest, 'a [package] whose name = "..." cannot be read']);
      continue;
    }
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
