import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { repoRoot } from "./tree.js";

const CLI_CRATE = "crates/mandate-cli/Cargo.toml";
const BRIDGE = "@mandate/bridge";
const WRONG = "0.0.0";
const crateManifests = readdirSync(join(repoRoot, "crates"), { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => `crates/${entry.name}/Cargo.toml`);

interface VersionEntry {
  version: string;
  dependencies: Record<string, string>;
}

type VersionFile = VersionEntry & { packages: Record<string, VersionEntry> };
type Change = (text: string) => string;

function jsonChange(change: (file: VersionFile) => void): Change {
  return (text) => {
    const file = JSON.parse(text) as VersionFile;
    change(file);
    return JSON.stringify(file);
  };
}

let dir: string;
beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "mdt-version-"));
  for (const file of ["scripts/version.mjs", "Cargo.toml", "Cargo.lock", "package.json", "bridge/package.json", "runtime/package.json", "package-lock.json", ...crateManifests]) {
    const to = join(dir, file);
    mkdirSync(dirname(to), { recursive: true });
    copyFileSync(join(repoRoot, file), to);
  }
});
afterAll(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
});

function version() {
  const result = spawnSync(process.execPath, [join(dir, "scripts/version.mjs")], { cwd: dir, encoding: "utf8", timeout: 10_000 });
  if (result.error) throw result.error;
  return result;
}

describe("the product version check", () => {
  it("prints the product version when the files agree", () => {
    const result = version();
    expect(result.status, result.stderr).toBe(0);
    expect(result.stdout).toBe("1.0.0\n");
    expect(result.stderr).toBe("");
  });

  type Case = [label: string, file: string, change: Change];
  const cases: Case[] = [
    ...["package.json", "bridge/package.json", "runtime/package.json"].map((file): Case => [
      file, file, jsonChange((json) => { json.version = WRONG; }),
    ]),
    ["runtime/package.json dependencies @mandate/bridge", "runtime/package.json", jsonChange((json) => { json.dependencies[BRIDGE] = WRONG; })],
    ...["", "bridge", "runtime"].map((key): Case => [
      `package-lock.json packages["${key}"]`, "package-lock.json", jsonChange((json) => { json.packages[key]!.version = WRONG; }),
    ]),
    ['package-lock.json packages["runtime"] dependencies @mandate/bridge', "package-lock.json", jsonChange((json) => { json.packages["runtime"]!.dependencies[BRIDGE] = WRONG; })],
    ["Cargo.lock mandate-cli", "Cargo.lock", (text) => text.replace(/(name = "mandate-cli"\r?\nversion = )"[^"]+"/, `$1"${WRONG}"`)],
    [CLI_CRATE, CLI_CRATE, (text) => text.replace(/^version\.workspace = true$/m, `version = "${WRONG}"`)],
    [`Cargo.toml says ${WRONG}`, "Cargo.toml", (text) => text.replace(/(\[workspace\.package\]\r?\nversion = )"[^"]+"/, `$1"${WRONG}"`)],
  ];

  it.each(cases)("reports a version disagreement mentioning %s", (label, file, change) => {
    const at = join(dir, file);
    const original = readFileSync(at, "utf8");
    const changed = change(original);
    expect(changed).not.toBe(original);
    try {
      writeFileSync(at, changed);
      const result = version();
      expect(result.status, result.stdout + result.stderr).toBe(1);
      expect(result.stdout).toBe("");
      expect(result.stderr).toContain(label);
    } finally {
      writeFileSync(at, original);
    }
  });

  it("accepts a trailing comment on the [package] header and on version.workspace = true", () => {
    const at = join(dir, CLI_CRATE);
    const original = readFileSync(at, "utf8");
    const changed = original
      .replace(/^\[package\]$/m, "[package] # the command-line tool")
      .replace(/^version\.workspace = true$/m, "version.workspace = true # from the workspace");
    expect(changed).toContain("[package] # the command-line tool");
    expect(changed).toContain("version.workspace = true # from the workspace");
    try {
      writeFileSync(at, changed);
      const result = version();
      expect(result.status, result.stdout + result.stderr).toBe(0);
      expect(result.stdout).toBe("1.0.0\n");
    } finally {
      writeFileSync(at, original);
    }
  });

  it("checks a crate whose name line ends in a comment, and fails on a [package] whose name it cannot read", () => {
    const at = join(dir, CLI_CRATE);
    const original = readFileSync(at, "utf8");
    const commented = original
      .replace(/^name = ("[^"]+")$/m, "name = $1 # the command-line tool")
      .replace(/^version\.workspace = true$/m, `version = "${WRONG}"`);
    const unreadable = original.replace(/^name = "([^"]+)"$/m, "name = '$1'");
    expect(commented).toMatch(/^name = "[^"]+" # the command-line tool$/m);
    expect(unreadable).not.toBe(original);
    try {
      writeFileSync(at, commented);
      const checked = version();
      expect(checked.status, checked.stdout + checked.stderr).toBe(1);
      expect(checked.stderr).toContain(`${CLI_CRATE}: ${WRONG} instead of version.workspace = true`);
      writeFileSync(at, unreadable);
      const refused = version();
      expect(refused.status, refused.stdout + refused.stderr).toBe(1);
      expect(refused.stderr).toContain(`${CLI_CRATE}: a [package] whose name = "..." cannot be read`);
    } finally {
      writeFileSync(at, original);
    }
  });
});
