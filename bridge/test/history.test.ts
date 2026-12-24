// The record of the languages before 0.8 in history/pre-0.8/ (its README.md): the manifest is the one whose digest
// stands here, every file it lists has the digest and the size it gives, and there is no other file but the three about
// the record, of which README.md and .gitattributes are not checked. Whoever changes the manifest on purpose changes
// the digest here with it. The test is here, beside the other checks of the repository's files, because it needs nothing
// but Node.

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { repoRoot } from "./tree.js";

const DIR = join(repoRoot, "history", "pre-0.8");
/** The sha-256 of manifest.tsv: a file cannot change together with its line, nor a column of a line, unseen. */
const MANIFEST = "236391a000f10d534dea5234b7fec7806d8a7e7b281535282b9c6ac6d1f59dca";
/** The files about the record, which the manifest does not list. */
const ABOUT = new Set([".gitattributes", "README.md", "manifest.tsv"]);

/** Every path under `dir` that is not a directory, relative to it, with `/`. */
function filesUnder(dir: string, prefix = ""): string[] {
  return readdirSync(join(dir, prefix), { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? filesUnder(dir, `${prefix}${e.name}/`) : [`${prefix}${e.name}`],
  );
}

describe("the record of the languages before 0.8", () => {
  it("has the manifest it was made with", () => {
    expect(createHash("sha256").update(readFileSync(join(DIR, "manifest.tsv"))).digest("hex")).toBe(MANIFEST);
  });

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
