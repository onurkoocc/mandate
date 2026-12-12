// The hand-off of a start (spec/runtime.md "Repeating a start"): a run is written in one transaction and then handed
// to a worker. When the hand-off is lost (the process dies, the scheduler fails or its answer is lost), the caller
// repeats the start under the same run id it gave. The run is written once, reserves once, is prepared by the start
// that writes it, gets one driver and applies each external action once; a different request under the same run id is
// refused (`run_id_taken`) and the run is left as it is. A start that does not write its run gives back the working
// copies it claimed. `tick` takes over no run that is still `accepted`.

import { afterAll, describe, expect, it } from "vitest";
import type { Row } from "../src/db.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { Runtime, type Driver } from "../src/runtime.js";
import { deferred, SimTool } from "../src/sim.js";
import { Violation } from "../src/signals.js";
import { tickPass } from "../src/tick.js";
import type { Value } from "../src/values.js";
import { closeAll, digests, fixtureLibrary, pinOf, start, UNSIGNED, until, world, type World } from "./helpers.js";
import { acmeModules, lockFor, TWO_COMPONENTS } from "./acme.js";
import { declaredErp, declaredMailbox } from "./fake-mcp.js";
import { FOLLOW, ISSUE } from "./programs.js";

afterAll(closeAll);

/** FOLLOW (an external effect, then a delegate), and a second workflow of the same package. */
const SRC = `${FOLLOW}
workflow Fix(issue: Issue) -> Inferred<Text>
  caps    ModelStd
  budget  { tokens: 10k, steps: 20 }
{
  delegate Worker.fix(issue)
}
`;

/** A world whose `git.comment` would apply a second execution as a second comment: nothing deduplicates it. */
async function follow(): Promise<World & { tool: SimTool }> {
  const tool = new SimTool("git.comment", "non_retryable");
  return { ...(await world(SRC, { tools: [tool] })), tool };
}

async function count(w: World, sql: string, params: unknown[]): Promise<number> {
  const [r] = await w.db.query<{ n: unknown }>(sql, params);
  return Number(r?.n);
}

const events = (w: World, runId: string, type: string): Promise<number> => count(w, "select count(*) as n from events where run_id = $1 and type = $2", [runId, type]);

/**
 * One run, written once, with one set of budgets and one driver (one worker got past `running`; a claim of its first
 * drive that another took before that write leaves a lease and nothing else), whose adapters were called once each.
 */
async function once(w: World & { tool: SimTool }, runId: string): Promise<void> {
  expect(await count(w, "select count(*) as n from runs where run_id = $1", [runId])).toBe(1);
  expect(await events(w, runId, "run_accepted")).toBe(1);
  expect(await count(w, "select count(*) as n from budgets where run_id = $1", [runId])).toBe(2);
  expect(await events(w, runId, "run_running")).toBe(1);
  expect((await w.rt.getRun(runId)).state).toBe("succeeded");
  expect(w.tool.executions).toHaveLength(1);
  expect(w.tool.appliedCount()).toBe(1);
  expect(w.agents.count()).toBe(1);
}

/** The inline hand-off fails once after the run is written: its first lease is not taken (the connection was lost). */
function loseFirstLease(w: World): void {
  const journal = w.rt.journal;
  const acquire = journal.acquire.bind(journal) as (runId: string, first?: boolean) => ReturnType<typeof journal.acquire>;
  let lost = 1;
  journal.acquire = (async (runId: string, first?: boolean) => {
    if (lost-- > 0) throw new Error("the connection to the database was lost");
    return acquire(runId, first);
  }) as typeof journal.acquire;
}

/**
 * The inline hand-off fails once after its claim of the first drive was taken (fence 1) and before the run was written
 * `running`: the process stops there (here, the connection is lost), and the run stays `accepted`.
 */
function dieAfterLease(w: World): void {
  const journal = w.rt.journal;
  const acquire = journal.acquire.bind(journal) as (runId: string, first?: boolean) => ReturnType<typeof journal.acquire>;
  let lost = 1;
  journal.acquire = (async (runId: string, first?: boolean) => {
    const leased = await acquire(runId, first);
    if (lost-- > 0) throw new Error("the connection to the database was lost");
    return leased;
  }) as typeof journal.acquire;
}

/** Holds each claim of the first drive by `rts`, once taken, until all of them have taken theirs. */
function holdAfterLease(rts: Runtime[]): void {
  const gate = deferred<void>();
  let leased = 0;
  for (const rt of rts) {
    const journal = rt.journal;
    const acquire = journal.acquire.bind(journal) as (runId: string, first?: boolean) => ReturnType<typeof journal.acquire>;
    journal.acquire = (async (runId: string, first?: boolean) => {
      const got = await acquire(runId, first);
      if (first && got) {
        if (++leased === rts.length) gate.resolve();
        await gate.promise;
      }
      return got;
    }) as typeof journal.acquire;
  }
}

