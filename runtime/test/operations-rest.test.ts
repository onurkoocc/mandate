// Rule G3 (language 0.8, spec/assurance.md "Idempotency across runs"), the rest of its checklist: the owner's own
// reconciliation against another run's, the query that is denied or crashes before its answer is written, the reset
// owner, the recovery of an action that was or was not sent, and a second run whose owner's program this process has
// not loaded. operations.test.ts holds the core; these use the same world (operations-world.ts).

import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { check, linkedProgram, load } from "@mandate/bridge";
import { Connectors } from "../src/connectors.js";
import { CompilerFailure } from "@mandate/bridge/mode";
import type { Row, Tx } from "../src/db.js";
import { shownPackage, signDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import type { RunRow } from "../src/journal.js";
import { buildPackage, Runtime } from "../src/runtime.js";
import { Crash } from "../src/signals.js";
import { digest, type Obj, type Value } from "../src/values.js";
import { closeAll, digests, planChecker, until, world } from "./helpers.js";
import { leadChat } from "./planning.js";
import { acmeModules, lockFor } from "./acme.js";
import { LAND } from "./acme-changeset.js";
import { baseOf, type WorkerChecker } from "../src/plan.js";
import { MxcAdapter } from "../src/sandbox.js";
import { SimSandboxHost, SimTool, toolUse } from "../src/sim.js";
import type { ToolAdapter } from "../src/adapters.js";
import { ERP_KEY, ERP_URL, logged, match, ordersSource, ordersWorld, posts, POST, reconciliation, type OWorld } from "./operations-world.js";

afterAll(closeAll);

const byClerk = { authorize: { [POST]: { by: "human" as const, role: "clerk" } } };

function postOne(w: OWorld, runId: string, m: Obj = match("INV-1"), o: Obj = {}): Promise<RunRow> {
  return w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m }, runId, ...o });
}

async function crashed(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    if (e instanceof Crash) return e.message;
    throw e;
  }
  throw new Error("the run did not crash");
}

async function events(w: OWorld, runId: string): Promise<Array<{ seq: number; type: string; data: Obj }>> {
  return (await w.rt.journal.events(runId)).map((e) => ({ seq: e.seq, type: e.type, data: e.data as Obj }));
}

async function g3(w: OWorld, runId: string): Promise<Array<{ type: string; data: Obj }>> {
  return (await events(w, runId)).filter((e) => e.type.startsWith("operation_")).map(({ type, data }) => ({ type, data }));
}

const types = async (w: OWorld, runId: string): Promise<string[]> => (await g3(w, runId)).map((e) => e.type);

async function rows(w: OWorld): Promise<Row[]> {
  return w.db.query("select * from operations order by claim_key");
}

async function actionOf(w: OWorld, runId: string): Promise<{ operation_key: string; state: string; receipt: Value }> {
  const [a] = await w.rt.journal.actions(runId);
  return a as never;
}

const outbox = async (w: OWorld, runId: string): Promise<string[]> => (await w.db.query<{ state: string }>("select state from outbox where run_id = $1", [runId])).map((r) => r.state);

const finds = (w: OWorld): Value[] => w.s.sent.filter((x) => x.tool === "find_draft_invoice").map((x) => x.arguments!);

/** A person's signed reconciliation of run `runId`'s action. */
async function reconcile(w: OWorld, runId: string): Promise<RunRow> {
  const op = (await actionOf(w, runId)).operation_key;
  return w.rt.reconcileAction(runId, op, await reconciliation(w, w.alice!, runId, op));
}

/**
 * Another process on the same store, as after a restart: the same adapters, artifact store and evidence key (durable
 * in a deployment), and nothing of any package cached.
 */
const restarted = (w: OWorld): Runtime => new Runtime(w.db, w.adapters, w.faults, undefined, { artifacts: w.rt.artifacts, signer: w.rt.signer, decisions: { keys: new TrustedKeys([w.alice!.publicKey]) } });

/** The orders program of 0.8 with its write `idempotent` (no `reconcile by`), packaged under the world's lock. */
const idempotentPkg = (w: OWorld) =>
  buildPackage(check(ordersSource("0.8").replace("    retry_class reconcilable\n    reconcile by find_draft_invoice", "    retry_class idempotent"), "mdt").program!, w.pkg.lock, undefined, undefined);

/** The orders program of 0.8 with `extra` added after its workflows, packaged under the world's lock. */
const withWorkflow = (w: OWorld, extra: string) => {
  const r = check(`${ordersSource("0.8")}\n${extra}`, "mdt");
  expect(r.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  return buildPackage(r.program!, w.pkg.lock, undefined, undefined);
};

/** A write whose request left and never reached the ERP: the run is left with an unknown outcome, nothing applied. */
async function unsent(w: OWorld, runId: string, o: Obj = {}): Promise<RunRow> {
  w.s.erp.writeFaults.push("network");
  const r = await postOne(w, runId, match("INV-1"), o);
  expect((await actionOf(w, runId)).state).toBe("unknown_outcome");
  return r;
}

/** The ERP's reconcile tool answers every query with a tool error (`once`: the next query only). */
const failFinds = (w: OWorld, once = false): void => {
  w.s.before = (sent, erp) => {
    if (sent.tool !== "find_draft_invoice") return;
    erp.faults.push("is_error");
    if (once) w.s.before = undefined;
  };
};

describe("another run's query, the rest", () => {
  it("denied by the egress proxy is a violation at <node>#reconcile: nothing of G3 is written, the row is unchanged, and the resume asks again", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    const row = await rows(w);
    w.s.before = (sent, erp) => {
      if (sent.tool !== "find_draft_invoice") return;
      erp.faults.push("denied");
      w.s.before = undefined;
    };
    const b = await postOne(w, "B");
    expect(b.state).toBe("attention_required");
    expect(b.attention).toMatchObject({ violation: "egress_denied" });
    const violation = (await events(w, "B")).find((e) => e.type === "violation")!;
    expect(String(violation.data["step"])).toMatch(/#reconcile$/);
    expect(await types(w, "B")).toEqual(["operation_scope"]);
    expect(await rows(w)).toEqual(row);
    expect(finds(w)).toHaveLength(1);
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect(finds(w)).toHaveLength(2);
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose worker dies with the answer in hand, before anything of it is recorded: no event, and the resume asks once more", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    w.faults.arm("after_operation", (i) => i.kind === "asked");
    await crashed(postOne(w, "B"));
    expect(await types(w, "B")).toEqual(["operation_scope"]);
    expect(await rows(w)).toMatchObject([{ state: "claimed" }]);
    expect(finds(w)).toHaveLength(1);
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect(finds(w)).toHaveLength(2);
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
  });

  it("of an owner that committed and never sent gets the reconcile tool's null: not_applied, a hold, and nothing sent", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_commit");
    await crashed(postOne(w, "A"));
    expect((await actionOf(w, "A")).state).toBe("dispatched");
    const b = await postOne(w, "B");
    expect(b.state).toBe("attention_required");
    expect((await g3(w, "B")).slice(1).map((e) => [e.type, e.data["answer"] ?? e.data["reason"]])).toEqual([
      ["operation_reconciled", "not_applied"],
      ["operation_held", "not_applied"],
    ]);
    expect(posts(w.s)).toHaveLength(0);
  });

  it("is made from the owner's program as the store holds it: a runtime that has not loaded the owner's package asks, and uses the receipt", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
    // Another process, as after a restart: nothing of A's package is cached in it.
    const other = restarted(w);
    const b = await other.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
    expect(b.state).toBe("succeeded");
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
    // And when B's package is another one, made from the same program, which A's runtime never loaded either.
    const third = restarted(w);
    expect((await third.startRun({ pkg: idempotentPkg(w), workflow: "PostOne", input: { m: match("INV-1") }, runId: "C" })).state).toBe("succeeded");
    expect(w.s.erp.postings).toBe(1);
  });
});

