// The `asks` line of a run's report (spec/attention.md "`asks` at run time", "When a run ends"): a run that ended keeps
// what it reserved and did not use, as stored, and its text report says so, `unused n (run ended)`, in place of
// `reserved n`. A run that has not ended, `status --json` and the stored row are as they were. Every call is a separate
// CLI call over one PGlite database in a directory, as a person would make it; every key is made by `mandate key new`.

import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { main } from "../src/cli.js";

const dir = mkdtempSync(join(tmpdir(), "mandate-cli-asks-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

/** One question always, a second for a long note: a run reserves two; `asks` leaves one to spare. */
const PROGRAM = `mandate @ 0.7

module cli.asks @ 0.1

use std.{human}

role accountant "Accountant"

workflow Ask(note: Text) -> Text
  caps   []
  budget { steps: 4, asks: 3 }
{
  let a = human.ask("Is {note} right?", role: accountant)
  if len(note) > 3 {
    human.ask("Long: {note}?", role: accountant)
  }
  "done"
}
`;

const CONFIG = join(dir, "mandate.runtime.json");
const FILE = join(dir, "asks.mdt");
const LOCK = join(dir, "mandate.lock.json");
writeFileSync(FILE, PROGRAM);
writeFileSync(CONFIG, JSON.stringify({ database: "pglite:db", decisions: { keys: "decision-keys", mode: "signed" } }));

async function mandate(args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  try {
    const code = await main([...args, "--config", CONFIG], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.stderr.write = write;
  }
}

let key = "";

beforeAll(async () => {
  const home = join(dir, "people");
  mkdirSync(home, { recursive: true });
  key = join(home, "ana.key");
  const made = await mandate(["key", "new", "--out", key]);
  expect(made.code, made.err).toBe(0);
  const id = made.out.match(/^key (sha256:[0-9a-f]{64})\n/)![1]!;
  mkdirSync(join(dir, "decision-keys"), { recursive: true });
  copyFileSync(join(home, `${id.slice("sha256:".length)}.pem`), join(dir, "decision-keys", `${id.slice("sha256:".length)}.pem`));
  writeFileSync(LOCK, JSON.stringify({ lock: "mandate/lock/0.7", modules: {}, members: { ana: { keys: [id] } }, roles: { accountant: ["ana"] } }));
}, 60_000);

const asksLine = (out: string): string => out.split("\n").find((l) => l.startsWith("budget asks:")) ?? "";
const revisionOf = (out: string): string => out.match(/ revision (\d+)\n/)![1]!;

describe("the asks line of a run's report", () => {
  it("shows what a run that ended reserved and did not use as unused, in status and in the report of the command that ended it", async () => {
    const started = await mandate(["run", FILE, "--workflow", "Ask", "--input", '{"note":"hi"}', "--lock", LOCK, "--run-id", "a1"]);
    expect(started.code, started.err).toBe(0);
    // Waiting for its first answer: one question settled, one still reserved. A run that has not ended is shown as before.
    expect(asksLine(started.out)).toBe("budget asks: limit 3, settled 1, reserved 1, available 1");
    const waiting = await mandate(["status", "a1"]);
    expect(asksLine(waiting.out)).toBe("budget asks: limit 3, settled 1, reserved 1, available 1");
    const before = JSON.parse((await mandate(["status", "a1", "--json"])).out) as { budget: unknown };

    // The answer ends the run (the note is short): the one it reserved for the question it did not ask is kept.
    const answered = await mandate(["answer", "a1", "--revision", revisionOf(waiting.out), "--key", key, "yes"]);
    expect(answered.code, answered.err).toBe(0);
    expect(answered.out).toContain("run a1  Ask  succeeded");
    expect(asksLine(answered.out)).toBe("budget asks: limit 3, settled 1, unused 1 (run ended), available 1");
    const ended = await mandate(["status", "a1"]);
    expect(asksLine(ended.out)).toBe("budget asks: limit 3, settled 1, unused 1 (run ended), available 1");
    expect(asksLine(ended.out)).not.toContain("reserved");

    // What is stored, and status --json, are as they were: the reservation stands.
    const json = await mandate(["status", "a1", "--json"]);
    expect(json.out).not.toContain("unused");
    expect((JSON.parse(json.out) as { budget: unknown }).budget).toEqual(before.budget);
    expect((before.budget as { dimensions: unknown[] }).dimensions).toContainEqual({ dimension: "asks", limit: 3, settled: 1, reserved: 1, available: 1 });
  });

  it("shows nothing as unused when a run ended with nothing reserved", async () => {
    const started = await mandate(["run", FILE, "--workflow", "Ask", "--input", '{"note":"long note"}', "--lock", LOCK, "--run-id", "a2"]);
    expect(started.code, started.err).toBe(0);
    const first = await mandate(["answer", "a2", "--revision", revisionOf(started.out), "--key", key, "yes"]);
    expect(first.code, first.err).toBe(0);
    expect(asksLine(first.out)).toBe("budget asks: limit 3, settled 2, reserved 0, available 1");
    const second = await mandate(["answer", "a2", "--revision", revisionOf(first.out), "--key", key, "yes"]);
    expect(second.code, second.err).toBe(0);
    expect(second.out).toContain("run a2  Ask  succeeded");
    expect(asksLine(second.out)).toBe("budget asks: limit 3, settled 2, reserved 0, available 1");
    expect(asksLine((await mandate(["status", "a2"])).out)).toBe("budget asks: limit 3, settled 2, reserved 0, available 1");
  });
});
