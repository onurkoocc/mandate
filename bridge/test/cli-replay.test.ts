// `mandate`, as Node runs it (src/cli.ts), is the Rust command line run in the compiler's module (src/wasm/session.ts):
// what the native command line's tests hold it to, it is held to here, through the Node entry, in child processes.
//
//   - The golden files (vectors/golden/outputs.json, 0.6.json and 0.7.json), as crates/mandate-cli/tests/cli.rs holds
//     the command line to them (`every_command_prints_what_the_golden_files_pin`): each command of each program, run
//     over a directory that holds the program and, as the command is pinned, its modules and its lock, prints what
//     the golden file pins.
//   - What tests/process.rs holds the executable to: the two streams and the exit status, the deepest program on the
//     command's own stack, the library commands over a real directory.
//   - What tests/cli.rs says in the open of a command's streams and status, wherever a real file system can stand for
//     its memory one (a file it cannot read for want of permission cannot be made on every platform; a missing file's
//     message is the platform's, as the native command's is).
//   - The commands with libraries, the card and the attention view of 0.7, as the native command prints them.
//
// The command line runs from JavaScript built into a temporary directory (tree.ts), so no dist/ is needed.

import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism, tmpdir } from "node:os";
import { dirname, join, sep } from "node:path";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { buildTree, repoRoot, type Tree } from "./tree.js";

// The tests here start the command many times each: the default five seconds is too little on a busy machine.
vi.setConfig({ testTimeout: 120_000 });

const repo = (rel: string): string => readFileSync(join(repoRoot, rel), "utf8");
const sha = (text: string): string => `sha256:${createHash("sha256").update(text, "utf8").digest("hex")}`;
/** A path the command line made by joining, as it writes it on this platform. */
const P = (path: string): string => path.replaceAll("/", sep);

let tree: Tree;
const dirs: string[] = [];
const scratch = (name: string): string => {
  const d = mkdtempSync(join(tmpdir(), `mdt-cli-${name}-`));
  dirs.push(d);
  return d;
};

beforeAll(() => {
  tree = buildTree();
}, 120_000);

afterAll(() => {
  tree?.remove();
  for (const d of dirs) rmSync(d, { recursive: true, force: true });
});

interface Run {
  code: number | null;
  out: string;
  err: string;
}

/** At most this many commands at once. */
const LANES = Math.max(2, Math.min(8, availableParallelism()));
let running = 0;
const waiting: Array<() => void> = [];

/** `mandate <args>` in `cwd`, given `input` on standard input (none: an empty pipe). */
async function mandate(cwd: string, args: string[], input?: string | Buffer): Promise<Run> {
  if (running >= LANES) await new Promise<void>((r) => waiting.push(r));
  running++;
  try {
    return await new Promise((resolve, reject) => {
      const child = spawn(process.execPath, [tree.bridgeCli, ...args], { cwd, stdio: ["pipe", "pipe", "pipe"] });
      const out: Buffer[] = [];
      const err: Buffer[] = [];
      child.stdout.on("data", (c: Buffer) => out.push(c));
      child.stderr.on("data", (c: Buffer) => err.push(c));
      child.on("error", reject);
      child.on("close", (code) => resolve({ code, out: Buffer.concat(out).toString("utf8"), err: Buffer.concat(err).toString("utf8") }));
      // A command that stops before the end of its input takes no more.
      child.stdin.on("error", () => {});
      child.stdin.end(input ?? "");
    });
  } finally {
    running--;
    waiting.shift()?.();
  }
}

/** Copies repository files into `dir` under the same paths. */
function put(dir: string, ...files: string[]): void {
  for (const f of files) {
    mkdirSync(dirname(join(dir, f)), { recursive: true });
    cpSync(join(repoRoot, f), join(dir, f));
  }
}

/** The acceptance library in the layout of the operator's directory, under `dir`/libs. */
function acmeConnectors(dir: string): void {
  for (const f of ["mandate.library.json", "connectors.mdt", "types.mdt"]) {
    mkdirSync(join(dir, "libs", "acme.connectors", "2.3.0"), { recursive: true });
    cpSync(join(repoRoot, "fixtures/library/acme.connectors", f), join(dir, "libs", "acme.connectors", "2.3.0", f));
  }
  writeFileSync(join(dir, "libs", "acme.connectors", "2.3.0", "index.json"), '{ "published_at": "2026-11-01T09:00:00Z" }\n');
}

// ── the golden files ────────────────────────────────────────────────────

/** `module_files_of` of tests/cli.rs. */
function moduleFilesOf(program: string): string[] {
  const connectors = ["fixtures/library/acme.connectors/types.mdt", "fixtures/library/acme.connectors/connectors.mdt"];
  switch (program) {
    case "fixtures/envelope/migrate-all.mdt":
      return ["fixtures/envelope/domain.mdt"];
    case "fixtures/library/summarize.mdt":
      return ["fixtures/library/shared.mdt"];
    case "fixtures/library/drafts.mdt":
    case "fixtures/library/review.mdt":
      return connectors;
    case "fixtures/library/invoices.mdt":
    case "fixtures/attention/invoices.mdt":
    case "fixtures/library/migrate-all.mdt":
      return [];
    case "fixtures/library/batch.mdt":
      return [...connectors, "fixtures/library/batch.patterns.mdt"];
    default:
      return ["fixtures/system/acme.system.mdt", "fixtures/system/repos.mdt"];
  }
}

/** `lock_file_of` of tests/cli.rs. */
function lockFileOf(program: string): string | undefined {
  const at = program.lastIndexOf("/");
  const dir = program.slice(0, at);
  const file = program.slice(at + 1);
  const name = file.includes(".") ? file.slice(0, file.lastIndexOf(".")) : file;
  return [`${dir}/${name}.lock.json`, `${dir}/mandate.lock.json`].find((p) => existsSync(join(repoRoot, p)));
}