/**
 * On PostgreSQL, where transactions run side by side: holds the first two transactions that claim working copies, each
 * at its first ask about a root, until both are there, and then lets both ask at once: both ask about roots no start
 * has claimed yet. (A claim read first and written after would let both through.) PGlite runs one transaction at a
 * time, and is left as it is. Undone by the function it returns.
 */
function claimTogether(w: World): () => void {
  if (!process.env["MANDATE_TEST_DATABASE_URL"]) return () => undefined;
  const db = w.db;
  const tx = db.tx.bind(db);
  const both = deferred<void>();
  let claims = 0;
  db.tx = (fn) =>
    tx((inner) => {
      let first = true;
      return fn({
        query: async <T extends Row = Row>(sql: string, params?: unknown[]): Promise<T[]> => {
          const claim = sql.includes("workspace_claims") && !sql.trimStart().startsWith("delete");
          if (first && claim && claims < 2) {
            first = false;
            if (++claims === 2) both.resolve();
            await both.promise;
          }
          return inner.query<T>(sql, params);
        },
      });
    });
  return () => {
    db.tx = tx;
  };
}

/** Everything of a run that a refused or repeated start must leave as it is. */
async function snapshot(w: World, runId: string): Promise<Value> {
  const run = await w.rt.getRun(runId);
  const rows = async (sql: string): Promise<Value> => (await w.db.query(sql, [runId])) as unknown as Value;
  return {
    run: run as unknown as Value,
    events: await rows("select seq, type, data from events where run_id = $1 order by seq"),
    budgets: await rows("select dimension, limit_value from budgets where run_id = $1 order by dimension"),
    reservations: await rows("select command_id, dimension, amount, state from reservations where run_id = $1 order by command_id, dimension"),
    commands: await rows("select command_id, state from commands where run_id = $1 order by command_id"),
  };
}

/**
 * Holds each start of `rts` after its look for an existing run, until both have looked: both go on to write. The look
 * is the start's first read of a run (`Journal.run`), which finds none here; its later reads are let through.
 */
function holdAfterLook(rts: Runtime[]): { looked: () => boolean; release: () => void } {
  const gate = deferred<void>();
  let arrived = 0;
  for (const rt of rts) {
    const run = rt.journal.run.bind(rt.journal);
    let first = true;
    rt.journal.run = async (...args: Parameters<typeof run>) => {
      if (!first) return run(...args);
      first = false;
      const look = run(...args);
      await look.catch(() => undefined);
      arrived++;
      await gate.promise;
      return look;
    };
  }
  return { looked: () => arrived === rts.length, release: () => gate.resolve() };
}

describe("the hand-off fails after the run is written", () => {
  it("with a scheduler whose start fails: the repeated start hands the run over, and it runs once", async () => {
    const w = await follow();
    const starts: string[] = [];
    let fail = 1;
    // The worker's own runtime drives inline, as a Temporal worker's does.
    const driver: Driver = {
      start: async (runId) => {
        starts.push(runId);
        if (fail-- > 0) throw new Error("the scheduler did not answer");
        await w.rt.resume(runId);
      },
      wake: async (runId) => void (await w.rt.resume(runId)),
    };
    const caller = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const ask = () => caller.startRun({ pkg: w.pkg, workflow: "Follow", runId: "a1", input: ISSUE });
    await expect(ask()).rejects.toThrow("the scheduler did not answer");
    expect((await w.rt.getRun("a1")).state).toBe("accepted");
    expect((await ask()).state).toBe("succeeded");
    expect(starts).toEqual(["a1", "a1"]);
    await once(w, "a1");
  });

  it("inline, when the lease cannot be taken: the repeated start drives the run, and it runs once", async () => {
    const w = await follow();
    loseFirstLease(w);
    await expect(start(w, "Follow", "a2")).rejects.toThrow("the connection to the database was lost");
    expect((await w.rt.getRun("a2")).state).toBe("accepted");
    expect(w.tool.executions).toHaveLength(0);
    expect((await start(w, "Follow", "a2")).state).toBe("succeeded");
    await once(w, "a2");
  });

  it("inline, when it stops after the first drive was claimed and before the run is running: the repeated start drives the run, and it runs once", async () => {
    const w = await follow();
    dieAfterLease(w);
    await expect(start(w, "Follow", "a3")).rejects.toThrow("the connection to the database was lost");
    expect((await w.rt.getRun("a3")).state).toBe("accepted");
    expect(await events(w, "a3", "lease_acquired")).toBe(1);
    expect(w.tool.executions).toHaveLength(0);
    expect((await start(w, "Follow", "a3")).state).toBe("succeeded");
    expect(await events(w, "a3", "lease_acquired")).toBe(2);
    await once(w, "a3");
  });
});

