// Rule G3 (language 0.8, spec/assurance.md "Idempotency across runs"): `mandate status --json` shows a run as it
// showed it in 1.0.0. The run's operation scheme is a column of its row that the runtime reads alone; it is not a
// member of the status of a run of 0.7 or of 0.8.

import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { main } from "../src/cli.js";

const dir = mkdtempSync(join(tmpdir(), "mandate-cli-ops-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const program = (language: string): string => `mandate @ ${language}

module cli.ops @ 0.1

use std.{fs}

capability Note = fs.read("/tmp/notes")

workflow Hello(name: Text) -> Text
  caps   Note
  budget { time: 1m }
{
  name
}
`;

writeFileSync(join(dir, "mandate.runtime.json"), JSON.stringify({ database: "pglite:db" }));

async function mandate(...args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  try {
    const code = await main([...args, "--config", join(dir, "mandate.runtime.json")], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.stderr.write = write;
  }
}

describe("mandate status --json", () => {
  it("has no operation_scheme member for a run of 0.7 or of 0.8, and the same members for both", async () => {
    const members: Record<string, string[]> = {};
    for (const language of ["0.7", "0.8"]) {
      const file = join(dir, `hello-${language}.mdt`);
      writeFileSync(file, program(language));
      const runId = `h${language.replace(".", "")}`;
      const started = await mandate("run", file, "--workflow", "Hello", "--input", '{"name":"x"}', "--run-id", runId);
      expect(started.code, started.err).toBe(0);
      const status = await mandate("status", runId, "--json");
      expect(status.code, status.err).toBe(0);
      const run = (JSON.parse(status.out) as { run: Record<string, unknown> }).run;
      expect(run["state"]).toBe("succeeded");
      expect(Object.keys(run)).not.toContain("operation_scheme");
      members[language] = Object.keys(run).sort();
    }
    expect(members["0.8"]).toEqual(members["0.7"]);
  });
});