const fromLibraries = (program: string): boolean => program === "fixtures/library/invoices.mdt" || program === "fixtures/attention/invoices.mdt";

/** The directory a golden command of `program` runs over: the program, and with `withModules` and `locked` its modules, its lock and its libraries. */
const worlds = new Map<string, string>();
function worldOf(program: string, locked: boolean, withModules: boolean): string {
  const key = `${program} ${locked} ${withModules}`;
  let dir = worlds.get(key);
  if (dir) return dir;
  dir = scratch("golden");
  put(dir, program);
  if (withModules) put(dir, ...moduleFilesOf(program));
  const lock = lockFileOf(program);
  if (locked && lock) {
    put(dir, lock);
    if (fromLibraries(program)) acmeConnectors(dir);
  }
  worlds.set(key, dir);
  return dir;
}

/** `output` of tests/cli.rs: the arguments of a golden command of `program`. */
function goldenArgs(program: string, locked: boolean, withModules: boolean, command: string[]): string[] {
  const args = command.map((a) => (a === "FILE" ? program : a));
  if (withModules) for (const m of moduleFilesOf(program)) args.push("--module", m);
  const lock = lockFileOf(program);
  if (locked && lock) {
    // `mandate.lock.json` beside the program is found without being named.
    if (!lock.endsWith("/mandate.lock.json")) args.push("--lock", lock);
    if (fromLibraries(program)) args.push("--libraries", "libs");
  }
  return args;
}

type Pinned = [name: string, locked: boolean, withModules: boolean, command: string[]];
const PINNED: Pinned[] = [
  ["check", false, false, ["check", "FILE", "--json"]],
  ["check --module", false, true, ["check", "FILE", "--json"]],
  ["check --lock", true, true, ["check", "FILE", "--json"]],
  ["ir --canonical", false, false, ["ir", "FILE", "--canonical"]],
  ["fmt", false, false, ["fmt", "FILE"]],
  ["hash", false, false, ["hash", "FILE"]],
  ["view --format json", true, true, ["view", "FILE", "--format", "json"]],
  ["view --format md", true, true, ["view", "FILE"]],
  ["view --format html", true, true, ["view", "FILE", "--format", "html"]],
  ["sandbox", true, true, ["sandbox", "FILE"]],
  ["view --card --format json", true, true, ["view", "FILE", "--card", "--format", "json"]],
  ["view --card --format md", true, true, ["view", "FILE", "--card"]],
  ["view --card --format html", true, true, ["view", "FILE", "--card", "--format", "html"]],
];

describe("the golden files, through the Node entry", () => {
  it("every command prints what the golden files pin, as tests/cli.rs holds the command line to them", async () => {
    const goldens: Array<[file: string, of06: boolean]> = [
      ["vectors/golden/outputs.json", false],
      ["vectors/golden/0.6.json", true],
      ["vectors/golden/0.7.json", true],
    ];
    const runs: Array<Promise<string | undefined>> = [];
    let programs = 0;
    for (const [file, of06] of goldens) {
      const golden = JSON.parse(repo(file)) as Record<string, Record<string, string>>;
      for (const [program, pinned] of Object.entries(golden)) {
        programs++;
        for (const [name, locked, withModules, command] of PINNED) {
          const digest = pinned[name];
          if (digest === undefined) continue;
          if (name === "check --module" && fromLibraries(program)) continue;
          if (name === "check --lock" && !lockFileOf(program)) continue;
          // The TypeScript's golden file pins the document made with the program's modules; the command makes it from
          // the program alone for 0.1 to 0.5 (tests/cli.rs).
          if (!of06 && (name === "view --format md" || name === "view --format html")) continue;
          const cwd = worldOf(program, locked, withModules);
          runs.push(
            mandate(cwd, goldenArgs(program, locked, withModules, command)).then((r) =>
              sha(r.out) === digest ? undefined : `${name} @ ${program}: not the pinned output (exit ${r.code}); it begins\n${r.out.slice(0, 300)}\n${r.err.slice(0, 300)}`,
            ),
          );
        }
      }
    }
    const problems = (await Promise.all(runs)).filter((p) => p !== undefined);
    expect(problems.join("\n")).toBe("");
    expect(programs).toBeGreaterThanOrEqual(30);
    expect(runs.length).toBeGreaterThanOrEqual(240);
  }, 600_000);

  it("the attention view of every program of 0.7 is what the golden file and vectors/attention-0.7/view.json pin", async () => {
    const golden = JSON.parse(repo("vectors/golden/0.7.json")) as Record<string, Record<string, string>>;
    const views = JSON.parse(repo("vectors/attention-0.7/view.json")) as Record<string, Record<string, { json: unknown; md: string; html: string }>>;
    const runs: Array<Promise<string | undefined>> = [];
    for (const [program, pinned] of Object.entries(golden)) {
      const lock = program.replace(/\.[^./]+$/, ".lock.json");
      const cwd = scratch("attention");
      put(cwd, program);
      const argv: string[] = [];
      if (existsSync(join(repoRoot, lock))) {
        put(cwd, lock);
        argv.push("--lock", lock);
      }
      // The acceptance program's modules are its libraries'; the others are given the system's.
      if (program === "fixtures/attention/invoices.mdt") {
        acmeConnectors(cwd);
        argv.push("--libraries", "libs");
      } else {
        put(cwd, "fixtures/system/acme.system.mdt", "fixtures/system/repos.mdt");
        argv.push("--module", "fixtures/system/acme.system.mdt", "--module", "fixtures/system/repos.mdt");
      }
      for (const [format, extra] of [["json", ["--format", "json"]], ["md", []], ["html", ["--format", "html"]]] as const) {
        runs.push(
          mandate(cwd, ["view", program, "--attention", ...extra, ...argv]).then((r) => {
            if (r.code !== 0 || r.err !== "") return `${program} ${format}: exit ${r.code}: ${r.err.slice(0, 300)}`;
            return sha(r.out) === pinned[`view --attention --format ${format}`] ? undefined : `${program} ${format}: not the pinned output; it begins\n${r.out.slice(0, 300)}`;
          }),
        );
      }
      for (const [workflow, view] of Object.entries(views[program] ?? {})) {
        const forms: Array<[string[], string]> = [
          [["--format", "json"], JSON.stringify(view.json, null, 2) + "\n"],
          [[], view.md],
          [["--format", "html"], view.html],
        ];
        for (const [extra, want] of forms)
          runs.push(mandate(cwd, ["view", program, "--attention", "--workflow", workflow, ...extra, ...argv]).then((r) => (r.code === 0 && r.out === want ? undefined : `${program} ${workflow} ${extra.join(" ")}: not the view of the file (exit ${r.code})`)));
      }
    }
    const problems = (await Promise.all(runs)).filter((p) => p !== undefined);
    expect(problems.join("\n")).toBe("");
    expect(runs.length).toBeGreaterThanOrEqual(90);
  }, 600_000);
});

