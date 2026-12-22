// spec/assurance.md "Taking over", "Events", "Export", "Command reuse" and "Known limits", spec/boundary.md "Classes".

import { afterAll, expect, it } from "vitest";
import { TrustedKeys } from "../src/evidence.js";
import { Crash } from "../src/signals.js";
import { SimTool } from "../src/sim.js";
import { digest } from "../src/values.js";
import { prelude } from "./g2-oracle.js";
import { closeAll, world } from "./helpers.js";
import { logged, match, ordersWorld, posts, type OWorld } from "./operations-world.js";

afterAll(closeAll);

function post(w: OWorld, runId: string, invoice = match("INV-1")) {
  return w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m: invoice }, runId });
}

it("a recorded action cancellation lets another run take over a committed claim", async () => {
  const w = await ordersWorld({ language: "0.8" });
  w.faults.arm("after_commit");
  await expect(post(w, "owner")).rejects.toBeInstanceOf(Crash);
  const [ownerAction] = await w.rt.journal.actions("owner");
  expect(ownerAction?.state).toBe("dispatched");
  expect(posts(w.s)).toEqual([]);
  expect((await post(w, "held")).state).toBe("attention_required");
  expect(posts(w.s)).toEqual([]);
  const heldEvents = await w.rt.journal.events("held");
  expect(heldEvents.find((event) => event.type === "operation_held")?.data)
    .toMatchObject({ owner_run: "owner", owner_operation: ownerAction!.operation_key, reason: "not_applied" });
  expect(Object.keys(heldEvents.find((event) => event.type === "operation_held")?.data ?? {}).sort())
    .toEqual(["claim", "owner_operation", "owner_run", "owner_state", "reason"]);
  expect(Object.keys(heldEvents.find((event) => event.type === "operation_reconciled")?.data ?? {}).sort())
    .toEqual(["answer", "claim", "owner_operation", "owner_run"]);

  // Connector adapters have no cancel method. Record a conclusive cancellation at the journal boundary.
  expect(await w.rt.journal.finishAction("owner", undefined, ownerAction!.operation_key, "cancelled", {
    detail: { cancelled: "made-up" },
  }, "dispatched")).toBe("written");
  expect(await w.db.query("select state from outbox where operation_key = $1", [ownerAction!.operation_key])).toEqual([{ state: "done" }]);

  expect((await post(w, "successor")).state).toBe("succeeded");
  const successorEvents = await w.rt.journal.events("successor");
  const takeOver = successorEvents.find((event) => event.type === "operation_taken_over");
  const [successorAction] = await w.rt.journal.actions("successor");
  expect(successorAction!.operation_key).not.toBe(ownerAction!.operation_key);
  expect(takeOver?.data).toMatchObject({ operation: successorAction!.operation_key, previous_run: "owner", previous_operation: ownerAction!.operation_key, why: "cancelled" });
  expect(Object.keys(takeOver?.data ?? {}).sort()).toEqual(["claim", "operation", "params_digest", "previous_operation", "previous_run", "why"]);
  expect(await w.db.query("select owner_run, state from operations")).toEqual([{ owner_run: "successor", state: "confirmed" }]);
  expect(posts(w.s)).toHaveLength(1);
});

it("replay returns the recorded receipt without querying the operations table", async () => {
  const w = await ordersWorld({ language: "0.8" });
  const owner = await post(w, "owner");
  const reused = await post(w, "reused");
  expect(owner).toMatchObject({ state: "succeeded", result: { draft_id: "D-INV-1" } });
  expect(reused).toMatchObject({ state: "succeeded", result: owner.result });
  expect(await w.rt.journal.events("reused")).toContainEqual(expect.objectContaining({ type: "operation_reused" }));
  expect(posts(w.s)).toHaveLength(1);

  const { log, restore } = logged(w.db);
  try {
    expect(await w.rt.replayRun("reused")).toEqual({ status: "complete", value: owner.result });
    expect(log.filter((sql) => /\boperations\b/i.test(sql))).toEqual([]);
  } finally {
    restore();
  }
});

it("operation events carry receipt digests and stay out of a role's watch", async () => {
  const w = await ordersWorld({ language: "0.8" });
  const owner = await post(w, "owner");
  expect(owner).toMatchObject({ state: "succeeded", result: { draft_id: "D-INV-1" } });
  expect((await post(w, "reused")).state).toBe("succeeded");
  expect((await post(w, "conflicted", match("INV-1", "PO-2"))).state).toBe("failed");
  w.s.erp.writeFaults.push("lose_response");
  expect((await post(w, "lost", match("INV-2"))).state).toBe("attention_required");
  const reconciled = await post(w, "reconciled", match("INV-2"));
  expect(reconciled).toMatchObject({ state: "succeeded", result: { draft_id: "D-INV-2" } });

  const keysByEvent = new Map([
    ["operation_confirmed", ["claim", "operation", "receipt_digest"]],
    ["operation_reused", ["claim", "established_by", "owner_operation", "owner_run", "receipt_digest"]],
    ["operation_conflict", ["claim", "claim_params_digest", "owner_operation", "owner_run", "owner_state", "receipt_digest", "run_params_digest"]],
    ["operation_reconciled", ["answer", "claim", "owner_operation", "owner_run", "receipt_digest"]],
  ]);
  for (const [run, type, receipt] of [
    ["owner", "operation_confirmed", owner.result],
    ["reused", "operation_reused", owner.result],
    ["conflicted", "operation_conflict", owner.result],
    ["reconciled", "operation_reconciled", reconciled.result],
  ] as const) {
    const exported = await w.rt.exportJournal(run);
    const event = exported.events.find((entry) => entry.type === type);
    expect(Object.keys(event?.data ?? {}).sort()).toEqual(keysByEvent.get(type));
    expect(event?.data).toMatchObject({ receipt_digest: digest("request", receipt!) });
    const audit = await w.rt.watchRun(run, { audit: true }, { limit: 500 });
    expect(audit.events.find((entry) => entry.type === type)?.class).toBe("S3");
    const watched = await w.rt.watchRun(run, { role: "clerk" }, { limit: 500 });
    expect(watched.as_of.event).toBe(audit.as_of.event);
    expect(watched.events).toContainEqual(expect.objectContaining({ type: "run_accepted" }));
    expect(watched.events.filter((entry) => entry.type.startsWith("operation_"))).toEqual([]);
  }
});

it("a configured effect adapter sends separately in two runs with the same business key", async () => {
  const pay = new SimTool("pay");
  const w = await world(`${prelude()}

workflow Pay() -> Bool
  caps PR
  budget { time: 10m }
{
  effect pay(1) idempotent_by "same"
  true
}
`, { lock: { modules: {} }, tools: [pay], decisions: { keys: new TrustedKeys() } });

  for (const runId of ["one", "two"]) {
    const run = await w.rt.startRun({ pkg: w.pkg, workflow: "Pay", input: {}, runId });
    expect(run).toMatchObject({ state: "succeeded", result: true });
    const events = await w.rt.journal.events(runId);
    expect(events.filter((event) => event.type.startsWith("operation_")).map((event) => event.type)).toEqual(["operation_scope"]);
  }
  expect(pay.executions).toHaveLength(2);
  expect(new Set(pay.executions.map((execution) => execution.operationKey)).size).toBe(2);
  expect(await w.db.query("select claim_key from operations")).toEqual([]);
});
