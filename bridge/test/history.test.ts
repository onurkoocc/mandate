// The record of the languages before 0.8 in history/pre-0.8/ (its README.md): every file is as its manifest says, and
// there is no other. Nothing else reads the directory, so without this test a change of the record would go unseen. It
// is here, beside the other checks of the repository's files, because it needs nothing but Node.

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { repoRoot } from "./tree.js";

const DIR = join(repoRoot, "history", "pre-0.8");
/** The files about the record, which the manifest does not list. */
const ABOUT = new Set([".gitattributes", "README.md", "manifest.tsv"]);

/** Every path under `dir` that is not a directory, relative to it, with `/`. */
function filesUnder(dir: string, prefix = ""): string[] {
  return readdirSync(join(dir, prefix), { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? filesUnder(dir, `${prefix}${e.name}/`) : [`${prefix}${e.name}`],
  );
}

describe("the record of the languages before 0.8", () => {
  it("holds exactly the files of its manifest, unchanged", () => {
    const [header, ...lines] = readFileSync(join(DIR, "manifest.tsv"), "utf8").trimEnd().split("\n");
    expect(header).toBe(["path", "sha256", "size", "language", "original", "planned"].join("\t"));
    const listed = new Map(lines.map((l) => [l.split("\t")[0]!, l.split("\t")]));
    expect(listed.size, "a path is listed once").toBe(lines.length);
    const present = new Set(filesUnder(DIR).filter((f) => !ABOUT.has(f)));

    const problems: string[] = [];
    for (const [path, [, sha256, size]] of listed) {
      if (!present.has(path)) {
        problems.push(`missing: ${path}`);
        continue;
      }
      const bytes = readFileSync(join(DIR, path));
      if (createHash("sha256").update(bytes).digest("hex") !== sha256 || String(bytes.length) !== size) problems.push(`changed: ${path}`);
    }
    for (const path of present) if (!listed.has(path)) problems.push(`not in the manifest: ${path}`);
    expect(problems, "history/pre-0.8 is a record of what was: undo the change").toEqual([]);
  });
});
