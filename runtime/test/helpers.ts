import { randomUUID } from "node:crypto";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { check, libraryVerify, type LibraryPin, type LibrarySource, type Modules } from "@mandate/bridge";
import { build, type Plugin } from "esbuild";
import { expect } from "vitest";
import type { FakeMcp } from "./fake-mcp.js";
import { ISSUE } from "./programs.js";
import { heldUnder, lockUnder, modulesUnder } from "./relabel.js";
import type { Clock, ModelAdapter } from "../src/adapters.js";
import { openDb, type Db, type Tx } from "../src/db.js";
import { Faults } from "../src/faults.js";
import type { Journal } from "../src/journal.js";
import { McpClient, type McpFetch } from "../src/mcp-client.js";
import type { Value } from "../src/values.js";
import { buildPackage, Runtime, type Lock, type Package, type RuntimeOptions, type StartOptions } from "../src/runtime.js";
import { deferred, simulate, type Sim, type SimAgents, type SimModel, type SimReads, type SimTool, type SimVerifier } from "../src/sim.js";
import { WorkerChecker } from "../src/plan.js";

export const here = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

/** A file of the repository as text, by its path from the repository's root. */
export const read = (path: string): string => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");

/** A library fixture under `fixtures/library/<dir>`: its manifest and the files it lists. */
export function fixtureLibrary(dir: string): LibrarySource {
  const manifest = read(`fixtures/library/${dir}/mandate.library.json`);
  const files = Object.fromEntries((JSON.parse(manifest).modules as string[]).map((f) => [f, read(`fixtures/library/${dir}/${f}`)]));
  return { manifest, files };
}

/** The digests of a server's tools as it lists them now. */
export async function digests(f: FakeMcp): Promise<Record<string, string>> {
  const listed = await new McpClient({ url: `https://${f.host}/mcp`, fetch: f.fetch as McpFetch }).listTools();
  f.received.length = 0;
  return Object.fromEntries(listed.map((t) => [t.name, t.digest]));
}

/** The lock's pin of a library: the Rust compiler's, whatever compiler the test runs with. */
export const pinOf = (l: LibrarySource): LibraryPin => libraryVerify(l).pin!;

/** A string as a Mandate string literal: escaped, with no interpolation. */
export const mdt = (s: string): string => `"${s.replace(/[\\"{}]/g, (c) => `\\${c}`)}"`;

/**
 * The checker of a lead's sub-programs, as the runtime uses it: the compiler in a worker process. A worker process
 * runs JavaScript, so its entry point is bundled first, once for a test file; `entry` names another worker, for a
 * test of a check that never ends. The compiler reads its schemas from beside its own files, so each of its files
 * keeps its own address in the bundle.
 */
export async function planChecker(entry = "../src/plan-worker.ts", maxMb?: number): Promise<WorkerChecker> {
  const out = here("./.build");
  mkdirSync(out, { recursive: true });
  const outfile = join(out, `plan-worker-${process.pid}-${randomUUID().slice(0, 8)}.mjs`);
  await build({
    entryPoints: [here(entry)],
    outfile,
    bundle: true,
    platform: "node",
    format: "esm",
    target: "node22",
    alias: { "@mandate/bridge": here("../../bridge/src/index.ts"), "@mandate/bridge/mode": here("../../bridge/src/mode.ts") },
    external: ["ajv", "ajv/*", "ajv-formats"],
    plugins: [OWN_ADDRESS],
    logLevel: "error",
  });
  return new WorkerChecker(outfile, maxMb);
}

/**
 * The esbuild plugin by which each file of the compiler and of the bridge keeps its own address in a bundle: the
 * compiler reads its schemas from beside its files, and the bridge its module from its own wasm/ (never from beside
 * the bundle).
 */
export const OWN_ADDRESS: Plugin = {
  name: "own-address",
  setup(b) {
    b.onLoad({ filter: /[\\/](compiler|bridge)[\\/]src[\\/].*\.ts$/ }, (a) => ({ contents: readFileSync(a.path, "utf8").replaceAll("import.meta.url", JSON.stringify(pathToFileURL(a.path).href)), loader: "ts" }));
  },
};

