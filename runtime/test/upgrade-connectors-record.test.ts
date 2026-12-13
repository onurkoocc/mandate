// Records the upgrade fixture of connector runs (upgrade-connectors.ts) from the code it runs on, which for the fixture
// that is committed (test/fixtures/upgrade-1.0.0-connectors.json) was the release 1.0.0, commit 3c4a87d. It does
// nothing unless MANDATE_RECORD_UPGRADE_CONNECTORS is set to the commit the code under it is at (seven to forty
// hexadecimal digits), which the fixture names. It refuses unless the checkout's HEAD is that commit, or a commit whose
// one parent is that commit and whose tree is the release's outside runtime/test/ and the `test` scripts of
// runtime/package.json and bridge/package.json: a depth-1 clone holds no parent to diff against, so HEAD's tree is held
// to a digest of the release's (`RELEASE_TREE`, of 3c4a87d; `releaseTree` says what it covers). It prints the fixture
// on one line that starts with a marker, so that no reporter output can land inside it:
//
//   git clone <repository> r && cd r && git checkout <commit>
//   # copy test/upgrade-fixture.ts, test/operations-world.ts, test/upgrade-connectors.ts and this file into
//   # runtime/test/, then, with the compiler built (npm run build && npm run build:wasm), in runtime/:
//   MANDATE_RECORD_UPGRADE_CONNECTORS=$(git rev-parse --short=7 HEAD) npx vitest run test/upgrade-connectors-record.test.ts
//
// Alice's key is made for the recording and never stored: the fixture holds her public key and the decisions she
// signed, which the code under test checks against it. Each case holds the public key of the runtime that wrote its
// rows, whose anchors it signed; the runtime's private key never leaves it.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { afterAll, describe, expect, it } from "vitest";
import { EvidenceSigner } from "../src/evidence.js";
import { closeAll } from "./helpers.js";
import { ordersLock, ordersSource, servers } from "./operations-world.js";
import { CASES, FORMAT, recordCase, type RecordedCase } from "./upgrade-connectors.js";

afterAll(closeAll);

const commit = process.env["MANDATE_RECORD_UPGRADE_CONNECTORS"];

/** `releaseTree` of the release 1.0.0, commit 3c4a87d. */
const RELEASE_TREE = "b94f7b95b6329d36971f7cc79b27d11c7c7efb0f4ecd3acbed68dc2a7858f8a9";

/**
 * The lines `releaseTree` digests: every entry at the top of the repository and under runtime/ and bridge/ by its
 * object hash, except runtime/test/ and the two package.json files, which are taken whole but for their `test` script.
 * Read from the commit's own tree, at the repository's root (`git ls-tree` reads paths from where it runs), so a
 * depth-1 clone can make them.
 */
export function releaseEntries(rev: string): string[] {
  const root = execFileSync("git", ["rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim();
  const git = (...a: string[]): string => execFileSync("git", a, { encoding: "utf8", cwd: root });
  const entries = (dir: string, skip: string[]): string[] => git("ls-tree", rev, ...(dir ? [dir] : [])).split("\n").filter((l) => l && !skip.includes(l.split("\t")[1]!));
  const lines = [...entries("", ["runtime", "bridge"]), ...entries("runtime/", ["runtime/test", "runtime/package.json"]), ...entries("bridge/", ["bridge/package.json"])];
  for (const p of ["runtime/package.json", "bridge/package.json"]) {
    const j = JSON.parse(git("show", `${rev}:${p}`)) as { scripts: Record<string, string> };
    delete j.scripts["test"];
    lines.push(`${p} ${JSON.stringify(j)}`);
  }
  return lines;
}

/** A digest of a commit's tree, all of it except what a recording commit may change (`releaseEntries`). */
function releaseTree(rev: string): string {
  return createHash("sha256").update(releaseEntries(rev).join("\n")).digest("hex");
}

describe("the tree a recording commit is held to", () => {
  it("is read at the repository's root: its top entries, runtime/ and bridge/ without runtime/test/ and the two package.json files", () => {
    const names = releaseEntries("HEAD").map((l) => l.split("\t")[1] ?? l.split(" ")[0]);
    for (const n of ["crates", "spec", "runtime/src", "bridge/src", "runtime/package.json", "bridge/package.json"]) expect(names).toContain(n);
    for (const n of ["runtime", "bridge", "runtime/test", "src", "test"]) expect(names).not.toContain(n);
  });

  /** Whether this clone holds the release's commit (a depth-1 clone does not). */
  const hasRelease = ((): boolean => {
    try {
      return execFileSync("git", ["cat-file", "-t", "3c4a87d"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim() === "commit";
    } catch {
      return false;
    }
  })();
  it.skipIf(!hasRelease)("gives the release 1.0.0's tree its recorded digest, run from runtime/", () => {
    expect(releaseTree("3c4a87d")).toBe(RELEASE_TREE);
  });
});

describe("the recording of the upgrade fixture of connector runs", () => {
  it.skipIf(commit === undefined)("prints the fixture: each case's rows, and what the code did for each stimulus", async () => {
    if (!/^[0-9a-f]{7,40}$/.test(commit ?? "")) throw new Error("MANDATE_RECORD_UPGRADE_CONNECTORS must be the commit the code is at (seven to forty hexadecimal digits): the fixture names it");
    // The checkout is the commit, or a commit on it that copies these test files in and changes nothing else.
    const head = execFileSync("git", ["cat-file", "-p", "HEAD"], { encoding: "utf8" });
    const self = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
    const parents = [...head.matchAll(/^parent ([0-9a-f]{40})$/gm)].map((m) => m[1]!);
    if (!self.startsWith(commit!) && !(parents.length === 1 && parents[0]!.startsWith(commit!))) throw new Error(`the checkout (${self}) is not ${commit}, nor a commit on it`);
    if (!commit!.startsWith("3c4a87d")) throw new Error(`the fixture is the release 1.0.0's: MANDATE_RECORD_UPGRADE_CONNECTORS names 3c4a87d, not ${commit}`);
    if (!self.startsWith(commit!) && releaseTree("HEAD") !== RELEASE_TREE) throw new Error(`the checkout (${self}) changes more of the release 3c4a87d than runtime/test/ and the two test scripts`);
    const alice = EvidenceSigner.generate();
    const cases: Record<string, RecordedCase> = {};
    for (const c of CASES) cases[c.name] = await recordCase(c, alice);
    const fixture = {
      format: FORMAT,
      recorded_at: commit,
      store: process.env["MANDATE_TEST_DATABASE_URL"] ? "postgresql" : "pglite",
      public_key: alice.publicKeyPem(),
      key_id: alice.keyId,
      source: ordersSource("0.7"),
      lock: await ordersLock(servers(), alice.keyId),
      cases,
    };
    process.stdout.write(`\nMANDATE_UPGRADE_CONNECTORS ${JSON.stringify(fixture)}\n`);
  }, 600_000);
});
