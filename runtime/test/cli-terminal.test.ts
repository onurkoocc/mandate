// What the commands that read a run, a journal export, a decision or a halt print for a person: text that a server, a
// model or another person wrote moves no cursor and hides no line (`terminalText`, spec/library.md); `--json` is data.

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { main } from "../src/cli.js";
import { decisionId, signDecision } from "../src/decisions.js";
import { EvidenceSigner } from "../src/evidence.js";

const dir = mkdtempSync(join(tmpdir(), "mandate-cli-terminal-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const file = (name: string): string => join(dir, name);

const program = (language: string): string => `mandate @ ${language}

module cli.terminal @ 0.1

use std.{fs}

capability Note = fs.read("/tmp/notes")

workflow Hello(name: Text) -> Text
  caps   Note
  budget { time: 1m }
{
  name
}
`;

writeFileSync(file("mandate.runtime.json"), JSON.stringify({ database: "pglite:db" }));

async function mandate(...args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  try {
    const code = await main([...args, "--config", file("mandate.runtime.json")], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.stderr.write = write;
  }
}

const HOSTILE = "\u001b[2Jfake\nreplay: complete\u202e";
const SHOWN = "\\u001B[2Jfake\\u000Areplay: complete\\u202E";

async function hello(language: string, runId: string): Promise<void> {
  writeFileSync(file(`hello-${language}.mdt`), program(language));
  const r = await mandate("run", file(`hello-${language}.mdt`), "--workflow", "Hello", "--input", JSON.stringify({ name: HOSTILE }), "--run-id", runId);
  expect(r.code, r.err).toBe(0);
}

describe("text of a run, an export, a decision and a halt in a terminal", () => {
  it("mandate replay escapes the result's text, and leaves --json as it was", async () => {
    for (const language of ["0.2", "0.7", "0.8"]) {
      const id = `r${language}`;
      await hello(language, id);
      expect((await mandate("replay", id)).out).toBe(`replay: complete\n${SHOWN}\n`);
      expect((await mandate("replay", id, "--json")).out).toBe(JSON.stringify({ status: "complete", value: HOSTILE }, null, 2) + "\n");
    }
  });

  it("mandate shadow-diff escapes the runs' ids", async () => {
    await hello("0.8", "a\u001b[2J");
    await hello("0.8", "b");
    const r = await mandate("shadow-diff", "b", "a\u001b[2J");
    expect(r.code, r.err).toBe(0);
    expect(r.out).toContain("in a\\u001B[2J: 0");
    expect(r.out).not.toContain("\u001b");
  });

  it("mandate halt --list escapes a halt's reason", async () => {
    expect((await mandate("halt", "--tenant", "t1", "--reason", HOSTILE)).out).toContain(`(${SHOWN})`);
    const r = await mandate("halt", "--list");
    expect(r.out).toContain(`: ${SHOWN}\n`);
    expect(r.out.split("\n")).toHaveLength(2);
    expect((await mandate("halt", "--lift", "--tenant", "t1", "--by", "\u001b[2Jme")).out).toContain("by \\u001B[2Jme\n");
  });

  it("mandate journal verify escapes the run an export names", async () => {
    await hello("0.8", "x");
    expect((await mandate("journal", "export", "x", "--out", file("x.json"))).code).toBe(0);
    expect((await mandate("journal", "key", "--out", file("keys.pem"))).code).toBe(0);
    const x = JSON.parse(readFileSync(file("x.json"), "utf8")) as { run: string };
    writeFileSync(file("y.json"), JSON.stringify({ ...x, run: HOSTILE }));
    const r = await mandate("journal", "verify", file("y.json"), "--key", file("keys.pem"));
    expect(r.out).toContain(SHOWN);
    expect(r.out).not.toContain("\u001b");
  });

  it("mandate verify-decision escapes the record's text, valid or not", async () => {
    const key = EvidenceSigner.generate();
    const signed = signDecision(key, { package: "sha256:made-up", subject: HOSTILE, role: "owner" }, { kind: "envelope", member: HOSTILE, at: new Date(0) });
    expect(decisionId(signed.record)).toMatch(/^sha256:/);
    writeFileSync(file("d.json"), JSON.stringify(signed));
    writeFileSync(file("d.pem"), key.publicKeyPem());
    const valid = await mandate("verify-decision", file("d.json"), "--key", file("d.pem"));
    expect(valid.code, valid.err).toBe(0);
    expect(valid.out).toContain(`envelope by ${SHOWN} as owner`);
    expect(valid.out).not.toContain("\u001b");
    writeFileSync(file("lock.json"), JSON.stringify({ modules: {} }));
    const refused = await mandate("verify-decision", file("d.json"), "--key", file("d.pem"), "--lock", file("lock.json"));
    expect(refused.code).toBe(1);
    expect(refused.out).toContain(SHOWN);
    expect(refused.out).not.toContain("\u001b");
  });
});
