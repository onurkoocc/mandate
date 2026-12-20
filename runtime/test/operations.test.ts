// Rule G3 (language 0.8, spec/assurance.md): a keyed connector write is claimed across runs, so a second run with
// the same business intent does not send it again. These tests hold the core of the rule: the claim, the owner's
// confirmation and the take-over as conditional writes, the ownership gate, what a second run does with each claim it
// finds, the events of those paths, and that a run without an operation scheme never reaches `operations`.
//
// Each runs on the store the suite runs on (PGlite, or PostgreSQL with MANDATE_TEST_DATABASE_URL), where two writers
// use two connections. Sends (`posts`, what the gateway was handed) and applications (`erp.postings`, what the ERP
// applied) are counted apart.

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { randomUUID } from "node:crypto";
import { openDb, SCHEMA, type Row } from "../src/db.js";
import { shownPackage, signDecision } from "../src/decisions.js";
import { OPERATION_SCHEME, type RunRow } from "../src/journal.js";
import { Crash } from "../src/signals.js";
import { digest, type Obj, type Value } from "../src/values.js";
import { check, linkedProgram, type Lock } from "@mandate/bridge";
import { reconcileContract } from "../src/connectors.js";
import { verifyExport, type ExportedEvent, type JournalExport, type JournalReport } from "../src/journal-chain.js";
import { buildPackage } from "../src/runtime.js";
import { closeAll, digests, planChecker, until } from "./helpers.js";
import { commenting, finish, planned, run as runPlan, submit } from "./planning.js";
import { SimTool } from "../src/sim.js";
import type { WorkerChecker } from "../src/plan.js";
import { ERP_KEY, ERP_URL, logged, match, ordersSource, ordersWorld, posts, POST, reconciliation, servers, type OWorld } from "./operations-world.js";

afterAll(closeAll);

const byClerk = { authorize: { [POST]: { by: "human" as const, role: "clerk" } } };

function postOne(w: OWorld, runId: string, m: Obj = match("INV-1"), o: Obj = {}): Promise<RunRow> {
  return w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m }, runId, ...o });
}

/** Starts a run, and gives back the crash that stopped its worker. */
async function crashed(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    if (e instanceof Crash) return e.message;
    throw e;
  }
  throw new Error("the run did not crash");
}

async function approve(w: OWorld, runId: string): Promise<RunRow> {
  const signed = signDecision(w.alice!, await w.rt.shown(runId, "wait"), { kind: "approve", member: "alice", at: new Date(w.adapters.clock.now()) });
  return w.rt.decideAction(runId, { sender: "alice", messageId: `m-${runId}-${Date.now()}` }, { signed });
}

async function events(w: OWorld, runId: string): Promise<Array<{ seq: number; type: string; data: Obj }>> {
  return (await w.rt.journal.events(runId)).map((e) => ({ seq: e.seq, type: e.type, data: e.data as Obj }));
}

async function g3(w: OWorld, runId: string): Promise<Array<{ type: string; data: Obj }>> {
  return (await events(w, runId)).filter((e) => e.type.startsWith("operation_")).map(({ type, data }) => ({ type, data }));
}

async function rows(w: OWorld): Promise<Row[]> {
  return w.db.query("select * from operations order by claim_key");
}

async function count(w: OWorld, sql: string, params: unknown[] = []): Promise<number> {
  const [r] = await w.db.query<{ n: unknown }>(sql, params);
  return Number(r?.n);
}

async function hashOf(w: OWorld, runId: string, seq: number): Promise<string> {
  const [r] = await w.db.query<{ hash: string }>("select hash from events where run_id = $1 and seq = $2", [runId, seq]);
  return r!.hash;
}

async function actionOf(w: OWorld, runId: string): Promise<{ operation_key: string; state: string; receipt: Value }> {
  const [a] = await w.rt.journal.actions(runId);
  return a as never;
}

/** The ERP's own record of what it applied for an invoice: the draft it made. */
const draftOf = (w: OWorld, invoice: string): Value => w.s.erp.drafts.get(invoice) as unknown as Value;

describe("a 0.8 run's scheme", () => {
  it("is written with the run and named by operation_scope right after run_accepted; a 0.7 run has neither", async () => {
    const w8 = await ordersWorld({ language: "0.8" });
    await postOne(w8, "r8");
    const [s8] = await w8.db.query<{ operation_scheme: unknown }>("select operation_scheme from runs where run_id = 'r8'");
    expect(s8!.operation_scheme).toBe(OPERATION_SCHEME);
    const e8 = await events(w8, "r8");
    expect(e8.slice(0, 2).map((e) => e.type)).toEqual(["run_accepted", "operation_scope"]);
    expect(e8[1]!.data).toEqual({ scheme: "mandate/operations/0.1" });
    expect(Object.keys((await w8.rt.journal.run("r8")) as unknown as Obj)).not.toContain("operation_scheme");

    const w7 = await ordersWorld({ language: "0.7" });
    expect((await postOne(w7, "r7")).state).toBe("succeeded");
    const [s7] = await w7.db.query<{ operation_scheme: unknown }>("select operation_scheme from runs where run_id = 'r7'");
    expect(s7!.operation_scheme).toBeNull();
    expect(await g3(w7, "r7")).toEqual([]);
    expect(await count(w7, "select count(*) as n from operations")).toBe(0);
  });
});

describe("the owner", () => {
  it("claims, sends once, and confirms its claim in the transaction of its action's confirmation", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const a = await postOne(w, "A");
    expect(a.state).toBe("succeeded");
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    const all = await events(w, "A");
    const types = all.map((e) => e.type);
    // The claim: operation_claimed, then action_prepared, in one transaction; the confirmation right after action_confirmed.
    expect(types.indexOf("action_prepared")).toBe(types.indexOf("operation_claimed") + 1);
    expect(types.indexOf("operation_confirmed")).toBe(types.indexOf("action_confirmed") + 1);
    const action = await actionOf(w, "A");
    const claimed = all.find((e) => e.type === "operation_claimed")!;
    expect(claimed.data).toMatchObject({ operation: action.operation_key, effect: POST });
    expect(Object.keys(claimed.data).sort()).toEqual(["claim", "destination", "effect", "operation", "params_digest"]);
    const confirmed = all.find((e) => e.type === "operation_confirmed")!;
    expect(confirmed.data).toEqual({ claim: claimed.data["claim"], operation: action.operation_key, receipt_digest: digest("request", action.receipt) });
    // action_confirmed keeps the payload of 0.7.
    expect(all.find((e) => e.type === "action_confirmed")!.data).toEqual({ operation: action.operation_key });
    const [row] = await rows(w);
    expect(row).toMatchObject({
      claim_key: claimed.data["claim"],
      owner_run: "A",
      owner_operation: action.operation_key,
      state: "confirmed",
      receipt: action.receipt,
      receipt_digest: digest("request", action.receipt),
      confirmed_run: "A",
      confirmed_hash: await hashOf(w, "A", confirmed.seq),
    });
    expect(Number(row!["confirmed_seq"])).toBe(confirmed.seq);
  });

  it("does not claim a second time when its worker died right after the claim: the resume finds its own action", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_operation", (i) => i.kind === "claim");
    expect(await crashed(postOne(w, "A"))).toContain("after_operation");
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect((await g3(w, "A")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose worker died right after its confirmation does not confirm again on resume", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_operation", (i) => i.kind === "confirm");
    expect(await crashed(postOne(w, "A"))).toContain("after_operation");
    expect((await rows(w))[0]).toMatchObject({ state: "confirmed", owner_run: "A" });
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect((await g3(w, "A")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    const c = await w.rt.replayRun("A");
    expect(c.status).toBe("complete");
  });

  it("whose worker died after the server applied its write confirms by its own reconciliation, once", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_execute");
    await crashed(postOne(w, "A"));
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    expect((await g3(w, "A")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect((await rows(w))[0]).toMatchObject({ state: "confirmed", owner_run: "A" });
  });

  // The host changes, in place and in what it holds, the connector's declaration and the lock's URL.
  const moveUrl = (v: unknown): void => {
    if (v === null || typeof v !== "object") return;
    const o = v as Record<string, unknown>;
    for (const k of Object.keys(o)) {
      if (o[k] === ERP_URL) o[k] = `${ERP_URL}/`;
      else moveUrl(o[k]);
    }
  };
  type Held = { program: unknown; lock: unknown };
  const handed: Array<[string, (w: OWorld) => Promise<Held>]> = [
    ["the object it handed over", async (w) => w.pkg],
    ["the package storedPackage gave it", (w) => w.rt.storedPackage(w.pkg.hash)],
    ["the program and lock packageOf gave it", (w) => w.rt.packageOf(w.pkg.hash)],
  ];
  for (const [what, held] of handed) {
    it(`runs from the package it was started with: a host that changes the connector's URL in ${what} after the crash changes neither the claim nor the send`, async () => {
      const w = await ordersWorld({ language: "0.8" });
      w.faults.arm("after_execute");
      await crashed(postOne(w, "A"));
      const claim = (await rows(w))[0]!["claim_key"];
      // The same server answers at the new URL too.
      const server = w.s.transport;
      w.adapters.connectors = { fetch: (gateway: { spec: { host: string } }) => { const inner = server.fetch(gateway); return (url: string, init: never) => inner(url.replace(/\/mcp\/$/, "/mcp"), init); } } as never;
      const mine = await held(w);
      moveUrl(mine.program);
      moveUrl(mine.lock);
      expect(JSON.stringify(mine)).toContain(`${ERP_URL}/`);
      expect((await w.rt.resume("A")).state).toBe("succeeded");
      expect(posts(w.s)).toHaveLength(1);
      expect(w.s.erp.postings).toBe(1);
      expect((await rows(w)).map((r) => r["claim_key"])).toEqual([claim]);
    });
  }

  // The runtime hands the package's own parts to code the host supplies (here the door of the attention facts, which a
  // host may stand another in for; the amendment checker is the same kind of boundary). What it keeps cannot change
  // the package a run runs from: the runtime's copy is frozen.
  it("runs from the package it was started with: what a host's door keeps of the package cannot be changed, and a resume makes one claim and one send", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const kept: unknown[] = [];
    const door = w.rt.attentionFacts;
    w.rt.attentionFacts = (input) => {
      kept.push(input);
      return door(input);
    };
    w.faults.arm("after_execute");
    await crashed(postOne(w, "A"));
    const claim = (await rows(w))[0]!["claim_key"];
    const server = w.s.transport;
    w.adapters.connectors = { fetch: (gateway: { spec: { host: string } }) => { const inner = server.fetch(gateway); return (url: string, init: never) => inner(url.replace(/\/mcp\/$/, "/mcp"), init); } } as never;
    expect(kept.length).toBeGreaterThan(0);
    // Changing it either throws or has no effect.
    for (const input of kept) {
      try {
        moveUrl(input);
      } catch {
        // a frozen object refuses the change
      }
    }
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    expect((await rows(w)).map((r) => r["claim_key"])).toEqual([claim]);
  });

  it("reads the options of a start as the caller gave them: a setting the options object has from its prototype still holds", async () => {
    const w = await ordersWorld({ language: "0.8" });
    class Given {
      pkg = w.pkg;
      workflow = "PostOne";
      input = { m: match("INV-1") };
      runId = "A";
      get mode(): "read_only" {
        return "read_only";
      }
      get tenant(): string {
        return "acme";
      }
    }
    const a = await w.rt.startRun(new Given());
    expect(a.state).toBe("succeeded");
    expect(a.manifest).toMatchObject({ mode: "read_only", tenant: "acme" });
    expect(posts(w.s)).toHaveLength(0);
    expect(await rows(w)).toEqual([]);
  });

  it("stores the package an envelope approval verified: an edit of the object right after the call stores no bytes under a hash they do not match", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const before = JSON.stringify(w.pkg.lock);
    const signed = signDecision(w.alice!, shownPackage(w.pkg.hash, "owner"), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) });
    const approving = w.rt.approveEnvelope(w.pkg, signed);
    moveUrl(w.pkg.lock);
    await approving;
    const [stored] = await w.db.query<{ lock: unknown }>("select lock from packages where package_hash = $1", [w.pkg.hash]);
    expect(stored!.lock).toEqual(JSON.parse(before));
  });

  it("keeps the package of a repeated start as the first start verified it: an object that no longer matches its hash is refused and replaces nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_execute");
    await crashed(postOne(w, "A"));
    const changed = structuredClone(w.pkg);
    (changed.lock.connectors as Record<string, { url: string }>)[ERP_KEY]!.url = `${ERP_URL}/`;
    await expect(w.rt.startRun({ pkg: changed, workflow: "PostOne", input: { m: match("INV-1") }, runId: "A" })).rejects.toMatchObject({ code: "package_hash_mismatch" });
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });
});

