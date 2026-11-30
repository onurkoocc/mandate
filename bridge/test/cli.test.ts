// The `mandate` command line (bridge/src/cli.ts) gives what the TypeScript reference compiler's own command line
// (`mandate-ts`, retired at the tag `ts-reference-final`) gave: stdout, stderr, the exit status and the files it
// writes, byte for byte, over the repository's fixtures. What the reference's gave is recorded in cli-recorded.json,
// by invocation: the exit status and the SHA-256 of each of the three. The command line runs as a child process from
// JavaScript built into a temporary directory (tree.ts), so no dist/ is needed.

import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { buildTree, repoRoot, type Tree } from "./tree.js";

const R = (p: string): string => join(repoRoot, p).replaceAll("\\", "/");
const work = mkdtempSync(join(tmpdir(), "mdt-bridge-cli-"));
let tree: Tree;

beforeAll(() => {
  tree = buildTree();
  writeFileSync(join(work, "not-json.json"), "{ this is not json");
  writeFileSync(join(work, "empty-patch.json"), JSON.stringify({ base: "sha256:0000", ops: [] }));
  writeFileSync(join(work, "wrong-patch.json"), JSON.stringify({ ops: "none" }));
  writeFileSync(join(work, "denials.json"), JSON.stringify({ format: "made-up", denials: [] }));
  writeFileSync(join(work, "broken.mdt"), "mandate @ 0.5\n\nthis is not a program\n");
}, 60_000);

afterAll(() => {
  tree?.remove();
  rmSync(work, { recursive: true, force: true });
});

interface Run {
  code: number | null;
  out: string;
  err: string;
}

function run(script: string, args: string[], cwd: string): Promise<Run> {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [script, ...args], { cwd, stdio: ["ignore", "pipe", "pipe"] });
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    child.stdout.on("data", (c: Buffer) => out.push(c));
    child.stderr.on("data", (c: Buffer) => err.push(c));
    child.on("error", reject);
    child.on("close", (code) => resolve({ code, out: Buffer.concat(out).toString("utf8"), err: Buffer.concat(err).toString("utf8") }));
  });
}

/** Every file under `dir` with its bytes, for the commands that write a directory. */
function files(dir: string): Record<string, string> {
  const found: Record<string, string> = {};
  const walk = (d: string, rel: string): void => {
    for (const name of readdirSync(d).sort()) {
      const p = join(d, name);
      if (statSync(p).isDirectory()) walk(p, rel + name + "/");
      else found[rel + name] = readFileSync(p, "utf8");
    }
  };
  if (existsSync(dir)) walk(dir, "");
  return found;
}

const DOMAIN = R("fixtures/envelope/domain.mdt");
const MIGRATE = R("fixtures/envelope/migrate-all.mdt");
const FIXBUG = R("fixtures/fixbug/fixbug.mdt");
const FIXBUG_IR = R("fixtures/fixbug/fixbug.ir.json");
const FIXBUG_LOCK = R("fixtures/fixbug/mandate.lock.json");
const TARGET = R("fixtures/fixbug-target/fixbug.mdt");
const TARGET_LOCK = R("fixtures/fixbug-target/mandate.lock.json");
const ACME = R("fixtures/system/acme.system.mdt");
const AUDIENCE = R("fixtures/system/audience.mdt");
const INCIDENT = R("fixtures/system/incident.mdt");
const REACH = R("fixtures/boundary/reach.mdt");
const REACH_LOCK = R("fixtures/boundary/reach.lock.json");
const FETCH = R("fixtures/boundary/fetch.mdt");
const SYNTAX = ["capabilities", "decision", "effects", "function", "remote", "supervision", "types"].map((n) => R(`fixtures/syntax/${n}.mdt`));
const w = (name: string): string => join(work, name).replaceAll("\\", "/");

