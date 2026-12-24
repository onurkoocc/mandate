// G14, the use-site line (Doc 11 §7, K68): paths the agents name, used in the
// control plane, are relative to their root or refused, and written or deleted
// only through real directories. The type is the first line (gate4.test.ts).

import { cpSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { inside, outside, PathRefused, realEntries, removeWithin, writeWithin } from "../src/paths.js";

const tmp = mkdtempSync(join(tmpdir(), "mandate-paths-"));
afterAll(() => rmSync(tmp, { recursive: true, force: true }));

describe("inside", () => {
  const root = join(tmp, "work");

  it("keeps a path inside its root, relative and with forward slashes", () => {
    expect(inside(root, "src/a.ts")).toBe("src/a.ts");
    expect(inside(root, "./src/../src/a.ts")).toBe("src/a.ts");
    expect(inside(root, join(root, "src", "a.ts"))).toBe("src/a.ts");
  });

  it("refuses `..`, an absolute path elsewhere, the root itself and an empty path", () => {
    for (const f of ["..", "../x", "src/../../x", "../../home/user/.ssh/id_ed25519", join(tmp, "other", "x"), ".", "", "a\0b"]) expect(inside(root, f), f).toBeUndefined();
    expect(outside(root, ["src/a.ts", "../x"])).toEqual(["../x"]);
  });

  it.runIf(process.platform === "win32")("refuses another drive and a UNC path on Windows", () => {
    const other = root.slice(0, 1).toUpperCase() === "Z" ? "Y:\\x" : "Z:\\x";
    for (const f of [other, "\\\\server\\share\\x", "..\\x"]) expect(inside(root, f), f).toBeUndefined();
    expect(inside(root, "src\\a.ts")).toBe("src/a.ts");
  });
});

describe("writeWithin and removeWithin", () => {
  const dir = join(tmp, "copy");
  const victim = join(tmp, "victim");
  mkdirSync(dir, { recursive: true });
  mkdirSync(victim, { recursive: true });
  writeFileSync(join(victim, "keep.txt"), "keep\n");
  symlinkSync(victim, join(dir, "linked"), process.platform === "win32" ? "junction" : "dir");

  it("writes and removes through real directories, creating them on the way", () => {
    writeWithin(dir, "src/deep/a.ts", "a\n");
    expect(readFileSync(join(dir, "src", "deep", "a.ts"), "utf8")).toBe("a\n");
    removeWithin(dir, "src/deep/a.ts");
    expect(existsSync(join(dir, "src", "deep", "a.ts"))).toBe(false);
    removeWithin(dir, "src/missing.ts");
  });

  it("refuses a path outside the directory or through a link, and touches nothing", () => {
    expect(() => removeWithin(dir, `../${basename(victim)}/keep.txt`)).toThrow(PathRefused);
    expect(() => removeWithin(dir, "linked/keep.txt")).toThrow(/passes through a link \(linked\)/);
    expect(() => writeWithin(dir, "linked/keep.txt", "changed\n")).toThrow(PathRefused);
    expect(() => writeWithin(dir, "linked/new/x.txt", "x\n")).toThrow(PathRefused);
    expect(readFileSync(join(victim, "keep.txt"), "utf8")).toBe("keep\n");
    expect(existsSync(join(victim, "new"))).toBe(false);
  });
});

// R-3: a hard link is a second name of the same file, which lstat cannot tell from a plain file. The copies a run works
// in are made with `realEntries`: a file with two names becomes two files there. `writeWithin` refuses a path through a
// symbolic link or junction and looks at no hard link: a write to one of the names changes the file under every name.
// That a hard link to a file outside the copy cannot be made from inside a sandbox is tried in mxc.test.ts (Bubblewrap)
// and mxc-windows.test.ts (AppContainer); docs/KNOWN-LIMITS.md says what is left.
describe("hard links", () => {
  it("are copied by realEntries as files of their own: a write to the copy leaves the source as it was", () => {
    const src = join(tmp, "hard-src");
    const copy = join(tmp, "hard-copy");
    mkdirSync(src, { recursive: true });
    writeFileSync(join(src, "a.txt"), "a\n");
    linkSync(join(src, "a.txt"), join(src, "b.txt"));
    expect(statSync(join(src, "a.txt")).nlink).toBe(2);
    cpSync(src, copy, { recursive: true, filter: realEntries(src) });
    expect(statSync(join(copy, "b.txt")).nlink).toBe(1);
    writeFileSync(join(copy, "b.txt"), "changed\n");
    expect(readFileSync(join(src, "a.txt"), "utf8")).toBe("a\n");
    expect(readFileSync(join(src, "b.txt"), "utf8")).toBe("a\n");
    expect(readFileSync(join(copy, "a.txt"), "utf8")).toBe("a\n");
  });

  it("are written through by writeWithin: the file's other name, outside the directory, changes too (a known limit)", () => {
    const dir = join(tmp, "hard-dir");
    const elsewhere = join(tmp, "hard-elsewhere");
    mkdirSync(dir, { recursive: true });
    mkdirSync(elsewhere, { recursive: true });
    writeFileSync(join(elsewhere, "kept.txt"), "kept\n");
    linkSync(join(elsewhere, "kept.txt"), join(dir, "named.txt"));
    writeWithin(dir, "named.txt", "changed\n");
    expect(readFileSync(join(elsewhere, "kept.txt"), "utf8")).toBe("changed\n");
  });
});