// ── tests/process.rs ────────────────────────────────────────────────────

/** deep_program of crates/mandate-cli/tests/deep/mod.rs. */
function deepProgram(depth: number): string {
  const nest = (inner: string): string => {
    let e = inner;
    for (let i = 0; i < depth; i++) e = `(1 + ${e})`;
    return e;
  };
  const lines = ["mandate @ 0.6", "module m @ 0.1", "use std.{fs}", "use std.patterns.{FanOutMerge}", 'capability R = fs.read("/w")'];
  for (let i = 0; i < 59; i++) lines.push(`fn f${i}(n: Int) -> Int { ${nest(i + 1 < 59 ? `f${i + 1}(n)` : "n")} }`);
  lines.push(`pattern Deep(n: const Int) -> Int {\n  ${nest("f0(n)")}\n}`);
  lines.push("workflow W = Deep(n: 1)\n  caps   R\n  budget { time: 1m }");
  return `${lines.join("\n")}\n`;
}

describe("the executable, as tests/process.rs holds it", () => {
  it("the exit status and the two streams are the command's", async () => {
    const ok = await mandate(repoRoot, ["check", "fixtures/fixbug/fixbug.mdt"]);
    expect(ok.code, ok.err).toBe(0);
    expect(ok.out.startsWith("ok sha256:")).toBe(true);
    expect(ok.err).not.toContain("error");
    const dir = scratch("streams");
    writeFileSync(join(dir, "bad.mdt"), "mandate @ 0.5\n\nthis is not a program\n");
    const no = await mandate(dir, ["check", "bad.mdt"]);
    expect(no.code).toBe(1);
    expect(no.out).toBe("");
    expect(no.err).toContain(": error MDT-E");
    const json = await mandate(dir, ["check", "bad.mdt", "--json"]);
    expect(json.code).toBe(1);
    expect(json.out.startsWith('{\n  "ok": false,')).toBe(true);
    expect(json.err).toBe("");
    for (const args of [[], ["nothing"], ["check", "no-such-file.mdt"], ["explain", "E9999"]]) {
      const o = await mandate(dir, args);
      expect(o.code, args.join(" ")).toBe(2);
      expect(o.out, args.join(" ")).toBe("");
      expect(o.err, args.join(" ")).not.toBe("");
    }
    expect((await mandate(dir, [])).err.startsWith("usage: mandate <command> [options]\n")).toBe(true);
    expect((await mandate(dir, ["check", "no-such-file.mdt"])).err.startsWith("mandate: cannot read no-such-file.mdt: ")).toBe(true);
  });

  it("prints what the golden file pins for ir, fmt and hash of each program, in the repository", async () => {
    const golden = JSON.parse(repo("vectors/golden/outputs.json")) as Record<string, Record<string, string>>;
    const runs: Array<Promise<string | undefined>> = [];
    for (const [program, pinned] of Object.entries(golden))
      for (const [name, args] of [["ir --canonical", ["ir", program, "--canonical"]], ["fmt", ["fmt", program]], ["hash", ["hash", program]]] as const) {
        const digest = pinned[name];
        if (digest === undefined) continue;
        runs.push(mandate(repoRoot, [...args]).then((o) => (o.code === 0 && sha(o.out) === digest ? undefined : `${name} @ ${program}: exit ${o.code}: ${o.err}`)));
      }
    const problems = (await Promise.all(runs)).filter((p) => p !== undefined);
    expect(problems.join("\n")).toBe("");
    expect(runs.length).toBeGreaterThanOrEqual(50);
  });

  it("checks the deepest program on the command's own stack, whatever stack Node's main thread has", async () => {
    const dir = scratch("deep");
    writeFileSync(join(dir, "deep.mdt"), deepProgram(54));
    const o = await mandate(dir, ["check", "deep.mdt"]);
    expect(o.code, o.err).toBe(0);
    expect(o.out.startsWith("ok sha256:")).toBe(true);
    // Through standard input as well.
    const piped = await mandate(dir, ["check", "-"], deepProgram(54));
    expect(piped.out).toBe(o.out);
  });

  it("runs publish, add and upgrade over a real directory: what one writes the next reads", async () => {
    const dir = scratch("libraries");
    const source = (v: string): string => join(repoRoot, "fixtures/library/upgrade/acme.ops", v);
    let o = await mandate(dir, ["publish", source("1.0.0"), "--libraries", "libs"]);
    expect(o.code, o.err).toBe(0);
    expect(o.out.startsWith("published acme.ops 1.0.0 sha256:")).toBe(true);
    for (const f of ["mandate.library.json", "ops.mdt", "index.json"]) expect(existsSync(join(dir, "libs", "acme.ops", "1.0.0", f)), f).toBe(true);
    o = await mandate(dir, ["add", "acme.ops", "--libraries", "libs", "--lock", "mandate.lock.json"]);
    expect(o.code, o.err).toBe(0);
    expect(o.out.startsWith("acme.ops 1.0.0 sha256:")).toBe(true);
    const written = readFileSync(join(dir, "mandate.lock.json"), "utf8");
    expect(written).toContain('"version": "1.0.0"');
    o = await mandate(dir, ["publish", source("1.1.0"), "--libraries", "libs"]);
    expect(o.code).toBe(1);
    expect(o.err).toContain(" error MDT-E1607: ");
    expect(existsSync(join(dir, "libs", "acme.ops", "1.1.0"))).toBe(false);
    o = await mandate(dir, ["publish", source("2.0.0"), "--libraries", "libs"]);
    expect(o.code, o.err).toBe(0);
    const upgrade = ["upgrade", "acme.ops", "--libraries", "libs", "--lock", "mandate.lock.json"];
    o = await mandate(dir, upgrade);
    expect(o.code, o.err).toBe(1);
    expect(o.out).toContain("\ngovernance change: widened at ");
    expect(readFileSync(join(dir, "mandate.lock.json"), "utf8")).toBe(written);
    o = await mandate(dir, [...upgrade, "--accept-governance"]);
    expect(o.code, o.err).toBe(0);
    expect(readFileSync(join(dir, "mandate.lock.json"), "utf8")).toContain('"version": "2.0.0"');
  });
});

