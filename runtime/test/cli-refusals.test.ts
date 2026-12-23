// CHANGELOG.md "Unreleased" ("Added" and "Changed"), spec/runtime.md "Control CLI".

import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, it, vi } from "vitest";
import { main } from "../src/cli.js";

const folders: string[] = [];

function fresh() {
  const dir = mkdtempSync(join(tmpdir(), "mandate-cli-refusals-"));
  folders.push(dir);
  return dir;
}

async function command(...args: string[]) {
  let error = "";
  const stderr = vi.spyOn(process.stderr, "write").mockImplementation((chunk) => {
    error += String(chunk);
    return true;
  });
  try {
    return { code: await main(args, () => {}, {}), error };
  } finally {
    stderr.mockRestore();
  }
}

afterEach(() => {
  for (const dir of folders.splice(0)) rmSync(dir, { recursive: true, force: true });
});

it("init refuses a directory in place of gitignore without writing files", async () => {
  const dir = fresh();
  const ignore = join(dir, ".gitignore");
  mkdirSync(ignore);
  writeFileSync(join(ignore, "kept"), "unchanged\n");

  expect(await command("init", "--dir", dir)).toMatchObject({ code: 2, error: expect.stringContaining(".gitignore") });
  expect(readdirSync(dir)).toEqual([".gitignore"]);
  expect(readdirSync(ignore)).toEqual(["kept"]);
  expect(readFileSync(join(ignore, "kept"), "utf8")).toBe("unchanged\n");
});

it("control commands reject unsupported flags before reading configuration", async () => {
  const config = join(fresh(), "mandate.runtime.json");
  writeFileSync(config, "{");
  for (const [args, name] of [
    [["status", "run"], "status"],
    [["journal", "export", "run"], "journal export"],
  ] as const) {
    expect(await command(...args, "--config", config), name).toMatchObject({ code: 1, error: expect.stringContaining("bad_config") });
    expect(await command(...args, "--key", "made-up", "--config", config), name)
      .toMatchObject({ code: 2, error: expect.stringContaining(`unknown flag --key for ${name}\n`) });
  }
});
