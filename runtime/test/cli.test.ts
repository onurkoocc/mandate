// The control CLI (K19): a run is started, answered, approved, cancelled and
// replayed from separate CLI calls over a PGlite database in a directory, and
// every decision names the revision the person saw.

import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { CONTROL_COMMANDS, main } from "../src/cli.js";
import { openDb } from "../src/db.js";

const dir = mkdtempSync(join(tmpdir(), "mandate-cli-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const PROGRAM = `mandate @ 0.2

module cli.demo @ 0.1

use std.{fs, human}

type Draft = { title: Text }

capability Note = fs.read("/tmp/notes")

contract Approved(d: Draft) {
  accept owner_approved "The owner approved" by human.approve(role: "owner")
}

workflow Ship(d: Draft) -> Untrusted<Text>
  caps   Note
  budget { spend: 1 USD }
{
  let reason = human.ask("Why ship it?")
  let checked = verify d against Approved(d)
  reason
}
`;

writeFileSync(join(dir, "ship.mdt"), PROGRAM);
// The program is 0.2 and its people decide by name (--by), so the configuration says so: a runtime takes signed
// decisions unless it is told otherwise (spec/envelope.md "Unsigned mode"). The signed commands are in cli-decisions.test.ts.
writeFileSync(join(dir, "mandate.runtime.json"), JSON.stringify({ database: "pglite:db", decisions: { mode: "unsigned" } }));

/** One CLI call, as a person would make it; returns its exit status and output. */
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

const revisionOf = (out: string): string => out.match(/revision (\d+)/)![1]!;

describe("the control CLI (K19)", () => {
  it("runs a program, takes an answer and an approval at the revision a person saw, and replays it", async () => {
    const started = await mandate("run", join(dir, "ship.mdt"), "--workflow", "Ship", "--input", '{"d":{"title":"v1"}}', "--run-id", "c1");
    expect(started.code, started.err).toBe(0);
    expect(started.out).toContain("run c1  Ship  waiting");
    expect(started.out).toContain("waiting for: an answer: Why ship it?");
    const r1 = revisionOf(started.out);

    // An answer given on another revision is refused, and nothing is recorded.
    const stale = await mandate("answer", "c1", "--revision", String(Number(r1) - 1), "--by", "ann", "it", "is", "ready");
    expect(stale.code).toBe(1);
    expect(stale.err).toContain("stale_revision");
    const answered = await mandate("answer", "c1", "--revision", r1, "--by", "ann", "it", "is", "ready");
    expect(answered.code, answered.err).toBe(0);
    expect(answered.out).toContain("waiting for: owner to approve Approved.owner_approved");
    expect(answered.out).toMatch(/subject digest sha256:[0-9a-f]{64}/);
    expect(answered.out).toContain(`mandate approve c1 --revision ${revisionOf(answered.out)} --by <you>`);

    const status = await mandate("status", "c1", "--json");
    const seen = JSON.parse(status.out) as { run: { revision: number } };
    expect(seen.run.revision).toBe(Number(revisionOf(answered.out)));
    expect((await mandate("approve", "c1", "--revision", String(seen.run.revision - 1), "--by", "bob")).err).toContain("stale_revision");
    const approved = await mandate("approve", "c1", "--revision", String(seen.run.revision), "--by", "bob");
    expect(approved.code, approved.err).toBe(0);
    expect(approved.out).toContain("succeeded");
    expect(approved.out).toContain("result: it is ready");
    expect(approved.out).toContain("evidence Approved.owner_approved: met (human.approve; signed)");
    // Each call loads the same evidence key, created on first use, so a later call can check what an earlier one signed.
    expect(existsSync(join(dir, ".mandate", "evidence.key"))).toBe(true);
    expect((await mandate("status", "c1")).out).toContain("(human.approve; signed)");
    // The run's views (§15): the same evidence, under the program's hash, as a page that runs nothing.
    const page = await mandate("show", "c1", "--format", "html");
    expect(page.code, page.err).toBe(0);
    expect(page.out).toContain("Approved.owner_approved");
    expect(page.out).toContain("Content-Security-Policy");

    const replay = await mandate("replay", "c1");
    expect(replay.out).toBe("replay: complete\nit is ready\n");

    // A rotated key: the old public half stays trusted, so what it signed still counts.
    const rotated = await mandate("rotate-key");
    expect(rotated.code, rotated.err).toBe(0);
    expect(rotated.out).toMatch(/evidence key rotated: sha256:[0-9a-f]{64} → sha256:[0-9a-f]{64}/);
    expect(existsSync(join(dir, ".mandate", "trusted-keys"))).toBe(true);
    expect((await mandate("status", "c1")).out).toContain("(human.approve; signed)");
  });

  it("cancels a waiting run and refuses a raise above the workflow's own budget", async () => {
    const started = await mandate("run", join(dir, "ship.mdt"), "--workflow", "Ship", "--input", '{"d":{"title":"v2"}}', "--run-id", "c2");
    const raise = await mandate("raise-limits", "c2", "--revision", revisionOf(started.out), "--by", "erin", "--limit", "spend=5USD");
    expect(raise.code).toBe(1);
    expect(raise.err).toContain("above_program_budget");
    const cancelled = await mandate("cancel", "c2");
    expect(cancelled.out).toContain("run c2  Ship  cancelled");
  });

  it("explains how to call it", async () => {
    const r = await mandate("approve", "c1");
    expect(r.code).toBe(2);
    expect(r.err).toContain("usage:");
  });

  it("is reached through the mandate binary: its command line hands it every command it has, and no other", () => {
    // The binary cannot depend on the runtime, which depends on the bridge it lives in, so its command line keeps the
    // names. A command missing there is one nobody can call. The binary is the bridge's.
    const file = "../../bridge/src/cli.ts";
    const binary = readFileSync(new URL(file, import.meta.url), "utf8");
    const handed = binary.match(/^const CONTROL = new Set\((\[[^\]]*\])\);$/m);
    expect(handed, file).not.toBeNull();
    expect((JSON.parse(handed![1]!) as string[]).sort(), file).toEqual([...CONTROL_COMMANDS].sort());
  });
});

// ── a flag the command does not take, and a flag given where a value is (G5-b) ──

describe("the flags of a command", () => {
  /** The runs the database holds. */
  const runs = async (): Promise<number> => {
    const db = await openDb(`pglite:${join(dir, "db")}`);
    try {
      const [row] = await db.query<{ n: unknown }>("select count(*) as n from runs");
      return Number(row!.n);
    } finally {
      await db.close();
    }
  };
  const SHIP = [join(dir, "ship.mdt"), "--workflow", "Ship", "--input", '{"d":{"title":"flags"}}'];
  const refused = (r: { code: number; err: string }, message: string): void => {
    expect(r.code, r.err).toBe(2);
    expect(r.err).toContain(`mandate: ${message}\n`);
    expect(r.err).toContain("usage:");
  };

  it("refuses one it does not take, and starts nothing: a typo, --help, --dry-run, --passphrase, another command's", async () => {
    const before = await runs();
    refused(await mandate("run", ...SHIP, "--run-id", "f1", "--dry-run"), "unknown flag --dry-run for run");
    expect(await runs()).toBe(before);
    refused(await mandate("status", "c1", "--jsonn"), "unknown flag --jsonn for status");
    refused(await mandate("status", "c1", "--help"), "unknown flag --help for status");
    const key = join(dir, "flags.key");
    refused(await mandate("key", "new", "--out", key, "--passphrase"), "unknown flag --passphrase for key");
    expect(existsSync(key)).toBe(false);
    refused(await mandate("halt", "--list", "--to", "live"), "unknown flag --to for halt");
    refused(await mandate("status", "c1", "--"), "unknown flag -- for status");
    // `--flag=value` is a flag of that name.
    refused(await mandate("run", ...SHIP, "--run-id=abc"), "unknown flag --run-id=abc for run");
    expect(await runs()).toBe(before);
    // A word that does not start with `--` is no flag.
    const short = await mandate("status", "-h");
    expect([short.code, short.err]).toEqual([1, "mandate: unknown_run: No run -h.\n"]);
  });

  it("refuses a flag given where a value is, and takes a word that starts with one dash as a value", async () => {
    const before = await runs();
    refused(await mandate("run", ...SHIP, "--run-id", "--dry-run"), "--run-id needs a value, not the flag --dry-run");
    expect(await runs()).toBe(before);
    refused(await mandate("run", ...SHIP, "--module", "--x"), "--module needs a value, not the flag --x");
    refused(await mandate("onboard", "--component", "--x=y"), "--component needs a value, not the flag --x=y");
    refused(await mandate("halt", "--tenant", "t", "--reason", "--urgent"), "--reason needs a value, not the flag --urgent");
    // (The helper ends every line with --config FILE.)
    refused(await mandate("status", "c1", "--tenant"), "--tenant needs a value, not the flag --config");
    const err = process.stderr.write.bind(process.stderr);
    let said = "";
    process.stderr.write = ((t: string) => ((said += t), true)) as typeof process.stderr.write;
    try {
      expect(await main(["status", "c1", "--tenant"], () => undefined, {})).toBe(2);
    } finally {
      process.stderr.write = err;
    }
    expect(said).toContain("mandate: --tenant needs a value\n");
    // A word of the answer that starts with `--` is a flag, which answer does not take.
    refused(await mandate("answer", "c1", "--revision", "1", "--key", join(dir, "none.key"), "yes", "--x"), "unknown flag --x for answer");
    const minus = await mandate("run", join(dir, "ship.mdt"), "--workflow", "Ship", "--input", "-1");
    refused(minus, "--input takes a JSON object, inline or in a file");
    expect(await runs()).toBe(before);
  });

  it("takes --key, --member and --by only on a command that decides, and reads no key file for any other", async () => {
    const key = join(dir, "valid.key");
    expect((await mandate("key", "new", "--out", key)).code).toBe(0);
    refused(await mandate("status", "c1", "--key", key), "unknown flag --key for status");
    refused(await mandate("status", "c1", "--key", join(dir, "missing.key")), "unknown flag --key for status");
    refused(await mandate("show", "c1", "--member", "m"), "unknown flag --member for show");
    refused(await mandate("shadow-diff", "c1", "c2", "--key", key), "unknown flag --key for shadow-diff");
    refused(await mandate("replay", "c1", "--by", "x"), "unknown flag --by for replay");
    // Of the three a run's command reads, each is checked: --module, and the pairs.
    refused(await mandate("status", "c1", "--module", "m.mdt"), "unknown flag --module for status");
    refused(await mandate("status", "c1", "--component", "a=dir"), "unknown flag --component for status");
    // The flags a deciding command, and promote, signs with are theirs: the next unknown flag is the one refused.
    for (const [cmd, flags] of [
      ["approve", ["--revision", "1", "--key", key, "--member", "m", "--by", "b"]],
      ["cancel", ["--key", key, "--member", "m", "--by", "b", "--revision", "1"]],
      ["promote", ["--to", "live", "--key", key, "--member", "m", "--yes"]],
    ] as const) {
      refused(await mandate(cmd, "c1", ...flags, "--zz"), `unknown flag --zz for ${cmd}`);
    }
  });

  it("of journal, takes the flags of each operation, and leaves a missing or unknown one to journal", async () => {
    refused(await mandate("journal", "export", "c1", "--key", "f"), "unknown flag --key for journal export");
    refused(await mandate("journal", "verify", "x", "--out", "f"), "unknown flag --out for journal verify");
    refused(await mandate("journal", "key", "--key", "f"), "unknown flag --key for journal key");
    refused(await mandate("journal", "export", "c1", "--out", "f", "--zz"), "unknown flag --zz for journal export");
    refused(await mandate("journal", "key", "--out", "f", "--zz"), "unknown flag --zz for journal key");
    refused(await mandate("journal", "verify", "x", "--key", "k1", "--key", "k2", "--json", "--zz"), "unknown flag --zz for journal verify");
    refused(await mandate("journal", "foo", "--x"), "journal takes export, key or verify");
    refused(await mandate("journal", "--x"), "journal takes export, key or verify");
  });

  it("takes every flag its lines of the usage show, with the options every command takes", async () => {
    const usage = (await mandate("no-such-command")).err;
    const lines = usage.split("\n").filter((l) => l.startsWith("  mandate "));
    expect(lines.length).toBeGreaterThan(30);
    const valued = new Set(["--mode", "--priority", "--config", "--workflow", "--input", "--run-id", "--limit", "--revision", "--by", "--lock", "--message-id", "--format", "--name", "--target", "--agents", "--harness-tokens", "--key", "--member", "--out", "--tenant", "--reason", "--role", "--endpoint", "--run", "--libraries", "--waive", "--decline", "--interval", "--to", "--refresh", "--module"]);
    const pairs = new Set(["--component", "--host", "--repo"]);
    let checked = 0;
    for (const line of lines) {
      const words = line.trim().split(" ");
      const cmd = words[1]!;
      const head = cmd === "journal" ? [cmd, words[2]!] : [cmd];
      const label = head.join(" ");
      for (const flag of new Set([...(line.match(/--[a-z][a-z-]*/g) ?? []), "--json", "--message-id"])) {
        const given = valued.has(flag) ? [flag, "v"] : pairs.has(flag) ? [flag, "a=b"] : [flag];
        refused(await mandate(...head, ...given, "--zz"), `unknown flag --zz for ${label}`);
        checked++;
      }
    }
    expect(checked).toBeGreaterThan(100);
  });
});