describe("the answer of a start that worked is lost", () => {
  it("repeated after the run ran: the caller gets the run as it is, and nothing is written", async () => {
    const w = await follow();
    expect((await start(w, "Follow", "b1")).state).toBe("succeeded");
    const before = await snapshot(w, "b1");
    const again = await start(w, "Follow", "b1");
    expect(again.state).toBe("succeeded");
    expect(await snapshot(w, "b1")).toEqual(before);
    await once(w, "b1");
  });

  it("repeated by another caller while the first adapter call is held open: the caller gets the running run, and the call is made once", async () => {
    const hold = deferred<void>();
    const w = await follow();
    w.tool.then({ hold });
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    const first = start(w, "Follow", "b2");
    await until(() => w.tool.executions.length === 1, "the comment in flight");
    const before = await snapshot(w, "b2");
    const again = await other.startRun({ pkg: w.pkg, workflow: "Follow", runId: "b2", input: ISSUE });
    expect(again.state).toBe("running");
    // The same caller repeating it changes nothing either.
    expect((await start(w, "Follow", "b2")).state).toBe("running");
    expect(await snapshot(w, "b2")).toEqual(before);
    expect(w.tool.executions).toHaveLength(1);
    hold.resolve();
    expect((await first).state).toBe("succeeded");
    expect((await other.startRun({ pkg: w.pkg, workflow: "Follow", runId: "b2", input: ISSUE })).state).toBe("succeeded");
    await once(w, "b2");
  });

  it("with a scheduler that took the run and whose answer was lost: the repeated start gets the run, and starts nothing", async () => {
    const w = await follow();
    const starts: string[] = [];
    let lose = 1;
    const driver: Driver = {
      start: async (runId) => {
        starts.push(runId);
        await w.rt.resume(runId);
        if (lose-- > 0) throw new Error("the scheduler's answer was lost");
      },
      wake: async (runId) => void (await w.rt.resume(runId)),
    };
    const caller = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const ask = () => caller.startRun({ pkg: w.pkg, workflow: "Follow", runId: "b3", input: ISSUE });
    await expect(ask()).rejects.toThrow("the scheduler's answer was lost");
    expect((await ask()).state).toBe("succeeded");
    expect(starts).toEqual(["b3"]);
    await once(w, "b3");
  });
});

describe("two starts of one run id at the same time", () => {
  it("on one runtime: one run, one lease, one set of actions", async () => {
    const w = await follow();
    const runs = await Promise.all([start(w, "Follow", "c1"), start(w, "Follow", "c1")]);
    expect(runs.map((r) => r.run_id)).toEqual(["c1", "c1"]);
    expect(runs.some((r) => r.state === "succeeded")).toBe(true);
    await once(w, "c1");
  });

  it("on two runtimes, both past the look for an existing run: the second insert meets the first run, and it runs once", async () => {
    const w = await follow();
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    const held = holdAfterLook([w.rt, other]);
    const both = Promise.all([w.rt.startRun({ pkg: w.pkg, workflow: "Follow", runId: "c2", input: ISSUE }), other.startRun({ pkg: w.pkg, workflow: "Follow", runId: "c2", input: ISSUE })]);
    await until(held.looked, "both starts past their look");
    held.release();
    const runs = await both;
    expect(runs.some((r) => r.state === "succeeded")).toBe(true);
    await once(w, "c2");
  });

  it("on two runtimes, a lost hand-off repeated by both at once: one wins the first drive", async () => {
    const hold = deferred<void>();
    const w = await follow();
    w.tool.then({ hold });
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    loseFirstLease(w);
    await expect(start(w, "Follow", "c3")).rejects.toThrow("the connection to the database was lost");
    const both = Promise.all([start(w, "Follow", "c3"), other.startRun({ pkg: w.pkg, workflow: "Follow", runId: "c3", input: ISSUE })]);
    await until(() => w.tool.executions.length === 1, "the comment in flight");
    hold.resolve();
    const runs = await both;
    expect(runs.some((r) => r.state === "succeeded")).toBe(true);
    await once(w, "c3");
  });

  it("on two runtimes, a lost hand-off repeated by both, both claims taken before either is running: one drives, the other gets the run as it is", async () => {
    const w = await follow();
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    loseFirstLease(w);
    await expect(start(w, "Follow", "c4")).rejects.toThrow("the connection to the database was lost");
    holdAfterLease([w.rt, other]);
    const runs = await Promise.all([start(w, "Follow", "c4"), other.startRun({ pkg: w.pkg, workflow: "Follow", runId: "c4", input: ISSUE })]);
    expect(runs.map((r) => r.run_id)).toEqual(["c4", "c4"]);
    expect(runs.some((r) => r.state === "succeeded")).toBe(true);
    expect(await events(w, "c4", "lease_acquired")).toBe(2);
    await once(w, "c4");
  });
});