describe("another run's query, in another process", () => {
  it("a second run started in the first runtime and resumed in a new one, after its worker died with the answer in hand: asks again, confirms, uses the receipt", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    w.faults.arm("after_operation", (i) => i.kind === "asked");
    await crashed(postOne(w, "B"));
    const b = await restarted(w).resume("B");
    expect(b.state, JSON.stringify(b.attention ?? b.error)).toBe("succeeded");
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reconciled", "operation_reused"]);
    expect(finds(w)).toHaveLength(2);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("whose owner's program the compiler fails on cannot be made: the second run holds not_reconcilable and asks nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    const rt = restarted(w);
    const loaded = (rt as unknown as { loaded: (h: string, run?: RunRow) => Promise<unknown> }).loaded.bind(rt);
    const spy = vi.spyOn(rt as unknown as { loaded: (h: string, run?: RunRow) => Promise<unknown> }, "loaded").mockImplementation(async (h, run) => {
      if (run?.run_id === "A") throw new CompilerFailure("trap", "link", "made-up trap");
      return loaded(h, run);
    });
    try {
      const b = await rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
      expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "unknown_outcome", reason: "not_reconcilable" });
    } finally {
      spy.mockRestore();
    }
    expect(finds(w)).toEqual([]);
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe("the owner's own reconciliation, the rest", () => {
  it("an owner whose write was refused handles Rejected and goes on: B takes over and sends its own key once, and A's reconciliation asks and writes nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const pkg = withWorkflow(
      w,
      `/// Posts one match, and goes on when the ERP refuses it.
workflow PostOrGoOn(m: Match) -> Bool
  caps   ErpDraft
  budget { time: 10m }
{
  let posted = effect erp.post_draft_invoice(m) idempotent_by m.invoice_no
  on error(Rejected(why, detail)) => false
  true
}
`,
    );
    w.s.before = (sent, erp) => {
      if (sent.tool !== "post_draft_invoice") return;
      erp.errorCode = -32602;
      erp.faults.push("jsonrpc_error");
      w.s.before = undefined;
    };
    const a = await w.rt.startRun({ pkg, workflow: "PostOrGoOn", input: { m: match("INV-1") }, runId: "A" });
    expect(a.state).toBe("succeeded");
    expect((await actionOf(w, "A")).state).toBe("rejected");
    const op1 = (await actionOf(w, "A")).operation_key;
    const b = await postOne(w, "B");
    expect(b.state).toBe("succeeded");
    expect((await g3(w, "B")).find((e) => e.type === "operation_taken_over")!.data).toMatchObject({ previous_run: "A", previous_operation: op1, why: "rejected" });
    const n = (await events(w, "A")).length;
    await reconcile(w, "A");
    expect((await events(w, "A")).length).toBe(n);
    expect(finds(w)).toEqual([]);
    expect(posts(w.s).map((p) => (p as Obj)["key"])).toEqual([op1, (await actionOf(w, "B")).operation_key]);
    expect(w.s.erp.postings).toBe(1);
  });

  for (const how of ["expired", "cancel requested, the write last", "cancel requested, a command after it"] as const) {
    it(`whose late not_applied comes after another run confirmed the claim, its authorization ${how === "expired" ? "expired" : "fresh"}${how === "expired" ? "" : ` and its ${how}`}: the gate adopts the receipt`, async () => {
      const w = await ordersWorld({ language: "0.8" });
      w.s.erp.writeFaults.push("lose_response");
      const twice = how === "cancel requested, a command after it";
      if (twice) await w.rt.startRun({ pkg: w.pkg, workflow: "PostTwo", input: { a: match("INV-1"), b: match("INV-2") }, runId: "A" });
      else await postOne(w, "A");
      let letA!: () => void;
      const aGate = new Promise<void>((r) => (letA = r));
      let asking = false;
      w.s.before = async (sent, erp) => {
        if (sent.tool !== "find_draft_invoice" || asking) return;
        asking = true;
        await aGate;
        erp.byKey.delete((sent.arguments as Obj)["key"] as string);
      };
      const r = reconcile(w, "A");
      await until(() => asking, "A's own query");
      w.s.before = undefined;
      expect((await postOne(w, "B")).state).toBe("succeeded");
      if (how === "expired") w.clock.advance(60 * 60_000);
      else expect((await w.rt.cancelRun("A")).state).toBe("attention_required");
      letA();
      const a = await r;
      const [first] = await w.rt.journal.actions("A");
      expect(first!.state).toBe("confirmed");
      expect(await outbox(w, "A")).toEqual(["done"]);
      expect(a.state).toBe(twice ? "cancelled" : "succeeded");
      expect(await types(w, "A")).toContain("operation_reused");
      expect((await events(w, "A")).filter((e) => e.type === "action_committed")).toHaveLength(1);
      expect(posts(w.s).filter((p) => ((p as Obj)["m"] as Obj)["invoice_no"] === "INV-1")).toHaveLength(1);
      expect(w.s.erp.postings).toBe(1);
    });
  }

  it("reset to prepared and then stopped: (a) expired, (b) cancelled, (c) halted; the claim stays claimed with its outbox row, and a second run holds and sends nothing", async () => {
    for (const end of ["expired", "cancelled", "halted"] as const) {
      const w = await ordersWorld({ language: "0.8" });
      await unsent(w, "A");
      if (end === "expired") w.clock.advance(60 * 60_000);
      if (end === "cancelled") expect((await w.rt.cancelRun("A")).state).toBe("attention_required");
      if (end === "halted") await w.rt.halt({ tenant: (await w.rt.journal.run("A")).tenant });
      const a = await reconcile(w, "A");
      expect(a.state, end).toBe(end === "expired" ? "failed" : "cancelled");
      if (end === "expired") expect(a.error).toMatchObject({ $tag: "Rejected", $args: ["authorization_expired"] });
      expect((await actionOf(w, "A")).state).toBe("prepared");
      expect(await outbox(w, "A")).toEqual(["pending"]);
      expect(await rows(w)).toMatchObject([{ owner_run: "A", state: "claimed" }]);
      if (end === "halted") {
        // The halted tenant starts nothing: what a second run meets is the state above, as in (a) and (b).
        expect(posts(w.s)).toHaveLength(1);
        continue;
      }
      const b = await postOne(w, "B");
      expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "prepared", reason: "not_applied" });
      const c = await w.rt.startRun({ pkg: idempotentPkg(w), workflow: "PostOne", input: { m: match("INV-1") }, runId: "C" });
      expect((c.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "prepared", reason: "not_reconcilable" });
      expect(posts(w.s)).toHaveLength(1);
      expect(w.s.erp.postings).toBe(0);
    }
  });

  it("reset to prepared, then (d) its worker dies before the send: the resume sends its key once under the same authorization", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await unsent(w, "A");
    const auths = await w.db.query("select authorization_id from authorizations where run_id = 'A'");
    w.faults.arm("after_commit");
    await crashed(reconcile(w, "A"));
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    const op1 = (await actionOf(w, "A")).operation_key;
    expect(posts(w.s).map((p) => (p as Obj)["key"])).toEqual([op1, op1]);
    expect(w.s.erp.postings).toBe(1);
    expect(await w.db.query("select authorization_id from authorizations where run_id = 'A'")).toEqual(auths);
    expect(await types(w, "A")).toContain("operation_confirmed");
  });
});

describe("the recovery of an owner whose claim another run confirmed", () => {
  it("unknown_outcome, resumed: adopts the receipt, also when its own read tool answers with an error", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    expect((await postOne(w, "B")).state).toBe("succeeded");
    failFinds(w);
    const a = await w.rt.resume("A");
    expect(a.state).toBe("succeeded");
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    expect(await types(w, "A")).toEqual(["operation_scope", "operation_claimed", "operation_reused"]);
    expect(w.s.erp.postings).toBe(1);
  });

  it("unknown_outcome, resumed while the server does not answer its tool list: the resume stops before the gate, and adopts once the server answers", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    expect((await postOne(w, "B")).state).toBe("succeeded");
    w.s.before = (sent, erp) => {
      if (sent.method === "tools/list") erp.faults.push("network");
    };
    const a = await w.rt.resume("A");
    w.s.before = undefined;
    expect(a.state).toBe("attention_required");
    expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
    expect(await types(w, "A")).toEqual(["operation_scope", "operation_claimed"]);
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect(await types(w, "A")).toEqual(["operation_scope", "operation_claimed", "operation_reused"]);
  });

  it("dispatched and reconcilable, whose recovery query answers unknown: adopts in the same drive", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_execute");
    await crashed(postOne(w, "A"));
    expect((await actionOf(w, "A")).state).toBe("dispatched");
    expect((await postOne(w, "B")).state).toBe("succeeded");
    failFinds(w, true);
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    // A's recovery query was asked, and answered with the tool's error: unknown.
    expect(finds(w)).toHaveLength(2);
    expect(w.s.before).toBeUndefined();
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    expect(await types(w, "A")).toEqual(["operation_scope", "operation_claimed", "operation_reused"]);
    expect(posts(w.s)).toHaveLength(1);
  });

  it("dispatched and reconcilable, resumed after B confirmed: its own query confirms it, the row untouched", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_execute");
    await crashed(postOne(w, "A"));
    expect((await postOne(w, "B")).state).toBe("succeeded");
    const row = await rows(w);
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect((await actionOf(w, "A")).state).toBe("confirmed");
    expect(await rows(w)).toEqual(row);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("not sent (a crash after its commit): B asks and holds; A, resumed, sends once and confirms; B, resumed, uses the receipt; idempotent, B holds not_reconcilable", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_commit");
    await crashed(postOne(w, "A"));
    expect((await postOne(w, "B")).attention).toMatchObject({ operation_held: { reason: "not_applied" } });
    const c = await w.rt.startRun({ pkg: idempotentPkg(w), workflow: "PostOne", input: { m: match("INV-1") }, runId: "C" });
    expect((c.attention as Obj)["operation_held"]).toMatchObject({ reason: "not_reconcilable" });
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    expect(await types(w, "A")).toContain("operation_confirmed");
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reconciled", "operation_held", "operation_reused"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("idempotent and sent (a crash after the server applied it): B holds not_reconcilable; A resends its own key, one application, and B then uses the receipt", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const pkg = idempotentPkg(w);
    w.faults.arm("after_execute");
    await crashed(w.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "A" }));
    const b = await w.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ reason: "not_reconcilable" });
    expect(finds(w)).toEqual([]);
    expect((await w.rt.resume("A")).state).toBe("succeeded");
    const op1 = (await actionOf(w, "A")).operation_key;
    expect(posts(w.s).map((p) => (p as Obj)["key"])).toEqual([op1, op1]);
    expect(w.s.erp.postings).toBe(1);
    expect(await types(w, "A")).toContain("operation_confirmed");
    expect((await w.rt.resume("B")).state).toBe("succeeded");
    expect((await types(w, "B")).at(-1)).toBe("operation_reused");
  });

  it("idempotent and dispatched, its claim confirmed under its key (the defence, written by the test): the gate adopts before the send", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const pkg = idempotentPkg(w);
    w.faults.arm("after_commit");
    await crashed(w.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "A" }));
    const receipt = { draft_id: "D-INV-1" };
    await w.db.query("update operations set state = 'confirmed', receipt = $1::jsonb, receipt_digest = $2, confirmed_run = 'B', confirmed_seq = 1, confirmed_hash = 'sha256:made-up'", [JSON.stringify(receipt), digest("request", receipt)]);
    const a = await w.rt.resume("A");
    expect(a.state).toBe("succeeded");
    expect(a.result).toEqual(receipt);
    expect(posts(w.s)).toHaveLength(0);
    expect((await actionOf(w, "A")).state).toBe("confirmed");
  });
});

describe("the gate of a claim whose row the next drive does not find, the store changed outside the runtime", () => {
  // A run cannot reach this by itself: the claim key comes from the run's package, its lock and its tenant (see "a run's
  // connector between two drives"). The test changes the row's key in the store.
  it("prepared: stops the run for a person (bad_connector) and sends nothing; a resume stops again, and mandate cancel ends it", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A", match("INV-1"), byClerk)).state).toBe("waiting");
    await w.db.query("update operations set claim_key = 'made-up'");
    const signed = signDecision(w.alice!, await w.rt.shown("A", "wait"), { kind: "approve", member: "alice", at: new Date(w.adapters.clock.now()) });
    const a = await w.rt.decideAction("A", { sender: "alice", messageId: "m-A" }, { signed });
    const left = async () => ({ action: (await actionOf(w, "A")).state, outbox: await outbox(w, "A"), sent: posts(w.s).length, consumed: (await w.db.query<{ c: unknown }>("select consumed_by as c from authorizations where run_id = 'A'")).map((r) => r.c) });
    const stopped = { action: "prepared", outbox: [], sent: 0, consumed: [null] };
    expect([a.state, (a.attention as Obj)["violation"]]).toEqual(["attention_required", "bad_connector"]);
    expect(String((a.attention as Obj)["message"])).toMatch(/holds no claim sha256:[0-9a-f]+ in the store/);
    expect(await left()).toEqual(stopped);
    expect((await events(w, "A")).map((e) => e.type)).not.toContain("action_committed");
    const r = await w.rt.resume("A");
    expect([r.state, (r.attention as Obj)["violation"]]).toEqual(["attention_required", "bad_connector"]);
    expect(await left()).toEqual(stopped);
    const c = await w.rt.cancelRun("A");
    expect(c.state).toBe("cancelled");
    expect(await left()).toEqual(stopped);
  });

  it("dispatched, found not applied by its recovery: stops before the send; no reconciliation or cancel moves it on", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_commit");
    await crashed(postOne(w, "A"));
    await w.db.query("update operations set claim_key = 'made-up'");
    const a = await w.rt.resume("A");
    expect([a.state, (a.attention as Obj)["violation"]]).toEqual(["attention_required", "bad_connector"]);
    expect((await actionOf(w, "A")).state).toBe("dispatched");
    expect(finds(w)).toHaveLength(1);
    const n = (await events(w, "A")).length;
    // A 0.8 reconciliation leaves a dispatched action as it is; a cancel keeps the run needing attention for it.
    expect((await reconcile(w, "A")).state).toBe("attention_required");
    expect((await events(w, "A")).length).toBe(n);
    const c = await w.rt.cancelRun("A");
    expect(c.state).toBe("attention_required");
    expect(c.attention).toMatchObject({ open_actions: [{ effect: POST, state: "dispatched" }] });
    expect((await actionOf(w, "A")).state).toBe("dispatched");
    expect(posts(w.s)).toHaveLength(0);
  });
});