describe("a second run", () => {
  it("whose claim is confirmed with equal arguments uses the receipt: no send, a reuse command, and the owner's event as established_by", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const a = await postOne(w, "A");
    const c = await postOne(w, "C");
    expect(c.state).toBe("succeeded");
    expect(c.result).toEqual(a.result);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    expect(await w.rt.journal.actions("C")).toEqual([]);
    const ownerConfirmed = (await events(w, "A")).find((e) => e.type === "operation_confirmed")!;
    const established = { run: "A", seq: ownerConfirmed.seq, hash: await hashOf(w, "A", ownerConfirmed.seq) };
    const claim = ownerConfirmed.data["claim"] as string;
    const ownerOp = (await actionOf(w, "A")).operation_key;
    expect(await g3(w, "C")).toEqual([
      { type: "operation_scope", data: { scheme: OPERATION_SCHEME } },
      { type: "operation_reused", data: { claim, owner_run: "A", owner_operation: ownerOp, receipt_digest: ownerConfirmed.data["receipt_digest"], established_by: established } },
    ]);
    // The reuse command: its kind, its request's digest, no reservation and no cost, and its place around the event.
    const node = "/defs/PostOne/body";
    const id = (await w.db.query<{ command_id: string }>("select command_id from commands where run_id = 'C' and kind = 'reuse'"))[0]!.command_id;
    expect(id.endsWith("/reuse")).toBe(true);
    expect(id.startsWith(node)).toBe(true);
    const cmd = (await w.rt.journal.command("C", id))!;
    const paramsDigest = (await events(w, "A")).find((e) => e.type === "operation_claimed")!.data["params_digest"] as string;
    const [stored] = await w.db.query<{ cost: Value; inside: Value }>("select cost, inside from commands where run_id = 'C' and command_id = $1", [id]);
    expect(stored).toEqual({ cost: {}, inside: null });
    expect(cmd).toMatchObject({ kind: "reuse", state: "succeeded", request_digest: digest("request", { kind: "reuse", request: { claim, params_digest: paramsDigest } }) });
    expect(cmd.result).toEqual({ receipt: a.result, owner_run: "A", owner_operation: ownerOp, established_by: established });
    const order = (await events(w, "C")).filter((e) => ["command_dispatched", "command_completed", "operation_reused"].includes(e.type) && (e.data["command"] === id || e.type === "operation_reused"));
    expect(order.map((e) => e.type)).toEqual(["command_dispatched", "operation_reused", "command_completed"]);
    expect(order[0]!.data).toEqual({ command: id, kind: "reuse", reserved: {} });
    expect(order[2]!.data).toEqual({ command: id, ok: true, cost: {} });
    expect(await count(w, "select count(*) as n from reservations where run_id = 'C' and command_id = $1", [id])).toBe(0);
    // The prepare command comes before the reuse command, and a replay reads the receipt from the command, with no row.
    const cmds = (await events(w, "C")).filter((e) => e.type === "command_dispatched").map((e) => e.data["command"] as string);
    expect(cmds.findIndex((x) => x.endsWith("/prepare"))).toBeLessThan(cmds.indexOf(id));
    // A second arrival at the recorded reuse command, as a gate path would arrive, writes nothing and gives its receipt.
    const again = { key: claim, tenant: "made-up", destination: "made-up", paramsDigest, effect: POST, node: id.slice(0, -"/reuse".length), fits: () => true, above: async () => false, contract: undefined, contractOf: async () => undefined, ask: async () => ({ unknown: "made-up" }) };
    const n = (await events(w, "C")).length;
    const { fence } = await w.rt.journal.run("C");
    expect(await w.rt.journal.claim("C", fence, again, { operationKey: "made-up", commandId: "made-up", effect: POST, actionDigest: "made-up", params: [], retryClass: "reconcilable" } as never)).toEqual({ step: "reuse", receipt: a.result });
    expect((await events(w, "C")).length).toBe(n);
    expect((await w.rt.journal.command("C", id))!.state).toBe("succeeded");
    await w.db.query("delete from operations");
    expect(await w.rt.replayRun("C")).toEqual({ status: "complete", value: a.result });
  });

  it("whose claim is confirmed with other arguments fails with idempotency_conflict, recorded before it is thrown, and its replay throws it again", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A");
    const b = await postOne(w, "B", match("INV-1", "PO-2"));
    expect(b.state).toBe("failed");
    const err = b.error as { $tag: string; $args: [string, Obj] };
    expect(err.$tag).toBe("Rejected");
    expect(err.$args[0]).toBe("idempotency_conflict");
    const aClaim = (await events(w, "A")).find((e) => e.type === "operation_claimed")!.data;
    const ownerOp = (await actionOf(w, "A")).operation_key;
    expect(Object.keys(err.$args[1]).sort()).toEqual(["claim", "claim_params_digest", "owner_operation", "owner_run", "run_params_digest"]);
    expect(err.$args[1]).toMatchObject({ claim: aClaim["claim"], owner_run: "A", owner_operation: ownerOp, claim_params_digest: aClaim["params_digest"] });
    expect(err.$args[1]["run_params_digest"]).not.toBe(aClaim["params_digest"]);
    const [conflict] = (await g3(w, "B")).filter((e) => e.type === "operation_conflict");
    expect(conflict!.data).toEqual({ ...err.$args[1], owner_state: "confirmed", receipt_digest: (await rows(w))[0]!["receipt_digest"] });
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    expect(await w.rt.replayRun("B")).toEqual({ status: "failed", error: b.error });
    // A second arrival at the recorded conflict writes nothing and gives the same fault.
    const id = (await w.db.query<{ command_id: string }>("select command_id from commands where run_id = 'B' and kind = 'reuse'"))[0]!.command_id;
    const again = { key: aClaim["claim"] as string, tenant: "made-up", destination: "made-up", paramsDigest: err.$args[1]["run_params_digest"] as string, effect: POST, node: id.slice(0, -"/reuse".length), fits: () => true, above: async () => false, contract: undefined, contractOf: async () => undefined, ask: async () => ({ unknown: "made-up" }) };
    const n = (await events(w, "B")).length;
    const step = await w.rt.journal.claim("B", (await w.rt.journal.run("B")).fence, again, {} as never);
    expect(step.step).toBe("conflict");
    expect((step as unknown as { error: { tag: string; args: Value[] } }).error).toMatchObject({ tag: "Rejected", args: ["idempotency_conflict", err.$args[1]] });
    expect((await events(w, "B")).length).toBe(n);
  });

  it("whose claim is confirmed with a receipt the call's tool does not hold stops: operation_held (receipt_incompatible)", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A");
    // Another package's tool, or a schema pinned again, gave a receipt this one does not hold.
    await w.db.query(`update operations set receipt = '{"draft_id": 7}'::jsonb`);
    const b = await postOne(w, "B");
    expect(b.state).toBe("attention_required");
    const held = (await g3(w, "B")).filter((e) => e.type === "operation_held");
    expect(held).toHaveLength(1);
    expect(held[0]!.data).toMatchObject({ owner_run: "A", owner_state: "confirmed", reason: "receipt_incompatible" });
    expect(b.attention).toEqual({ operation_held: held[0]!.data });
    expect(posts(w.s)).toHaveLength(1);
  });

  it("while the owner waits for a person (no outbox row) stops with owner_active, and once the owner has sent it uses the receipt", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A", match("INV-1"), byClerk)).state).toBe("waiting");
    const b = await postOne(w, "B");
    expect(b.state).toBe("attention_required");
    const ownerOp = (await actionOf(w, "A")).operation_key;
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_operation: ownerOp, owner_state: "prepared", reason: "owner_active" });
    expect(posts(w.s)).toHaveLength(0);
    expect(await count(w, "select count(*) as n from operations")).toBe(1);
    expect((await approve(w, "A")).state).toBe("succeeded");
    // Every resume of a held run is a new evaluation.
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_held", "operation_reused"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose owner never sent and has ended takes the claim over (never_committed) and sends its own key once", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A", match("INV-1"), byClerk)).state).toBe("waiting");
    expect((await w.rt.cancelRun("A")).state).toBe("cancelled");
    const op1 = (await actionOf(w, "A")).operation_key;
    const b = await postOne(w, "B");
    expect(b.state).toBe("succeeded");
    const op2 = (await actionOf(w, "B")).operation_key;
    const taken = (await g3(w, "B")).find((e) => e.type === "operation_taken_over")!;
    expect(taken.data).toMatchObject({ previous_run: "A", previous_operation: op1, why: "never_committed", operation: op2 });
    const types = (await events(w, "B")).map((e) => e.type);
    expect(types.indexOf("action_prepared")).toBe(types.indexOf("operation_taken_over") + 1);
    expect((await rows(w))[0]).toMatchObject({ owner_run: "B", owner_operation: op2, effect: POST, state: "confirmed", confirmed_run: "B" });
    expect(posts(w.s)).toHaveLength(1);
    expect((posts(w.s)[0] as Obj)["key"]).toBe(op2);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose owner's write was refused (rejected) takes the claim over and sends once; the owner sends nothing more", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.before = (sent, erp) => {
      if (sent.tool !== "post_draft_invoice") return;
      erp.errorCode = -32602;
      erp.faults.push("jsonrpc_error");
      w.s.before = undefined;
    };
    const a = await postOne(w, "A");
    expect(a.state).toBe("failed");
    expect((await actionOf(w, "A")).state).toBe("rejected");
    const b = await postOne(w, "B");
    expect(b.state).toBe("succeeded");
    expect((await g3(w, "B")).find((e) => e.type === "operation_taken_over")!.data).toMatchObject({ previous_run: "A", why: "rejected" });
    expect(posts(w.s)).toHaveLength(2);
    expect(w.s.erp.postings).toBe(1);
    // The owner's own reconciliation of its rejected action asks nothing and writes nothing (spec/assurance.md).
    const n = (await events(w, "A")).length;
    const op = (await actionOf(w, "A")).operation_key;
    await w.rt.reconcileAction("A", op, await reconciliation(w, w.alice!, "A", op));
    expect((await events(w, "A")).length).toBe(n);
    expect(w.s.sent.filter((s) => s.tool === "find_draft_invoice")).toEqual([]);
    expect(posts(w.s)).toHaveLength(2);
  });

  it("three at once after a refused owner: one take-over, one send of the new key, one application", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.before = (sent, erp) => {
      if (sent.tool !== "post_draft_invoice") return;
      erp.errorCode = -32602;
      erp.faults.push("jsonrpc_error");
      w.s.before = undefined;
    };
    expect((await postOne(w, "A")).state).toBe("failed");
    const runs = await Promise.all(["B", "C", "D"].map((id) => postOne(w, id)));
    const takeOvers = (await Promise.all(["B", "C", "D"].map((id) => g3(w, id)))).flat().filter((e) => e.type === "operation_taken_over");
    expect(takeOvers).toHaveLength(1);
    expect(posts(w.s)).toHaveLength(2);
    expect(w.s.erp.postings).toBe(1);
    // A run that met the new owner before it sent holds (owner_active); resumed, it uses the receipt.
    for (const r of runs) {
      if (r.state === "succeeded") continue;
      expect((r.attention as Obj)["operation_held"]).toMatchObject({ reason: "owner_active" });
      expect((await w.rt.resume(r.run_id)).state).toBe("succeeded");
    }
    expect(posts(w.s)).toHaveLength(2);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose cancel was requested ends cancelled without looking at the claim", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A");
    w.faults.arm("after_record", (i) => i.kind === "prepare");
    await crashed(postOne(w, "B"));
    await w.rt.cancelRun("B");
    expect((await w.rt.resume("B")).state).toBe("cancelled");
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope"]);
    expect(await count(w, "select count(*) as n from commands where run_id = 'B' and kind = 'reuse'")).toBe(0);
  });

  it("whose worker died after each step does not record the step again on resume", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A");
    w.faults.arm("after_operation", (i) => i.kind === "reuse");
    await crashed(postOne(w, "C"));
    expect((await w.rt.resume("C")).state).toBe("succeeded");
    expect((await g3(w, "C")).map((e) => e.type)).toEqual(["operation_scope", "operation_reused"]);
    w.faults.arm("after_operation", (i) => i.kind === "conflict");
    await crashed(postOne(w, "D", match("INV-1", "PO-2")));
    expect((await w.rt.resume("D")).state).toBe("failed");
    expect((await g3(w, "D")).map((e) => e.type)).toEqual(["operation_scope", "operation_conflict"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose worker died right after its take-over does not take over again on resume, and sends once", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A", match("INV-1"), byClerk);
    await w.rt.cancelRun("A");
    w.faults.arm("after_operation", (i) => i.kind === "take_over");
    await crashed(postOne(w, "B"));
    expect((await rows(w))[0]).toMatchObject({ owner_run: "B", state: "claimed" });
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_taken_over", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("held at the hold point and resumed is evaluated anew: one more hold, after the new run_running", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A", match("INV-1"), byClerk);
    w.faults.arm("after_operation", (i) => i.kind === "hold");
    await crashed(postOne(w, "B"));
    expect((await w.rt.resume("B")).state).toBe("attention_required");
    const all = (await events(w, "B")).map((e) => e.type);
    expect(all.filter((t) => t === "operation_held")).toHaveLength(2);
    expect(all.lastIndexOf("operation_held")).toBeGreaterThan(all.lastIndexOf("run_running"));
    expect(posts(w.s)).toHaveLength(0);
  });
});