describe("a program that works on components", () => {
  const components = async () => {
    const modules = acmeModules();
    return world(TWO_COMPONENTS, { modules, lock: lockFor(modules) });
  };

  it("a repeated start prepares nothing again, and a new base commit does not make it another request", async () => {
    const w = await components();
    const run = await w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws1" });
    expect(run.state).toBe("succeeded");
    w.workspace.advance("mcp");
    const again = await w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws1" });
    expect(again.state).toBe("succeeded");
    expect(again.manifest_hash).toBe(run.manifest_hash);
    expect(w.workspace.prepared).toHaveLength(1);
  });

  /** Holds the first prepare of working copies until it is let go; counts the calls. */
  const holdFirstPrepare = (w: World): { calls: () => number; release: () => void } => {
    const preparing = deferred<void>();
    const prepare = w.workspace.prepare.bind(w.workspace);
    let calls = 0;
    w.workspace.prepare = async (c) => {
      if (calls++ === 0) await preparing.promise;
      return prepare(c);
    };
    return { calls: () => calls, release: () => preparing.resolve() };
  };

  /** Two starts past their look (and, on PostgreSQL, claiming at once); each outcome is kept as it comes, a state or what was thrown. */
  const startBoth = async (w: World, asks: (() => Promise<{ state: string }>)[], rts: Runtime[]): Promise<{ outcomes: unknown[]; all: Promise<unknown[]> }> => {
    const outcomes: unknown[] = [];
    const held = holdAfterLook(rts);
    const together = claimTogether(w);
    const all = Promise.all(asks.map((ask) => ask().then((r) => r.state, (e: unknown) => e).then((o) => (outcomes.push(o), o)))).finally(together);
    await until(held.looked, "both starts past their look");
    held.release();
    return { outcomes, all };
  };

  it("of two starts of one run id past their look, one prepares the working copies; the other prepares nothing and is told to repeat", async () => {
    const w = await components();
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    // The first prepare is held, so the second start claims while the first is still preparing.
    const preparing = holdFirstPrepare(w);
    const ask = (rt: Runtime) => () => rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws2" });
    const { outcomes, all } = await startBoth(w, [ask(w.rt), ask(other)], [w.rt, other]);
    // The second start reaches the claim while the first prepares, and is refused before anything is prepared.
    await until(() => outcomes.length === 1, "the second start's answer");
    expect(preparing.calls()).toBe(1);
    const refused = outcomes[0];
    expect(refused).toBeInstanceOf(Violation);
    expect((refused as Violation).code).toBe("workspace_busy");
    expect((refused as Violation).message).toContain("is claimed by another start of run ws2: one that is preparing it now, or one that ended less than ten minutes ago without writing the run");
    preparing.release();
    expect(await all).toContain("succeeded");
    expect(w.workspace.prepared).toHaveLength(1);
    expect(await count(w, "select count(*) as n from runs where run_id = $1", ["ws2"])).toBe(1);
    // Repeated, it gets the run.
    expect((await other.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws2" })).state).toBe("succeeded");
    expect(w.workspace.prepared).toHaveLength(1);
  });

  it("of two starts of different run ids that claim the same free working copies at once, one is refused before anything is prepared", async () => {
    const w = await components();
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    const preparing = holdFirstPrepare(w);
    const ask = (rt: Runtime, runId: string) => () => rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId });
    const { outcomes, all } = await startBoth(w, [ask(w.rt, "ws3a"), ask(other, "ws3b")], [w.rt, other]);
    await until(() => outcomes.length === 1, "the second start's answer");
    expect(preparing.calls()).toBe(1);
    const refused = outcomes[0];
    expect(refused).toBeInstanceOf(Violation);
    expect((refused as Violation).code).toBe("workspace_busy");
    expect((refused as Violation).message).toMatch(/is in use by run ws3[ab]\.$/);
    preparing.release();
    expect(await all).toContain("succeeded");
    expect(w.workspace.prepared).toHaveLength(1);
    expect(await count(w, "select count(*) as n from runs where run_id in ('ws3a', 'ws3b')", [])).toBe(1);
  });

  it("a start that fails after its claim and before its run is written gives the claim back: a repeat at once starts the run", async () => {
    const w = await components();
    const journal = w.rt.journal;
    const createRun = journal.createRun.bind(journal);
    let lost = 1;
    journal.createRun = (async (...args: Parameters<typeof createRun>) => {
      if (lost-- > 0) throw new Error("the connection to the database was lost");
      return createRun(...args);
    }) as typeof journal.createRun;
    const ask = () => w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws5" });
    await expect(ask()).rejects.toThrow("the connection to the database was lost");
    expect(await count(w, "select count(*) as n from workspace_claims", [])).toBe(0);
    expect((await ask()).state).toBe("succeeded");
  });

  it("a start that dies between its claim and its run leaves the claim: a repeat is refused until the claim is ten minutes old", async () => {
    const w = await components();
    const journal = w.rt.journal;
    const createRun = journal.createRun.bind(journal);
    let lost = 1;
    journal.createRun = (async (...args: Parameters<typeof createRun>) => {
      if (lost-- > 0) throw new Error("the process stopped");
      return createRun(...args);
    }) as typeof journal.createRun;
    // It dies: it gives back nothing.
    const tx = w.db.tx.bind(w.db);
    w.db.tx = ((fn: Parameters<typeof tx>[0]) =>
      tx((t) =>
        fn({
          query: (async (sql: string, params?: unknown[]) => {
            if (sql.trimStart().startsWith("select root from workspace_claims where root = $1 for update")) throw new Error("the process stopped");
            return t.query(sql, params);
          }) as typeof t.query,
        }),
      )) as typeof w.db.tx;
    try {
      await expect(w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws6" })).rejects.toThrow("the process stopped");
    } finally {
      w.db.tx = tx;
    }
    expect(await count(w, "select count(*) as n from workspace_claims where run_id = $1", ["ws6"])).toBe(2);
    const ask = (runId: string) => w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId });
    await expect(ask("ws6")).rejects.toEqual(expect.objectContaining({ code: "workspace_busy", message: expect.stringContaining("is claimed by another start of run ws6") }));
    await expect(ask("ws7")).rejects.toEqual(expect.objectContaining({ code: "workspace_busy", message: expect.stringContaining("is in use by run ws6.") }));
    w.clock.advance(600_000);
    expect((await ask("ws6")).state).toBe("succeeded");
    // The start that died prepared them, and this one again: the run starts from the bases this one gave.
    expect(w.workspace.prepared).toHaveLength(2);
  });

  it("another request of the id whose claims went stale meets the run written meanwhile: it is refused, and the run keeps its working copies", async () => {
    const w = await components();
    // The run's own start hands it to a scheduler that has not taken it yet: the run stays `accepted`, its claims held.
    const driver: Driver = { start: async () => undefined, wake: async () => undefined };
    const scheduled = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const preparing = deferred<void>();
    const late = deferred<void>();
    const prepare = w.workspace.prepare.bind(w.workspace);
    let calls = 0;
    w.workspace.prepare = async (c) => {
      const n = calls++;
      await (n === 0 ? preparing.promise : late.promise);
      return prepare(c);
    };
    const first = scheduled.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws4" });
    await until(() => calls === 1, "the first prepare");
    // The first prepare takes more than ten minutes: its claims are stale, and another request of the id takes them.
    w.clock.advance(600_000);
    const second = w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "other" }, runId: "ws4" }).then(
      () => undefined,
      (e: unknown) => e,
    );
    await until(() => calls === 2, "the second prepare");
    preparing.resolve();
    expect((await first).state).toBe("accepted");
    late.resolve();
    expect(await second).toEqual(expect.objectContaining({ code: "run_id_taken", message: expect.stringContaining("differs in its input.") }));
    // The roots the run's manifest names stay claimed for it.
    expect(await count(w, "select count(*) as n from workspace_claims where run_id = $1", ["ws4"])).toBe(2);
  });

  it.each([
    ["throws", async (): Promise<Record<string, { base: string }>> => Promise.reject(new Error("the clone failed"))],
    ["gives no base", async (): Promise<Record<string, { base: string }>> => ({})],
  ])("a start of the id whose claims went stale and whose preparation %s after the run was written leaves the run its claims, at the same clock reading", async (_, fail) => {
    const w = await components();
    // The run's own start hands it to a scheduler that has not taken it yet: the run stays `accepted`, its claims held.
    const driver: Driver = { start: async () => undefined, wake: async () => undefined };
    const scheduled = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const preparing = deferred<void>();
    const late = deferred<void>();
    const prepare = w.workspace.prepare.bind(w.workspace);
    let calls = 0;
    w.workspace.prepare = async (c) => {
      const n = calls++;
      await (n === 0 ? preparing.promise : late.promise);
      return n === 1 ? fail() : prepare(c);
    };
    const first = scheduled.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws11" });
    await until(() => calls === 1, "the first prepare");
    // The first prepare takes more than ten minutes: its claims are stale, and another start of the id takes them. The
    // clock stands still from here: the run's start renews the claims at the reading the second start took them at.
    w.clock.advance(600_000);
    const second = w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws11" }).then(
      () => undefined,
      (e: unknown) => e,
    );
    await until(() => calls === 2, "the second prepare");
    preparing.resolve();
    expect((await first).state).toBe("accepted");
    late.resolve();
    expect(await second).toEqual(expect.objectContaining({ code: "workspace_failed" }));
    expect(await count(w, "select count(*) as n from workspace_claims where run_id = $1", ["ws11"])).toBe(2);
    await expect(w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws12" })).rejects.toEqual(
      expect.objectContaining({ code: "workspace_busy", message: expect.stringContaining("is in use by run ws11.") }),
    );
  });

  it("a start of the id whose claims are gone because the run it lost to has ended gets that run", async () => {
    const w = await components();
    const preparing = deferred<void>();
    const late = deferred<void>();
    const prepare = w.workspace.prepare.bind(w.workspace);
    let calls = 0;
    w.workspace.prepare = async (c) => {
      const n = calls++;
      await (n === 0 ? preparing.promise : late.promise);
      return prepare(c);
    };
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    const first = w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws13" });
    await until(() => calls === 1, "the first prepare");
    w.clock.advance(600_000);
    const second = other.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws13" });
    await until(() => calls === 2, "the second prepare");
    preparing.resolve();
    // The run is written, runs to its end, and its claims go with it.
    expect((await first).state).toBe("succeeded");
    expect(await count(w, "select count(*) as n from workspace_claims", [])).toBe(0);
    late.resolve();
    expect((await second).state).toBe("succeeded");
    expect(await count(w, "select count(*) as n from runs where run_id = $1", ["ws13"])).toBe(1);
    expect(await count(w, "select count(*) as n from workspace_claims", [])).toBe(0);
  });

  it("a start of the id that reaches its claim after the other start wrote and finished the run prepares nothing again, and gets the run", async () => {
    const w = await components();
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    // The late start looks for the run before it exists, and is held there.
    const held = holdAfterLook([other]);
    const late = other.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws14" });
    await until(held.looked, "the late start past its look");
    // Meanwhile the first start writes the run, which ends, and its claims go with it.
    const first = await w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws14" });
    expect(first.state).toBe("succeeded");
    expect(await count(w, "select count(*) as n from workspace_claims", [])).toBe(0);
    expect(w.workspace.prepared).toHaveLength(1);
    const before = await snapshot(w, "ws14");
    held.release();
    expect(await late).toEqual(first);
    expect(w.workspace.prepared).toHaveLength(1);
    expect(await count(w, "select count(*) as n from workspace_claims", [])).toBe(0);
    expect(await snapshot(w, "ws14")).toEqual(before);
  });

  it("a start whose claims another run id took over while it prepared does not become a run, and the other run keeps its claims", async () => {
    const w = await components();
    // The run that takes the roots over hands itself to a scheduler that has not taken it yet: it stays `accepted`.
    const driver: Driver = { start: async () => undefined, wake: async () => undefined };
    const scheduled = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const preparing = holdFirstPrepare(w);
    const first = w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws8" }).then(
      () => undefined,
      (e: unknown) => e,
    );
    await until(() => preparing.calls() === 1, "the first prepare");
    // The first prepare takes more than ten minutes: its claims are stale, and a start of another run id takes them.
    w.clock.advance(600_000);
    expect((await scheduled.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws9" })).state).toBe("accepted");
    const claims = () => w.db.query("select root, run_id, claimed_at from workspace_claims order by root");
    const before = { run: await snapshot(w, "ws9"), claims: await claims() };
    expect(before.claims.map((c) => c["run_id"])).toEqual(["ws9", "ws9"]);
    preparing.release();
    expect(await first).toEqual(expect.objectContaining({ code: "workspace_busy", message: expect.stringContaining("was taken over by run ws9 while this start of run ws8 prepared it") }));
    expect(await w.db.query("select run_id from runs where run_id = 'ws8'")).toEqual([]);
    expect({ run: await snapshot(w, "ws9"), claims: await claims() }).toEqual(before);
  });

  it("a start whose claims are gone when it would write its run does not become a run and leaves no claim behind", async () => {
    const w = await components();
    const preparing = holdFirstPrepare(w);
    const first = w.rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws10" }).then(
      () => undefined,
      (e: unknown) => e,
    );
    await until(() => preparing.calls() === 1, "the first prepare");
    // The first prepare takes more than ten minutes, and meanwhile its claims are deleted: a start that took them
    // over gave them back, or the run that held them ended.
    w.clock.advance(600_000);
    await w.db.query("delete from workspace_claims");
    preparing.release();
    expect(await first).toEqual(expect.objectContaining({ code: "workspace_busy", message: expect.stringContaining("lost its claim while this start of run ws10 prepared it: the claim is gone") }));
    expect(await w.db.query("select run_id from runs where run_id = 'ws10'")).toEqual([]);
    expect(await count(w, "select count(*) as n from workspace_claims", [])).toBe(0);
  });
});