describe("the owner's outcome and another run's answer, at once", () => {
  // A is held after the server answered its write and before it records the answer; B is held after its query of A's
  // key was answered and before it records that. Both are released together, in each order, so that A's
  // `finishAction` and B's step 3 run at once on two connections (PostgreSQL with MANDATE_TEST_DATABASE_URL).
  for (const outcome of ["confirmed, equal arguments", "confirmed, other arguments", "rejected"] as const) {
    for (const first of ["A", "B"] as const) {
      it(`${outcome}, released ${first} first: one application, the row confirmed or taken over once, and the second run ends by it`, async () => {
        const w = await ordersWorld({ language: "0.8" });
        // The ERP refuses A's write only.
        if (outcome === "rejected") {
          w.s.before = (sent, erp) => {
            if (sent.tool !== "post_draft_invoice") return;
            erp.errorCode = -32602;
            erp.faults.push("jsonrpc_error");
            w.s.before = undefined;
          };
        }
        const owner = w.faults.barrier("after_execute");
        const a = postOne(w, "A");
        await owner.reached;
        const asked = w.faults.barrier("after_operation", (i) => i.kind === "asked");
        const b = postOne(w, "B", outcome === "confirmed, other arguments" ? match("INV-1", "PO-2") : match("INV-1"));
        await asked.reached;
        if (first === "A") {
          owner.release();
          asked.release();
        } else {
          asked.release();
          owner.release();
        }
        const [ra, rb0] = await Promise.all([a, b]);
        const rb = rb0.state === "attention_required" ? await w.rt.resume("B") : rb0;
        const typesA = await types(w, "A");
        const typesB = await types(w, "B");
        const [row] = await rows(w);
        if (outcome === "rejected") {
          expect(ra.state).toBe("failed");
          expect(rb.state).toBe("succeeded");
          expect(typesB.filter((t) => t === "operation_taken_over")).toHaveLength(1);
          expect(row).toMatchObject({ owner_run: "B", state: "confirmed" });
          expect(posts(w.s)).toHaveLength(2);
          expect(new Set(posts(w.s).map((p) => (p as Obj)["key"])).size).toBe(2);
        } else {
          expect(ra.state).toBe("succeeded");
          expect(row).toMatchObject({ owner_run: "A", state: "confirmed" });
          // Confirmed once: by A's own outcome or by B's answer, never both.
          const byA = typesA.includes("operation_confirmed");
          expect(row!["confirmed_run"]).toBe(byA ? "A" : "B");
          if (outcome === "confirmed, equal arguments") {
            expect(rb.state).toBe("succeeded");
            expect(typesB.at(-1)).toBe("operation_reused");
          } else {
            expect(rb.state).toBe("failed");
            expect((rb.error as { $args: Value[] }).$args[0]).toBe("idempotency_conflict");
            expect(typesB.at(-1)).toBe("operation_conflict");
          }
          expect(posts(w.s)).toHaveLength(1);
        }
        expect(w.s.erp.postings).toBe(1);
      });
    }
  }
});

/**
 * The orders program of 0.8 packaged under another binding of the same ERP: declared and bound at `url`, its lock
 * entry naming `credential`, and with `rename`, as the connector `ledger` of the module `test.books`. The ERP answers
 * at whatever path the binding names (`reachAnyPath`).
 */
function boundAs(w: OWorld, o: { url?: string; credential?: string; rename?: boolean } = {}) {
  let src = ordersSource("0.8", o.url ?? ERP_URL);
  let key = ERP_KEY;
  if (o.rename) {
    src = src.replace("module test.orders @ 0.1", "module test.books @ 0.1").replace("connector erp =", "connector ledger =").replace(/\berp\.(?=[a-z_]+\()/g, "ledger.").replaceAll("tool.call(erp,", "tool.call(ledger,");
    key = "test.books.ledger";
  }
  const lock = w.pkg.lock as unknown as { connectors: Record<string, Obj> };
  const entry = { ...lock.connectors[ERP_KEY]!, url: o.url ?? ERP_URL, ...(o.credential ? { credential: o.credential } : {}) };
  const r = check(src, "mdt");
  expect(r.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  return buildPackage(r.program!, { ...w.pkg.lock, connectors: { [key]: entry } } as never, undefined, undefined);
}

/** Every request the ERP's gateway is handed reaches the fake ERP, at whatever path its binding names. */
function reachAnyPath(w: OWorld): void {
  const t = w.s.transport;
  w.adapters.connectors = { fetch: (g: { spec: { host: string } }) => (_url: string, init: RequestInit) => t.fetch(g)(ERP_URL, init) } as never;
}

describe("the destination of a claim, the rest", () => {
  const twice = async (a: ReturnType<typeof boundAs>, b: ReturnType<typeof boundAs>, w: OWorld) => {
    expect((await w.rt.startRun({ pkg: a, workflow: "PostOne", input: { m: match("INV-1") }, runId: "A" })).state).toBe("succeeded");
    const r = await w.rt.startRun({ pkg: b, workflow: "PostOne", input: { m: match("INV-1") }, runId: "B" });
    expect(r.state).toBe("succeeded");
    return { claims: Number((await w.db.query<{ n: unknown }>("select count(*) as n from operations"))[0]!.n), sends: posts(w.s).length, reused: (await types(w, "B")).includes("operation_reused") };
  };

  it("is one for https://h and https://h/: one claim, one send; https://H is refused by the compiler, so it cannot be bound", async () => {
    const w = await ordersWorld({ language: "0.8" });
    reachAnyPath(w);
    expect(await twice(boundAs(w, { url: "https://erp.acme.example" }), boundAs(w, { url: "https://erp.acme.example/" }), w)).toEqual({ claims: 1, sends: 1, reused: true });
    const upper = check(ordersSource("0.8", "https://ERP.acme.example/mcp"), "mdt").diagnostics.filter((d) => d.severity === "error").map((d) => d.code);
    expect(upper).toEqual(["MDT-E1402"]);
  });

  it("is two for /mcp and /mcp/, and for another credential name: two claims, two sends (a stated limit)", async () => {
    for (const [x, y] of [[{ url: ERP_URL }, { url: `${ERP_URL}/` }], [{}, { credential: "acme_erp_two" }]] as const) {
      const w = await ordersWorld({ language: "0.8" });
      reachAnyPath(w);
      expect(await twice(boundAs(w, x), boundAs(w, y), w), JSON.stringify([x, y])).toEqual({ claims: 2, sends: 2, reused: false });
    }
  });

  it("is one for two modules whose connectors have other names and the same endpoint, credential and tool: one send", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const r = await twice(w.pkg, boundAs(w, { rename: true }), w);
    expect(r).toEqual({ claims: 1, sends: 1, reused: true });
    expect(await rows(w)).toMatchObject([{ effect: POST, owner_run: "A" }]);
    expect(w.s.erp.postings).toBe(1);
  });
});

// ── Tools of the test world with a scalar result ─────────────────────────────────────────────────────────────────

/** Declarations of the ERP's note tools, put into the connector: a write with a scalar receipt, and one whose receipt is `null`. */
const NOTE_TOOLS = (o: { reversed?: boolean; noteType?: string } = {}): string => `
  tool find_note(key: Text) -> Untrusted<Option<${o.noteType ?? "Text"}>>
    read_only

  tool post_note(${o.reversed ? "b: Text, a: Text" : "a: Text, b: Text"}, key: Text) -> Receipt<${o.noteType ?? "Text"}>
    critical
    idempotency key key
    retry_class reconcilable
    reconcile by find_note

  tool post_mark(a: Text, key: Text) -> Receipt<Option<Text>>
    critical
    idempotency key key
    retry_class idempotent
`;

const NOTE_FLOWS = (noteType = "Text"): string => `
capability ErpNote = tool.call(erp, post_note)
capability ErpMark = tool.call(erp, post_mark)

/// Posts a note of two words, keyed by the first.
workflow Note(a: Text, b: Text) -> Receipt<${noteType}>
  caps   ErpNote
  budget { time: 10m }
{
  effect erp.post_note(a, b) idempotent_by a
}

/// Marks a word, keyed by it.
workflow Mark(a: Text) -> Receipt<Option<Text>>
  caps   ErpMark
  budget { time: 10m }
{
  effect erp.post_mark(a) idempotent_by a
}
`;

const wrapped = (schema: Obj): Obj => ({ type: "object", properties: { result: schema }, required: ["result"], additionalProperties: false });

/** Adds the note tools to the fake ERP: `post_note` answers the note `N-<a>-<b>` (as `noteSchema` says it is), `post_mark` answers null. */
function noteTools(erp: OWorld["s"]["erp"], noteSchema: Obj = { type: "string" }): void {
  const notes = new Map<string, string>();
  const str = { type: "string" };
  erp.tool({ name: "find_note", title: "Find a note", description: "Finds the note a key posted.", inputSchema: { type: "object", properties: { key: str }, required: ["key"], additionalProperties: false }, outputSchema: wrapped({ anyOf: [noteSchema, { type: "null" }] }), annotations: { readOnlyHint: true }, write: false, run: (args) => ({ structured: { result: notes.get(String(args["key"])) ?? null }, text: "note" }) });
  erp.tool({
    name: "post_note",
    title: "Post a note",
    description: "Posts a note.",
    inputSchema: { type: "object", properties: { a: str, b: str, key: str }, required: ["a", "b", "key"], additionalProperties: false },
    outputSchema: wrapped(noteSchema),
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true },
    write: true,
    run: (args) => {
      const key = String(args["key"]);
      if (!notes.has(key)) notes.set(key, `N-${String(args["a"])}-${String(args["b"])}`);
      return { structured: { result: notes.get(key)! }, text: "posted" };
    },
  });
  erp.tool({ name: "post_mark", title: "Mark a word", description: "Marks a word.", inputSchema: { type: "object", properties: { a: str, key: str }, required: ["a", "key"], additionalProperties: false }, outputSchema: wrapped({ anyOf: [str, { type: "null" }] }), annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true }, write: true, run: () => ({ structured: { result: null }, text: "marked" }) });
}

