// `mandate init` on Windows (spec 0.8, G4): a junction where .mandate or .mandate/keys should be is refused as a
// symbolic link is, since the key would be written where it points, and the cd line init prints carries a --dir as
// it was given, backslashes and all. Elsewhere the links are symbolic links, in cli.test.ts. The sandbox-windows job of
// ci.yml runs this file.

import { lstatSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { main } from "../src/cli.js";

const root = mkdtempSync(join(tmpdir(), "mandate-init-windows-"));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const fresh = (): string => mkdtempSync(join(root, "init-"));

/** Every path under `dir`, `/` between names; links are listed, never followed. */
function paths(dir: string, rel = ""): string[] {
  const found: string[] = [];
  for (const name of readdirSync(join(dir, rel)).sort()) {
    const sub = rel === "" ? name : `${rel}/${name}`;
    found.push(sub);
    const entry = lstatSync(join(dir, sub));
    if (entry.isDirectory() && !entry.isSymbolicLink()) found.push(...paths(dir, sub));
  }
  return found;
}

/** `mandate init` with `args`; returns its exit status and output. */
async function init(...args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  try {
    const code = await main(["init", ...args], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.stderr.write = write;
  }
}

describe.skipIf(process.platform !== "win32")("mandate init on Windows (spec 0.8, G4)", () => {
  it("refuses a junction in place of .mandate or .mandate/keys, and writes nothing where it points or in --dir", async () => {
    for (const rel of [".mandate", ".mandate/keys"]) {
      const d = fresh();
      const target = fresh();
      if (rel === ".mandate/keys") mkdirSync(join(d, ".mandate"));
      symlinkSync(target, join(d, ...rel.split("/")), "junction");
      expect(lstatSync(join(d, ...rel.split("/"))).isSymbolicLink(), `${rel} is a junction`).toBe(true);
      const before = paths(d);
      const r = await init("--dir", d);
      expect([r.code, rel]).toEqual([2, rel]);
      expect(r.err).toContain(`${rel} is a link (a symbolic link or a junction)`);
      expect(readdirSync(target), rel).toEqual([]);
      expect(paths(d), rel).toEqual(before);
    }
  });

  it("with a --dir that holds a space, prints a cd line that carries the path as it was given", async () => {
    const d = join(fresh(), "my project");
    expect(d).toContain("\\");
    const r = await init("--dir", d);
    expect(r.code, r.err).toBe(0);
    const lines = r.out.split("\n");
    expect(lines[lines.indexOf("next:") + 1]).toBe(`  cd -- '${d}'`);
    expect(paths(d)).toContain(".mandate/keys/me.key");
  });
});
