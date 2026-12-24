// A run whose main program is of a language before 0.8 counts its loop's repairs as it always did (spec/runtime.md
// "Agent loops"): the same requests to the model, the same request digests, the same journal and the same messages. It
// is held to a recording, fixtures/loop-before-0.8.json, made by this file from the code of commit d5804dd3, the last
// one with a single way to count; it is not to be recorded again from later code. With MANDATE_RECORD_LOOP set to a
// path, the file writes there what the code under it does, and compares nothing.

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { afterAll, describe, expect, it } from "vitest";
import type { Value } from "../src/values.js";
import { closeAll } from "./helpers.js";
import { observed, RECORDED, repairs } from "./loop-repairs-world.js";

const to = process.env["MANDATE_RECORD_LOOP"];
const at = new URL("fixtures/loop-before-0.8.json", import.meta.url);
const recorded = (existsSync(at) ? JSON.parse(readFileSync(at, "utf8")) : {}) as Record<string, Value>;
const now: Record<string, Value> = {};

afterAll(async () => {
  if (to) writeFileSync(to, `${JSON.stringify(now, null, 1)}\n`);
  await closeAll();
});

describe("the loop of a program before 0.8", () => {
  for (const version of ["0.2", "0.7"]) {
    for (const [i, [name, { workflow, turns }]] of Object.entries(RECORDED).entries()) {
      it(`${version}: ${name}`, async () => {
        const w = await repairs(version, turns);
        await w.rt.startRun({ pkg: w.pkg, workflow, input: { task: "made-up" }, runId: `r${i}` });
        const key = `${version}: ${name}`;
        now[key] = await observed(w, `r${i}`);
        if (!to) expect(now[key]).toEqual(recorded[key]);
      });
    }
  }
});