describe("another request under the same run id", () => {
  const refused = (what: string) => expect.objectContaining({ code: "run_id_taken", message: expect.stringContaining(`differs in its ${what}.`) });

  it("is refused by name, and the run is left as it is", async () => {
    const w = await follow();
    expect((await start(w, "Follow", "d1")).state).toBe("succeeded");
    const before = await snapshot(w, "d1");
    await expect(start(w, "Follow", "d1", { input: { issue: { id: "BUG-8", reproducible: true, scope: ["src/a.ts"] } } })).rejects.toEqual(refused("input"));
    await expect(w.rt.startRun({ pkg: w.pkg, workflow: "Fix", runId: "d1", input: ISSUE })).rejects.toEqual(refused("workflow"));
    await expect(start(w, "Follow", "d1", { mode: "read_only" })).rejects.toEqual(refused("mode"));
    await expect(start(w, "Follow", "d1", { tenant: "acme" })).rejects.toEqual(refused("tenant, policy"));
    await expect(start(w, "Follow", "d1", { limits: { steps: 10 } })).rejects.toEqual(refused("limits"));
    await expect(start(w, "Follow", "d1", { priority: "high" })).rejects.toEqual(refused("policy"));
    await expect(start(w, "Follow", "d1", { authorizationTtlMs: 60_000 })).rejects.toEqual(refused("policy"));
    await expect(start(w, "Follow", "d1", { authorize: { "git.comment": { by: "policy" } } })).rejects.toEqual(refused("policy"));
    expect(await snapshot(w, "d1")).toEqual(before);
    await once(w, "d1");
  });

  it("is refused for a run whose hand-off was lost, which it does not drive", async () => {
    const w = await follow();
    loseFirstLease(w);
    await expect(start(w, "Follow", "d2")).rejects.toThrow("the connection to the database was lost");
    const before = await snapshot(w, "d2");
    await expect(start(w, "Follow", "d2", { input: { issue: { id: "BUG-8" } } })).rejects.toEqual(refused("input"));
    expect(await snapshot(w, "d2")).toEqual(before);
    expect(w.tool.executions).toHaveLength(0);
    // The same request still hands it over.
    expect((await start(w, "Follow", "d2")).state).toBe("succeeded");
    await once(w, "d2");
  });

  it("is the same request when it states a default the run left out, or leaves out one the run stated", async () => {
    const w = await follow();
    const defaults = { priority: "normal", authorizationTtlMs: 15 * 60_000 } as const;
    expect((await start(w, "Follow", "d4")).state).toBe("succeeded");
    expect((await start(w, "Follow", "d5", defaults)).state).toBe("succeeded");
    const stored = { d4: await snapshot(w, "d4"), d5: await snapshot(w, "d5") };
    const runs = { d4: await w.rt.getRun("d4"), d5: await w.rt.getRun("d5") };
    expect(await start(w, "Follow", "d4", defaults)).toEqual(runs.d4);
    expect(await start(w, "Follow", "d4", { priority: "normal" })).toEqual(runs.d4);
    expect(await start(w, "Follow", "d5")).toEqual(runs.d5);
    // What the runs store is as it was: d4 states neither default, d5 both.
    expect({ d4: await snapshot(w, "d4"), d5: await snapshot(w, "d5") }).toEqual(stored);
    expect((await w.rt.getRun("d4")).policy).toEqual({ tenant: "default" });
    expect((await w.rt.getRun("d5")).policy).toEqual({ tenant: "default", ...defaults });
    // Another value is still another request.
    await expect(start(w, "Follow", "d4", { priority: "high" })).rejects.toEqual(refused("policy"));
    await expect(start(w, "Follow", "d5", { authorizationTtlMs: 60_000 })).rejects.toEqual(refused("policy"));
    expect(w.tool.executions).toHaveLength(2);
  });

  it("is the same request after the run's limits were raised", async () => {
    const w = await follow();
    loseFirstLease(w);
    await expect(start(w, "Follow", "d3")).rejects.toThrow("the connection to the database was lost");
    await w.db.tx((tx) => w.rt.journal.raiseLimits(tx, "d3", { steps: 30 }));
    expect((await start(w, "Follow", "d3")).state).toBe("succeeded");
    expect(w.tool.executions).toHaveLength(1);
  });
});