/** The orders program of 0.8 with the note tools and flows, packaged under a lock that pins the ERP's tools as it lists them now. */
async function notePkg(w: OWorld, o: { reversed?: boolean; noteType?: string } = {}) {
  const src = ordersSource("0.8").replace("\n}\n\ncapability ErpDraft", `${NOTE_TOOLS(o)}}\n\ncapability ErpDraft`) + NOTE_FLOWS(o.noteType);
  const r = check(src, "mdt");
  expect(r.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  const listed = await digests(w.s.erp);
  const lock = w.pkg.lock as unknown as { connectors: Record<string, { tools: Record<string, string> }> };
  const entry = lock.connectors[ERP_KEY]!;
  const tools = { ...entry.tools, find_note: listed["find_note"]!, post_note: listed["post_note"]!, post_mark: listed["post_mark"]! };
  return buildPackage(r.program!, { ...w.pkg.lock, connectors: { [ERP_KEY]: { ...entry, tools } } } as never, undefined, undefined);
}

const notes = (w: OWorld): Value[] => w.s.sent.filter((x) => x.tool === "post_note").map((x) => x.arguments!);

describe("a receipt that is not a record", () => {
  it("a scalar result, carried in result: confirmed, and used by a second run", async () => {
    const w = await ordersWorld({ language: "0.8" });
    noteTools(w.s.erp);
    const pkg = await notePkg(w);
    const a = await w.rt.startRun({ pkg, workflow: "Note", input: { a: "x", b: "y" }, runId: "A" });
    expect([a.state, a.result]).toEqual(["succeeded", "N-x-y"]);
    expect(await rows(w)).toMatchObject([{ state: "confirmed", receipt: "N-x-y" }]);
    const b = await w.rt.startRun({ pkg, workflow: "Note", input: { a: "x", b: "y" }, runId: "B" });
    expect([b.state, b.result]).toEqual(["succeeded", "N-x-y"]);
    expect((await types(w, "B")).at(-1)).toBe("operation_reused");
    expect(notes(w)).toHaveLength(1);
  });

  it("a JSON null: confirmed with it, and used by a second run", async () => {
    const w = await ordersWorld({ language: "0.8" });
    noteTools(w.s.erp);
    const pkg = await notePkg(w);
    const a = await w.rt.startRun({ pkg, workflow: "Mark", input: { a: "x" }, runId: "A" });
    expect([a.state, a.result]).toEqual(["succeeded", null]);
    expect(await rows(w)).toMatchObject([{ state: "confirmed", receipt: null, receipt_digest: digest("request", null) }]);
    const b = await w.rt.startRun({ pkg, workflow: "Mark", input: { a: "x" }, runId: "B" });
    expect([b.state, b.result]).toEqual(["succeeded", null]);
    expect((await types(w, "B")).at(-1)).toBe("operation_reused");
    expect(w.s.sent.filter((x) => x.tool === "post_mark")).toHaveLength(1);
  });
});

describe("equal parameters", () => {
  it("are equal by name: two declarations of one tool with two Text parameters in reverse order give other params_digest, and a conflict", async () => {
    const w = await ordersWorld({ language: "0.8" });
    noteTools(w.s.erp);
    const a = await w.rt.startRun({ pkg: await notePkg(w), workflow: "Note", input: { a: "x", b: "y" }, runId: "A" });
    expect(a.state).toBe("succeeded");
    const b = await w.rt.startRun({ pkg: await notePkg(w, { reversed: true }), workflow: "Note", input: { a: "x", b: "y" }, runId: "B" });
    expect(b.state).toBe("failed");
    expect((b.error as { $args: Value[] }).$args[0]).toBe("idempotency_conflict");
    const detail = (b.error as { $args: [string, Obj] }).$args[1];
    expect(detail["claim_params_digest"]).not.toEqual(detail["run_params_digest"]);
    expect((await types(w, "B")).at(-1)).toBe("operation_conflict");
    expect(notes(w)).toEqual([{ a: "x", b: "y", key: expect.any(String) }]);
  });
});

describe("a re-pinned schema", () => {
  it("whose result no longer holds the old receipt holds the second run (receipt_incompatible), scalar and record alike, and sends nothing", async () => {
    // Scalar: the note was Text, and is pinned again as Int.
    const w = await ordersWorld({ language: "0.8" });
    noteTools(w.s.erp);
    expect((await w.rt.startRun({ pkg: await notePkg(w), workflow: "Note", input: { a: "x", b: "y" }, runId: "A" })).state).toBe("succeeded");
    for (const name of ["find_note", "post_note"]) {
      const t = (w.s.erp as unknown as { tools: Array<{ name: string; outputSchema: Obj }> }).tools.find((x) => x.name === name)!;
      t.outputSchema = name === "post_note" ? wrapped({ type: "integer" }) : wrapped({ anyOf: [{ type: "integer" }, { type: "null" }] });
    }
    const b = await w.rt.startRun({ pkg: await notePkg(w, { noteType: "Int" }), workflow: "Note", input: { a: "x", b: "y" }, runId: "B" });
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", reason: "receipt_incompatible" });
    expect(notes(w)).toHaveLength(1);

    // Record: the draft's id was Text, and is pinned again as Int.
    const v = await ordersWorld({ language: "0.8" });
    expect((await postOne(v, "A")).state).toBe("succeeded");
    const tools = (v.s.erp as unknown as { tools: Array<{ name: string; outputSchema: Obj }> }).tools;
    tools.find((x) => x.name === "post_draft_invoice")!.outputSchema = { type: "object", properties: { draft_id: { type: "integer" } }, required: ["draft_id"], additionalProperties: false };
    tools.find((x) => x.name === "find_draft_invoice")!.outputSchema = wrapped({ anyOf: [{ type: "object", properties: { draft_id: { type: "integer" } }, required: ["draft_id"], additionalProperties: false }, { type: "null" }] });
    const listed = await digests(v.s.erp);
    const lock = v.pkg.lock as unknown as { connectors: Record<string, { tools: Record<string, string> }> };
    const entry = lock.connectors[ERP_KEY]!;
    const src = ordersSource("0.8").replace("type DraftId = { draft_id: Text }", "type DraftId = { draft_id: Int }");
    const repinned = buildPackage(check(src, "mdt").program!, { ...v.pkg.lock, connectors: { [ERP_KEY]: { ...entry, tools: { ...entry.tools, post_draft_invoice: listed["post_draft_invoice"]!, find_draft_invoice: listed["find_draft_invoice"]! } } } } as never, undefined, undefined);
    const c = await v.rt.startRun({ pkg: repinned, workflow: "PostOne", input: { m: match("INV-1") }, runId: "C" });
    expect((c.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", reason: "receipt_incompatible" });
    expect(posts(v.s)).toHaveLength(1);
  });
});

describe("a receipt and the class it was obtained under", () => {
  /** The orders program of 0.8 whose ERP connector is of class `cls`, packaged under the world's lock. */
  const ofClass = (w: OWorld, cls: string) => buildPackage(check(ordersSource("0.8").replace("  class   internal\n", `  class   ${cls}\n`), "mdt").program!, w.pkg.lock, undefined, undefined);
  const start = (w: OWorld, rt: Runtime, cls: string, runId: string): Promise<RunRow> => rt.startRun({ pkg: ofClass(w, cls), workflow: "PostOne", input: { m: match("INV-1") }, runId });

  it.each([
    ["restricted", "internal"],
    ["restricted", "confidential"],
    ["internal", "public"],
  ])("one of a %s connector holds a second run whose connector is %s, in this process and in another: it is not sent and not shown", async (first, second) => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await start(w, w.rt, first, "A")).state).toBe("succeeded");
    for (const [rt, runId] of [[w.rt, "B"], [restarted(w), "C"]] as const) {
      const b = await start(w, rt, second, runId);
      expect(b.state).toBe("attention_required");
      expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", owner_state: "confirmed", reason: "receipt_incompatible" });
      expect(await types(w, runId)).toEqual(["operation_scope", "operation_held"]);
      expect((await rt.resume(runId)).state).toBe("attention_required");
      expect(JSON.stringify([await rt.journal.run(runId), await w.db.query("select * from commands where run_id = $1", [runId]), await w.db.query("select * from events where run_id = $1", [runId])])).not.toContain("D-INV-1");
    }
    expect(posts(w.s)).toHaveLength(1);
  });

  it.each([
    ["internal", "internal"],
    ["internal", "restricted"],
    ["confidential", "restricted"],
  ])("one of a %s connector is used by a second run whose connector is %s", async (first, second) => {
    const w = await ordersWorld({ language: "0.8" });
    const a = await start(w, w.rt, first, "A");
    const b = await start(w, restarted(w), second, "B");
    expect(b.state).toBe("succeeded");
    expect(b.result).toEqual(a.result);
    expect(posts(w.s)).toHaveLength(1);
  });

  it("of an owner whose package cannot be read is taken for restricted", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await start(w, w.rt, "public", "A")).state).toBe("succeeded");
    const rt = restarted(w);
    const loaded = (rt as unknown as { loaded: (h: string, run?: RunRow) => Promise<unknown> }).loaded.bind(rt);
    const spy = vi.spyOn(rt as unknown as { loaded: (h: string, run?: RunRow) => Promise<unknown> }, "loaded").mockImplementation(async (h, run) => {
      if (run?.run_id === "A") throw new CompilerFailure("trap", "link", "made-up trap");
      return loaded(h, run);
    });
    try {
      expect(((await start(w, rt, "confidential", "B")).attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", reason: "receipt_incompatible" });
      expect((await start(w, rt, "restricted", "C")).state).toBe("succeeded");
    } finally {
      spy.mockRestore();
    }
    expect((await rt.resume("B")).state).toBe("succeeded");
    expect(posts(w.s)).toHaveLength(1);
  });

  it.each([
    ["restricted", "internal"],
    ["internal", "restricted"],
  ])("an owner of a %s connector that has not settled is not asked by a run whose connector is %s; the owner settles it itself", async (first, second) => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    expect((await start(w, w.rt, first, "A")).state).toBe("attention_required");
    const b = await start(w, w.rt, second, "B");
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", reason: "not_reconcilable" });
    expect(finds(w)).toEqual([]);
    expect((await reconcile(w, "A")).state).toBe("succeeded");
    expect((await w.rt.resume("B")).state).toBe(second === "restricted" ? "succeeded" : "attention_required");
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe("the named arguments of a write's call", () => {
  it("are every parameter but the key, by name, in a call without the key; undefined when the values do not match in number", async () => {
    const w = await ordersWorld({ language: "0.8" });
    noteTools(w.s.erp);
    const of = async (reversed: boolean) => {
      const pkg = await notePkg(w, { reversed });
      const c = new Connectors({ program: linkedProgram(pkg.program, {}), lock: pkg.lock });
      return { c, tool: c.tool("erp", "post_note") };
    };
    const { c, tool } = await of(false);
    expect(c.named(tool, ["x", "y"])).toEqual({ a: "x", b: "y" });
    expect(Object.keys(c.named(tool, ["x", "y"])!)).not.toContain("key");
    expect(c.named(tool, ["x"])).toBeUndefined();
    expect(c.named(tool, ["x", "y", "z"])).toBeUndefined();
    const r = await of(true);
    expect(r.c.named(r.tool, ["x", "y"])).toEqual({ b: "x", a: "y" });
    // A parameter named __proto__ is a member of its own and sets no prototype (as args defines it).
    const proto = c.named({ ...tool, def: { ...tool.def, params: [{ name: "__proto__" }, ...tool.def.params.slice(1)] } } as never, ["x", "y"])!;
    expect(Object.getPrototypeOf(proto)).toBe(Object.prototype);
    expect(Object.keys(proto)).toEqual(["__proto__", "b"]);
  });
});

describe("a cancel answer through the configuration's adapter", () => {
  const program = (language: string) => `mandate @ ${language}

module test.cancel @ 0.1

use std.{git}

/// An issue of the tracker.
type Issue = { id: Text }

capability PR = git.pr("company/backend")

workflow Follow(issue: Issue) -> Bool
  caps    PR
  budget  { time: 10m }
{
  effect git.comment(issue, "fixed")
    idempotent_by issue.id
  true
}
`;

  for (const language of ["0.8", "0.7"] as const) {
    it(`late, after a reconciliation confirmed the action: ${language === "0.8" ? "0.8 writes nothing of it" : "0.7 writes it, as 1.0.0 did"}`, async () => {
      const tool = new SimTool("git.comment", "reconcilable").then("lose_response");
      let asked = false;
      let answer!: () => void;
      const late = new Promise<void>((r) => (answer = r));
      (tool as unknown as ToolAdapter).cancel = async () => {
        asked = true;
        await late;
        return { cancelled: "made-up: never posted" };
      };
      const alice = EvidenceSigner.generate();
      const w = await world(program(language), { tools: [tool], lock: { modules: {}, members: { alice: { keys: [alice.keyId] } }, roles: { owner: ["alice"] } } as never, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
      expect((await w.rt.startRun({ pkg: w.pkg, workflow: "Follow", input: { issue: { id: "BUG-7" } }, runId: "R" })).state).toBe("attention_required");
      const [action] = await w.rt.journal.actions("R");
      expect(action!.state).toBe("unknown_outcome");
      const cancelling = w.rt.cancelAction("R", action!.operation_key);
      await until(() => asked, "the cancel's question");
      const signed = await reconciliation(w as OWorld, alice, "R", action!.operation_key);
      expect((await w.rt.reconcileAction("R", action!.operation_key, signed)).state).toBe("succeeded");
      const before = { events: (await w.rt.journal.events("R")).map((e) => e.type), outbox: await w.db.query("select state from outbox where run_id = 'R'") };
      answer();
      await cancelling;
      const after = { events: (await w.rt.journal.events("R")).map((e) => e.type), outbox: await w.db.query("select state from outbox where run_id = 'R'") };
      const state = (await w.rt.journal.actions("R"))[0]!.state;
      if (language === "0.8") {
        // The answer is written only from the state it was asked in: the confirmed action, its outbox and events stay.
        expect(state).toBe("confirmed");
        expect(after).toEqual(before);
      } else {
        // As in 1.0.0: the late answer is written over the confirmation.
        expect(state).toBe("cancelled");
        expect(after.events.slice(before.events.length)).toEqual(["action_cancelled"]);
      }
    });
  }
});

describe("git.open_pr in a 0.8 run", () => {
  const opening = (language: string) => `mandate @ ${language}

module test.pr @ 0.1

use std.{git}

type Change = { files: List<Text> }

capability Pr = git.pr("example/api")

contract Listed(c: Change) {
  accept listed "The change names its files" by static true
}

workflow Opening(c: Change) -> Text
  caps   Pr
  budget { steps: 4 }
{
  let ok = verify c against Listed(c)
  let pr = effect git.open_pr(ok) idempotent_by "pr"
  "opened"
}
`;

  it("claims nothing: no row, no operation event but operation_scope, each run sends as in 0.7, and a reconciliation of its confirmed action writes nothing", async () => {
    const sent: Record<string, Value[]> = {};
    for (const language of ["0.7", "0.8"] as const) {
      const pr = new SimTool("git.open_pr");
      const alice = EvidenceSigner.generate();
      const w = await world(opening(language), { tools: [pr], lock: { modules: {}, members: { alice: { keys: [alice.keyId] } }, roles: { owner: ["alice"] } } as never, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
      for (const runId of ["A", "B"]) expect((await w.rt.startRun({ pkg: w.pkg, workflow: "Opening", input: { c: { files: ["a.ts"] } }, runId })).state).toBe("succeeded");
      expect(await w.db.query("select * from operations")).toEqual([]);
      const g = (await w.db.query<{ type: string }>("select type from events where type like 'operation_%' order by run_id, seq")).map((e) => e.type);
      expect(g).toEqual(language === "0.8" ? ["operation_scope", "operation_scope"] : []);
      sent[language] = pr.executions.map((e) => e.params);
      expect(pr.executions).toHaveLength(2);
      const [action] = await w.rt.journal.actions("A");
      expect(action!.state).toBe("confirmed");
      const n = (await w.rt.journal.events("A")).length;
      await w.rt.reconcileAction("A", action!.operation_key, await reconciliation(w as OWorld, alice, "A", action!.operation_key)).catch(() => undefined);
      // 0.8 asks nothing of a confirmed action and writes nothing; 0.7 asks the adapter, as 1.0.0 did.
      if (language === "0.8") {
        expect((await w.rt.journal.events("A")).length).toBe(n);
        expect(pr.reconciles).toEqual([]);
      } else expect(pr.reconciles).toEqual([action!.operation_key]);
    }
    expect(sent["0.8"]).toEqual(sent["0.7"]);
  });
});

describe("the search order, the rest", () => {
  const postTwo = (w: OWorld, runId: string, a: Obj, b: Obj): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostTwo", input: { a, b }, runId });

  it("a resume after a same-run conflict throws it again from <node>/reuse without reading the claim; another request digest there is nondeterministic_replay", async () => {
    for (const tamper of [false, true]) {
      const w = await ordersWorld({ language: "0.8" });
      w.faults.arm("after_operation", (i) => i.kind === "conflict");
      await crashed(postTwo(w, "R", match("INV-1"), match("INV-1", "PO-2")));
      const reuse = (await w.db.query<{ command_id: string }>("select command_id from commands where run_id = 'R' and kind = 'reuse'")).map((c) => c.command_id);
      expect(reuse).toHaveLength(1);
      expect(reuse[0]).toMatch(/\/reuse$/);
      if (tamper) await w.db.query("update commands set request_digest = 'sha256:made-up' where run_id = 'R' and kind = 'reuse'");
      const { log, restore } = logged(w.db);
      const r = await w.rt.resume("R");
      restore();
      expect(log.filter((q) => /\boperations\b/.test(q))).toEqual([]);
      if (tamper) {
        expect([r.state, (r.attention as Obj)["violation"]]).toEqual(["attention_required", "nondeterministic_replay"]);
        await expect(w.rt.replayRun("R")).rejects.toMatchObject({ code: "nondeterministic_replay" });
      } else {
        expect(r.state).toBe("failed");
        expect((r.error as { $args: Value[] }).$args[0]).toBe("idempotency_conflict");
        expect(await w.rt.replayRun("R")).toEqual({ status: "failed", error: r.error });
      }
      expect(posts(w.s)).toHaveLength(1);
    }
  });

  it("a replay refuses a reused receipt whose recorded request digest is another, and gives it when it is the call's own", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A")).state).toBe("succeeded");
    const b = await postOne(w, "B");
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reused"]);
    expect(await w.rt.replayRun("B")).toEqual({ status: "complete", value: b.result });
    await w.db.query("update commands set request_digest = 'sha256:made-up' where run_id = 'B' and kind = 'reuse'");
    await expect(w.rt.replayRun("B")).rejects.toMatchObject({ code: "nondeterministic_replay" });
    expect(posts(w.s)).toHaveLength(1);
  });

  it("a batch commit step's item refused a person is read from <item>/refused by the replay, as today; its claim, never committed, is taken over by a later run", async () => {
    const w = await ordersWorld({ language: "0.8", approve: true });
    // Accepted by a runtime whose scheduler drives nothing; by the time the run is driven its policy hands the write to
    // the clerk (written here into the run): a batch commit step's item, which no person is asked about.
    const scheduled = new Runtime(w.db, w.adapters, w.faults, { start: async () => undefined, wake: async () => undefined }, { artifacts: w.rt.artifacts, signer: w.rt.signer, decisions: { keys: new TrustedKeys([w.alice!.publicKey]) } });
    expect((await scheduled.startRun({ pkg: w.pkg, workflow: "PostAll", input: { ms: [match("INV-1"), match("INV-2")] }, runId: "M" })).state).toBe("accepted");
    await w.db.query("update runs set policy = $1::jsonb where run_id = 'M'", [JSON.stringify({ ...((await w.rt.journal.run("M")).policy as Obj), ...byClerk })]);
    const r = await w.rt.resume("M");
    const refused = (await w.db.query<{ command_id: string }>("select command_id from commands where run_id = 'M' and kind = 'refusal' order by command_id")).map((c) => c.command_id);
    expect(refused).toHaveLength(2);
    expect(refused.every((c) => c.endsWith("/refused"))).toBe(true);
    // The item claims before its authorization is decided; refused, its action is never committed.
    expect(await rows(w)).toMatchObject([{ owner_run: "M", state: "claimed" }, { owner_run: "M", state: "claimed" }]);
    expect(await types(w, "M")).toEqual(["operation_scope", "operation_claimed", "operation_claimed"]);
    expect(posts(w.s)).toHaveLength(0);
    expect((await events(w, "M")).find((e) => e.type === "map_ended")!.data["outcomes"]).toEqual(["PolicyDenied", "PolicyDenied"]);
    const { log, restore } = logged(w.db);
    const replay = await w.rt.replayRun("M");
    restore();
    expect(replay).toMatchObject({ status: r.state === "succeeded" ? "complete" : "failed" });
    expect(log.filter((q) => /\boperations\b/.test(q))).toEqual([]);
    // M has ended: a later run with the same business key takes the claim over (never_committed) and sends once.
    expect((await postOne(w, "B")).state).toBe("succeeded");
    expect((await g3(w, "B")).find((e) => e.type === "operation_taken_over")!.data).toMatchObject({ previous_run: "M", why: "never_committed" });
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe("one run, two nodes with one key, the rest", () => {
  it("the second holds (receipt_incompatible) when the first's confirmed receipt does not fit its tool, and sends nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_operation", (i) => i.kind === "confirm");
    await crashed(w.rt.startRun({ pkg: w.pkg, workflow: "PostTwo", input: { a: match("INV-1"), b: match("INV-1") }, runId: "R" }));
    await w.db.query(`update operations set receipt = '{"draft_id": 7}'::jsonb`);
    const r = await w.rt.resume("R");
    expect((r.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "R", reason: "receipt_incompatible" });
    expect(posts(w.s)).toHaveLength(1);
  });

  it("the second takes the claim over when the program handled the first's Rejected, sends once; the replay ends partial at the first, as today", async () => {
    const w = await ordersWorld({ language: "0.8" });
    const pkg = withWorkflow(
      w,
      `/// Posts a match, and posts it again when the ERP refused it.
workflow PostAgain(m: Match) -> Receipt<DraftId>
  caps   ErpDraft
  budget { time: 10m }
{
  let first = effect erp.post_draft_invoice(m) idempotent_by m.invoice_no
  on error(Rejected(why, detail)) => false
  effect erp.post_draft_invoice(m) idempotent_by m.invoice_no
}
`,
    );
    w.s.before = (sent, erp) => {
      if (sent.tool !== "post_draft_invoice") return;
      erp.errorCode = -32602;
      erp.faults.push("jsonrpc_error");
      w.s.before = undefined;
    };
    const r = await w.rt.startRun({ pkg, workflow: "PostAgain", input: { m: match("INV-1") }, runId: "R" });
    expect(r.state, JSON.stringify(r.error ?? r.attention)).toBe("succeeded");
    expect(await types(w, "R")).toEqual(["operation_scope", "operation_claimed", "operation_taken_over", "operation_confirmed"]);
    const keys = posts(w.s).map((p) => (p as Obj)["key"]);
    expect(keys).toHaveLength(2);
    expect(new Set(keys).size).toBe(2);
    expect(w.s.erp.postings).toBe(1);
    expect((await w.rt.replayRun("R")).status).toBe("partial");
  });
});

describe("a lead's sub-program of 0.8", () => {
  let checker: WorkerChecker;
  beforeAll(async () => {
    checker = await planChecker();
  }, 60_000);
  afterAll(async () => {
    await checker.close();
  });

  const PLANNING = `
capability ModelStd = model.infer(tier: standard)

agent Lead {
  role   "Posts what is left."
  caps   ModelStd
  budget { tokens: 60k, steps: 30 }
  skill finish(ms: List<Match>) -> Inferred<Text> ! {Model}
}

/// A lead posts the matches, by a sub-program within the envelope.
workflow Plan(ms: List<Match>) -> Inferred<Text>
  envelope {
    owner   owner
    caps    ModelStd, ErpDraft
    budget  { tokens: 200k, steps: 400, agents: 12 }
  }
{
  plan Lead.finish(ms) within envelope
}
`;

  const SUB = `mandate @ 0.8

module test.orders.plan_1 @ 0.1

use test.orders

workflow Post() -> Receipt<DraftId>
  caps   ErpDraft
  budget { tokens: 20k, steps: 40, agents: 4, time: 10m }
{
  effect erp.post_draft_invoice(Match { invoice_no: "INV-1", order: Order { order_no: "PO-1", vendor_id: "V1", total_cents: 1000 } }) idempotent_by "INV-1"
}
`;

  it("uses another run's receipt: its reuse command names the sub-program it is inside, and nothing is sent", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A")).state).toBe("succeeded");
    const src = ordersSource("0.8").replace("use std.{tool}", "use std.{tool, model}") + PLANNING;
    const c = check(src, "mdt");
    expect(c.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
    const pkg = buildPackage(c.program!, w.pkg.lock, undefined, undefined);
    const rt = new Runtime(w.db, w.adapters, w.faults, undefined, { artifacts: w.rt.artifacts, signer: w.rt.signer, decisions: { keys: new TrustedKeys([w.alice!.publicKey]) }, plan: { checker } });
    const ops = Object.entries(load(SUB, "mdt").program!.defs).map(([name, d]) => ({ op: "add", path: `/defs/${name}`, value: d as unknown as Value }));
    const { chat } = leadChat([[toolUse("s1", "submit_program", { base: baseOf("test.orders", 1, "mandate/0.8" as never), ops })], [toolUse("done", "finish", { result: "done" })]]);
    w.adapters.loop = { chat, sandbox: new MxcAdapter({ host: new SimSandboxHost(), schemaVersion: "0.8.0", modelEndpoints: {}, modelsInControlPlane: true }) };
    await rt.approveEnvelope(pkg, signDecision(w.alice!, shownPackage(pkg.hash, "owner"), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) }));
    const r = await rt.startRun({ pkg, workflow: "Plan", input: { ms: [match("INV-1")] }, runId: "P" });
    expect(r.state, JSON.stringify(r.error ?? r.attention ?? r.waiting)).toBe("succeeded");
    const reuse = await w.db.query<{ command_id: string; inside: string | null }>("select command_id, inside from commands where run_id = 'P' and kind = 'reuse'");
    expect(reuse).toEqual([{ command_id: expect.stringMatching(/^\/defs\/Plan\/body\/0\/value\/program\/1\/.*\/reuse$/), inside: "/defs/Plan/body/0/value/program/1" }]);
    expect((await types(w, "P")).filter((t) => t !== "operation_scope")).toEqual(["operation_reused"]);
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe("a change set of 0.8", () => {
  it("whose two members share the set's key claims nothing: no row, no operation event but operation_scope, each member sent with its own action and authorization", async () => {
    const modules = acmeModules();
    const alice = EvidenceSigner.generate();
    const roles = Object.fromEntries(["identity_owner", "core_owner", "support_platform_owner", "search_owner", "agent_owner", "db_owner", "architect"].map((r) => [r, ["alice"]]));
    const lock = { ...lockFor(modules), members: { alice: { keys: [alice.keyId] } }, roles } as never;
    const src = LAND.replace("mandate @ 0.3", "mandate @ 0.8").replace("    member mcp = git.merge(m)\n", "").replace("order auth, core, mcp", "order auth, core").replace("capability Repos", 'role architect "Architect"\n\ncapability Repos')
      // E0405 in 0.8: a member that cannot be undone takes the value of a `verify` of a variable, against a contract that
      // names the variable and whose criterion an architect approves.
      .replace("use std.{component, git}", "use std.{component, git, human}")
      .replace("workflow Land", 'contract ChangeApproved(change: Change) {\n  accept approved "An architect approves the change" by human.approve(role: architect)\n}\n\nworkflow Land')
      .replace('let a = verify Change { files: ["src/token.ts"] } against ChangeAccepted(Change { files: ["src/token.ts"] })', 'let ca = Change { files: ["src/token.ts"] }\n  let a = verify ca against ChangeApproved(ca)')
      .replace('let c = verify Change { files: ["src/main/java/Api.java"] } against ChangeAccepted(Change { files: ["src/main/java/Api.java"] })', 'let cc = Change { files: ["src/main/java/Api.java"] }\n  let c = verify cc against ChangeApproved(cc)');
    const merge = new SimTool("git.merge", "reconcilable");
    const w = await world(src, { modules, lock, tools: [merge], decisions: { keys: new TrustedKeys([alice.publicKey]) } });
    let run = await w.rt.startRun({ pkg: w.pkg, workflow: "Land", input: { task: "add scope" }, runId: "cs" });
    for (let n = 0; run.state === "waiting" && n < 10; n++) {
      const signed = signDecision(alice, await w.rt.shown("cs", "wait"), { kind: "approve", member: "alice", at: new Date(w.adapters.clock.now()) });
      run = await w.rt.decideAction("cs", { sender: "alice", messageId: `m${n}` }, { signed });
    }
    expect(run.state, JSON.stringify(run.error ?? run.attention ?? run.waiting)).toBe("succeeded");
    expect(await w.db.query("select * from operations")).toEqual([]);
    expect((await w.db.query<{ type: string }>("select type from events where type like 'operation_%'")).map((e) => e.type)).toEqual(["operation_scope"]);
    expect(merge.executions).toHaveLength(2);
    expect(new Set(merge.executions.map((e) => e.operationKey)).size).toBe(2);
    expect(new Set(merge.executions.map((e) => e.authorization)).size).toBe(2);
  });
});

describe("a held run and mandate cancel, the rest", () => {
  /** Cancels run `runId`, held for `reason` with no open action of its own: it ends cancelled, and nothing is sent. */
  const cancelHeld = async (w: OWorld, runId: string, reason: string): Promise<void> => {
    const held = await w.rt.journal.run(runId);
    expect([held.state, ((held.attention as Obj | null)?.["operation_held"] as Obj | undefined)?.["reason"]]).toEqual(["attention_required", reason]);
    const sent = posts(w.s).length;
    expect((await w.rt.cancelRun(runId)).state).toBe("cancelled");
    expect(posts(w.s)).toHaveLength(sent);
  };

  it("ends a second run cancelled when it holds not_applied or unknown", async () => {
    const notApplied = await ordersWorld({ language: "0.8" });
    notApplied.faults.arm("after_commit");
    await crashed(postOne(notApplied, "A"));
    await postOne(notApplied, "B");
    await cancelHeld(notApplied, "B", "not_applied");

    const unknown = await ordersWorld({ language: "0.8" });
    await unsent(unknown, "A");
    failFinds(unknown);
    await postOne(unknown, "B");
    await cancelHeld(unknown, "B", "unknown");
  });

  it("ends the owner cancelled when it holds receipt_incompatible at its gate: its action is prepared with an outbox row, and not open", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await unsent(w, "A");
    await w.db.query(
      "update operations set state = 'confirmed', receipt = $1::jsonb, receipt_digest = $2, confirmed_run = 'B', confirmed_seq = 1, confirmed_hash = 'sha256:made-up'",
      [JSON.stringify({ draft_id: 7 }), digest("request", { draft_id: 7 })],
    );
    const a = await reconcile(w, "A");
    expect((a.attention as Obj)["operation_held"]).toMatchObject({ owner_run: "A", reason: "receipt_incompatible" });
    expect((await actionOf(w, "A")).state).toBe("prepared");
    expect(await outbox(w, "A")).toEqual(["pending"]);
    await cancelHeld(w, "A", "receipt_incompatible");
    expect((await actionOf(w, "A")).state).toBe("prepared");
    expect(w.s.erp.postings).toBe(0);
  });
});

describe("the prepare command of a call that does not send", () => {
  it("comes before its reuse command when it conflicts, and before its hold; a resume reads it and does not write it again", async () => {
    const prepares = async (w: OWorld, runId: string): Promise<string[]> =>
      (await events(w, runId)).filter((e) => e.type === "command_dispatched" && String(e.data["command"]).endsWith("/prepare")).map((e) => String(e.data["command"]));
    const w = await ordersWorld({ language: "0.8" });
    await postOne(w, "A");
    expect((await postOne(w, "D", match("INV-1", "PO-2"))).state).toBe("failed");
    const cmds = (await events(w, "D")).filter((e) => e.type === "command_dispatched").map((e) => String(e.data["command"]));
    expect(cmds.findIndex((c) => c.endsWith("/prepare"))).toBeGreaterThanOrEqual(0);
    expect(cmds.findIndex((c) => c.endsWith("/prepare"))).toBeLessThan(cmds.findIndex((c) => c.endsWith("/reuse")));

    const h = await ordersWorld({ language: "0.8" });
    await postOne(h, "A", match("INV-1"), byClerk);
    const b = await postOne(h, "B");
    expect((b.attention as Obj)["operation_held"]).toMatchObject({ reason: "owner_active" });
    const held = (await events(h, "B")).find((e) => e.type === "operation_held")!;
    const prepare = (await events(h, "B")).find((e) => e.type === "command_dispatched" && String(e.data["command"]).endsWith("/prepare"))!;
    expect(prepare.seq).toBeLessThan(held.seq);
    expect((await h.rt.resume("B")).state).toBe("attention_required");
    expect(await prepares(h, "B")).toEqual([prepare.data["command"]]);
    expect(posts(h.s)).toHaveLength(0);
  });
});

describe("a business key that is null", () => {
  const POST_KEYED = `
/// Posts a match under the business key it is given, which may be none.
workflow PostKeyed(m: Match, k: Option<Text>) -> Receipt<DraftId>
  caps   ErpDraft
  budget { time: 10m }
{
  effect erp.post_draft_invoice(m) idempotent_by k
}
`;
  const postKeyed = (w: OWorld, runId: string, m: Obj): Promise<RunRow> =>
    w.rt.startRun({ pkg: withWorkflow(w, POST_KEYED), workflow: "PostKeyed", input: { m, k: null }, runId });

  it("is a key like any other: a second run with equal arguments uses the receipt, one with other arguments conflicts; one send", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postKeyed(w, "A", match("INV-1"))).state).toBe("succeeded");
    expect(await rows(w)).toMatchObject([{ owner_run: "A", state: "confirmed" }]);
    expect((await postKeyed(w, "B", match("INV-1"))).state).toBe("succeeded");
    expect(await types(w, "B")).toEqual(["operation_scope", "operation_reused"]);
    const c = await postKeyed(w, "C", match("INV-1", "PO-2"));
    expect(c.state).toBe("failed");
    expect(c.error).toMatchObject({ $tag: "Rejected", $args: ["idempotency_conflict", expect.anything()] });
    expect(await types(w, "C")).toEqual(["operation_scope", "operation_conflict"]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });
});

describe("the gate outside a commit, when the action moved after its caller read it", () => {
  for (const halted of [false, true]) {
    it(`a resume held before the gate while the owner's reconciliation confirms the action${halted ? " in a halted scope" : ""} is fenced out: one action_confirmed`, async () => {
      const w = await ordersWorld({ language: "0.8" });
      w.s.erp.writeFaults.push("lose_response");
      expect((await postOne(w, "A")).state).toBe("attention_required");
      expect((await postOne(w, "B")).state).toBe("succeeded");
      // A's own reconciliation asks, and is held at its query.
      let letFind!: () => void;
      const findGo = new Promise<void>((r) => (letFind = r));
      let asking = false;
      w.s.before = async (sent) => {
        if (sent.tool !== "find_draft_invoice" || asking) return;
        asking = true;
        await findGo;
      };
      const reconciled = reconcile(w, "A");
      await until(() => asking, "A's own query");
      // A resume reads unknown_outcome and is held as it enters the gate.
      const gate = w.rt.journal.gate.bind(w.rt.journal);
      let letGate!: () => void;
      const gateGo = new Promise<void>((r) => (letGate = r));
      let entered = false;
      const spy = vi.spyOn(w.rt.journal, "gate").mockImplementation(async (...args) => {
        entered = true;
        await gateGo;
        return gate(...args);
      });
      const resumed = w.rt.resume("A");
      await until(() => entered, "the resume at the gate");
      // A halt revokes the resume's lease; without it, the answer's drive takes the lease.
      if (halted) await w.rt.halt({ tenant: (await w.rt.journal.run("A")).tenant });
      letFind();
      await reconciled;
      expect((await actionOf(w, "A")).state).toBe("confirmed");
      letGate();
      await expect(resumed).resolves.toBeDefined();
      spy.mockRestore();
      expect((await w.rt.journal.run("A")).state).toBe(halted ? "cancelled" : "succeeded");
      expect((await events(w, "A")).filter((e) => e.type === "action_confirmed")).toHaveLength(1);
      expect(w.s.erp.postings).toBe(1);
    });
  }

  it("acts only from the state its caller read: called for unknown_outcome on a confirmed action, it returns the action and writes nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.s.erp.writeFaults.push("lose_response");
    await postOne(w, "A");
    expect((await postOne(w, "B")).state).toBe("succeeded");
    expect((await reconcile(w, "A")).state).toBe("succeeded");
    const action = await actionOf(w, "A");
    expect(action.state).toBe("confirmed");
    const [row] = await rows(w);
    const claim = { key: row!["claim_key"] as string, tenant: "made-up", destination: "made-up", paramsDigest: row!["params_digest"] as string, effect: POST, node: "/defs/PostOne/body", fits: () => true, above: async () => false, contract: undefined, contractOf: async () => undefined, ask: async () => ({ unknown: "made-up" }) };
    const n = (await events(w, "A")).length;
    const { fence } = await w.rt.journal.run("A");
    for (const [adoptOnly, from] of [[true, "unknown_outcome"], [false, "dispatched"]] as const) {
      const step = await w.rt.journal.gate("A", fence, action.operation_key, claim as never, adoptOnly, from);
      expect(step).toMatchObject({ step: "settled", action: { operation_key: action.operation_key, state: "confirmed" } });
    }
    expect((await events(w, "A")).length).toBe(n);
  });
});

describe("a late answer after a whole cycle of the action's states", () => {
  const program = `mandate @ 0.8

module test.cycle @ 0.1

use std.{git}

/// An issue of the tracker.
type Issue = { id: Text }

capability PR = git.pr("company/backend")

workflow Follow(issue: Issue) -> Bool
  caps    PR
  budget  { time: 10m }
{
  effect git.comment(issue, "fixed")
    idempotent_by issue.id
  true
}
`;
  /** A run whose first send timed out before it reached the system: unknown_outcome, nothing applied. */
  const cycled = async (tool: SimTool) => {
    const alice = EvidenceSigner.generate();
    const w = await world(program, { tools: [tool], lock: { modules: {}, members: { alice: { keys: [alice.keyId] } }, roles: { owner: ["alice"] } } as never, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
    expect((await w.rt.startRun({ pkg: w.pkg, workflow: "Follow", input: { issue: { id: "BUG-7" } }, runId: "R" })).state).toBe("attention_required");
    const [action] = await w.rt.journal.actions("R");
    expect(action!.state).toBe("unknown_outcome");
    return { w, alice, op: action!.operation_key };
  };

  it("of a reconciliation asked before another drove a resend whose answer was lost writes nothing: no third send", async () => {
    const tool = new SimTool("git.comment", "reconcilable").then("timeout", "lose_response");
    const reconcile0 = tool.reconcile.bind(tool);
    let calls = 0;
    let release!: () => void;
    const late = new Promise<void>((r) => (release = r));
    // The first question's answer is the one of the moment it was asked ("not applied"), held until the test lets it go.
    tool.reconcile = async (o: string) => {
      const answer = await reconcile0(o);
      if (++calls === 1) await late;
      return answer;
    };
    const { w, alice, op } = await cycled(tool);
    const held = w.rt.reconcileAction("R", op, await reconciliation(w as OWorld, alice, "R", op));
    await until(() => calls === 1, "the held question");
    // Another reconciliation is answered "not applied": the action is sent again, and that answer is lost.
    expect((await w.rt.reconcileAction("R", op, await reconciliation(w as OWorld, alice, "R", op))).state).toBe("attention_required");
    expect(tool.executions).toHaveLength(2);
    expect((await w.rt.journal.actions("R"))[0]!.state).toBe("unknown_outcome");
    const before = (await w.rt.journal.events("R")).map((e) => e.type);
    release();
    await held;
    expect(tool.executions).toHaveLength(2);
    expect((await w.rt.journal.actions("R"))[0]!.state).toBe("unknown_outcome");
    expect((await w.rt.journal.events("R")).map((e) => e.type)).toEqual(before);
  });

  it("of a cancel asked before a reconciliation drove a resend whose answer was lost writes nothing: the action stays unknown_outcome", async () => {
    const tool = new SimTool("git.comment", "reconcilable").then("timeout", "lose_response");
    let asked = false;
    let release!: () => void;
    const late = new Promise<void>((r) => (release = r));
    (tool as unknown as ToolAdapter).cancel = async () => {
      asked = true;
      await late;
      return { cancelled: "made-up: never posted" };
    };
    const { w, alice, op } = await cycled(tool);
    const cancelling = w.rt.cancelAction("R", op);
    await until(() => asked, "the cancel's question");
    expect((await w.rt.reconcileAction("R", op, await reconciliation(w as OWorld, alice, "R", op))).state).toBe("attention_required");
    expect(tool.executions).toHaveLength(2);
    const before = (await w.rt.journal.events("R")).map((e) => e.type);
    release();
    await cancelling;
    expect((await w.rt.journal.actions("R"))[0]!.state).toBe("unknown_outcome");
    expect((await w.rt.journal.events("R")).map((e) => e.type)).toEqual(before);
  });
});

/**
 * Holds one statement of a transaction until `go` resolves: the first statement whose text contains `marker`, or,
 * with `after`, the statement that follows it in the same transaction (so that what `marker` locked stays locked).
 * `reached` is set when it is held. Only one statement is held. On PostgreSQL each transaction has its own connection.
 */
function holdStatement(w: OWorld, marker: string, go: Promise<void>, after = false): { reached: () => boolean; restore: () => void } {
  let reached = false;
  let armed = true;
  const tx0 = w.db.tx.bind(w.db);
  const spy = vi.spyOn(w.db, "tx").mockImplementation(((fn: (tx: Tx) => Promise<unknown>) =>
    tx0((tx) => {
      let seen = false;
      return fn({
        query: async (sql: string, params?: unknown[]) => {
          if (armed && (after ? seen : sql.includes(marker))) {
            armed = false;
            reached = true;
            await go;
          }
          if (sql.includes(marker)) seen = true;
          return tx.query(sql, params);
        },
      } as Tx);
    })) as never);
  return { reached: () => reached, restore: () => spy.mockRestore() };
}

/** Transactions of this test's schema waiting for a row of `operations` another holds (PostgreSQL's tuple locks). */
async function waitingOnOperations(w: OWorld): Promise<number> {
  const [r] = await w.db.query<{ n: unknown }>(
    `select count(*) as n from pg_locks l join pg_class c on c.oid = l.relation join pg_namespace s on s.oid = c.relnamespace
     where l.locktype = 'tuple' and c.relname = 'operations' and s.nspname = current_schema()`,
  );
  return Number(r!.n);
}

describe.skipIf(!process.env["MANDATE_TEST_DATABASE_URL"])("the check of old actions, on PostgreSQL", () => {
  it("decides that the claim is absent and that an old action is open in one snapshot: a claim confirmed meanwhile is used, not held legacy_open", async () => {
    const w = await ordersWorld({ language: "0.8" });
    let go!: () => void;
    const held = holdStatement(w, "operation_scheme is null", new Promise<void>((r) => (go = r)));
    // A's claim step is held at the check of old actions, its transaction open.
    const a = postOne(w, "A");
    await until(held.reached, "A at the check of old actions");
    held.restore();
    // B claims, sends and confirms; then a run of 0.7 prepares the same effect and waits for a person.
    expect((await postOne(w, "B")).state).toBe("succeeded");
    const old = buildPackage(check(ordersSource("0.7"), "mdt").program!, w.pkg.lock, undefined, undefined);
    expect((await w.rt.startRun({ pkg: old, workflow: "PostOne", input: { m: match("INV-2") }, runId: "old", ...byClerk })).state).toBe("waiting");
    go();
    const r = await a;
    expect(r.state, JSON.stringify(r.attention)).toBe("succeeded");
    expect(await types(w, "A")).toEqual(["operation_scope", "operation_reused"]);
    expect(posts(w.s)).toHaveLength(1);
  });
});

describe.skipIf(!process.env["MANDATE_TEST_DATABASE_URL"])("the owner's outcome and another run's answer, on PostgreSQL, one holding the row's lock", () => {
  for (const outcome of ["confirmed", "rejected"] as const) {
    for (const first of ["A", "B"] as const) {
      it(`${outcome}: ${first} holds the row's lock and the other waits on it; released, one application, and the second run ends by it`, async () => {
        const w = await ordersWorld({ language: "0.8" });
        if (outcome === "rejected") {
          w.s.before = (sent, erp) => {
            if (sent.tool !== "post_draft_invoice") return;
            erp.errorCode = -32602;
            erp.faults.push("jsonrpc_error");
            w.s.before = undefined;
          };
        }
        const owner = w.faults.barrier("after_execute");
        const a = postOne(w, "A");
        await owner.reached;
        const asked = w.faults.barrier("after_operation", (i) => i.kind === "asked");
        const b = postOne(w, "B");
        await asked.reached;
        // The holder: A's finishAction after it locked the row by its owner's key, or B's step 3 after it locked it by
        // the claim's key. The other is released into the lock.
        let go!: () => void;
        const held = holdStatement(w, first === "A" ? "where owner_operation = $1 for update" : "where claim_key = $1 for update", new Promise<void>((r) => (go = r)), true);
        (first === "A" ? owner : asked).release();
        await until(held.reached, `${first} holding the row's lock`);
        held.restore();
        expect(await waitingOnOperations(w)).toBe(0);
        (first === "A" ? asked : owner).release();
        for (let i = 0; (await waitingOnOperations(w)) !== 1; i++) {
          if (i > 500) throw new Error("timed out waiting for the other to wait on the row's lock");
          await new Promise((r) => setTimeout(r, 10));
        }
        go();
        const [ra, rb0] = await Promise.all([a, b]);
        const rb = rb0.state === "attention_required" ? await w.rt.resume("B") : rb0;
        const [row] = await rows(w);
        if (outcome === "rejected") {
          expect(ra.state).toBe("failed");
          expect(rb.state).toBe("succeeded");
          expect((await types(w, "B")).filter((t) => t === "operation_taken_over")).toHaveLength(1);
          expect(row).toMatchObject({ owner_run: "B", state: "confirmed" });
          expect(posts(w.s)).toHaveLength(2);
        } else {
          expect(ra.state).toBe("succeeded");
          expect(rb.state).toBe("succeeded");
          // The holder confirms the row; the waiter finds it confirmed: A writes no operation_confirmed when B did.
          expect(row).toMatchObject({ owner_run: "A", state: "confirmed", confirmed_run: first });
          expect((await types(w, "A")).includes("operation_confirmed")).toBe(first === "A");
          expect((await types(w, "B")).at(-1)).toBe("operation_reused");
          expect(posts(w.s)).toHaveLength(1);
        }
        expect(w.s.erp.postings).toBe(1);
      });
    }
  }
});

describe("a run's connector between two drives", () => {
  // What the configuration holds for a connector is its transport (`adapters.connectors`): how a request leaves, not
  // where it goes. The endpoint, the credential's name and the tool come from the run's package and its lock, which a
  // run keeps (an amendment changes the envelope only). So the next drive, in another runtime with another
  // configuration, computes the same destination and claim key as the first.
  const another = (w: OWorld): { rt: Runtime; fetched: string[] } => {
    const fetched: string[] = [];
    const t = w.s.transport;
    const connectors = { fetch: (g: { spec: { host: string } }) => (url: string, init: RequestInit) => (fetched.push(url), t.fetch(g)(url, init)) };
    const rt = new Runtime(w.db, { ...w.adapters, connectors } as never, w.faults, undefined, { artifacts: w.rt.artifacts, signer: w.rt.signer, decisions: { keys: new TrustedKeys([w.alice!.publicKey]) } });
    return { rt, fetched };
  };
  const claimKeys = async (w: OWorld): Promise<string[]> => (await rows(w)).map((r) => String(r["claim_key"]));

  it("prepared, waiting for a person: approved in another runtime with another transport, it is sent once under its claim", async () => {
    const w = await ordersWorld({ language: "0.8" });
    expect((await postOne(w, "A", match("INV-1"), byClerk)).state).toBe("waiting");
    const keys = await claimKeys(w);
    const next = another(w);
    const signed = signDecision(w.alice!, await next.rt.shown("A", "wait"), { kind: "approve", member: "alice", at: new Date(w.adapters.clock.now()) });
    expect((await next.rt.decideAction("A", { sender: "alice", messageId: "m-A" }, { signed })).state).toBe("succeeded");
    expect(next.fetched.length).toBeGreaterThan(0);
    expect(await claimKeys(w)).toEqual(keys);
    expect(await types(w, "A")).toEqual(["operation_scope", "operation_claimed", "operation_confirmed"]);
    expect(posts(w.s)).toHaveLength(1);
  });

  it("dispatched, its worker dead before the send: resumed in another runtime with another transport, it asks, finds nothing, and sends once", async () => {
    const w = await ordersWorld({ language: "0.8" });
    w.faults.arm("after_commit");
    await crashed(postOne(w, "A"));
    expect((await actionOf(w, "A")).state).toBe("dispatched");
    const keys = await claimKeys(w);
    const next = another(w);
    expect((await next.rt.resume("A")).state).toBe("succeeded");
    expect(await claimKeys(w)).toEqual(keys);
    expect(finds(w)).toHaveLength(1);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(1);
  });

  it("unknown_outcome: resumed in another runtime with another transport, it stops for a person as before, under its claim, and sends nothing", async () => {
    const w = await ordersWorld({ language: "0.8" });
    await unsent(w, "A");
    const keys = await claimKeys(w);
    const sent = posts(w.s).length;
    const next = another(w);
    const a = await next.rt.resume("A");
    expect(a.state).toBe("attention_required");
    expect(a.attention).toMatchObject({ state: "unknown_outcome" });
    expect(await claimKeys(w)).toEqual(keys);
    expect(posts(w.s)).toHaveLength(sent);
  });
});

describe("a late answer about a claimed connector write", () => {
  it("of a reconciliation asked before another drove a resend whose answer was lost writes nothing: no third send", async () => {
    const w = await ordersWorld({ language: "0.8" });
    // The first send and the resend both leave and never reach the ERP: nothing is applied, each answer is lost.
    w.s.erp.writeFaults.push("network", "network");
    expect((await postOne(w, "A")).state).toBe("attention_required");
    expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
    expect(posts(w.s)).toHaveLength(1);
    // The first question's answer is the one of the moment it was asked ("not applied"), held until the test lets it go.
    let asked = 0;
    let release!: () => void;
    const late = new Promise<void>((r) => (release = r));
    w.s.before = async (sent) => {
      if (sent.tool !== "find_draft_invoice") return;
      if (++asked === 1) await late;
    };
    const held = reconcile(w, "A");
    await until(() => asked === 1, "the held question");
    // Another reconciliation is answered "not applied": the action is sent again, and that answer is lost too.
    expect((await reconcile(w, "A")).state).toBe("attention_required");
    expect(posts(w.s)).toHaveLength(2);
    expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
    const before = (await events(w, "A")).map((e) => e.type);
    const row = await rows(w);
    release();
    await held;
    expect(posts(w.s)).toHaveLength(2);
    expect(w.s.erp.postings).toBe(0);
    expect((await actionOf(w, "A")).state).toBe("unknown_outcome");
    expect((await events(w, "A")).map((e) => e.type)).toEqual(before);
    expect(await rows(w)).toEqual(row);
  });
});