/** The arguments of a case, by the command they exercise. */
const CASES: Record<string, string[][]> = {
  check: [
    [MIGRATE, "--module", DOMAIN],
    [MIGRATE, "--module", DOMAIN, "--json"],
    [MIGRATE],
    [MIGRATE, "--json"],
    [FIXBUG],
    [FIXBUG, "--json"],
    [FIXBUG, "--lock", FIXBUG_LOCK],
    [FIXBUG, "--lock", TARGET_LOCK],
    [FIXBUG, "--lock", w("not-json.json")],
    [FIXBUG, "--lock", w("missing.json")],
    [FIXBUG_IR],
    [AUDIENCE, "--module", ACME],
    [AUDIENCE, "--module", ACME, "--json"],
    [AUDIENCE],
    [INCIDENT, "--module", ACME],
    [REACH, "--lock", REACH_LOCK],
    [REACH],
    [FETCH],
    [w("broken.mdt")],
    [w("broken.mdt"), "--json"],
    [w("missing.mdt")],
    [FIXBUG, "--module", w("broken.mdt")],
    [FIXBUG, "--module", w("missing.mdt"), "--json"],
    [FIXBUG, "--denials", w("denials.json")],
    [FIXBUG, "--denials", w("not-json.json")],
    [FIXBUG, "--lock"],
    [],
    ...SYNTAX.map((f) => [f]),
    ...SYNTAX.slice(0, 3).map((f) => [f, "--json"]),
  ],
  ir: [[FIXBUG], [FIXBUG, "--canonical"], [FIXBUG_IR], [FIXBUG_IR, "--canonical"], [MIGRATE], [w("broken.mdt")], [w("broken.mdt"), "--json"], [w("missing.mdt")], [], ...SYNTAX.slice(0, 3).map((f) => [f])],
  fmt: [[FIXBUG], [FIXBUG_IR], [TARGET], [MIGRATE], [AUDIENCE], [w("broken.mdt")], [w("missing.mdt")], [], ...SYNTAX.slice(0, 3).map((f) => [f])],
  hash: [[FIXBUG], [FIXBUG_IR], [TARGET], [MIGRATE], [AUDIENCE], [w("broken.mdt")], [w("broken.mdt"), "--json"], [w("missing.mdt")], []],
  patch: [
    [FIXBUG, w("empty-patch.json")],
    [FIXBUG, w("empty-patch.json"), "--json"],
    [FIXBUG, w("wrong-patch.json")],
    [FIXBUG, w("not-json.json")],
    [FIXBUG, w("missing.json")],
    [FIXBUG],
    [AUDIENCE, w("empty-patch.json"), "--module", ACME],
    [w("broken.mdt"), w("empty-patch.json")],
    [],
  ],
  sandbox: [
    [FIXBUG],
    [FIXBUG, "--lock", FIXBUG_LOCK],
    [FIXBUG, "--agent", "Implementer"],
    [FIXBUG, "--agent", "NoSuchAgent"],
    [MIGRATE, "--module", DOMAIN],
    [REACH, "--lock", REACH_LOCK],
    [REACH, "--lock", REACH_LOCK, "--json"],
    [AUDIENCE, "--module", ACME],
    [w("broken.mdt")],
    [w("broken.mdt"), "--json"],
    [],
  ],
  view: [
    ...["md", "html", "json"].map((f) => [FIXBUG, "--format", f]),
    ...["md", "html", "json"].map((f) => [MIGRATE, "--module", DOMAIN, "--format", f]),
    [FIXBUG, "--format", "yaml"],
    [FIXBUG, "--format"],
    [AUDIENCE, "--module", ACME],
    [AUDIENCE, "--module", ACME, "--format", "json"],
    [REACH, "--lock", REACH_LOCK],
    [FIXBUG, "--lock", FIXBUG_LOCK],
    ...["md", "html", "json"].map((f) => [MIGRATE, "--module", DOMAIN, "--card", "--format", f]),
    [MIGRATE, "--module", DOMAIN, "--card", "--workflow", "MigrateAll"],
    [MIGRATE, "--module", DOMAIN, "--card", "--workflow", "NoSuchWorkflow"],
    [FIXBUG, "--card"],
    [REACH, "--lock", REACH_LOCK, "--card"],
    [FIXBUG, "--card", "--against", TARGET],
    ...["md", "html", "json"].map((f) => [FIXBUG, "--against", TARGET, "--format", f]),
    [TARGET, "--against", FIXBUG, "--against-lock", FIXBUG_LOCK],
    [FIXBUG, "--against", FIXBUG],
    [FIXBUG, "--against", w("broken.mdt")],
    [FIXBUG, "--against", w("missing.mdt")],
    [w("broken.mdt")],
    [],
  ],
  explain: [["E0130"], ["MDT-E0130"], ["E0320", "--json"], ["W0311"], ["E9999"], ["MDT-E9999", "--json"], []],
  target: [
    ["acs", FIXBUG, "--out", "acs-a"],
    ["acs", FIXBUG, "--out", "acs-b", "--json"],
    ["acs", FIXBUG, "--out", "acs-c", "--lock", FIXBUG_LOCK],
    ["acs", MIGRATE, "--module", DOMAIN, "--out", "acs-d"],
    ["acs", REACH, "--lock", REACH_LOCK, "--out", "acs-e"],
    ["acs", FIXBUG],
    ["acs", w("broken.mdt")],
    ["acs"],
    ["other", FIXBUG],
    [],
  ],
  other: [[], ["frobnicate"], ["--json"], ["--module"], ["check", "--module"], ["help"], ["--help"]],
};