describe("a repeat held to the checks of a first start", () => {
  it("is refused in a scope halted after the run ran, and the run is left as it is", async () => {
    const w = await follow();
    expect((await start(w, "Follow", "h1")).state).toBe("succeeded");
    await w.rt.halt({ tenant: "default" }, { reason: "drill", by: "ops" });
    const before = await snapshot(w, "h1");
    // A first start in this scope is refused; so is the repeat, although its run exists and ended before the halt.
    await expect(start(w, "Follow", "h0")).rejects.toMatchObject({ code: "halted" });
    await expect(start(w, "Follow", "h1")).rejects.toMatchObject({ code: "halted", message: expect.stringContaining("Run h1 does not start") });
    expect(await snapshot(w, "h1")).toEqual(before);
    await once(w, "h1");
  });

  it("is refused for a run still accepted in a halted scope, which it neither hands over nor drives", async () => {
    const w = await follow();
    // Inline: the first lease is lost, and the run stays accepted.
    loseFirstLease(w);
    await expect(start(w, "Follow", "h2")).rejects.toThrow("the connection to the database was lost");
    // With a scheduler that took the start and has not run its first activity yet.
    const starts: string[] = [];
    const driver: Driver = { start: async (runId) => void starts.push(runId), wake: async () => undefined };
    const caller = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const scheduled = () => caller.startRun({ pkg: w.pkg, workflow: "Follow", runId: "h3", input: ISSUE });
    expect((await scheduled()).state).toBe("accepted");
    // A halt that has not ended these runs: a halt ends them itself, so it is recorded here alone.
    await w.db.query("insert into halts (halt_id, tenant, halted_at) values ('halt-beside', 'default', 1)");
    const before = { h2: await snapshot(w, "h2"), h3: await snapshot(w, "h3") };
    await expect(start(w, "Follow", "h2")).rejects.toMatchObject({ code: "halted", message: expect.stringContaining("Run h2 does not start") });
    await expect(scheduled()).rejects.toMatchObject({ code: "halted", message: expect.stringContaining("Run h3 does not start") });
    expect({ h2: await snapshot(w, "h2"), h3: await snapshot(w, "h3") }).toEqual(before);
    expect(starts).toEqual(["h3"]);
    expect(await events(w, "h2", "lease_acquired")).toBe(0);
    expect(w.tool.executions).toHaveLength(0);
  });

  it("is refused for a run still accepted whose connector's pinned schema has changed, which it does not drive", async () => {
    const erp = declaredErp();
    const mailbox = declaredMailbox();
    const library = fixtureLibrary("acme.connectors");
    const lock = {
      modules: {},
      libraries: { "acme.connectors": pinOf(library) },
      connectors: {
        "acme.connectors.erp": { credential: "erp", url: `https://${erp.host}/mcp`, tools: await digests(erp) },
        "acme.connectors.mailbox": { credential: "mailbox", url: `https://${mailbox.host}/mcp`, tools: await digests(mailbox) },
      },
    };
    const w = await world(`mandate @ 0.6
module test.repeat @ 0.1
use std.{tool}
use acme.connectors.{mailbox}
use acme.connectors.types.{Invoice}

capability Inbox = tool.call(mailbox, list_invoices)

workflow ReadInbox() -> Untrusted<List<Invoice>>
  caps Inbox
{
  mailbox.list_invoices()
}
`, { libraries: [library], lock, decisions: { keys: new TrustedKeys([EvidenceSigner.generate().publicKey]) } });
    w.adapters.connectors = { fetch: ({ spec }) => (spec.host === mailbox.host ? mailbox.fetch : erp.fetch) };
    loseFirstLease(w);
    const ask = () => w.rt.startRun({ pkg: w.pkg, workflow: "ReadInbox", input: {}, runId: "h4" });
    await expect(ask()).rejects.toThrow("the connection to the database was lost");
    expect((await w.rt.getRun("h4")).state).toBe("accepted");
    const before = await snapshot(w, "h4");
    mailbox.dropTool("list_invoices");
    await expect(ask()).rejects.toMatchObject({ code: "tool_schema_mismatch", message: expect.stringContaining("list_invoices") });
    expect(await snapshot(w, "h4")).toEqual(before);
    expect(await events(w, "h4", "lease_acquired")).toBe(0);
  });
});

