// The hand-off of a start (spec/runtime.md "Repeating a start"): a run is written in one transaction and then handed
// to a worker. When the hand-off is lost (the process dies, the scheduler fails or its answer is lost), the caller
// repeats the start under the same run id it gave. The run is written once, reserves once, is prepared once, gets one
// driver and applies each external action once; a different request under the same run id is refused
// (`run_id_taken`) and the run is left as it is. `tick` takes over no run that is still `accepted`.

import { afterAll, describe, expect, it } from "vitest";
import { Runtime, type Driver } from "../src/runtime.js";
import { deferred, SimTool } from "../src/sim.js";
import { Violation } from "../src/signals.js";
import { tickPass } from "../src/tick.js";
import type { Value } from "../src/values.js";
import { closeAll, start, UNSIGNED, until, world, type World } from "./helpers.js";
import { acmeModules, lockFor, TWO_COMPONENTS } from "./acme.js";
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

/** One run, written once, with one set of budgets and one lease, whose adapters were called once each. */
async function once(w: World & { tool: SimTool }, runId: string): Promise<void> {
  expect(await count(w, "select count(*) as n from runs where run_id = $1", [runId])).toBe(1);
  expect(await events(w, runId, "run_accepted")).toBe(1);
  expect(await count(w, "select count(*) as n from budgets where run_id = $1", [runId])).toBe(2);
  expect(await events(w, runId, "lease_acquired")).toBe(1);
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
 * Holds each start of `rts` after its look for an existing run, until both have looked: both go on to write. What
 * comes right after the look is the start's first ask for a halt; its later asks (in its transaction) are let through.
 */
function holdAfterLook(rts: Runtime[]): { looked: () => boolean; release: () => void } {
  const gate = deferred<void>();
  let arrived = 0;
  for (const rt of rts) {
    const openHalt = rt.journal.openHalt.bind(rt.journal);
    let first = true;
    rt.journal.openHalt = async (...args: Parameters<typeof openHalt>) => {
      if (first) {
        first = false;
        arrived++;
        await gate.promise;
      }
      return openHalt(...args);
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

  it("of two starts of one run id past their look, one prepares the working copies; the other prepares nothing and is told to repeat", async () => {
    const w = await components();
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    // The first prepare is held, so the second start claims while the first is still preparing.
    const preparing = deferred<void>();
    const prepare = w.workspace.prepare.bind(w.workspace);
    let calls = 0;
    w.workspace.prepare = async (c) => {
      if (calls++ === 0) await preparing.promise;
      return prepare(c);
    };
    const held = holdAfterLook([w.rt, other]);
    const ask = (rt: Runtime) => rt.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws2" }).then((r) => r.state, (e: unknown) => e);
    const both = Promise.all([ask(w.rt), ask(other)]);
    await until(held.looked, "both starts past their look");
    held.release();
    await until(() => calls === 1, "the first prepare");
    // The second start reaches the claim while the first prepares, and is refused before anything is prepared.
    await new Promise((r) => setTimeout(r, 50));
    expect(calls).toBe(1);
    preparing.resolve();
    const outcomes = await both;
    expect(outcomes).toContain("succeeded");
    const refused = outcomes.find((o) => o !== "succeeded");
    expect(refused).toBeInstanceOf(Violation);
    expect((refused as Violation).code).toBe("workspace_busy");
    expect((refused as Violation).message).toContain("being prepared by another start of run ws2");
    expect(w.workspace.prepared).toHaveLength(1);
    expect(await count(w, "select count(*) as n from runs where run_id = $1", ["ws2"])).toBe(1);
    // Repeated, it gets the run.
    expect((await other.startRun({ pkg: w.pkg, workflow: "Change", input: { task: "t" }, runId: "ws2" })).state).toBe("succeeded");
    expect(w.workspace.prepared).toHaveLength(1);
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

  it("is the same request after the run's limits were raised", async () => {
    const w = await follow();
    loseFirstLease(w);
    await expect(start(w, "Follow", "d3")).rejects.toThrow("the connection to the database was lost");
    await w.db.tx((tx) => w.rt.journal.raiseLimits(tx, "d3", { steps: 30 }));
    expect((await start(w, "Follow", "d3")).state).toBe("succeeded");
    expect(w.tool.executions).toHaveLength(1);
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
