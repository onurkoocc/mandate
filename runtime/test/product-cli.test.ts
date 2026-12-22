// CHANGELOG.md "Unreleased" ("Added" and "Changed"), spec/runtime.md "Control CLI".

import { lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, it, vi } from "vitest";
import { main } from "../src/cli.js";
import * as control from "../src/control.js";

const folders: string[] = [];

function fresh() {
  const dir = mkdtempSync(join(tmpdir(), "mandate-product-cli-"));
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

  expect(await command("init", "--dir", dir)).toMatchObject({ code: 2, error: expect.stringContaining(".gitignore is a folder") });
  expect(readdirSync(dir)).toEqual([".gitignore"]);
  expect(readdirSync(ignore)).toEqual(["kept"]);
  expect(readFileSync(join(ignore, "kept"), "utf8")).toBe("unchanged\n");
});

it.skipIf(process.platform !== "win32")("init refuses a junction in place of decision keys without writing through it", async () => {
  const dir = fresh();
  const outside = fresh();
  const mandate = join(dir, ".mandate");
  mkdirSync(mandate);
  const keys = join(mandate, "decision-keys");
  symlinkSync(outside, keys, "junction");

  expect(await command("init", "--dir", dir)).toMatchObject({ code: 2, error: expect.stringContaining(".mandate/decision-keys is a link") });
  expect(readdirSync(dir)).toEqual([".mandate"]);
  expect(readdirSync(mandate)).toEqual(["decision-keys"]);
  expect(lstatSync(keys).isSymbolicLink()).toBe(true);
  expect(readdirSync(outside)).toEqual([]);
});

it("control commands reject unsupported flags before reading configuration", async () => {
  const config = join(fresh(), "mandate.runtime.json");
  writeFileSync(config, "{");
  const readConfig = vi.spyOn(control, "readConfig");
  try {
    expect(await command("status", "run", "--json", "--config", config)).toMatchObject({ code: 1, error: expect.stringContaining("bad_config") });
    expect(readConfig).toHaveBeenCalledWith(config);
    readConfig.mockClear();

    for (const [args, name] of [
      [["status", "run"], "status"],
      [["journal", "export", "run"], "journal export"],
    ] as const) {
      const result = await command(...args, "--key", "made-up", "--config", config);
      expect(result).toMatchObject({ code: 2, error: expect.stringContaining(`unknown flag --key for ${name}\n`) });
    }
    expect(readConfig).not.toHaveBeenCalled();
  } finally {
    readConfig.mockRestore();
  }
});