describe("two runs at once", () => {
  it("started together claim one row: one claim, one send, one application", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const [a, b] = await Promise.all([postOne(w, "A"), postOne(w, "B")]);
    expect(await count(w, "select count(*) as n from operations")).toBe(1);
    const claims = [...(await g3(w, "A")), ...(await g3(w, "B"))].filter((e) => e.type === "operation_claimed");
    expect(claims).toHaveLength(1);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
    expect([a.state, b.state]).toContain("succeeded");
  });

  it("with the owner held right after its claim: the second holds (owner_active); released, the owner sends once and the second uses it", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const held = w.faults.barrier("after_operation", (i) => i.kind === "claim");
    const a = postOne(w, "A");
    await held.reached;
    const b = await postOne(w, "B");
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", reason: "owner_active" });
    held.release();
    expect((await a).state).toBe("succeeded");
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("with the owner's write applied and not yet recorded: the second asks the owner's key, confirms the claim and uses the receipt; the owner then writes no operation_confirmed", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const held = w.faults.barrier("after_execute");
    const a = postOne(w, "A");
    await held.reached;
    const b = await postOne(w, "B");
    expect(b.state).toBe("succeeded");
    const ownerOp = (await actionOf(w, "A")).operation_key;
    const reconciled = (await events(w, "B")).find((e) => e.type === "operation_reconciled")!;
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
    expect(Object.keys(reconciled.data).sort()).toEqual(["answer", "claim", "owner_operation", "owner_run", "receipt_digest"]);
    expect(reconciled.data).toMatchObject({ owner_run: "A", owner_operation: ownerOp, answer: "applied", receipt_digest: digest("request", b.result as Value) });
    expect((await g3(w, "B"))[2]!.data["established_by"]).toEqual({ run: "B", seq: reconciled.seq, hash: await hashOf(w, "B", reconciled.seq) });
    expect(await rows(w)).toMatchObject([{ state: "confirmed", confirmed_run: "B", confirmed_seq: reconciled.seq }]);
    held.release();
    expect((await a).state).toBe("succeeded");
    expect((await g3(w, "A")).map((e) => e.type)).not.toContain("operation_confirmed");
    expect(await rows(w)).toMatchObject([{ confirmed_run: "B", confirmed_seq: reconciled.seq }]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("with the owner held after its commit, before it sent: the second asks, gets not_applied and holds; the owner sends once and the second then uses its receipt", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const held = w.faults.barrier("after_commit");
    const a = postOne(w, "A");
    await held.reached;
    const b = await postOne(w, "B");
    expect(b.state).toBe("attention_required");
    expect((await g3(w, "B")).map((e) => [e.type, e.data["answer"] ?? e.data["reason"] ?? null])).toEqual([
      ["operation_scope", null],
      ["operation_reconciled", "not_applied"],
      ["operation_held", "not_applied"],
    ]);
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "dispatched", reason: "not_applied" });
    expect(posts(w.s)).toHaveLength(0);
    held.release();
    expect((await a).state).toBe("succeeded");
    const b2 = await w.rt.resume("B");
    expect(b2.state).toBe("succeeded");
    const confirmed = (await events(w, "A")).find((e) => e.type === "operation_confirmed")!;
    expect((await g3(w, "B")).at(-1)!.data["established_by"]).toEqual({ run: "A", seq: confirmed.seq, hash: await hashOf(w, "A", confirmed.seq) });
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });
});

