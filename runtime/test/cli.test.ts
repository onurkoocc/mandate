// The control CLI (K19): a run is started, answered, approved, cancelled and
// replayed from separate CLI calls over a PGlite database in a directory, and
// every decision names the revision the person saw.

import { spawn, spawnSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it } from "vitest";
import { CONTROL_COMMANDS, INIT_PROGRAM, initProject, main, type InitSeams } from "../src/cli.js";
import { openDb } from "../src/db.js";
import { keyFileName } from "../src/decisions.js";
import { EvidenceSigner } from "../src/evidence.js";
import { schemaErrors } from "../src/schema.js";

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

  it("takes every flag its lines of the usage show, with the options every command but init takes", async () => {
    const usage = (await mandate("no-such-command")).err;
    const lines = usage.split("\n").filter((l) => l.startsWith("  mandate "));
    expect(lines.length).toBeGreaterThan(30);
    const valued = new Set(["--mode", "--priority", "--config", "--workflow", "--input", "--run-id", "--limit", "--revision", "--by", "--lock", "--message-id", "--format", "--name", "--target", "--agents", "--harness-tokens", "--key", "--member", "--out", "--tenant", "--reason", "--role", "--endpoint", "--run", "--libraries", "--waive", "--decline", "--interval", "--to", "--refresh", "--module", "--dir"]);
    const pairs = new Set(["--component", "--host", "--repo"]);
    let checked = 0;
    for (const line of lines) {
      const words = line.trim().split(" ");
      const cmd = words[1]!;
      const head = cmd === "journal" ? [cmd, words[2]!] : [cmd];
      const label = head.join(" ");
      // init takes --dir and --member alone (spec 0.8, G4); its refusals of the options are in "mandate init" below.
      for (const flag of new Set([...(line.match(/--[a-z][a-z-]*/g) ?? []), ...(cmd === "init" ? [] : ["--json", "--message-id"])])) {
        const given = valued.has(flag) ? [flag, "v"] : pairs.has(flag) ? [flag, "a=b"] : [flag];
        refused(await mandate(...head, ...given, "--zz"), `unknown flag --zz for ${label}`);
        checked++;
      }
    }
    expect(checked).toBeGreaterThan(100);
  });
});

// ── mandate init (spec 0.8, G4) ──────────────────────────────────────────────────────────────────────────────────────

const repo = fileURLToPath(new URL("../../", import.meta.url));
const POSIX = process.platform !== "win32";
/** The key a test gives `init` (`seams.newKey`), so that its public half's path is known beforehand. */
const GIVEN = EvidenceSigner.generateWithPem();
const KEY = GIVEN.signer;
const PEM = `.mandate/decision-keys/${keyFileName(KEY.keyId)}`;
const MEMBER_FILE = ".mandate/keys/me.key";
/** Another member's file, there before `init` runs. */
const OTHER_MEMBER_FILE = ".mandate/keys/ana.key";
/** The seven paths `init` and the commands it prints would write. */
const SEVEN = ["hello.mdt", "mandate.lock.json", "mandate.runtime.json", MEMBER_FILE, PEM, "anchor.pem", "export.json"];
/** The six files `init` writes, in the order it writes them. */
const SIX = [".gitignore", "hello.mdt", MEMBER_FILE, PEM, "mandate.lock.json", "mandate.runtime.json"];
/** What `init` says of the key it made, between what it wrote and the commands. */
const SECRET = (pem: string): string => `${MEMBER_FILE} is your private key: never share or commit it. ${pem} is its public half and may be shared.`;
const COMMANDS = [
  "mandate check hello.mdt",
  `mandate run hello.mdt --workflow Greet --input '{"g":{"text":"Hello, world"}}' --lock mandate.lock.json --run-id hello-1`,
  "mandate status hello-1",
  "mandate approve hello-1 --revision 2 --key .mandate/keys/me.key",
  "mandate journal key --out anchor.pem",
  "mandate journal export hello-1 --out export.json",
  "mandate journal verify export.json --key anchor.pem",
];