/**
 * The same text wherever it ran: the tree's directory (the runtime's address, in the hand-off's failure), the
 * temporary directory of the invocations and the repository's, each by a name.
 *
 * And the path that Node's own message of a file system error quotes at its end (`ENOENT: no such file or directory,
 * open '<work>\missing.mdt'`), with the separators of Windows. The reference's command line was recorded on Windows,
 * where Node writes that path with `\` whatever the command line was given; elsewhere it writes `/`. That quoted path
 * is the only text of the command line that depends on the system it runs on (the eight invocations that read a file
 * that is not there), so the recorded text is kept as it was and the path is turned to its form: on Windows this
 * changes nothing. No invocation is left out of the comparison for its system.
 */
const comparable = (s: string, dir: string): string => {
  let out = s;
  for (const [path, name] of [
    [dir, "<tree>"],
    [work, "<work>"],
    [repoRoot.replace(/[\\/]$/, ""), "<repo>"],
  ] as const)
    out = out.replaceAll(path.replaceAll("\\", "/"), name).replaceAll(path, name);
  return out.replace(/(: [A-Z]+: [^,\n]+, [a-z]+ ')(<tree>|<work>|<repo>)([^'\n]*)'/g, (_, head: string, name: string, rest: string) => `${head}${name}${rest.replaceAll("/", "\\")}'`);
};

const sha = (text: string): string => `sha256:${createHash("sha256").update(text, "utf8").digest("hex")}`;

/** What the reference's command line gave, by invocation (its label). */
interface Recorded {
  code: number | null;
  out: string;
  err: string;
  written: string;
}
const RECORDED = (JSON.parse(readFileSync(new URL("./cli-recorded.json", import.meta.url), "utf8")) as { invocations: Record<string, Recorded> }).invocations;

/**
 * One invocation as recorded: the exit status, and the SHA-256 of stdout, stderr (each made comparable, and without the
 * usage lines of 0.6 and later, `before06`) and the files written.
 */
function recordOf(r: Run, written: Record<string, string>): Recorded {
  const files = Object.fromEntries(Object.entries(written).map(([k, v]) => [k, comparable(v, tree.dir)]));
  return { code: r.code, out: sha(before06(comparable(r.out, tree.dir))), err: sha(before06(comparable(r.err, tree.dir))), written: sha(JSON.stringify(files)) };
}

/**
 * The bridge's usage text as it was before the libraries of 0.6: the reference's command line was frozen at 0.5,
 * and has neither `add`, `upgrade` and `publish` nor `--libraries` and `--config`. Nothing else is taken out: every
 * other line of the two usage texts is compared as it is (cli-library.test.ts holds the lines of 0.6).
 */
const LINES_06 = [
  "  add <library>[@<range>] [--lock <lock.json>] [--program <file>] [--libraries <dir>] [--config <file>] [--json]\n",
  "  upgrade <library>[@<range>] [--lock <lock.json>] [--program <file>] [--libraries <dir>] [--config <file>] [--accept-governance] [--json]\n",
  "  publish <source dir> [--libraries <dir>] [--config <file>] [--json]\n",
  // The control commands of 0.6, which the runtime answers: the reference's command line handed on none.
  "  connector pin <program> [--lock FILE] [--module FILE]… [--libraries DIR] [--config FILE]\n",
  "  review <run> --revision N --key FILE [--member NAME] [--waive I,J] [--decline K]\n",
  // The driver loop of 0.7, which the runtime answers too.
  "  tick [--follow] [--interval 10s] [--no-notify]\n",
  // The attention view of 0.7, which the reference's command line (frozen at 0.5) did not make.
  "  view <file> --attention [--workflow W] [--format md|html|json] [--lock <lock.json>] [--module <file>]… [--libraries <dir>] [--config <file>]\n",
  // The promotion of 0.7, which the runtime answers too.
  "  promote <run> --to read_only|live --key FILE [--member NAME] [--yes]\n",
  // What a person is shown and decides in 0.7, which the runtime answers too.
  "  waits (--role R | --member M) [--tenant T] [--json]\n",
  "  watch --member M --out DIR [--follow] [--interval 10s] [--refresh SECONDS]\n",
  "  watch <run> --role R --jsonl\n",
  "  decide --key FILE [--member NAME]\n",
];
function before06(s: string): string {
  if (!s.startsWith("usage: mandate <command> [options]\n")) return s;
  let out = s;
  for (const line of LINES_06) out = out.replace(line, "");
  return out
    .split("\n")
    .map((line) => (/^  (check|view|sandbox|target acs|approve-envelope|test) </.test(line) ? line.replace(/ \[--libraries <dir>\]( \[--config <file>\])?$/, "") : line))
    .join("\n");
}

/** The control commands the reference's command line handed to the runtime (its `CONTROL`, frozen at 0.5). */
const CONTROL_0_5 =
  '["run", "status", "approve", "decline", "answer", "cancel", "reconcile", "shadow-diff", "raise-limits", "replay", "artifact", "show", "denials", "rotate-key", "test", "onboard", "drift", "deploy", "key", "decision", "verify-decision", "approve-envelope", "amend", "journal", "egress", "halt", "otel"]';

/** The exit status of every invocation compared, by command. */
const seen: Record<string, Array<number | null>> = {};

describe("the mandate command line gives what the reference's own gave", () => {
  for (const [command, cases] of Object.entries(CASES)) {
    it(`${command}: ${cases.length} invocations give the recorded stdout, stderr, exit status and files`, async () => {
      const runs: Array<number | null> = (seen[command] = []);
      // Four at a time keeps the number of live processes small.
      for (let i = 0; i < cases.length; i += 4) {
        await Promise.all(
          cases.slice(i, i + 4).map(async (rest, j) => {
            const args = command === "other" || command === "control" ? rest : [command, ...rest];
            const b = join(work, `br-${command}-${i + j}`);
            mkdirSync(b, { recursive: true });
            const br = await run(tree.bridgeCli, args, b);
            const label = comparable(`mandate ${args.join(" ")}`, tree.dir);
            expect({ label, ...recordOf(br, files(b)) }).toEqual({ label, ...RECORDED[label] });
            runs.push(br.code);
          }),
        );
      }
      expect(runs).toHaveLength(cases.length);
    }, 120_000);
  }

  it("has a record for every invocation, and none besides", () => {
    const labels = Object.entries(CASES).flatMap(([command, cases]) => cases.map((rest) => comparable(`mandate ${(command === "other" || command === "control" ? rest : [command, ...rest]).join(" ")}`, tree.dir)));
    expect(new Set(labels).size).toBe(labels.length);
    expect(Object.keys(RECORDED).sort()).toEqual([...labels].sort());
  });

  it("covers programs that check and programs that do not, and every exit status the command line has", () => {
    const all = Object.values(seen).flat();
    expect([...new Set(all)].sort()).toEqual([0, 1, 2]);
    for (const command of ["check", "view", "sandbox", "patch"]) expect(new Set(seen[command]).size, command).toBeGreaterThan(1);
  });

  it("keeps the control list on one line, as runtime/test/cli.test.ts reads it", () => {
    const text = readFileSync(new URL("../src/cli.ts", import.meta.url), "utf8");
    expect(text).toMatch(/^const CONTROL = new Set\(\[[^\]]*\]\);$/m);
    // The reference's own, frozen at 0.5 (recorded here), and after it the control commands of 0.6, `connector` (pin)
    // and `review`, and of 0.7, `tick`, `promote`, `waits`, `watch` and `decide`.
    expect(text.match(/^const CONTROL = new Set\((\[[^\]]*\])\);$/m)![1]).toBe(
      CONTROL_0_5.replace(/\]$/, ', "connector", "review", "tick", "promote", "waits", "watch", "decide"]'),
    );
  });

  // Language 0.6, which the reference's command line did not read: `mandate view` gives the views the modules it
  // has, so that a workflow that applies a pattern of one of them is shown as its expansion (its commit, its review,
  // and its cost, 60 delegations of the map's bound at 0.30 USD).
  it("gives the views of a program of 0.6 its modules", async () => {
    const modules = ["fixtures/library/acme.connectors/types.mdt", "fixtures/library/acme.connectors/connectors.mdt", "fixtures/library/batch.patterns.mdt"].flatMap((m) => ["--module", R(m)]);
    const dir = join(work, "view-0.6");
    mkdirSync(dir, { recursive: true });
    const r = await run(tree.bridgeCli, ["view", R("fixtures/library/batch.mdt"), ...modules, "--format", "json"], dir);
    expect(r.code, r.err).toBe(0);
    const v = JSON.parse(r.out) as {
      authority: { rows: Array<{ who: string; effects: string[] }> };
      architecture: { workflows: Array<{ nodes: Array<{ label: string }> }> };
      cost: { workflows: Array<{ rows: Array<{ times: number }>; total: string }> };
    };
    expect(v.authority.rows.find((x) => x.who === "MatchInvoices")?.effects.map((e) => e.split(" (")[0])).toEqual(["erp.post_draft_invoice"]);
    expect(v.architecture.workflows[0]!.nodes.map((n) => n.label)).toContain("person: review");
    expect(v.cost.workflows[0]!.rows[0]!.times).toBe(60);
    expect(v.cost.workflows[0]!.total).toBe("18 USD · 3600000 tokens · 240 steps");
  }, 60_000);

  it("hands the control commands over by the same dynamic import of the runtime's command line, which the bridge does not depend on", () => {
    const text = readFileSync(new URL("../src/cli.ts", import.meta.url), "utf8");
    expect(text).toContain('const specifier: string = "@mandate/runtime/cli";');
    const pkg = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as Record<string, Record<string, string> | undefined>;
    for (const field of ["dependencies", "devDependencies", "optionalDependencies", "peerDependencies"]) expect(Object.keys(pkg[field] ?? {})).not.toContain("@mandate/runtime");
  });
});