/** The requests of the ERP's reconcile tool: each query of an operation key. */
const finds = (w: OWorld): Value[] => w.s.sent.filter((x) => x.tool === "find_draft_invoice").map((x) => x.arguments!);

describe("another run's query", () => {
  it("of an owner whose response was lost, with equal arguments: applied, the claim confirmed, the receipt used, one application", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    const a = await postOne(w, "A");
    expect(a.state).toBe("attention_required");
    expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
    const b = await postOne(w, "B");
    expect(b.state).toBe("succeeded");
    const ownerOp = (await actionOf(w, "A")).operation_key;
    expect(finds(w)).toEqual([{ key: ownerOp }]);
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("of an owner whose response was lost, with other arguments: applied, then operation_conflict and the claim's conflict, thrown again by the replay", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    const b = await postOne(w, "B", match("INV-1", "PO-2"));
    expect(b.state).toBe("failed");
    expect(b.error).toMatchObject({ $tag: "Rejected", $args: ["idempotency_conflict", { owner_run: "A" }] });
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_reconciled", "operation_conflict"]);
    const reuse = (await w.db.query<{ state: string }>("select state from commands where run_id = 'B' and kind = 'reuse'"))[0];
    expect(reuse).toEqual({ state: "failed" });
    expect(await w.rt.replayRun("B")).toEqual({ status: "failed", error: b.error });
    expect(w.s.erp.postings).toBe(1);
  });

  it("A, B, C: B confirms by its query, C uses the receipt with B's event as established_by; A later adopts it, the row unchanged and nothing sent", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    expect((await postOne(w, "B")).state).toBe("succeeded");
    const reconciled = (await events(w, "B")).find((e) => e.type === "operation_reconciled")!;
    const c = await postOne(w, "C");
    expect(c.state).toBe("succeeded");
    expect(finds(w)).toHaveLength(1);
    expect((await g3(w, "C")).map((e) => e.type)).toEqual(["operation_scope", "operation_reused"]);
    expect((await g3(w, "C"))[1]!.data["established_by"]).toEqual({ run: "B", seq: reconciled.seq, hash: await hashOf(w, "B", reconciled.seq) });
    // C's replay reads the receipt from its reuse command, with A still waiting for a person and no row.
    const row = await rows(w);
    const saved = await w.db.query("select * from operations");
    await w.db.query("delete from operations");
    expect(await w.rt.replayRun("C")).toEqual({ status: "complete", value: c.result });
    expect(saved).toHaveLength(1);
    await w.db.query("insert into operations select * from json_populate_record(null::operations, $1::json)", [JSON.stringify(saved[0])]);
    // A, resumed, adopts the confirmed claim of its own key: no query of its own sends anything, the row is unchanged.
    const a = await w.rt.resume("A");
    expect(a.state).toBe("succeeded");
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    expect((await g3(w, "A")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_reused"]);
    expect(await rows(w)).toEqual(row);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose worker died right after the confirming answer does not ask again on resume: it uses the receipt", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    w.faults.arm("after_operation", (i) => i.kind === "reconcile");
    await crashed(postOne(w, "B"));
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_reconciled"]);
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
    expect(finds(w)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("not applied, with a crash at the hold: the answer and the hold are there together; the resume asks once more and holds once more, after the new run_running", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const held = w.faults.barrier("after_commit");
    const a = postOne(w, "A");
    await held.reached;
    w.faults.arm("after_operation", (i) => i.kind === "hold");
    await crashed(postOne(w, "B"));
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_reconciled", "operation_held"]);
    const before = (await events(w, "B")).length;
    expect((await w.rt.resume("B")).state).toBe("attention_required");
    const after = (await events(w, "B")).slice(before).map((e) => e.type);
    expect(after.indexOf("run_running")).toBeLessThan(after.indexOf("operation_reconciled"));
    expect(after.filter((x) => x.startsWith("operation_"))).toEqual(["operation_reconciled", "operation_held"]);
    expect(finds(w)).toHaveLength(2);
    expect(posts(w.s)).toHaveLength(0);
    held.release();
    expect((await a).state).toBe("succeeded");
    expect(w.s.erp.postings).toBe(1);
  });

  it("answered after the owner lost the claim to a take-over is stale: it writes nothing, and the call holds on the new owner (owner_active)", async () => {
    const w = await ordersWorld({ language: "0.8" });
    let letA!: () => void;
    let letC!: () => void;
    const aGate = new Promise<void>((r) => (letA = r));
    const cGate = new Promise<void>((r) => (letC = r));
    const asked = { a: false, c: false };
    w.s.before = async (sent, erp) => {
      if (sent.tool === "post_draft_invoice" && !asked.a) {
        asked.a = true;
        await aGate;
        erp.errorCode = -32602;
        erp.faults.push("jsonrpc_error");
      } else if (sent.tool === "find_draft_invoice" && !asked.c) {
        asked.c = true;
        await cGate;
        // The server answers applied for the owner's key, as if it had applied it: the answer must prove nothing.
        erp.byKey.set((sent.arguments as Obj)["key"] as string, { draft_id: "D-INV-1" } as never);
      }
    };
    const a = postOne(w, "A");
    await until(() => asked.a, "A's request");
    const c = postOne(w, "C");
    await until(() => asked.c, "C's query");
    letA();
    expect((await a).state).toBe("failed");
    const takeOver = w.faults.barrier("after_operation", (i) => i.kind === "take_over");
    const b = postOne(w, "B");
    await takeOver.reached;
    letC();
    const cr = await c;
    expect(cr.state).toBe("attention_required");
    const op1 = (await actionOf(w, "A")).operation_key;
    const op2 = (await actionOf(w, "B")).operation_key;
    expect((cr.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "B", owner_operation: op2, reason: "owner_active" });
    expect((await g3(w, "C")).map((e) => e.type)).toEqual(["operation_scope", "operation_held"]);
    expect(await rows(w)).toMatchObject([{ state: "claimed", owner_operation: op2 }]);
    expect(op1).not.toBe(op2);
    takeOver.release();
    expect((await b).state).toBe("succeeded");
    expect((await w.rt.resume("C")).state).toBe("succeeded");
    expect((await g3(w, "C")).map((e) => e.type)).not.toContain("operation_reconciled");
    expect(posts(w.s)).toHaveLength(2);
  });

  it("while the run's cancel is requested writes nothing at step 3: the run ends cancelled", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    let letC!: () => void;
    const cGate = new Promise<void>((r) => (letC = r));
    let asking = false;
    w.s.before = async (sent) => {
      if (sent.tool !== "find_draft_invoice") return;
      asking = true;
      await cGate;
    };
    const c = postOne(w, "C");
    await until(() => asking, "C's query");
    await w.rt.cancelRun("C");
    letC();
    expect((await c).state).toBe("cancelled");
    expect((await g3(w, "C")).map((e) => e.type)).toEqual(["operation_scope"]);
    expect(await rows(w)).toMatchObject([{ state: "claimed" }]);
  });

  it("whose lease was taken between the read and the answer writes nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    let letC!: () => void;
    const cGate = new Promise<void>((r) => (letC = r));
    let asking = false;
    w.s.before = async (sent) => {
      if (sent.tool !== "find_draft_invoice") return;
      asking = true;
      await cGate;
    };
    const c = postOne(w, "C");
    await until(() => asking, "C's query");
    const { fence } = await w.rt.journal.acquire("C");
    letC();
    // The worker that lost the lease stops without writing; the run is the new holder's.
    await c;
    expect((await w.rt.journal.run("C")).fence).toBe(fence);
    expect((await g3(w, "C")).map((e) => e.type)).toEqual(["operation_scope"]);
    expect(await rows(w)).toMatchObject([{ state: "claimed" }]);
  });

  it("is not made when the two runs' contracts differ: an idempotent write of the same tool holds not_reconcilable and asks nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    const src = ordersSource("0.8").replace("    retry_class reconcilable\n    reconcile by find_draft_invoice", "    retry_class idempotent");
    const r = check(src, "mdt");
    const pkg = buildPackage(r.program!, w.pkg.lock, undefined, undefined);
    const b = await w.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
    expect(b.state).toBe("attention_required");
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "unknown_outcome", reason: "not_reconcilable" });
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_held"]);
    expect(finds(w)).toHaveLength(0);
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe("the check of old actions", () => {
  it("holds a 0.8 run while a run without a scheme has an action of the effect that can still send; once that settles, the resume claims and sends", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const old = buildPackage(check(ordersSource("0.7"), "mdt").program!, w.pkg.lock, undefined, undefined);
    w.s.erp.writeFaults.push("lose_response");
    await w.rt.startRun({ pkg: old, workflow: "PostOne", input: { m: match("INV-1") }, runId: "old" });
    const oldOp = (await actionOf(w, "old")).operation_key;
    const b = await postOne(w, "B", match("INV-2"));
    expect(b.state).toBe("attention_required");
    expect((b.attention as Obj)["operation_held"]).toEqual({ claim: expect.any(String), owner_run: "old", owner_operation: oldOp, owner_state: "unknown_outcome", reason: "legacy_open" });
    expect(await rows(w)).toEqual([]);
    expect(posts(w.s)).toHaveLength(1);
    // A resume while it is still open holds again.
    expect((await w.rt.resume("B")).state).toBe("attention_required");
    expect((await w.rt.reconcileAction("old", oldOp, await reconciliation(w, w.alice!, "old", oldOp))).state).toBe("succeeded");
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_held", "operation_held", "operation_claimed", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(2);
  });
});

describe("a 0.8 run's own reconciliation", () => {
  /** A person's signed reconciliation of run `runId`'s action. */
  const reconcile = async (w: OWorld, runId: string): Promise<RunRow> => {
    const op = (await actionOf(w, runId)).operation_key;
    return w.rt.reconcileAction(runId, op, await reconciliation(w, w.alice!, runId, op));
  };

  it("asks nothing and writes nothing, not even the decision, for an action that is not unknown_outcome: dispatched, confirmed, rejected, waiting for a person", async () => {
    const w = await ordersWorld({ language: "0.8" });
    // Dispatched, with the server's answer not yet recorded: the worker's own answer is the one written.
    const held = w.faults.barrier("after_execute");
    const a = postOne(w, "A");
    await held.reached;
    const n = (await events(w, "A")).length;
    expect((await reconcile(w, "A")).state).toBe("running");
    expect((await events(w, "A")).length).toBe(n);
    expect(finds(w)).toHaveLength(0);
    held.release();
    expect((await a).state).toBe("succeeded");
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    // Confirmed, in a run that has ended.
    const m = (await events(w, "A")).length;
    expect((await reconcile(w, "A")).state).toBe("succeeded");
    expect((await events(w, "A")).length).toBe(m);
    // Rejected.
    w.s.before = (sent, erp) => {
      if (sent.tool !== "post_draft_invoice") return;
      erp.errorCode = -32602;
      erp.faults.push("jsonrpc_error");
      w.s.before = undefined;
    };
    expect((await postOne(w, "R", match("INV-2"))).state).toBe("failed");
    const r = (await events(w, "R")).length;
    expect((await reconcile(w, "R")).state).toBe("failed");
    expect((await events(w, "R")).length).toBe(r);
    // Prepared, waiting for a person.
    const p = await postOne(w, "P", match("INV-3"), byClerk);
    expect((await actionOf(w, "P")).state).toBe("prepared");
    const q = (await events(w, "P")).length;
    expect((await reconcile(w, "P")).state).toBe(p.state);
    expect((await events(w, "P")).length).toBe(q);
    expect(finds(w)).toHaveLength(0);
    expect(w.s.erp.postings).toBe(1);
  });

  it("answered after the action settled another way writes nothing more than the decision: the answer is stale and nothing is driven", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    let letA!: () => void;
    const aGate = new Promise<void>((r) => (letA = r));
    let asking = false;
    w.s.before = async (sent) => {
      if (sent.tool !== "find_draft_invoice" || asking) return;
      asking = true;
      await aGate;
    };
    const r = reconcile(w, "A");
    await until(() => asking, "A's own query");
    // Meanwhile B confirms the claim by its query, and A, resumed, adopts it.
    expect((await postOne(w, "B")).state).toBe("succeeded");
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    const n = (await events(w, "A")).length;
    letA();
    expect((await r).state).toBe("succeeded");
    expect((await events(w, "A")).length).toBe(n);
    expect((await events(w, "A")).filter((e) => e.type === "reconcile_requested")).toHaveLength(1);
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose late not_applied comes after another run confirmed the claim: the commit's gate adopts the receipt, nothing is sent and no operation_confirmed is written", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    let letA!: () => void;
    const aGate = new Promise<void>((r) => (letA = r));
    let asking = false;
    w.s.before = async (sent, erp) => {
      if (sent.tool !== "find_draft_invoice" || asking) return;
      asking = true;
      await aGate;
      // The answer to A's own query comes late and says not applied.
      erp.byKey.delete((sent.arguments as Obj)["key"] as string);
    };
    const r = reconcile(w, "A");
    await until(() => asking, "A's own query");
    expect((await postOne(w, "B")).state).toBe("succeeded");
    const before = (await events(w, "A")).length;
    letA();
    const a = await r;
    expect(a.state).toBe("succeeded");
    const after = (await events(w, "A")).slice(before).map((e) => e.type);
    expect(after).toContain("action_prepared");
    expect(after).toContain("action_confirmed");
    expect(after).toContain("operation_reused");
    expect(after).not.toContain("operation_confirmed");
    expect(after).not.toContain("action_committed");
    expect(after).not.toContain("wait_opened");
    expect(after).not.toContain("action_authorized");
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });
});