/** Imported domain modules are pinned in every test package (S09). */
export const LOCK = { modules: { "company.domain": "sha256:0f1e" } };

/**
 * How the programs written before 0.4 take a person's decision: on the caller's word for who made it (`by`). A
 * runtime takes signed decisions unless it is told this (spec/envelope.md "Unsigned mode"), so every runtime these
 * tests build for an earlier program says it. Signed decisions have their own tests (decisions.test.ts).
 */
export const UNSIGNED = { decisions: { mode: "unsigned" } } as const satisfies RuntimeOptions;

export interface World extends Sim {
  rt: Runtime;
  db: Db;
  pkg: Package;
  faults: Faults;
}

let shared: Promise<Db> | undefined;

/**
 * A runtime over an empty database. One database serves a whole test file
 * (opening PGlite costs seconds) and is emptied for each world: in-process
 * PGlite by default, or a fresh schema on the PostgreSQL server named by
 * MANDATE_TEST_DATABASE_URL.
 */
export async function world(
  src: string,
  o: { tools?: SimTool[]; agents?: SimAgents; model?: SimModel; verifier?: SimVerifier; reads?: SimReads; clock?: Clock; lock?: Lock; realModel?: ModelAdapter; modules?: Modules; decisions?: RuntimeOptions["decisions"]; plan?: RuntimeOptions["plan"]; hostProbe?: RuntimeOptions["hostProbe"]; libraries?: LibrarySource[]; config?: RuntimeOptions["libraries"] } = {},
): Promise<World> {
  // 0.6: the libraries the program imports are given to its check, and carried by its package. In a run of a suite
  // under another language (relabel.ts) the program is of that language, and its lock the one given for it there.
  heldUnder(src);
  const given = modulesUnder(src, o.modules);
  const r = check(src, "mdt", { ...(given ? { modules: given } : {}), ...(o.libraries ? { libraries: o.libraries } : {}) });
  expect(r.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  const url = process.env["MANDATE_TEST_DATABASE_URL"];
  shared ??= openDb(url, url ? `t_${randomUUID().replaceAll("-", "")}` : undefined);
  const db = await shared;
  await db.query(`truncate ${TABLES.join(", ")} cascade`);
  const sim = simulate(o);
  if (o.realModel) sim.adapters.model = o.realModel;
  const faults = new Faults();
  return { ...sim, rt: new Runtime(db, sim.adapters, faults, undefined, { decisions: o.decisions ?? UNSIGNED.decisions, ...(o.plan ? { plan: o.plan } : {}), ...(o.hostProbe ? { hostProbe: o.hostProbe } : {}), ...(o.config ? { libraries: o.config } : {}) }), db, pkg: buildPackage(r.program!, lockUnder(o.lock ?? LOCK, r.program!), o.modules, o.libraries), faults };
}

const TABLES = ["operations", "notify_dead", "notify_cursors", "notify_channels", "otel_cursors", "halts", "journal_anchors", "decisions", "changesets", "workspace_claims", "rate_buckets", "artifacts", "outbox", "inbox", "evidence", "authorizations", "actions", "reservations", "budgets", "commands", "events", "runs", "packages"];

/**
 * A run written into the store as a writer other than `Runtime.startRun` would write it: its row, its budgets and its
 * `run_accepted`, and no anchor. Only startRun can call `Journal.createRun` (test/ladder.test.ts, "where a run
 * starts"); a test that stands for a runtime of an earlier version, or that needs a bare run under a journal, writes it so.
 */
export async function rawRun(j: Journal, tx: Tx, r: { runId: string; tenant: string; packageHash: string; workflow: string; input: Value; policy: Value; limits: Record<string, number>; manifest: Value; manifestHash: string }): Promise<void> {
  const at = Date.now();
  await tx.query(
    "insert into runs (run_id, tenant, package_hash, workflow, input, policy, state, created_at, updated_at, manifest, manifest_hash) values ($1, $2, $3, $4, $5, $6, 'accepted', $7, $7, $8, $9)",
    [r.runId, r.tenant, r.packageHash, r.workflow, JSON.stringify(r.input), JSON.stringify(r.policy), at, JSON.stringify(r.manifest), r.manifestHash],
  );
  for (const [dim, limit] of Object.entries(r.limits)) await tx.query("insert into budgets (run_id, dimension, limit_value) values ($1, $2, $3)", [r.runId, dim, limit]);
  await j.event(tx, r.runId, "run_accepted", { workflow: r.workflow, package: r.packageHash, limits: r.limits, manifest: r.manifestHash });
}

export async function closeAll(): Promise<void> {
  const db = shared;
  shared = undefined;
  if (db) await (await db).close();
}

/** Lets pending promise callbacks run, so "in flight" work reaches its next await. */
export async function flush(n = 20): Promise<void> {
  for (let i = 0; i < n; i++) await new Promise((r) => setImmediate(r));
}

export async function until(cond: () => boolean, what: string): Promise<void> {
  for (let i = 0; i < 2500; i++) {
    if (cond()) return;
    await new Promise((r) => setTimeout(r, 2));
  }
  throw new Error(`timed out waiting for ${what}`);
}

/**
 * Fixes the order in which commands reach the budget ledger: the dispatch of each command in `ids` waits until the
 * one before it has been dispatched or refused. The branches of a `par` start together and nothing orders their
 * dispatches (spec/runtime.md "Branch results"): PGlite's one connection takes them in the order they were sent, a
 * PostgreSQL server's pool of connections in any order. A test whose outcome depends on which branch reserves first
 * says which with this.
 *
 * That orders the dispatches and nothing after them: a branch whose dispatch came first runs on, and may finish and
 * give its reservation back before the next branch reserves. A test that needs the first to still hold its reservation
 * when the next is refused holds the first branch's work until `settled(id)` of the next, as the gate of its own.
 */
export function dispatchOrder(w: World, ids: string[]): { settled(id: string): Promise<void> } {
  const journal = w.rt.journal;
  const dispatched = ids.map(() => deferred<void>());
  const settled = ids.map(() => deferred<void>());
  const dispatch = journal.dispatch.bind(journal);
  journal.dispatch = async (...args: Parameters<typeof dispatch>) => {
    const i = ids.indexOf(args[2].id);
    if (i > 0) await dispatched[i - 1]!.promise;
    try {
      return await dispatch(...args);
    } finally {
      if (i >= 0) {
        dispatched[i]!.resolve();
        // A refusal goes on as a fault through the command, the delegation and the branch to its `par`, which tells
        // the other branches to stop; none of that waits for the database, so one turn of the event loop lets it run.
        void flush(1).then(() => settled[i]!.resolve());
      }
    }
  };
  return {
    /** Resolves once the dispatch of `id` has returned or been refused, and a refusal has reached its branch's `par`. */
    settled(id) {
      const i = ids.indexOf(id);
      if (i < 0) throw new Error(`dispatchOrder was not given ${id}`);
      return settled[i]!.promise;
    },
  };
}

/** Starts a run with a fixed id, so a test can resume it after a crash. */
export function start(w: World, workflow: string, runId: string, o: Omit<StartOptions, "pkg" | "workflow" | "runId" | "input"> & { input?: StartOptions["input"] } = {}) {
  return w.rt.startRun({ pkg: w.pkg, workflow, runId, input: o.input ?? ISSUE, ...o });
}

/** The ids of a run's commands of one kind, in dispatch order. */
export async function commandIds(w: World, runId: string, kind: string): Promise<string[]> {
  const rows = await w.db.query<{ command_id: string }>("select command_id from commands where run_id = $1 and kind = $2 order by command_id", [runId, kind]);
  return rows.map((r) => r.command_id);
}
