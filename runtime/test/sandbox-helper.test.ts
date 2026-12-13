// The Windows sandbox's file tools (runtime/src/sandbox-helper.ts), run here with node outside any sandbox: `grep`
// walks a tree as `grep -r` does. An entry it cannot read is said on stderr and passed over, and the exit is 2 once
// the walk ends, with every match printed; a link back to a directory the walk is in is not entered again. On
// Windows a directory link is a junction, and a link to a file cannot be made without the developer mode; the cases
// that need one run on Linux only. In a real AppContainer the same cases are in mxc-windows.test.ts.

import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { helperFile } from "../src/sandbox-helper.js";

const WINDOWS = process.platform === "win32";
const root = mkdtempSync(join(tmpdir(), "mandate-helper-test-"));
afterAll(() => rmSync(root, { recursive: true, force: true }));

/** A new directory of its own under the test's root. */
let made = 0;
const tree = (): string => {
  const dir = join(root, `t${made++}`);
  mkdirSync(dir, { recursive: true });
  return dir;
};

/** A link to a directory (on Windows a junction, which takes an absolute target, and may point at nothing). */
const dirLink = (target: string, path: string): void => (WINDOWS ? symlinkSync(join(path, "..", target), path, "junction") : symlinkSync(target, path));

/** The helper's grep, run in `cwd` over `.`, as the host runs it (after `preload`, a CommonJS file, when given). */
function grep(cwd: string, pattern = "bug", preload?: string): { status: number | null; stdout: string; stderr: string } {
  const r = spawnSync(process.execPath, [...(preload ? ["--require", preload] : []), helperFile(), "grep", pattern, "."], { cwd, encoding: "utf8" });
  return { status: r.status, stdout: r.stdout, stderr: r.stderr };
}

describe("the helper's grep", () => {
  it("prints every match of a tree with a link back into itself and a link to nothing once, says what it could not read, and exits 2", () => {
    const dir = tree();
    writeFileSync(join(dir, "a.txt"), "bug\n");
    dirLink(".", join(dir, "loop"));
    dirLink("missing", join(dir, "gone"));
    const r = grep(dir);
    expect(r.stdout).toBe("a.txt:1:bug\n");
    expect(r.stderr.split("\n").filter(Boolean)).toEqual([expect.stringMatching(/^grep: gone: /)]);
    expect(r.stderr).not.toMatch(/\n\s+at /);
    expect(r.status).toBe(2);
  });

  it("follows links in a tree with no loop as before: the matches under the links are printed too", () => {
    const dir = tree();
    writeFileSync(join(dir, "a.txt"), "bug\nok\n");
    mkdirSync(join(dir, "real"));
    writeFileSync(join(dir, "real", "b.txt"), "x\nbug here\n");
    dirLink("real", join(dir, "sub"));
    const fileLinks = !WINDOWS;
    if (fileLinks) symlinkSync("a.txt", join(dir, "link.txt"));
    const r = grep(dir);
    // What the helper of 1.0.0 (3c4a87d) printed for this tree, on Linux and on Windows.
    expect(r.stdout).toBe(["a.txt:1:bug\n", ...(fileLinks ? ["link.txt:1:bug\n"] : []), "real/b.txt:2:bug here\n", "sub/b.txt:2:bug here\n"].join(""));
    expect([r.status, r.stderr]).toEqual([0, ""]);
  });

  it("tells directories apart by their real path where the file system gives every one inode 0", () => {
    const dir = tree();
    writeFileSync(join(dir, "a.txt"), "bug\n");
    mkdirSync(join(dir, "real"));
    writeFileSync(join(dir, "real", "b.txt"), "bug\n");
    dirLink("real", join(dir, "sub"));
    dirLink(".", join(dir, "loop"));
    // As some network shares do: every status the helper reads says inode 0.
    const noInodes = join(root, "no-inodes.cjs");
    writeFileSync(
      noInodes,
      'const fs = require("node:fs"); const stat = fs.statSync; fs.statSync = (...a) => { const st = stat(...a); if (st) Object.defineProperty(st, "ino", { value: typeof st.ino === "bigint" ? 0n : 0 }); return st; }; require("node:module").syncBuiltinESMExports();\n',
    );
    expect(grep(dir, "bug", noInodes)).toEqual({ status: 0, stdout: "a.txt:1:bug\nreal/b.txt:1:bug\nsub/b.txt:1:bug\n", stderr: "" });
  });

  it("exits 1 with nothing on stderr when nothing matches", () => {
    const dir = tree();
    writeFileSync(join(dir, "c.txt"), "nothing\n");
    expect(grep(dir)).toEqual({ status: 1, stdout: "", stderr: "" });
  });

  it.skipIf(WINDOWS || process.getuid?.() === 0)("passes over a file it may not read, and prints the matches before and after it", () => {
    const dir = tree();
    writeFileSync(join(dir, "a.txt"), "bug\n");
    writeFileSync(join(dir, "b.txt"), "bug\n");
    writeFileSync(join(dir, "c.txt"), "bug\n");
    chmodSync(join(dir, "b.txt"), 0o000);
    try {
      expect(grep(dir)).toEqual({ status: 2, stdout: "a.txt:1:bug\nc.txt:1:bug\n", stderr: "grep: b.txt: Permission denied\n" });
    } finally {
      chmodSync(join(dir, "b.txt"), 0o644);
    }
  });
});
