// Breaks one rule at a time in a copy of the repository and wants a test to
// fail. By hand only: each fault builds and runs the tests once more, which
// takes minutes.
//
//   node scripts/faults.mjs                 every fault still has its place
//   node scripts/faults.mjs --run           try them all
//   node scripts/faults.mjs --run E08 G01   try these
//
// scripts/faults.json holds the faults. `unseen` says why no test can see one.
// What `spec/v1/proofs.md` lists names a rule; only this shows that it fails.

import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const faults = JSON.parse(readFileSync(join(root, "scripts/faults.json"), "utf8"));
const [run, ...ids] = process.argv.slice(2);
const read = (folder, file) => readFileSync(join(folder, file), "utf8").replace(/\r/g, "");
const CRATES = ["card", "conformance", "engine", "files", "host", "lang", "ledger", "proof", "runtime"].map((name) => `mandate-${name}`);
const TEST = ["test", "--locked", ...[...CRATES, "verify-journal"].flatMap((name) => ["-p", name])];

let problems = 0;
const fail = (what) => {
  console.error(what);
  problems += 1;
};
for (const { id, file, from } of faults) {
  if (read(root, file).split(from).length !== 2) fail(`${id}: its text does not stand once in ${file}`);
}
for (const id of ids) if (!faults.some((fault) => fault.id === id)) fail(`${id} is no fault`);
if (run !== undefined && run !== "--run") fail(`unknown argument ${run}`);

if (run === "--run" && problems === 0) {
  const copy = mkdtempSync(join(tmpdir(), "mandate-faults-"));
  const left = new Set([".git", "node_modules", "target", "work"]);
  cpSync(root, copy, { recursive: true, filter: (from) => !left.has(relative(root, from)) });
  const test = () => spawnSync("cargo", TEST, { cwd: copy, encoding: "utf8", maxBuffer: 2 ** 28, env: { ...process.env, MANDATE_FUZZ_SECONDS: "1" } });
  try {
    if (test().status !== 0) fail("the tests fail without any fault");
    else {
      for (const { id, rule, file, from, to, unseen } of faults) {
        if (ids.length > 0 && !ids.includes(id)) continue;
        const right = read(copy, file);
        writeFileSync(join(copy, file), right.replace(from, () => to));
        const { status, stdout, stderr } = test();
        writeFileSync(join(copy, file), right);
        const failed = [...stdout.matchAll(/^test (\S+) \.\.\. FAILED/gm)].map((found) => found[1]);
        if (status === 0 && unseen === undefined) fail(`${id} (${rule}): no test sees it`);
        else if (status === 0) console.log(`${id} (${rule}): not seen, since ${unseen}`);
        else if (failed.length > 0) console.log(`${id} (${rule}): seen by ${failed.join(", ")}`);
        else fail(`${id} (${rule}): it does not build, or the tests do not end: ${stderr.split("\n").filter((line) => line.startsWith("error")).slice(0, 2).join(" ")}`);
      }
    }
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
}
console.log(`${faults.length} faults, ${problems} problems`);
if (problems > 0) process.exitCode = 1;