/** A new empty folder under the system's temporary folder. */
const fresh = (): string => mkdtempSync(join(dir, "init-"));
const at = (root: string, rel: string): string => join(root, ...rel.split("/"));
const put = (root: string, rel: string, text: string): void => {
  mkdirSync(join(at(root, rel), ".."), { recursive: true });
  writeFileSync(at(root, rel), text);
};
const sha = (bytes: Buffer): string => createHash("sha256").update(bytes).digest("hex");

/** Everything under `root`, by path: each folder, each link with its target, each file by the digest of its bytes. */
function snapshot(root: string): Record<string, string> {
  const seen: Record<string, string> = {};
  const walk = (rel: string): void => {
    const path = rel === "" ? root : at(root, rel);
    const entry = lstatSync(path);
    if (entry.isSymbolicLink()) seen[rel] = `link ${readlinkSync(path)}`;
    else if (entry.isDirectory()) {
      seen[rel] = "folder";
      for (const name of readdirSync(path).sort()) walk(rel === "" ? name : `${rel}/${name}`);
    } else seen[rel] = `file ${sha(readFileSync(path))}`;
  };
  walk("");
  return seen;
}

/** `init` through the command line, in `cwd`; returns its exit status and output. */
async function initCli(cwd: string, ...args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  const was = process.cwd();
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  process.chdir(cwd);
  try {
    const code = await main(["init", ...args], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.chdir(was);
    process.stderr.write = write;
  }
}

/** The seams of a call with `KEY`, counting the calls of `afterCreate`. */
function counted(): { seams: InitSeams; created: string[] } {
  const created: string[] = [];
  return { seams: { newKey: () => GIVEN, afterCreate: (p) => void created.push(p) }, created };
}

/** The lines of `.gitignore` in force, as init reads them: whole lines, no `!` line after the last of each. */
const inForce = (text: string): boolean => {
  const lines = text.split("\n");
  return [".mandate/", "*.key"].every((want) => {
    const last = lines.lastIndexOf(want);
    return last >= 0 && !lines.slice(last + 1).some((l) => l.startsWith("!"));
  });
};

/** The built `mandate` command (bridge/dist/cli.js), behind a `mandate` on a PATH of its own. */
function mandateOnPath(): { PATH: string } {
  for (const f of ["bridge/dist/cli.js", "runtime/dist/cli.js"]) expect(existsSync(join(repo, f)), `${f}: run npm run build first`).toBe(true);
  const bin = fresh();
  writeFileSync(join(bin, "mandate"), `#!/bin/sh\nexec '${process.execPath}' '${join(repo, "bridge", "dist", "cli.js")}' "$@"\n`, { mode: 0o755 });
  return { PATH: `${bin}:${process.env.PATH ?? ""}` };
}

describe("mandate init (spec 0.8, G4)", () => {
  it("refuses when any of the seven paths exists, as a file, a link or a broken link, names it and writes nothing", async () => {
    const outside = fresh();
    writeFileSync(join(outside, "target"), "kept\n");
    for (const rel of SEVEN) {
      for (const kind of POSIX ? ["file", "link", "broken link"] : ["file"]) {
        const d = fresh();
        mkdirSync(join(at(d, rel), ".."), { recursive: true });
        if (kind === "file") writeFileSync(at(d, rel), "made-up\n");
        else symlinkSync(join(outside, kind === "link" ? "target" : "missing"), at(d, rel));
        const before = snapshot(d);
        const { seams, created } = counted();
        const r = await initProject({ dir: d }, seams);
        expect([r.status, rel, kind]).toEqual([2, rel, kind]);
        expect(r.error).toContain(`${rel} exists`);
        expect(snapshot(d), `${rel} as a ${kind}`).toEqual(before);
        expect(created).toEqual([]);
      }
    }
    expect(snapshot(outside)).toEqual({ "": "folder", target: `file ${sha(Buffer.from("kept\n"))}` });
  });

  it.skipIf(!POSIX)("refuses a link in place of .mandate, .mandate/keys or .mandate/decision-keys, and writes nothing there or here", async () => {
    for (const rel of [".mandate", ".mandate/keys", ".mandate/decision-keys"]) {
      const d = fresh();
      const target = fresh();
      mkdirSync(join(at(d, rel), ".."), { recursive: true });
      symlinkSync(target, at(d, rel));
      const before = snapshot(d);
      const r = await initProject({ dir: d }, { newKey: () => GIVEN });
      expect([r.status, rel]).toEqual([2, rel]);
      expect(r.error).toContain(`${rel} is a link`);
      expect(readdirSync(target), rel).toEqual([]);
      expect(snapshot(d), rel).toEqual(before);
    }
  });

  it("takes a file in place of .mandate as a write error: exit 1, and no key anywhere", async () => {
    const d = fresh();
    writeFileSync(join(d, ".mandate"), "made-up\n");
    const r = await initProject({ dir: d }, { newKey: () => GIVEN });
    expect(r.status).toBe(1);
    expect(r.error).toContain("could not make the folder .mandate: .mandate exists and is not a folder");
    expect(Object.keys(snapshot(d)).sort()).toEqual(["", ".gitignore", ".mandate"]);
  });

  it.skipIf(!POSIX)("refuses a .gitignore that is a link, to a folder or to a file outside, and leaves its target as it was", async () => {
    const outside = fresh();
    writeFileSync(join(outside, "ignore"), "dist\n");
    mkdirSync(join(outside, "folder"));
    for (const target of ["folder", "ignore"]) {
      const d = fresh();
      symlinkSync(join(outside, target), join(d, ".gitignore"));
      const before = snapshot(d);
      const outBefore = snapshot(outside);
      const r = await initProject({ dir: d }, { newKey: () => GIVEN });
      expect([r.status, target]).toEqual([2, target]);
      expect(r.error).toContain(".gitignore is a link");
      expect(snapshot(d)).toEqual(before);
      expect(snapshot(outside)).toEqual(outBefore);
    }
  });

  it("takes no argument, and refuses a --dir that is a file or holds a control character, writing nothing", async () => {
    const d = fresh();
    const positional = await initCli(d, "proje");
    expect(positional.code).toBe(2);
    expect(positional.err).toContain("mandate: init takes no argument; use --dir\n");
    expect(snapshot(d)).toEqual({ "": "folder" });

    writeFileSync(join(d, "file"), "made-up\n");
    const before = snapshot(d);
    const file = await initCli(d, "--dir", "file");
    expect(file.code).toBe(2);
    expect(file.err).toContain("--dir file is not a folder");
    for (const name of ["a\nb", "a\u001bb", "a\u007fb"]) {
      const r = await initCli(d, "--dir", name);
      expect(r.code, JSON.stringify(name)).toBe(2);
      expect(r.err).toContain("holds a control character");
    }
    expect(snapshot(d)).toEqual(before);
  });

  it("refuses an empty --dir as a usage error instead of writing into the current folder", async () => {
    const d = fresh();
    const r = await initCli(d, "--dir", "");
    expect(r.code).toBe(2);
    expect(r.err).toContain("--dir needs a value");
    expect(snapshot(d)).toEqual({ "": "folder" });
    expect(await initProject({ dir: "" })).toMatchObject({ status: 2, usage: true, error: "--dir needs a value" });
  });

  it("names every existing target in one message", async () => {
    const d = fresh();
    for (const rel of ["hello.mdt", "mandate.lock.json", "anchor.pem", PEM]) put(d, rel, "made-up\n");
    if (POSIX) symlinkSync(fresh(), join(d, ".mandate", "keys"));
    const before = snapshot(d);
    const r = await initProject({ dir: d }, { newKey: () => GIVEN });
    expect(r.status).toBe(2);
    for (const named of ["hello.mdt exists", "mandate.lock.json exists", "anchor.pem exists", `${PEM} exists`, ...(POSIX ? [".mandate/keys is a link"] : [])]) expect(r.error).toContain(named);
    expect(r.error!.split("\n")).toHaveLength(1);
    expect(snapshot(d)).toEqual(before);
  });

  it("writes beside an existing .gitignore, .mandate folder, other files and another member's key, and changes none of them", async () => {
    const cases: Record<string, string>[] = [{ ".gitignore": "node_modules/\n" }, { ".mandate/notes.txt": "kept\n" }, { "notes.txt": "kept\n", "src/a.txt": "kept\n" }, { [OTHER_MEMBER_FILE]: "made-up\n" }];
    for (const files of cases) {
      const d = fresh();
      for (const [rel, text] of Object.entries(files)) put(d, rel, text);
      const r = await initProject({ dir: d });
      expect([r.status, r.error]).toEqual([0, undefined]);
      for (const [rel, text] of Object.entries(files)) {
        const now = readFileSync(at(d, rel), "utf8");
        expect(now, rel).toBe(rel === ".gitignore" ? `${text}.mandate/\n*.key\n` : text);
      }
    }
  });

  it("refuses a member's name that is not the lock's, is longer than 64 characters or is a device name, before any path", async () => {
    const parent = fresh();
    const d = join(parent, "p");
    mkdirSync(d);
    const before = snapshot(parent);
    for (const name of ["../x", "a/b", "a.b", "1a", "CON", "nul", "Aux", "LPT9", "a".repeat(65)]) {
      const r = await initCli(parent, "--dir", d, "--member", name);
      expect([r.code, name]).toEqual([2, name]);
      for (const rule of ["is not a member's name", "^[A-Za-z_][A-Za-z0-9_]*$", "at most 64 characters", "Windows device name", "CON, PRN, AUX, NUL"]) expect(r.err).toContain(rule);
      expect(r.err).toContain("usage:");
    }
    expect(snapshot(parent)).toEqual(before);
    const long = "a".repeat(64);
    const ok = await initCli(parent, "--dir", d, "--member", long);
    expect(ok.code, ok.err).toBe(0);
    expect(existsSync(at(d, `.mandate/keys/${long}.key`))).toBe(true);
  });

  it("names the member me when --member is not given, whatever USER and USERNAME say", async () => {
    const d = fresh();
    const was = { USER: process.env.USER, USERNAME: process.env.USERNAME };
    process.env.USER = "someone";
    process.env.USERNAME = "someone";
    try {
      expect((await initCli(d, "--dir", d)).code).toBe(0);
    } finally {
      for (const [k, v] of Object.entries(was)) {
        if (v === undefined) delete process.env[k];
        else process.env[k] = v;
      }
    }
    expect(existsSync(at(d, ".mandate/keys/me.key"))).toBe(true);
    expect(Object.keys((JSON.parse(readFileSync(join(d, "mandate.lock.json"), "utf8")) as { members: object }).members)).toEqual(["me"]);
  });

  it("writes a lock of 0.7 with the members G4 names, the configuration, the key as key new writes it and its public half", async () => {
    const d = fresh();
    const r = await initProject({ dir: d }, { newKey: () => GIVEN });
    expect(r.status).toBe(0);
    const lock = JSON.parse(readFileSync(join(d, "mandate.lock.json"), "utf8")) as Record<string, unknown>;
    expect(lock).toEqual({ lock: "mandate/lock/0.7", modules: {}, members: { me: { keys: [KEY.keyId] } }, roles: { reviewer: ["me"] } });
    const schema = JSON.parse(readFileSync(join(repo, "spec", "lock-0.7.schema.json"), "utf8")) as Record<string, unknown>;
    expect(schemaErrors(schema, lock as never)).toEqual([]);
    expect(readFileSync(join(d, "mandate.runtime.json"), "utf8")).toBe('{"database":"pglite:.mandate/db"}\n');
    const pem = readFileSync(at(d, MEMBER_FILE), "utf8");
    // The key's bytes are never printed: only what is true of them.
    // createPrivateKey with no passphrase succeeds for an unencrypted key only; the PKCS#8 PEM export of it is the file's text.
    const privateKey = createPrivateKey(pem);
    expect(privateKey.type).toBe("private");
    expect(privateKey.asymmetricKeyType).toBe("ed25519");
    expect((privateKey.export({ type: "pkcs8", format: "pem" }) as string) === pem).toBe(true);
    expect(pem === GIVEN.pem).toBe(true);
    if (POSIX) expect((lstatSync(at(d, MEMBER_FILE)).mode & 0o777).toString(8)).toBe("600");
    const spki = createPublicKey(privateKey).export({ type: "spki", format: "der" });
    const id = `sha256:${sha(spki)}`;
    expect(id).toBe(KEY.keyId);
    expect(readdirSync(at(d, ".mandate/decision-keys"))).toEqual([`${id.slice("sha256:".length)}.pem`]);
    expect(readFileSync(at(d, PEM), "utf8")).toBe(createPublicKey(privateKey).export({ type: "spki", format: "pem" }));
  });

  it.skipIf(!POSIX)("makes .mandate and .mandate/keys readable by their owner only whatever the umask, and leaves a folder that was there as it was", async () => {
    const was = process.umask(0o000);
    try {
      const d = fresh();
      expect((await initProject({ dir: d }, { newKey: () => GIVEN })).status).toBe(0);
      expect((lstatSync(at(d, ".mandate")).mode & 0o777).toString(8)).toBe("700");
      expect((lstatSync(at(d, ".mandate/keys")).mode & 0o777).toString(8)).toBe("700");
      const e = fresh();
      mkdirSync(at(e, ".mandate/keys"), { recursive: true, mode: 0o755 });
      expect((await initProject({ dir: e }, { newKey: () => GIVEN })).status).toBe(0);
      expect((lstatSync(at(e, ".mandate")).mode & 0o777).toString(8)).toBe("755");
      expect(lstatSync(at(e, ".mandate/keys")).mode & 0o077).not.toBe(0);
    } finally {
      process.umask(was);
    }
  });

  it("writes hello.mdt: examples/hello/hello.mdt with the language version of 0.8", async () => {
    const example = readFileSync(join(repo, "examples", "hello", "hello.mdt"), "utf8");
    expect(INIT_PROGRAM).toBe(example.replace(/^[^\n]*\n/, "mandate @ 0.8\n"));
    const d = fresh();
    expect((await initProject({ dir: d })).status).toBe(0);
    expect(readFileSync(join(d, "hello.mdt"), "utf8")).toBe(INIT_PROGRAM);
  });

  it("makes .gitignore, adds the lines it lacks at its end in one write, and changes no line it has", async () => {
    const cases: [string | undefined, string, string | undefined][] = [
      [undefined, ".mandate/\n*.key\n", "created .gitignore"],
      [".mandate/\n", ".mandate/\n*.key\n", "updated .gitignore"],
      [".mandate/\n*.key\n", ".mandate/\n*.key\n", undefined],
      ["dist", "dist\n.mandate/\n*.key\n", "updated .gitignore"],
      // A line that ends in \r is another line: both are added.
      [".mandate/\r\n*.key\r\n", ".mandate/\r\n*.key\r\n.mandate/\n*.key\n", "updated .gitignore"],
    ];
    for (const [before, after, line] of cases) {
      const d = fresh();
      if (before !== undefined) writeFileSync(join(d, ".gitignore"), before);
      const { seams, created } = counted();
      const r = await initProject({ dir: d }, seams);
      expect([r.status, before]).toEqual([0, before]);
      expect(readFileSync(join(d, ".gitignore"), "utf8")).toBe(after);
      const lines = r.out.split("\n");
      if (line === undefined) {
        expect(lines.filter((l) => l.includes(".gitignore"))).toEqual([]);
        expect(created).not.toContain(join(d, ".gitignore"));
      } else {
        expect(lines[0]).toBe(line);
        expect(created[0]).toBe(join(d, ".gitignore"));
      }
    }
  });

  it("keeps the key and its public half out of git, re-adding a line an earlier ! line undoes", async () => {
    // No global or system git configuration and no global ignore file: only the folder's own rules can ignore a path.
    const home = fresh();
    const empty = join(home, "empty-gitconfig");
    writeFileSync(empty, "");
    const env = { ...process.env, GIT_CONFIG_GLOBAL: empty, GIT_CONFIG_NOSYSTEM: "1", XDG_CONFIG_HOME: home };
    const git = (cwd: string, ...a: string[]) => spawnSync("git", ["-c", "user.email=t@mandate", "-c", "user.name=t", ...a], { cwd, env, encoding: "utf8" });
    const cases: [string | undefined, string][] = [
      [undefined, ".mandate/\n*.key\n"],
      [".mandate/\n*.key\n", ".mandate/\n*.key\n"],
      [".mandate/\n*.key\n!.mandate/\n", ".mandate/\n*.key\n!.mandate/\n.mandate/\n*.key\n"],
      ["*.key\n!*.key\n", "*.key\n!*.key\n.mandate/\n*.key\n"],
      [".mandate/\n!.mandate/keys/\n", ".mandate/\n!.mandate/keys/\n.mandate/\n*.key\n"],
    ];
    for (const [before, after] of cases) {
      const d = fresh();
      expect(git(d, "init", "-q").status).toBe(0);
      if (before !== undefined) writeFileSync(join(d, ".gitignore"), before);
      expect((await initProject({ dir: d }, { newKey: () => GIVEN })).status).toBe(0);
      expect(readFileSync(join(d, ".gitignore"), "utf8")).toBe(after);
      for (const rel of [MEMBER_FILE, PEM]) expect([git(d, "check-ignore", "-q", rel).status, before, rel]).toEqual([0, before, rel]);
      const status = git(d, "status", "--porcelain", "--untracked-files=all").stdout;
      expect(status).not.toContain("me.key");
      expect(status).not.toContain(".pem");
    }
  });

  it("writes no key when .gitignore is gone before it, and writes .gitignore before the key", async () => {
    const d = fresh();
    const r = await initProject({ dir: d }, { afterCreate: (p) => (p === join(d, "hello.mdt") ? rmSync(join(d, ".gitignore")) : undefined) });
    expect(r.status).toBe(1);
    expect(r.error).toContain(`could not write ${MEMBER_FILE}: .gitignore no longer keeps .mandate/ and *.key out of git`);
    expect(snapshot(d)).toEqual({ "": "folder" });

    // The key cannot be written: .gitignore holds its lines all the same.
    const e = fresh();
    put(e, ".mandate/keys", "made-up\n");
    const failed = await initProject({ dir: e });
    expect(failed.status).toBe(1);
    expect(failed.error).toContain("could not make the folder .mandate/keys");
    expect(readFileSync(join(e, ".gitignore"), "utf8")).toBe(".mandate/\n*.key\n");
    expect(Object.keys(snapshot(e)).sort()).toEqual(["", ".gitignore", ".mandate", ".mandate/keys"]);
  });

  it("on a write error removes what it created, .gitignore aside, and leaves what was there", async () => {
    const d = fresh();
    put(d, "notes.txt", "kept\n");
    put(d, ".mandate/decision-keys", "made-up\n");
    const before = snapshot(d);
    const r = await initProject({ dir: d }, { newKey: () => GIVEN });
    expect(r.status).toBe(1);
    expect(r.error).toContain("could not make the folder .mandate/decision-keys");
    const { [".gitignore"]: ignore, ...rest } = snapshot(d);
    expect(ignore).toBeDefined();
    expect(rest).toEqual(before);

    for (const rel of SIX) {
      const e = fresh();
      put(e, "notes.txt", "kept\n");
      mkdirSync(join(e, ".mandate"));
      const kept = snapshot(e);
      const thrown = await initProject({ dir: e }, { newKey: () => GIVEN, afterCreate: (p) => { if (p === at(e, rel)) throw new Error("made-up failure"); } });
      expect([thrown.status, rel]).toEqual([1, rel]);
      expect(thrown.error).toContain(`could not write ${rel}: made-up failure`);
      const { [".gitignore"]: made, ...left } = snapshot(e);
      expect([made !== undefined, rel]).toEqual([true, rel]);
      expect(left, rel).toEqual(kept);
    }

    // A --dir that was not there: it stays, with .gitignore, and nothing else.
    const parent = fresh();
    const f = join(parent, "new");
    const thrown = await initProject({ dir: f }, { afterCreate: (p) => { if (p === at(f, MEMBER_FILE)) throw new Error("made-up failure"); } });
    expect(thrown.status).toBe(1);
    expect(Object.keys(snapshot(f)).sort()).toEqual(["", ".gitignore"]);
  });

  it("makes only the last folder of --dir: a missing parent is a write error, and nothing is left", async () => {
    const parent = fresh();
    const r = await initProject({ dir: join(parent, "a", "b") });
    expect(r.status).toBe(1);
    expect(r.error).toContain(`could not make the folder ${join(parent, "a", "b")}`);
    expect(snapshot(parent)).toEqual({ "": "folder" });
  });

  it("refuses a key whose id meets a public key already there, and writes nothing", async () => {
    const d = fresh();
    put(d, PEM, "made-up\n");
    const before = snapshot(d);
    const { seams, created } = counted();
    const r = await initProject({ dir: d }, seams);
    expect(r.status).toBe(2);
    expect(r.error).toContain(`${PEM} exists`);
    expect(created).toEqual([]);
    expect(snapshot(d)).toEqual(before);
  });

  it("stops a call that starts after another wrote hello.mdt, and leaves .gitignore alone once the other has failed", async () => {
    const d = fresh();
    put(d, "notes.txt", "kept\n");
    const before = snapshot(d);
    let helloWritten!: () => void;
    const written = new Promise<void>((r) => (helloWritten = r));
    let bDone!: () => void;
    const done = new Promise<void>((r) => (bDone = r));
    const a = initProject({ dir: d }, {
      afterCreate: async (p) => {
        if (p === join(d, "hello.mdt")) helloWritten();
        if (p === at(d, MEMBER_FILE)) {
          await done;
          throw new Error("made-up failure");
        }
      },
    });
    await written;
    const b = await initProject({ dir: d });
    bDone();
    expect(b.status).toBe(2);
    expect(b.error).toContain("hello.mdt exists");
    expect((await a).status).toBe(1);
    const { [".gitignore"]: ignore, ...rest } = snapshot(d);
    expect(ignore).toBeDefined();
    expect(rest).toEqual(before);
    expect((await initProject({ dir: d })).status).toBe(0);
  });

  it("of two calls at once in one folder, as two processes, lets one write a whole set and stops the other", async () => {
    for (const f of ["bridge/dist/cli.js", "runtime/dist/cli.js"]) expect(existsSync(join(repo, f)), `${f}: run npm run build first`).toBe(true);
    const run = (d: string): Promise<number> =>
      new Promise((resolve, reject) => {
        const child = spawn(process.execPath, [join(repo, "bridge", "dist", "cli.js"), "init", "--dir", d], { stdio: "ignore" });
        child.on("error", reject);
        child.on("exit", (code) => resolve(code ?? -1));
      });
    for (let attempt = 0; attempt < 4; attempt++) {
      const d = fresh();
      const start = attempt % 2 === 0 ? undefined : "dist\n";
      if (start !== undefined) writeFileSync(join(d, ".gitignore"), start);
      const codes = await Promise.all([run(d), run(d)]);
      expect(codes.sort(), `attempt ${attempt}`).toEqual([0, 2]);
      const files = Object.keys(snapshot(d)).sort();
      expect(files.filter((f) => !f.startsWith(".mandate/decision-keys/"))).toEqual(["", ".gitignore", ".mandate", ".mandate/decision-keys", ".mandate/keys", MEMBER_FILE, "hello.mdt", "mandate.lock.json", "mandate.runtime.json"]);
      expect(readdirSync(at(d, ".mandate/decision-keys"))).toHaveLength(1);
      const ignore = readFileSync(join(d, ".gitignore"), "utf8");
      expect(ignore.endsWith("\n")).toBe(true);
      for (const line of ignore.slice(0, -1).split("\n")) expect(["dist", ".mandate/", "*.key"]).toContain(line);
      expect(inForce(ignore)).toBe(true);
    }
  });

  it("refuses a flag it does not take, and a flag given for a value, writing nothing", async () => {
    const d = fresh();
    for (const given of [["--force"], ["--template", "x"], ["--approve-now"], ["--json"], ["--config", "x"], ["--key", "f"], ["--dir=x"], ["--message-id", "m"]]) {
      const r = await initCli(d, ...given);
      expect([r.code, given]).toEqual([2, given]);
      expect(r.err).toContain(`mandate: unknown flag ${given[0]} for init\n`);
    }
    const dir = await initCli(d, "--dir", "--force");
    expect([dir.code, dir.err.split("\n")[0]]).toEqual([2, "mandate: --dir needs a value, not the flag --force"]);
    const member = await initCli(d, "--member", "--dir", "x");
    expect([member.code, member.err.split("\n")[0]]).toEqual([2, "mandate: --member needs a value, not the flag --dir"]);
    expect(snapshot(d)).toEqual({ "": "folder" });
  });

  it("says what it wrote, then the commands to run, with a cd line when --dir is another folder", async () => {
    const d = fresh();
    const r = await initProject({ dir: d }, { newKey: () => GIVEN });
    const created = SIX.map((rel) => `created ${rel}`);
    expect(r.out).toBe([...created, SECRET(PEM), "next:", `  cd -- '${d}'`, ...COMMANDS.map((c) => `  ${c}`), ""].join("\n"));
    const e = fresh();
    const here = await initCli(e);
    expect(here.code, here.err).toBe(0);
    const [pem] = readdirSync(at(e, ".mandate/decision-keys"));
    expect(here.out.split("\n").slice(SIX.length)).toEqual([SECRET(`.mandate/decision-keys/${pem}`), "next:", ...COMMANDS.map((c) => `  ${c}`), ""]);
    const dot = await initCli(fresh(), "--dir", ".");
    expect(dot.out).not.toContain("cd --");
  });

  it.skipIf(!POSIX)("prints a cd line that takes a POSIX shell to the folder, whatever its name holds", async () => {
    for (const name of ["a b", 'a"b', "a$HOME", "a`b", "a'b", "-x"]) {
      const parent = fresh();
      const r = await initCli(parent, "--dir", name);
      expect([r.code, name], r.err).toEqual([0, name]);
      const cd = r.out.split("\n").find((l) => l.startsWith("  cd -- "))!.slice(2);
      const sh = spawnSync("sh", ["-c", `${cd} && pwd -P`], { cwd: parent, encoding: "utf8" });
      expect([sh.status, sh.stdout.trimEnd()]).toEqual([0, realpathSync(join(parent, name))]);
    }
  });

  /** Runs `mandate init` and then each command it printed, as printed, with `sh -c`; returns each command's output. */
  async function printedCommands(cwd: string, initLine: string): Promise<string[]> {
    const env = { ...mandateOnPath(), HOME: cwd };
    const made = spawnSync("sh", ["-c", initLine], { cwd, env, encoding: "utf8" });
    expect(made.status, made.stderr).toBe(0);
    const lines = made.stdout.split("\n");
    const printed = lines.slice(lines.indexOf("next:") + 1).filter((l) => l.startsWith("  ")).map((l) => l.slice(2));
    const cd = printed[0]!.startsWith("cd -- ") ? printed.shift()! : undefined;
    expect(printed).toEqual(COMMANDS);
    const outs: string[] = [];
    for (const command of printed) {
      const r = spawnSync("sh", ["-c", cd === undefined ? command : `${cd}\n${command}`], { cwd, env, encoding: "utf8" });
      expect([r.status, command], r.stderr).toEqual([0, command]);
      outs.push(r.stdout);
    }
    const checked = spawnSync("sh", ["-c", `${cd === undefined ? "" : `${cd}\n`}mandate check hello.mdt --json`], { cwd, env, encoding: "utf8" });
    expect(checked.status, checked.stderr).toBe(0);
    expect((JSON.parse(checked.stdout) as { diagnostics: unknown[] }).diagnostics).toEqual([]);
    return outs;
  }

  const expectFlow = (outs: string[]): void => {
    expect(outs[0]).toMatch(/^ok sha256:[0-9a-f]{64}\n$/);
    expect(outs[2]).toContain("waiting");
    expect(outs[2]).toContain("revision 2");
    expect(outs[3]).toContain("succeeded");
    expect(outs[6]).toContain("verified: run hello-1");
  };

  it.skipIf(!POSIX)("prints commands that, run as printed in the folder, check, run, approve, export and verify", async () => {
    expectFlow(await printedCommands(fresh(), "mandate init"));
  }, 90_000);

  it.skipIf(!POSIX)("prints commands that, run as printed with a --dir that holds a space, do the same", async () => {
    expectFlow(await printedCommands(fresh(), "mandate init --dir 'my project'"));
  }, 90_000);
});