// ── tests/cli.rs, in the open ───────────────────────────────────────────

describe("the commands, as tests/cli.rs says them in the open", () => {
  const FIXBUG = "fixtures/fixbug/fixbug.mdt";
  let dir: string;
  beforeAll(() => {
    dir = scratch("commands");
    put(dir, FIXBUG, "fixtures/fixbug/mandate.lock.json", "fixtures/envelope/migrate-all.mdt", "fixtures/envelope/domain.mdt", "fixtures/boundary/fetch.mdt", "fixtures/boundary/mandate.lock.json");
    writeFileSync(join(dir, "bad.mdt"), "mandate @ 0.5\n\nthis is not a program\n");
    writeFileSync(join(dir, "broken.mdt"), "mandate @ 0.5\n\nthis is not a module\n");
    writeFileSync(join(dir, "not.json"), "{ this is not json");
    writeFileSync(join(dir, "denials.json"), '{"format":"made-up","denials":[]}');
    writeFileSync(join(dir, "stale.json"), '{"base":"sha256:0000","ops":[]}');
    writeFileSync(join(dir, "wrong.json"), '{"ops":"none"}');
  });
  const run = (...args: string[]): Promise<Run> => mandate(dir, args);
  const usage = (r: Run): boolean => r.err.startsWith("usage: mandate <command> [options]\n");
  /**
   * The usage through the Node entry: the Rust command line's (USAGE of crates/mandate-cli/src/commands.rs) up to its
   * last line, which says the commands that control a run are not the executable's, then their lines (CONTROL_USAGE of
   * src/cli.ts).
   */
  const NODE_USAGE = [
    "usage: mandate <command> [options]",
    "  check <file> [--json] [--lock <lock.json>] [--denials <report.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    "  ir <file> [--canonical]",
    "  fmt <file>",
    "  hash <file>",
    '  patch <program> <patch.json> [--json]   patch.json: { "base": "sha256:…", "ops": [ … ] }',
    "  sandbox <file> [--agent <name>] [--lock <lock.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    "  target acs <file> [--out <dir>] [--json] [--lock <lock.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    "  explain <code> [--json]",
    "  view <file> [--against <old file>] [--against-lock <old lock.json>] [--format md|html|json] [--lock <lock.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    "  view <file> --card [--workflow W] [--format md|html|json] [--lock <lock.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    "  view <file> --attention [--workflow W] [--format md|html|json] [--lock <lock.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    "  add <library>[@<range>] [--lock <lock.json>] [--program <file>] [--libraries <dir>] [--config <file>] [--json]",
    "  upgrade <library>[@<range>] [--lock <lock.json>] [--program <file>] [--libraries <dir>] [--config <file>] [--accept-governance] [--json]",
    "  publish <source dir> [--libraries <dir>] [--config <file>] [--json]",
    "  mcp [--module <file>]…   (an MCP server on stdio)",
    "  --version",
    "  init [--dir DIR] [--member NAME]",
    "  run | status | approve | decline | answer | cancel | raise-limits | replay | artifact | show | denials | rotate-key   (see `mandate status`)",
    "  reconcile <run> <operation> [--key FILE] | shadow-diff <run> <other run>",
    "  key new [--out FILE] | decision <run> <digest> | verify-decision <record.json> --key <public key.pem> [--lock FILE]",
    "  approve-envelope <file> --key FILE [--member NAME] [--workflow W] [--lock <lock.json>] [--module <file>]… [--libraries <dir>]",
    "  amend <run> --revision N --key FILE [--member NAME] (approve | decline)",
    "  journal export <run> [--out FILE] | journal key [--out FILE] | journal verify <export.json> --key <public key.pem>…",
    "  halt (--tenant T | --all) [--reason TEXT] [--by WHO] | halt --lift (--tenant T | --all) --by WHO | halt --list",
    "  otel export --endpoint <url> [--run R | --tenant T] [--follow] [--json]",
    "  egress serve --config <mandate.egress.json>   (the reference egress proxy)",
    "  connector pin <program> [--lock FILE] [--module FILE]… [--libraries DIR] [--config FILE]",
    "  review <run> --revision N --key FILE [--member NAME] [--waive I,J] [--decline K]",
    "  tick [--follow] [--interval 10s] [--no-notify]",
    "  promote <run> --to read_only|live --key FILE [--member NAME] [--yes]",
    "  waits (--role R | --member M) [--tenant T] [--json]",
    "  watch --member M --out DIR [--follow] [--interval 10s] [--refresh SECONDS]",
    "  watch <run> --role R --jsonl",
    "  decide --key FILE [--member NAME]",
    "  test <file> [--json] [--lock <lock.json>] [--libraries <dir>]",
    "  onboard --component NAME=DIR… [--host HOST=NAME]… [--repo NAME=OWNER/REPO]… [--name MODULE]",
    "  drift --module MODEL --component NAME=DIR… [--host HOST=NAME]… [--json]",
    "  deploy <program> --target managed-agents [--lock FILE] [--module FILE]… [--libraries DIR] [--agents A,B] [--name PREFIX] [--harness-tokens N]",
    "",
  ].join("\n");

  it("check says ok with the hash, or the diagnostics on standard error; as JSON all on standard output", async () => {
    const ok = await run("check", FIXBUG);
    expect(ok.code).toBe(0);
    expect(ok.out).toMatch(/^ok sha256:[0-9a-f]{64}\n$/);
    const bad = await run("check", "bad.mdt");
    expect(bad).toMatchObject({ code: 1, out: "" });
    expect(bad.err.startsWith("bad.mdt:")).toBe(true);
    expect(bad.err).toContain(": error MDT-E");
    const json = await run("check", "bad.mdt", "--json");
    expect(json.code).toBe(1);
    expect(json.err).toBe("");
    expect(JSON.parse(json.out)).toMatchObject({ ok: false, diagnostics: expect.any(Array) });
  });

  it("a lock or a denial report that is not JSON stops the check; a lock that is missing where it is named cannot be read", async () => {
    for (const option of ["--lock", "--denials"]) {
      const r = await run("check", FIXBUG, option, "not.json");
      expect(r.code, option).toBe(1);
      expect(r.err.startsWith("not.json:1:"), r.err).toBe(true);
      expect(r.out).toBe("");
    }
    const denials = await run("check", FIXBUG, "--denials", "denials.json", "--json");
    expect(denials.code).toBe((JSON.parse(denials.out) as { ok: boolean }).ok ? 0 : 1);
    const missing = await run("check", FIXBUG, "--lock", "none.json");
    expect(missing.code).toBe(2);
    expect(missing.err.startsWith("mandate: cannot read none.json: ")).toBe(true);
  });

  it("a module that does not load stops every command", async () => {
    for (const command of [["check", FIXBUG, "--module", "broken.mdt"], ["explain", "E0101", "--module", "broken.mdt"]]) {
      const r = await run(...command);
      expect(r.code, command.join(" ")).toBe(1);
      expect(r.err.startsWith("broken.mdt:")).toBe(true);
      expect(r.out).toBe("");
    }
    const none = await run("explain", "E0101", "--module", "none.mdt");
    expect(none.code).toBe(2);
    expect(none.err.startsWith("mandate: cannot read none.mdt: ")).toBe(true);
  });

  it("ir, fmt and hash print the program; standard input stands for the file -", async () => {
    const canonical = await run("ir", FIXBUG, "--canonical");
    expect(canonical.code).toBe(0);
    expect(canonical.out.endsWith("\n")).toBe(false);
    const pretty = await run("ir", FIXBUG);
    expect(pretty.out.startsWith('{\n  "')).toBe(true);
    writeFileSync(join(dir, "again.ir.json"), canonical.out);
    expect((await run("ir", "again.ir.json", "--canonical")).out).toBe(canonical.out);
    const printed = await run("fmt", FIXBUG);
    expect(printed.out.startsWith("mandate @ ")).toBe(true);
    const fromInput = await mandate(dir, ["fmt", "-"], repo(FIXBUG));
    expect(fromInput).toEqual(printed);
    const hash = await run("hash", FIXBUG);
    expect(typeof (JSON.parse(hash.out) as { program: unknown }).program).toBe("string");
    for (const cmd of ["ir", "fmt", "hash"]) {
      const r = await run(cmd, "bad.mdt");
      expect(r.code, cmd).toBe(1);
      expect(r.out, cmd).toBe("");
      expect(r.err, cmd).toContain(" error MDT-E");
    }
  });

  it("standard input is read to its end, however large, whatever its pipe gives at a time", async () => {
    const hash = await run("hash", FIXBUG);
    // Blank lines after the program, to just under the source limit of 1 MiB (many reads of a pipe): the same program.
    const text = repo(FIXBUG);
    const large = await mandate(dir, ["hash", "-"], text + "\n".repeat(1024 * 1024 - Buffer.byteLength(text) - 1));
    expect(large.code, large.err).toBe(0);
    expect(large.out).toBe(hash.out);
    // Past the limit, the compiler's own diagnostic.
    const over = await mandate(dir, ["hash", "-"], text + "\n".repeat(4 * 1024 * 1024));
    expect(over.code).toBe(1);
    expect(over.err).toContain("error MDT-E0105: Input exceeds the 1048576-byte source limit.");
    // An empty standard input is a file with nothing in it.
    const empty = await mandate(dir, ["check", "-"], "");
    expect(empty.code).toBe(1);
    expect(empty.out).toBe("");
  });

  it("patch applies operations written for the program's hash, and refuses others", async () => {
    const hash = (JSON.parse((await run("hash", FIXBUG)).out) as { program: string }).program;
    writeFileSync(join(dir, "empty.json"), JSON.stringify({ base: hash, ops: [] }));
    const applied = await run("patch", FIXBUG, "empty.json");
    expect(applied.code, applied.err).toBe(0);
    expect(applied.out.startsWith("{\n")).toBe(true);
    const json = await run("patch", FIXBUG, "empty.json", "--json");
    expect(JSON.parse(json.out)).toMatchObject({ ok: true, hash, governance: expect.any(Array), program: expect.any(Object) });
    const stale = await run("patch", FIXBUG, "stale.json");
    expect(stale).toMatchObject({ code: 1, out: "" });
    expect(stale.err).toContain(" error MDT-E");
    const staleJson = await run("patch", FIXBUG, "stale.json", "--json");
    expect(staleJson.code).toBe(1);
    expect(JSON.parse(staleJson.out)).toMatchObject({ hash: null, program: null });
    expect(await run("patch", FIXBUG, "wrong.json")).toEqual({ code: 2, out: "", err: 'mandate: patch file must be { "base": "sha256:…", "ops": [ … ] }\n' });
    const notJson = await run("patch", FIXBUG, "not.json");
    expect(notJson.code).toBe(1);
    expect(notJson.err.startsWith("not.json:1:")).toBe(true);
    const short = await run("patch", FIXBUG);
    expect(short.code).toBe(2);
    expect(usage(short)).toBe(true);
  });

  it("sandbox prints every requirement, or the one of an agent", async () => {
    const all = await run("sandbox", FIXBUG);
    expect(all.code, all.err).toBe(0);
    const requirements = (JSON.parse(all.out) as { requirements: Record<string, unknown> }).requirements;
    const agent = Object.keys(requirements)[0]!;
    const one = await run("sandbox", FIXBUG, "--agent", agent);
    expect(JSON.parse(one.out)).toEqual(requirements[agent]);
    expect(await run("sandbox", FIXBUG, "--agent", "Nobody")).toEqual({ code: 2, out: "", err: `mandate: no local agent Nobody in ${FIXBUG}\n` });
  });

  it("target acs writes the manifest, the policy and the requirement of each agent", async () => {
    const r = await run("target", "acs", FIXBUG, "--out", "o");
    expect(r.code, r.err).toBe(0);
    const profile = JSON.parse(readFileSync(join(dir, "o", "profile.json"), "utf8")) as { agents: string[]; binding: string };
    expect(profile.agents.length).toBeGreaterThan(0);
    expect(r.out).toBe(`wrote ${profile.agents.length} agent(s) to o; hosts present ${profile.binding} as envelope.agent.version\n`);
    for (const a of profile.agents) {
      expect(readFileSync(join(dir, "o", a, "policy.rego"), "utf8")).toContain("package");
      const requirement = JSON.parse(readFileSync(join(dir, "o", `${a}.sandbox-requirement.json`), "utf8")) as unknown;
      expect(JSON.parse((await run("sandbox", FIXBUG, "--agent", a)).out)).toEqual(requirement);
    }
    const json = await run("target", "acs", FIXBUG, "--json");
    expect(JSON.parse(json.out)).toMatchObject({ out: "acs", binding: profile.binding });
    expect(existsSync(join(dir, "acs", "profile.json"))).toBe(true);
    const other = await run("target", "other", FIXBUG);
    expect(other.code).toBe(2);
    expect(usage(other)).toBe(true);
  });

  it("view shows the program, its diff and its card, and refuses what it cannot show", async () => {
    const file = "fixtures/envelope/migrate-all.mdt";
    const domain = "fixtures/envelope/domain.mdt";
    const shown = await run("view", file, "--module", domain);
    expect(shown.code, shown.err).toBe(0);
    expect(shown.out.startsWith("# ")).toBe(true);
    const diff = await run("view", file, "--module", domain, "--against", file, "--format", "json");
    expect(JSON.parse(diff.out)).toMatchObject({ kind: "diff", governance: [] });
    expect((await run("view", file, "--module", domain, "--card")).code).toBe(0);
    const nobody = await run("view", file, "--module", domain, "--card", "--workflow", "Nobody");
    expect(nobody.code).toBe(2);
    expect(nobody.err.startsWith(`mandate: no workflow Nobody with an envelope in ${file}; name one with --workflow: `)).toBe(true);
    for (const extra of [["--card", "--against", file], ["--format", "pdf"]]) {
      const r = await run("view", file, "--module", domain, ...extra);
      expect(r.code, extra.join(" ")).toBe(2);
      expect(usage(r)).toBe(true);
    }
    expect(await run("view", "fixtures/boundary/fetch.mdt", "--card")).toEqual({ code: 1, out: "", err: "mandate: fixtures/boundary/fetch.mdt has no workflow with an envelope, so it has no card\n" });
    expect(await run("view", "bad.mdt")).toMatchObject({ code: 1, out: "" });
  });

  it("explain prints a code of the table", async () => {
    const a = await run("explain", "E1607");
    expect(a.code).toBe(0);
    expect(a.out.startsWith("MDT-E1607 ")).toBe(true);
    expect(await run("explain", "MDT-E1607")).toEqual(a);
    const json = await run("explain", "E0101", "--json");
    expect(Object.keys(JSON.parse(json.out) as object)).toEqual(["code", "title", "explain"]);
    expect(await run("explain", "E9999")).toEqual({ code: 2, out: "", err: "mandate: unknown code E9999\n" });
    expect(usage(await run("explain"))).toBe(true);
  });

  it("what is not a command is refused with the usage of every command the Node entry takes, the control commands' lines after the Rust's", async () => {
    for (const args of [[], ["nothing"], ["check"], ["check", "f", "--lock"], ["resume", "x"], ["--version", "x"]]) {
      const r = await run(...args);
      expect(r.code, args.join(" ")).toBe(2);
      expect(r.out).toBe("");
      expect(r.err, args.join(" ")).toBe(NODE_USAGE);
    }
    // Every command the launcher hands to the runtime has its line, and the native line that says they are not here is gone.
    const control = JSON.parse(/^const CONTROL = new Set\((\[[^\]]*\])\);$/m.exec(readFileSync(join(repoRoot, "bridge", "src", "cli.ts"), "utf8"))![1]!) as string[];
    expect(control.length).toBeGreaterThan(30);
    for (const name of control) expect(NODE_USAGE, name).toMatch(new RegExp(`\\n  (?:[^\\n]*\\| )?${name.replace("-", "\\-")}\\b`));
    expect(NODE_USAGE).not.toContain("not this executable's");
  });

  it("--version prints the version of the Cargo package, the product's", async () => {
    const version = /^\[workspace\.package\]\nversion = "([^"]+)"$/m.exec(repo("Cargo.toml"))![1]!;
    expect(await run("--version")).toEqual({ code: 0, out: `mandate ${version}\n`, err: "" });
  });

  it("a file that is missing is a usage error, named as the command line was given it", async () => {
    for (const cmd of ["check", "ir", "fmt", "hash", "sandbox", "view"]) {
      const r = await run(cmd, "none.mdt");
      expect(r.code, cmd).toBe(2);
      expect(r.out, cmd).toBe("");
      expect(r.err.startsWith("mandate: cannot read none.mdt: "), r.err).toBe(true);
    }
    expect((await run("target", "acs", "none.mdt")).code).toBe(2);
    expect((await run("patch", "none.mdt", "p.json")).code).toBe(2);
    const patch = await run("patch", FIXBUG, "p.json");
    expect(patch.code).toBe(2);
    expect(patch.err.startsWith("mandate: cannot read p.json: ")).toBe(true);
  });
});