describe("one run, two nodes with one key", () => {
  const postTwo = (w: OWorld, runId: string, a: Obj, b: Obj): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostTwo", input: { a, b }, runId });

  it("the second uses the first's receipt when the arguments are equal", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const r = await postTwo(w, "R", match("INV-1"), match("INV-1"));
    expect(r.state).toBe("succeeded");
    expect((await g3(w, "R")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed", "operation_reused"]);
    expect((await g3(w, "R"))[3]!.data).toMatchObject({ owner_run: "R" });
    expect(posts(w.s)).toHaveLength(1);
  });

  it("the second fails with idempotency_conflict when they differ, and sends nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const r = await postTwo(w, "R", match("INV-1"), match("INV-1", "PO-2"));
    expect(r.state).toBe("failed");
    expect((r.error as { $args: Value[] }).$args[0]).toBe("idempotency_conflict");
    expect((await g3(w, "R")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed", "operation_conflict"]);
    expect(posts(w.s)).toHaveLength(1);
    // The replay throws it again from the node's reuse command.
    expect(await w.rt.replayRun("R")).toEqual({ status: "failed", error: r.error });
  });
});

describe("a batch commit step's items", () => {
  const postAll = (w: OWorld, runId: string, ms: Obj[]): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostAll", input: { ms }, runId });

  it("with one key stay one action under today's shared key: one claim, one send, no reuse command", async () => {
    const w = await ordersWorld({ language: "0.8", approve: true });
    expect((await postAll(w, "M", [match("INV-1"), match("INV-1")])).state).toBe("succeeded");
    expect(await w.rt.journal.actions("M")).toHaveLength(1);
    expect((await g3(w, "M")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(await count(w, "select count(*) as n from commands where run_id = 'M' and kind = 'reuse'")).toBe(0);
    expect(posts(w.s)).toHaveLength(1);
  });

  it("with other arguments under one key give today's conflict, with its detail and without a reuse command", async () => {
    const w = await ordersWorld({ language: "0.8", approve: true });
    await postAll(w, "M", [match("INV-1"), match("INV-1", "PO-2")]);
    const [a] = await w.rt.journal.actions("M");
    // The second item's Rejected is today's, from `prepareAction` (its detail is not journaled: the item's outcome is).
    expect((await events(w, "M")).find((e) => e.type === "map_ended")!.data["outcomes"]).toEqual(["Ok", "Rejected"]);
    expect(a!.state).toBe("confirmed");
    expect((await g3(w, "M")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(await count(w, "select count(*) as n from commands where run_id = 'M' and kind = 'reuse'")).toBe(0);
    expect(posts(w.s)).toHaveLength(1);
  });

  it("after another run's confirmed claim: the first item reuses, an item with other arguments gets the claim's conflict", async () => {
    const w = await ordersWorld({ language: "0.8", approve: true });
    await postOne(w, "A");
    await postAll(w, "M", [match("INV-1"), match("INV-1", "PO-2")]);
    const types = (await g3(w, "M")).map((e) => e.type);
    expect(types).toEqual(["operation_scope", "operation_reused", "operation_conflict"]);
    const failed = (await w.db.query<{ command_id: string; error: { args: [string, Obj] } }>("select command_id, error from commands where run_id = 'M' and kind = 'reuse' and state = 'failed'"))[0]!;
    expect(failed.error.args[1]).toMatchObject({ owner_run: "A" });
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe("the ownership gate", () => {
  it("refuses the owner's commit when the claim names another owner: operation_conflict, no outbox row, the authorization untouched", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A", match("INV-1"), byClerk)).state).toBe("waiting");
    expect((await postOne(w, "X", match("INV-9"), byClerk)).state).toBe("waiting");
    const opX = (await actionOf(w, "X")).operation_key;
    // Written directly: the protocol never gives a waiting owner's claim to another (the gate is its defence).
    await w.db.query("delete from operations where owner_operation = $1", [opX]);
    await w.db.query("update operations set owner_run = 'X', owner_operation = $1", [opX]);
    const a = await approve(w, "A");
    expect(a.state).toBe("failed");
    expect((a.error as { $args: Value[] }).$args[0]).toBe("idempotency_conflict");
    expect((await g3(w, "A")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_conflict"]);
    expect((await events(w, "A")).map((e) => e.type)).not.toContain("action_committed");
    expect(await count(w, "select count(*) as n from outbox where run_id = 'A'")).toBe(0);
    expect(await count(w, "select count(*) as n from authorizations where run_id = 'A' and consumed_by is not null")).toBe(0);
    expect((await actionOf(w, "A")).state).toBe("prepared");
    expect(posts(w.s)).toHaveLength(0);
  });

  it("adopts in a recovery: a claim confirmed under the action's own key is not sent again", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_commit");
    await crashed(postOne(w, "A"));
    const action = await actionOf(w, "A");
    // Written directly, as another run's query that found it applied would have.
    await confirmDirectly(w, { draft_id: "D-9" });
    const a = await w.rt.resume("A");
    expect(a.state).toBe("succeeded");
    expect(a.result).toEqual({ draft_id: "D-9" });
    expect(posts(w.s)).toHaveLength(0);
    expect((await actionOf(w, "A"))).toMatchObject({ operation_key: action.operation_key, state: "confirmed", receipt: { draft_id: "D-9" } });
    const types = (await events(w, "A")).map((e) => e.type);
    expect(types).not.toContain("operation_confirmed");
    expect(types.indexOf("operation_reused")).toBe(types.indexOf("action_confirmed") + 1);
    expect(await count(w, "select count(*) as n from authorizations where run_id = 'A' and consumed_by is not null")).toBe(1);
    // The outbox row is settled with the adoption: no later resume, recovery or replay sends it.
    expect(await w.db.query("select state from outbox where run_id = 'A'")).toEqual([{ state: "done" }]);
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect((await w.rt.replayRun("A")).status).toBe("complete");
    expect(posts(w.s)).toHaveLength(0);
  });

  it("adopts an unknown outcome when the claim was confirmed under its key, and holds when the receipt does not fit", async () => {
    for (const [receipt, end] of [[{ draft_id: "D-9" }, "succeeded"], [{ draft_id: 9 }, "attention_required"]] as const) {
      const w = await ordersWorld({ language: "0.8" });
      // The answer is lost: the action is left unknown_outcome.
      w.s.erp.writeFaults.push("lose_response");
      expect((await postOne(w, "A")).state).toBe("attention_required");
      expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
      await confirmDirectly(w, receipt);
      const sent = posts(w.s).length;
      const a = await w.rt.resume("A");
      expect(a.state).toBe(end);
      expect(posts(w.s)).toHaveLength(sent);
      if (end === "succeeded") {
        expect((await actionOf(w, "A")).state).toBe("confirmed");
        expect(await w.db.query("select state from outbox where run_id = 'A'")).toEqual([{ state: "done" }]);
        await w.rt.resume("A");
        expect(posts(w.s)).toHaveLength(sent);
      }
      else {
        expect((a.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "unknown_outcome", reason: "receipt_incompatible" });
        expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
        // The owner's own action is open: mandate cancel leaves the run needing attention, for that action.
        const cancelled = await w.rt.cancelRun("A");
        expect(cancelled.state).toBe("attention_required");
        expect(cancelled.attention).toMatchObject({ open_actions: [{ effect: POST, state: "unknown_outcome" }] });
        expect(posts(w.s)).toHaveLength(sent);
      }
    }
  });
});

describe("a held run and mandate cancel", () => {
  /** Cancels a held second run: it has no action of its own, so it ends cancelled, and nothing is sent. */
  const cancelHeld = async (w: OWorld, runId: string, reason: string): Promise<void> => {
    const held = await w.rt.journal.run(runId);
    expect([held.state, ((held.attention as Obj | null)?.["operation_held"] as Obj | undefined)?.["reason"]]).toEqual(["attention_required", reason]);
    const sent = posts(w.s).length;
    expect(await w.rt.journal.actions(runId)).toEqual([]);
    expect((await w.rt.cancelRun(runId)).state).toBe("cancelled");
    expect(posts(w.s)).toHaveLength(sent);
  };

  it("ends a second run cancelled whatever its hold: owner_active, not_reconcilable, receipt_incompatible, legacy_open", async () => {
    const active = await ordersWorld({ language: "0.8" });
    await postOne(active, "A", match("INV-1"), byClerk);
    await postOne(active, "B");
    await cancelHeld(active, "B", "owner_active");

    const idempotent = await ordersWorld({ language: "0.8" });
    idempotent.s.erp.writeFaults.push("lose_response");
    await postOne(idempotent, "A");
    const pkg = buildPackage(check(ordersSource("0.8").replace("    retry_class reconcilable\n    reconcile by find_draft_invoice", "    retry_class idempotent"), "mdt").program!, idempotent.pkg.lock, undefined, undefined);
    await idempotent.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
    await cancelHeld(idempotent, "B", "not_reconcilable");

    const unfit = await ordersWorld({ language: "0.8" });
    await postOne(unfit, "A");
    await unfit.db.query(`update operations set receipt = '{"draft_id": 7}'::jsonb`);
    await postOne(unfit, "B");
    await cancelHeld(unfit, "B", "receipt_incompatible");

    const legacy = await ordersWorld({ language: "0.8" });
    legacy.s.erp.writeFaults.push("lose_response");
    const old = buildPackage(check(ordersSource("0.7"), "mdt").program!, legacy.pkg.lock, undefined, undefined);
    await legacy.rt.startRun({ pkg: old, workflow: "PostOne", input: { m: match("INV-1") }, runId: "old" });
    await postOne(legacy, "B", match("INV-2"));
    await cancelHeld(legacy, "B", "legacy_open");
  });
});

describe("a read_only run, then a live run", () => {
  it("the read_only run claims nothing; the live run claims and sends once", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "R", match("INV-1"), { mode: "read_only" });
    expect(await rows(w)).toEqual([]);
    expect((await g3(w, "R")).map((e) => e.type)).toEqual(["operation_scope"]);
    expect(posts(w.s)).toHaveLength(0);
    expect((await postOne(w, "L")).state).toBe("succeeded");
    expect((await g3(w, "L")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });
});

/** Confirms the one claim as another run's query would, with made-up evidence of where. */
async function confirmDirectly(w: OWorld, receipt: Value): Promise<void> {
  await w.db.query(
    "update operations set state = 'confirmed', receipt = $1::jsonb, receipt_digest = $2, confirmed_run = 'B', confirmed_seq = 1, confirmed_hash = 'sha256:made-up'",
    [JSON.stringify(receipt), digest("request", receipt)],
  );
}

describe("a run without an operation scheme", () => {
  let checker: WorkerChecker;
  beforeAll(async () => {
    checker = await planChecker();
  }, 60_000);
  afterAll(async () => {
    await checker.close();
  });

  it("never sends a query to operations: start, crash, resume, read_only, design, map, a wait and its tick, a decision, reconcile, cancel of an action and of a run, halt and replay of 0.7 runs", async () => {
    const w = await ordersWorld({ language: "0.7", approve: true });
    const { log, restore } = logged(w.db);
    await postOne(w, "ok");
    w.faults.arm("after_execute");
    await crashed(postOne(w, "crashed", match("INV-2")));
    await w.rt.resume("crashed");
    expect((await postOne(w, "dry", match("INV-5"), { mode: "read_only" })).state).toBe("succeeded");
    expect((await postOne(w, "design", match("INV-10"), { mode: "design" })).state).toBe("succeeded");
    expect((await w.rt.startRun({ pkg: w.pkg, workflow: "PostAll", input: { ms: [match("INV-6"), match("INV-7")] }, runId: "map" })).state).toBe("succeeded");
    expect((await postOne(w, "decided", match("INV-11"), byClerk)).state).toBe("waiting");
    expect((await approve(w, "decided")).state).toBe("succeeded");
    await postOne(w, "waiting", match("INV-3"), byClerk);
    w.clock.advance(24 * 60 * 60_000);
    await w.rt.tick("waiting");
    await w.rt.cancelRun("waiting");
    // Lost answers: one reconciled by a person (Runtime.reconcileAction), one cancelled, one left open for the halt.
    w.s.erp.writeFaults.push("lose_response", "lose_response", "lose_response");
    expect((await postOne(w, "reconciled", match("INV-8"))).state).toBe("attention_required");
    const op = (await actionOf(w, "reconciled")).operation_key;
    expect((await w.rt.reconcileAction("reconciled", op, await reconciliation(w, w.alice!, "reconciled", op))).state).toBe("succeeded");
    expect((await postOne(w, "open", match("INV-4"))).state).toBe("attention_required");
    await w.rt.cancelAction("open", (await actionOf(w, "open")).operation_key);
    await w.rt.cancelRun("open");
    expect((await postOne(w, "halted", match("INV-9"))).state).toBe("attention_required");
    await w.rt.halt({ tenant: "default" }, { reason: "drill" });
    for (const r of ["ok", "crashed", "dry", "design", "map", "decided", "waiting", "reconciled", "open", "halted"]) await w.rt.replayRun(r);
    restore();
    expect(log.length).toBeGreaterThan(100);
    expect(log.filter((q) => /\boperations\b/.test(q))).toEqual([]);
    // Each stimulus ran: the design run sent nothing, the decision let its run send.
    const sent = posts(w.s).map((x) => ((x as Obj)["m"] as Obj)["invoice_no"]);
    expect(sent).not.toContain("INV-10");
    expect(sent).toContain("INV-11");
    expect(await count(w, "select count(*) as n from events where type like 'operation_%'")).toBe(0);
  });

  it("never sends a query to operations from a lead's sub-program whose effect has a business key", async () => {
    const tool = new SimTool("git.comment", "reconcilable");
    const p = await planned(checker, [submit(1, commenting("a", "fixed")), finish("commented")], { tools: [tool] });
    const { log, restore } = logged(p.db);
    const r = await runPlan(p, "sub");
    expect(r.state, JSON.stringify(r.error ?? r.attention ?? r.waiting)).toBe("succeeded");
    expect(tool.executions).toHaveLength(1);
    await p.rt.replayRun("sub");
    restore();
    expect(log.filter((q) => /\boperations\b/.test(q))).toEqual([]);
    expect(await p.db.query("select count(*) as n from events where type like 'operation_%'").then((x) => Number((x[0] as { n: unknown }).n))).toBe(0);
  });
});

describe("a host's checker", () => {
  let checker: WorkerChecker;
  beforeAll(async () => {
    checker = await planChecker();
  }, 60_000);
  afterAll(async () => {
    await checker.close();
  });

  // A sub-program's check is given the parent and the modules (the lock goes only to an amendment's check, which needs
  // a lead that amends: no such test exists here, and the lock reaches it frozen by the same call).
  it("is given the parent program and the modules of the run frozen, nested objects included", async () => {
    const seen: Array<{ parent: boolean; modules: boolean; lock: boolean; nested: boolean }> = [];
    const frozen = (v: unknown): boolean => v === undefined || (Object.isFrozen(v) && Object.values(v as object).every((x) => x === null || typeof x !== "object" || Object.isFrozen(x)));
    const spy = {
      check: (input: { parent: unknown; modules: unknown; lock: unknown }, ms: number) => {
        seen.push({ parent: frozen(input.parent), modules: frozen(input.modules), lock: frozen(input.lock), nested: Object.isFrozen((input.parent as { defs: object }).defs) });
        return checker.check(input as never, ms);
      },
      close: async () => {},
    };
    const tool = new SimTool("git.comment", "reconcilable");
    const p = await planned(spy as never, [submit(1, commenting("a", "fixed")), finish("commented")], { tools: [tool], plan: { checker: spy as never } });
    const r = await runPlan(p, "sub");
    expect(r.state, JSON.stringify(r.error ?? r.attention ?? r.waiting)).toBe("succeeded");
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.every((x) => x.parent && x.modules && x.lock && x.nested)).toBe(true);
  });
});

describe("the reconciliation contract", () => {
  /** The contract of `effect` in the orders program changed by `edit`, linked as a run runs it, under `lock` (the world's, or an edited copy). */
  const contractOf = (lock: Lock, edit: (src: string) => string = (s) => s, effect = POST): string | undefined => {
    const r = check(edit(ordersSource("0.8")), "mdt");
    expect(r.program, JSON.stringify(r.diagnostics)).toBeTruthy();
    return reconcileContract(linkedProgram(r.program!, {}), lock, effect);
  };
  /** A copy of the lock whose pins of the ERP are changed by `pins`, and bound under `as` (the connector's lock key). */
  const relocked = (lock: Lock, pins: (p: Record<string, string>) => void, as = ERP_KEY): Lock => {
    const copy = JSON.parse(JSON.stringify(lock)) as Lock & { connectors: Record<string, { tools: Record<string, string> }> };
    pins(copy.connectors[ERP_KEY]!.tools);
    if (as !== ERP_KEY) {
      copy.connectors[as] = copy.connectors[ERP_KEY]!;
      delete copy.connectors[ERP_KEY];
    }
    return copy;
  };

  it("differs, so that a second run does not ask, for each part the two runs must share; a connector of another name with the same contract is the same", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const lock = w.pkg.lock as Lock;
    const same = contractOf(lock);
    expect(same).toEqual(expect.any(String));
    // Another retry class: no contract.
    expect(contractOf(lock, (s) => s.replace("    retry_class reconcilable\n    reconcile by find_draft_invoice", "    retry_class idempotent"))).toBeUndefined();
    // Another data class of the connector.
    const classed = contractOf(lock, (s) => s.replace("  class   internal\n", "  class   restricted\n"));
    expect(classed).toEqual(expect.any(String));
    expect(classed).not.toBe(same);
    // Another `reconcile by` tool, with the same parameter, result and pinned schema.
    const another = (s: string): string =>
      s.replace("    reconcile by find_draft_invoice", "    reconcile by find_draft").replace("  tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>\n    read_only\n", "  tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>\n    read_only\n\n  tool find_draft(key: Text) -> Untrusted<Option<DraftId>>\n    read_only\n");
    const byAnother = contractOf(relocked(lock, (p) => (p["find_draft"] = p["find_draft_invoice"]!)), another);
    expect(byAnother).toEqual(expect.any(String));
    expect(byAnother).not.toBe(same);
    // Another schema pinned for the same tool.
    expect(contractOf(relocked(lock, (p) => (p["find_draft_invoice"] = digest("request", "made-up"))))).not.toBe(same);
    // The same pin, its parameter named otherwise.
    const renamed = contractOf(lock, (s) => s.replace("tool find_draft_invoice(key: Text)", "tool find_draft_invoice(client_key: Text)"));
    expect(renamed).toEqual(expect.any(String));
    expect(renamed).not.toBe(same);
    // The same pin, its result a type with another member.
    const other = contractOf(lock, (s) => s.replace("type DraftId = { draft_id: Text }", "type DraftId = { draft_id: Text }\n\n/// A draft, named otherwise.\ntype DraftRef = { draft: Text }").replace("tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>", "tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftRef>>"));
    expect(other).toEqual(expect.any(String));
    expect(other).not.toBe(same);
    // A module that names the connector otherwise, with the same contract, asks.
    const books = (s: string): string => s.replace("connector erp = mcp(", "connector books = mcp(").replaceAll("tool.call(erp, ", "tool.call(books, ").replaceAll("effect erp.", "effect books.");
    expect(contractOf(relocked(lock, () => {}, "test.orders.books"), books, "books.post_draft_invoice")).toBe(same);
  });

  it("decides a second run, run against the owner: each part that differs holds it not_reconcilable and asks nothing; the same contract under another connector name asks and uses the receipt", async () => {
    const another = (s: string): string =>
      s.replace("    reconcile by find_draft_invoice", "    reconcile by find_draft").replace("  tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>\n    read_only\n", "  tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>\n    read_only\n\n  tool find_draft(key: Text) -> Untrusted<Option<DraftId>>\n    read_only\n");
    const books = (s: string): string => s.replace("connector erp = mcp(", "connector books = mcp(").replaceAll("tool.call(erp, ", "tool.call(books, ").replaceAll("effect erp.", "effect books.");
    type Tool = { name: string; title?: string; description?: string; inputSchema: Obj; outputSchema: Obj };
    // What the server lists for the second run's program and lock, changed after the owner sent, and re-pinned.
    type Variant = { name: string; listed?: (tools: Tool[]) => void; edit: (s: string) => string; server?: (tools: Tool[]) => void; pins?: string[]; as?: string; asks: boolean };
    const find = (tools: Tool[]): Tool => tools.find((x) => x.name === "find_draft_invoice")!;
    const swap = (o: Obj, from: string, to: string): Obj => JSON.parse(JSON.stringify(o).replaceAll(`"${from}"`, `"${to}"`)) as Obj;
    const variants: Variant[] = [
      { name: "another retry class", edit: (s) => s.replace("    retry_class reconcilable\n    reconcile by find_draft_invoice", "    retry_class idempotent"), asks: false },
      { name: "another reconcile by tool", edit: another, server: (tools) => void tools.push({ ...find(tools), name: "find_draft" }), pins: ["find_draft"], asks: false },
      { name: "another pinned schema", edit: (s) => s, server: (tools) => void (find(tools).inputSchema = { ...find(tools).inputSchema, description: "The key of an operation." }), pins: ["find_draft_invoice"], asks: false },
      // The parameter named otherwise in the program alone: the schema the server lists, from the owner's run on, has a
      // property for each name, so the lock's pin is the same for both runs.
      { name: "another parameter name, the pin equal", listed: (tools) => void (find(tools).inputSchema = { ...find(tools).inputSchema, properties: { ...(find(tools).inputSchema["properties"] as Obj), client_key: { type: "string" } } }), edit: (s) => s.replace("tool find_draft_invoice(key: Text)", "tool find_draft_invoice(client_key: Text)"), asks: false },
      { name: "another parameter name", edit: (s) => s.replace("tool find_draft_invoice(key: Text)", "tool find_draft_invoice(client_key: Text)"), server: (tools) => void (find(tools).inputSchema = swap(find(tools).inputSchema, "key", "client_key")), pins: ["find_draft_invoice"], asks: false },
      // The same pins, the result type a record with another member: the write's and the query's alike, as E1401 asks.
      { name: "another result type", edit: (s) => s.replace("type DraftId = { draft_id: Text }", "type DraftId = { draft: Text }").replace("old.draft_id", "old.draft"), asks: false },
      { name: "another connector name", edit: books, as: "test.orders.books", asks: true },
    ];
    for (const v of variants) {
      const s0 = servers();
      v.listed?.((s0.erp as unknown as { tools: Tool[] }).tools);
      const w = await ordersWorld({ language: "0.8", s: s0 });
      w.s.erp.writeFaults.push("lose_response");
      expect((await postOne(w, "A")).state).toBe("attention_required");
      v.server?.((w.s.erp as unknown as { tools: Tool[] }).tools);
      const listed = await digests(w.s.erp);
      const lock = relocked(w.pkg.lock as Lock, (p) => v.pins?.forEach((n) => (p[n] = listed[n]!)), v.as);
      if (v.pins) expect(v.pins.map((n) => listed[n]), v.name).not.toContain(undefined);
      const r = check(v.edit(ordersSource("0.8")), "mdt");
      expect(r.diagnostics.filter((d) => d.severity === "error"), v.name).toEqual([]);
      const pkg = buildPackage(r.program!, lock, undefined, undefined);
      const b = await w.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
      const asked = w.s.sent.filter((x) => x.tool === "find_draft_invoice" || x.tool === "find_draft").length;
      if (v.asks) {
        expect([v.name, b.state, asked]).toEqual([v.name, "succeeded", 1]);
        expect((await g3(w, "B")).map((e) => e.type), v.name).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
      } else {
        expect([v.name, b.state, ((b.attention as Obj | null)?.["operation_held"] as Obj | undefined)?.["reason"], asked]).toEqual([v.name, "attention_required", "not_reconcilable", 0]);
      }
      expect(posts(w.s), v.name).toHaveLength(1);
    }
  });
});

describe("the export of runs that share a claim", () => {
  const verified = async (w: OWorld, runId: string): Promise<{ x: JournalExport; r: JournalReport }> => {
    const x = await w.rt.exportJournal(runId);
    return { x, r: verifyExport(JSON.stringify(x), w.rt.trusted.publicKeys()) };
  };
  const at = (x: JournalExport, seq: number): ExportedEvent => x.events.find((e) => e.seq === seq)!;

  it("A, B, C: B's and C's exports verify and agree on the confirming event; it is signed evidence once B's next state event anchors it", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    // B's worker dies right after its confirming answer, before any state event of B follows it.
    w.faults.arm("after_operation", (i) => i.kind === "reconcile");
    await crashed(postOne(w, "B"));
    const reconciled = (await events(w, "B")).find((e) => e.type === "operation_reconciled")!;
    const before = await verified(w, "B");
    expect(before.r.status).toBe("verified");
    expect(before.r.anchored_through!).toBeLessThan(reconciled.seq);
    expect(before.r.findings).toEqual([expect.objectContaining({ code: "unanchored_tail" })]);
    expect((await postOne(w, "C")).state).toBe("succeeded");
    const c = await verified(w, "C");
    expect(c.r).toMatchObject({ status: "verified", findings: [] });
    const reused = c.x.events.find((e) => e.type === "operation_reused")!.data as Obj;
    expect(reused["established_by"]).toEqual({ run: "B", seq: reconciled.seq, hash: at(before.x, reconciled.seq).hash });
    expect(reused["owner_run"]).toBe("A");
    expect(reused["owner_operation"]).toBe((before.x.events.find((e) => e.type === "operation_reconciled")!.data as Obj)["owner_operation"]);
    expect(reused["receipt_digest"]).toBe(reconciled.data["receipt_digest"]);
    // B resumed: its next state event anchors the confirming event, whose hash has not changed.
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    const after = await verified(w, "B");
    expect(after.r).toMatchObject({ status: "verified", findings: [] });
    expect(after.r.anchored_through!).toBeGreaterThanOrEqual(reconciled.seq);
    expect(at(after.x, reconciled.seq).hash).toBe(at(before.x, reconciled.seq).hash);
    expect(w.s.erp.postings).toBe(1);
  });

  it("the owner confirms, C reuses: both exports verify, show the same hash at the same seq and one receipt digest, and action_confirmed is as in 0.7", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A");
    expect((await postOne(w, "C")).state).toBe("succeeded");
    const a = await verified(w, "A");
    const c = await verified(w, "C");
    expect(a.r).toMatchObject({ status: "verified", findings: [] });
    expect(c.r).toMatchObject({ status: "verified", findings: [] });
    const confirmed = a.x.events.find((e) => e.type === "operation_confirmed")!;
    const reused = c.x.events.find((e) => e.type === "operation_reused")!.data as Obj;
    expect(reused["established_by"]).toEqual({ run: "A", seq: confirmed.seq, hash: confirmed.hash });
    expect(reused["receipt_digest"]).toBe((confirmed.data as Obj)["receipt_digest"]);
    expect(a.r.anchored_through!).toBeGreaterThanOrEqual(confirmed.seq);
    // The owner's action_confirmed, right before its operation_confirmed, has the members a 0.7 run's has.
    const old = await ordersWorld({ language: "0.7" });
    await postOne(old, "A");
    const members = (x: JournalExport): string[] => Object.keys(x.events.find((e) => e.type === "action_confirmed")!.data as Obj).sort();
    expect(members(a.x)).toEqual(members(await old.rt.exportJournal("A")));
    expect(a.x.events[a.x.events.indexOf(confirmed) - 1]!.type).toBe("action_confirmed");
  });
});

describe("the store of the release 1.0.0, opened by this runtime", () => {
  it("gains the table operations and the column runs.operation_scheme, twice without harm: old runs have none, and a half-confirmed row is refused", async () => {
    const url = process.env["MANDATE_TEST_DATABASE_URL"];
    const db = await openDb(url, url ? `t_${randomUUID().replaceAll("-", "")}` : undefined);
    try {
      // A run of 0.7 written, then the store taken back to the form of 1.0.0: no table operations, no column.
      const w = await ordersWorld({ language: "0.7" });
      await postOne(w, "old");
      for (const t of ["packages", "runs"]) await db.query(`insert into ${t} select * from json_populate_recordset(null::${t}, $1::json)`, [JSON.stringify(await w.db.query(`select * from ${t}`))]);
      await db.query("drop table operations");
      await db.query("alter table runs drop column operation_scheme");
      const open = async (): Promise<void> => {
        for (const stmt of SCHEMA.split(";").map((s) => s.trim()).filter(Boolean)) await db.query(stmt);
      };
      await open();
      await open();
      expect(await db.query("select run_id, operation_scheme from runs")).toEqual([{ run_id: "old", operation_scheme: null }]);
      expect(await db.query("select * from operations")).toEqual([]);
      const half = "insert into operations (claim_key, tenant, destination, params_digest, effect, owner_run, owner_operation, state, receipt, receipt_digest) values ('k', 't', 'd', 'p', 'e', 'r', 'o', 'confirmed', '{}'::jsonb, 'x')";
      await expect(db.query(half)).rejects.toThrow();
      await expect(db.query(half.replace("'confirmed'", "'claimed'"))).rejects.toThrow();
      expect(await db.query("select * from operations")).toEqual([]);
    } finally {
      await db.close();
    }
  });
});

describe("the destination of a claim", () => {
  it("is per tenant: the same business key in another tenant is another claim, and is sent", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A", match("INV-1"), { tenant: "acme" })).state).toBe("succeeded");
    expect((await postOne(w, "B", match("INV-1"), { tenant: "globex" })).state).toBe("succeeded");
    const claims = await rows(w);
    expect(claims.map((r) => [r["tenant"], r["owner_run"], r["state"]]).sort()).toEqual([["acme", "A", "confirmed"], ["globex", "B", "confirmed"]]);
    expect(claims[0]!["destination"]).toBe(claims[1]!["destination"]);
    expect((await g3(w, "B")).map((e) => e.type)).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(2);
  });
});