describe("a run still accepted, owned by a scheduler whose first activity is delayed", () => {
  it("is taken over neither by a repeated start nor by tick, and runs once when its activity comes", async () => {
    const w = await follow();
    const starts: string[] = [];
    // The scheduler takes the start (a Temporal workflow is started); its first activity has not run yet.
    const driver: Driver = { start: async (runId) => void starts.push(runId), wake: async () => undefined };
    const caller = new Runtime(w.db, w.adapters, w.faults, driver, UNSIGNED);
    const ask = () => caller.startRun({ pkg: w.pkg, workflow: "Follow", runId: "e1", input: ISSUE });
    expect((await ask()).state).toBe("accepted");
    w.clock.advance(24 * 3_600_000);
    const before = await snapshot(w, "e1");
    // A repeated start asks the scheduler again (its start of a workflow it has is a no-op) and drives nothing here.
    expect((await ask()).state).toBe("accepted");
    expect(starts).toEqual(["e1", "e1"]);
    // An inline tick, however late, leaves the run to its scheduler.
    expect(await tickPass(w.db, { runtimeFor: async () => ({ rt: w.rt }), now: () => w.clock.now() })).toEqual({ waiting: 0, due: 0, moved: 0, failed: 0 });
    expect((await w.rt.tick("e1")).state).toBe("accepted");
    expect(await snapshot(w, "e1")).toEqual(before);
    expect(w.tool.executions).toHaveLength(0);
    // The activity comes: the worker's runtime resumes the run.
    expect((await w.rt.resume("e1")).state).toBe("succeeded");
    await once(w, "e1");
  });
});