// ── libraries ───────────────────────────────────────────────────────────

describe("the commands with libraries", () => {
  const OPS = "fixtures/library/upgrade/acme.ops";
  const VERSIONS = ["1.0.0", "1.0.1", "1.1.0", "1.2.0", "2.0.0"];
  const INVOICES = "fixtures/library/invoices.mdt";
  const INVOICES_LOCK = "fixtures/library/invoices.lock.json";
  let work: string;

  beforeAll(() => {
    work = scratch("libraries");
    cpSync(join(repoRoot, "fixtures", "library"), join(work, "fixtures", "library"), { recursive: true });
    cpSync(join(repoRoot, "fixtures", "attention"), join(work, "fixtures", "attention"), { recursive: true });
    for (const v of VERSIONS) cpSync(join(repoRoot, OPS, v), join(work, "libs", "acme.ops", v), { recursive: true });
    acmeConnectors(work);
  });
  const run = (...args: string[]): Promise<Run> => mandate(work, args);
  const write = (rel: string, text: string): void => writeFileSync(join(work, rel), text);
  const remove = (rel: string): void => rmSync(join(work, rel), { recursive: true, force: true });

  it("checks a program with the libraries its lock pins, from --libraries or the configuration's directory", async () => {
    const check = ["check", INVOICES, "--lock", INVOICES_LOCK, "--libraries", "libs"];
    const ok = await run(...check);
    expect(ok.code, ok.err).toBe(0);
    expect(ok.out).toMatch(/^ok sha256:[0-9a-f]{64}\n$/);
    write("mandate.runtime.json", '{"libraries":{"dir":"libs"}}');
    expect((await run("check", INVOICES, "--lock", INVOICES_LOCK)).out).toBe(ok.out);
    remove("mandate.runtime.json");
    mkdirSync(join(work, "etc"), { recursive: true });
    write("etc/c.json", '{"libraries":{"dir":"../libs"}}');
    expect((await run("check", INVOICES, "--lock", INVOICES_LOCK, "--config", "etc/c.json")).out).toBe(ok.out);
    // Without the directory the pinned library was not handed in: E1605.
    const without = await run("check", INVOICES, "--lock", INVOICES_LOCK);
    expect(without).toMatchObject({ code: 1, out: "" });
    expect(without.err).toContain(" error MDT-E1605: ");
    // A library that is not what the lock pins: E1605.
    const types = "libs/acme.connectors/2.3.0/types.mdt";
    const text = readFileSync(join(work, types), "utf8");
    write(types, `${text}\n/// Another line.\npub type Extra = { id: Text }\n`);
    const changed = await run(...check);
    write(types, text);
    expect(changed.code).toBe(1);
    expect(changed.err).toContain(" error MDT-E1605: ");
    for (const option of ["--libraries", "--config"]) {
      const r = await run("check", INVOICES, option);
      expect(r.code, option).toBe(2);
      expect(r.err.startsWith("usage: mandate <command> [options]\n"), option).toBe(true);
    }
    // A configuration that is not one stops the check, as it stops a library command.
    write("etc/c.json", '{"libraries":{"dir":"../libs","wait_day":1}}');
    const bad = await run("check", INVOICES, "--lock", INVOICES_LOCK, "--config", "etc/c.json");
    expect(bad).toMatchObject({ code: 2, out: "" });
    expect(bad.err.startsWith("mandate: etc/c.json: its member libraries is not { dir, wait_days?, revoked? }: "), bad.err).toBe(true);
  });

  it("shows the views, the card, the diff, the sandbox requirements and the ACS target with the modules of the libraries", async () => {
    const lib = ["--lock", INVOICES_LOCK, "--libraries", "libs"];
    for (const format of ["md", "html", "json"]) {
      const card = await run("view", INVOICES, ...lib, "--card", "--format", format);
      expect(card.code, `${format}: ${card.err}`).toBe(0);
      expect(card.err).toBe("");
      expect(card.out, format).toContain("MatchInvoices");
      if (format === "md") expect(card.out).toContain("Spend bound of map it: 60 × 0.30 USD = 18 USD ≤ 20 USD.");
      const view = await run("view", INVOICES, ...lib, "--format", format);
      expect(view.code, `${format}: ${view.err}`).toBe(0);
      expect(view.out, format).toContain("MatchInvoices");
    }
    const diff = await run("view", INVOICES, ...lib, "--against", INVOICES, "--against-lock", INVOICES_LOCK, "--format", "json");
    expect(diff.code, diff.err).toBe(0);
    expect((JSON.parse(diff.out) as { governance: unknown[] }).governance).toEqual([]);
    const sandbox = await run("sandbox", INVOICES, ...lib);
    expect(sandbox.code, sandbox.err).toBe(0);
    expect(JSON.parse(sandbox.out)).toHaveProperty("requirements");
    const target = await run("target", "acs", INVOICES, ...lib, "--out", "o");
    expect(target.code, target.err).toBe(0);
    expect(existsSync(join(work, "o", "profile.json"))).toBe(true);
    for (const cmd of [["view", INVOICES, "--lock", INVOICES_LOCK], ["sandbox", INVOICES, "--lock", INVOICES_LOCK], ["target", "acs", INVOICES, "--lock", INVOICES_LOCK, "--out", "o2"]]) {
      const r = await run(...cmd);
      expect(r.code, cmd.join(" ")).toBe(1);
      expect(r.err, cmd.join(" ")).toContain(" error MDT-E1605: ");
      expect(r.out).toBe("");
    }
    expect(existsSync(join(work, "o2"))).toBe(false);
  });

  it("refuses with E1608 a check whose lock pins a digest the configuration revokes", async () => {
    const digest = (JSON.parse(repo(INVOICES_LOCK)) as { libraries: Record<string, { digest: string }> }).libraries["acme.connectors"]!.digest;
    write("mandate.runtime.json", JSON.stringify({ libraries: { dir: "libs", revoked: [digest] } }));
    for (const cmd of [["check", INVOICES, "--lock", INVOICES_LOCK], ["view", INVOICES, "--lock", INVOICES_LOCK], ["view", INVOICES, "--lock", INVOICES_LOCK, "--card"], ["sandbox", INVOICES, "--lock", INVOICES_LOCK], ["target", "acs", INVOICES, "--lock", INVOICES_LOCK, "--out", "o3"]]) {
      const r = await run(...cmd);
      expect(r.code, cmd.join(" ")).toBe(1);
      expect(r.err, cmd.join(" ")).toContain(" error MDT-E1608: ");
      expect(r.err).toContain(digest);
      expect(r.out).toBe("");
    }
    write("mandate.runtime.json", JSON.stringify({ libraries: { dir: "libs", revoked: [`sha256:${"0".repeat(64)}`] } }));
    const ok = await run("check", INVOICES, "--lock", INVOICES_LOCK);
    remove("mandate.runtime.json");
    expect(ok.code, ok.err).toBe(0);
  });

  it("runs add, upgrade and publish, and prints their usage", async () => {
    // Every version of the fixture was published before today, so the process's own clock resolves them all.
    const added = await run("add", "acme.ops@1.0.0", "--libraries", "libs", "--lock", "exe.lock.json");
    expect(added.code, added.err).toBe(0);
    expect(added.out.startsWith("acme.ops 1.0.0 sha256:")).toBe(true);
    const lock = readFileSync(join(work, "exe.lock.json"), "utf8");
    expect((JSON.parse(lock) as { libraries: Record<string, { version: string }> }).libraries["acme.ops"]!.version).toBe("1.0.0");
    const held = await run("upgrade", "acme.ops@1.1.0", "--lock", "exe.lock.json", "--libraries", "libs");
    expect(held.code).toBe(1);
    expect(held.err).toBe("");
    expect(held.out).toContain("governance change: ");
    expect(readFileSync(join(work, "exe.lock.json"), "utf8")).toBe(lock);
    const accepted = await run("upgrade", "acme.ops@1.1.0", "--accept-governance", "--lock", "exe.lock.json", "--libraries", "libs", "--json");
    expect(accepted.code, accepted.err).toBe(0);
    expect((JSON.parse(readFileSync(join(work, "exe.lock.json"), "utf8")) as { libraries: Record<string, { version: string }> }).libraries["acme.ops"]!.version).toBe("1.1.0");
    const published = await run("publish", "fixtures/library/upgrade/acme.ops/1.1.0", "--libraries", "pub");
    expect(published.code, published.err).toBe(0);
    expect(published.out).toMatch(new RegExp(`^published acme\\.ops 1\\.1\\.0 sha256:[0-9a-f]{64} to ${P("pub/acme.ops/1.1.0").replaceAll("\\", "\\\\").replaceAll(".", "\\.")}\n$`));
    expect(readFileSync(join(work, "pub", "acme.ops", "1.1.0", "index.json"), "utf8")).toMatch(/^\{ "published_at": "\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ" \}\n$/);
    const again = await run("publish", "fixtures/library/upgrade/acme.ops/1.1.0", "--libraries", "pub");
    expect(again.code).toBe(1);
    expect(again.err).toContain(" error MDT-E1607: ");
    const usage = await run("add");
    expect(usage.code).toBe(2);
    for (const line of [
      "  add <library>[@<range>] [--lock <lock.json>] [--program <file>] [--libraries <dir>] [--config <file>] [--json]",
      "  upgrade <library>[@<range>] [--lock <lock.json>] [--program <file>] [--libraries <dir>] [--config <file>] [--accept-governance] [--json]",
      "  publish <source dir> [--libraries <dir>] [--config <file>] [--json]",
      "  check <file> [--json] [--lock <lock.json>] [--denials <report.json>] [--module <file>]… [--libraries <dir>] [--config <file>]",
    ])
      expect(usage.err).toContain(`\n${line}\n`);
  });

  it("refuses a view --attention it cannot make, with the native command's words and statuses", async () => {
    const lib = ["--lock", "fixtures/attention/invoices.lock.json", "--libraries", "libs"];
    expect(await run("view", INVOICES, "--lock", INVOICES_LOCK, "--libraries", "libs", "--attention")).toEqual({ code: 1, out: "", err: `mandate: ${INVOICES} is not a program of language 0.7, so it has no attention view\n` });
    const absent = await run("view", "fixtures/attention/invoices.mdt", ...lib, "--attention", "--workflow", "Nope");
    expect(absent.code).toBe(2);
    expect(absent.err).toBe("mandate: no workflow Nope in fixtures/attention/invoices.mdt; name one of: MatchInvoices\n");
    for (const other of [["--card"], ["--against", "fixtures/attention/invoices.mdt"]]) {
      const r = await run("view", "fixtures/attention/invoices.mdt", ...lib, "--attention", ...other);
      expect(r.code, other.join(" ")).toBe(2);
      expect(r.err.startsWith("usage: mandate <command> [options]\n"), other.join(" ")).toBe(true);
    }
    const without = await run("view", "fixtures/attention/invoices.mdt", "--lock", "fixtures/attention/invoices.lock.json", "--attention");
    expect(without.code).toBe(1);
    expect(without.err).toContain(" error MDT-E1605: ");
  });
});
