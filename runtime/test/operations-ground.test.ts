// What the release 1.0.0 does that rule G3 (idempotency of a connector write across runs, work plan "G3") builds on,
// pinned before G3 changes anything: the first tasks of its checklist. Each is a property of the runtime as it is,
// shown on a 0.7 program of a connector write (operations-world.ts), and each still holds for that program after G3:
//
// 1. the end states a run of 1.0.0 reaches: an unhandled `Rejected` from an effect, an action that settles in a run
//    whose cancel was requested, and `mandate cancel` of a run that needs attention (runtime.ts `fail`, `finish`,
//    `cancelTarget`, `cancelRun`);
// 2. a journal with an event of a type the verifier does not know verifies, as any event does
//    (crates/verify-journal/tests/unknown_event.rs holds the Rust verifier to the same);
// 3. the gateway's endpoint (`connectorGateway(...).endpoint`) is the URL the client connects to, for every form of
//    the lock's URL that is valid, an uppercase host included;
// 4. a connector write reaches its adapter's `execute` only through `dispatchAction` (interp.ts);
// 5. a run that has ended can keep an action `prepared`: with no outbox row (it waited for an authorization), and
//    with a pending one (a reconciliation found it not applied).
//
// Sends are what the gateway was handed (`posts`); applications are what the ERP applied (`postings`).

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { check, type Lock, type Program } from "@mandate/bridge";
import { afterAll, describe, expect, it } from "vitest";
import { Connectors, ConnectorWrite } from "../src/connectors.js";
import { connectorGateway } from "../src/gateway.js";
import type { RunRow } from "../src/journal.js";
import { verifyExport } from "../src/journal-chain.js";
import { Crash } from "../src/signals.js";
import { deferred } from "../src/sim.js";
import type { Obj, Value } from "../src/values.js";
import { declaredErp } from "./fake-mcp.js";
import { closeAll, digests, flush, here, until, world } from "./helpers.js";
import { ASK, ISSUE } from "./programs.js";
import { ERP_KEY, match, ordersSource, ordersWorld, posts, POST, reconciliation, type OWorld } from "./operations-world.js";

afterAll(closeAll);

const postOne = (w: OWorld, runId: string, invoice = "INV-1", o: Obj = {}): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m: match(invoice) }, runId, ...o });
const postTwo = (w: OWorld, runId: string): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostTwo", input: { a: match("INV-A"), b: match("INV-B") }, runId });
const postAndDelete = (w: OWorld, runId: string): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostAndDelete", input: { m: match("INV-A"), old: { draft_id: "D-OLD" } }, runId });
const postAll = (w: OWorld, runId: string, invoices: string[]): Promise<RunRow> => w.rt.startRun({ pkg: w.pkg, workflow: "PostAll", input: { ms: invoices.map((i) => match(i)) }, runId });

/** What a write was sent for: the invoice of a posting, the draft of a deletion. */
const subjectOf = (first: Value | undefined): string => String((first as Obj)["invoice_no"] ?? (first as Obj)["draft_id"]);
const invoiceOf = (args: Value | undefined): string => subjectOf(((args as Obj)["m"] ?? (args as Obj)["id"]) as Value);

/** The run's actions: what each was for (`invoice`: an invoice, or a deleted draft) and its state, in that order. */
async function actions(w: OWorld, runId: string): Promise<Array<{ invoice: string; state: string }>> {
  const rows = await w.rt.journal.actions(runId);
  return rows.map((a) => ({ invoice: subjectOf((a.params as Value[])[0]), state: a.state })).sort((a, b) => (a.invoice < b.invoice ? -1 : 1));
}

/** The run's outbox rows, by state. */
async function outbox(w: OWorld, runId: string): Promise<string[]> {
  return (await w.db.query<{ state: string }>("select state from outbox where run_id = $1 order by operation_key", [runId])).map((r) => r.state);
}

/** Whether a call of `tool` has reached the ERP, which answers it at once. */
const reached = (w: OWorld, tool: string): boolean => w.s.erp.received.some((r) => ((r.body as Obj | undefined)?.["params"] as Obj | undefined)?.["name"] === tool);

/** Makes the ERP refuse the next write for `invoice` before running it: a JSON-RPC error of invalid params. */
function refuseWrite(w: OWorld, invoice: string): void {
  const before = w.s.before;
  w.s.before = async (sent, erp) => {
    if (sent.tool !== undefined && sent.tool !== "find_draft_invoice" && invoiceOf(sent.arguments) === invoice) {
      erp.errorCode = -32602;
      erp.faults.push("jsonrpc_error");
    }
    await before?.(sent, erp);
  };
}

/**
 * Sends the writes for `invoice` only once `ready` holds: in a par, which branch reaches its write first is not
 * fixed, and a branch whose sibling has failed already is stopped before it sends.
 */
function sendAfter(w: OWorld, invoice: string, ready: () => boolean): void {
  const before = w.s.before;
  w.s.before = async (sent, erp) => {
    if (sent.tool !== undefined && sent.tool !== "find_draft_invoice" && invoiceOf(sent.arguments) === invoice) await until(ready, `the send of ${invoice} to wait for`);
    await before?.(sent, erp);
  };
}

/** Holds the writes for `invoice` until the promise given is resolved; `held` tells when one is held. */
function holdWrite(w: OWorld, invoice: string, until: Promise<void>, then?: "lose_response"): { held: () => boolean } {
  let held = false;
  const before = w.s.before;
  w.s.before = async (sent, erp) => {
    await before?.(sent, erp);
    if (sent.tool !== undefined && sent.tool !== "find_draft_invoice" && invoiceOf(sent.arguments) === invoice) {
      held = true;
      await until;
      if (then) erp.writeFaults.push(then);
    }
  };
  return { held: () => held };
}

// ── 1. the end states of 1.0.0 ───────────────────────────────────────────

describe("first task 1: the end states of 1.0.0, which G3 keeps", () => {
  it("an unhandled Rejected from a write fails the run when no action is open", async () => {
    const w = await ordersWorld();
    refuseWrite(w, "INV-1");
    const run = await postOne(w, "rej");
    expect(run.state).toBe("failed");
    expect(run.error).toMatchObject({ $tag: "Rejected" });
    expect(await actions(w, "rej")).toEqual([{ invoice: "INV-1", state: "rejected" }]);
    expect(posts(w.s)).toHaveLength(1);
    expect(w.s.erp.postings).toBe(0);
  });

  // The other half of `fail`, `attention_required` with `{ error, open_actions }`, is not reached by a write of a
  // connector in 1.0.0: a par waits for each of its branches, and a branch that needs attention takes precedence over
  // one that failed; a map's batch commit step goes on past a refused item; and a sequence stops at an unknown outcome.
  it("an unhandled Rejected from a write while another write is in flight: the par waits for it, and its unknown outcome takes precedence", async () => {
    // In a par: the posting is in flight and its answer is then lost; the deletion is refused meanwhile.
    const w = await ordersWorld();
    const release = deferred<void>();
    const a = holdWrite(w, "INV-A", release.promise, "lose_response");
    refuseWrite(w, "D-OLD");
    sendAfter(w, "D-OLD", a.held);
    const p = postAndDelete(w, "rej-open");
    await until(() => a.held() && reached(w, "delete_draft_invoice"), "the posting held, the deletion answered");
    await flush();
    release.resolve();
    const run = await p;
    const posting = (await w.rt.journal.actions("rej-open")).find((x) => x.effect === POST)!;
    expect(run.state).toBe("attention_required");
    expect(run.attention).toEqual({ state: "unknown_outcome", effect: POST, operation: posting.operation_key });
    expect(await actions(w, "rej-open")).toEqual([
      { invoice: "D-OLD", state: "rejected" },
      { invoice: "INV-A", state: "unknown_outcome" },
    ]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 1]);
  });

  it("an unhandled Rejected from a write while another write was in flight when the worker crashed: the resume settles that write first, then fails", async () => {
    const w = await ordersWorld();
    const release = deferred<void>();
    const a = holdWrite(w, "INV-A", release.promise);
    refuseWrite(w, "D-OLD");
    sendAfter(w, "D-OLD", a.held);
    let executed = 0;
    w.faults.arm("after_execute", () => ++executed === 2);
    const p = postAndDelete(w, "rej-crash");
    await until(() => a.held() && reached(w, "delete_draft_invoice"), "the posting held, the deletion answered");
    await until(() => executed === 1, "the deletion's answer back");
    for (let i = 0; i < 500 && !(await actions(w, "rej-crash")).some((r) => r.state === "rejected"); i++) await new Promise((r) => setTimeout(r, 2));
    release.resolve();
    await expect(p).rejects.toBeInstanceOf(Crash);
    expect(await actions(w, "rej-crash")).toEqual([
      { invoice: "D-OLD", state: "rejected" },
      { invoice: "INV-A", state: "dispatched" },
    ]);
    w.s.before = undefined;
    w.s.sent.length = 0;
    const run = await w.rt.resume("rej-crash");
    expect(run.state).toBe("failed");
    expect(run.error).toMatchObject({ $tag: "Rejected" });
    expect(await actions(w, "rej-crash")).toEqual([
      { invoice: "D-OLD", state: "rejected" },
      { invoice: "INV-A", state: "confirmed" },
    ]);
    expect(w.s.sent.map((x) => x.tool ?? x.method)).toEqual(["tools/list", "find_draft_invoice"]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([0, 1]);
  });

  it("an unhandled Rejected from an item of a batch commit step: the other items go on, and the run succeeds", async () => {
    const w = await ordersWorld({ approve: true });
    refuseWrite(w, "INV-A");
    const run = await postAll(w, "rej-batch", ["INV-A", "INV-B"]);
    expect(run.state).toBe("succeeded");
    expect(await actions(w, "rej-batch")).toEqual([
      { invoice: "INV-A", state: "rejected" },
      { invoice: "INV-B", state: "confirmed" },
    ]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([2, 1]);
  });

  it("a write that settles after the cancel was asked: the workflow's last expression, so the run succeeds", async () => {
    const w = await ordersWorld();
    const release = deferred<void>();
    const a = holdWrite(w, "INV-1", release.promise);
    const p = postOne(w, "cancel-last");
    await until(a.held, "the write in flight");
    expect((await w.rt.cancelRun("cancel-last")).cancel_requested).toBe(true);
    release.resolve();
    const run = await p;
    expect(run.state).toBe("succeeded");
    expect(await actions(w, "cancel-last")).toEqual([{ invoice: "INV-1", state: "confirmed" }]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 1]);
  });

  it("a write that settles after the cancel was asked, with a command after it: cancelled at that command, which sends nothing", async () => {
    const w = await ordersWorld();
    const release = deferred<void>();
    const a = holdWrite(w, "INV-A", release.promise);
    const p = postTwo(w, "cancel-next");
    await until(a.held, "the first write in flight");
    await w.rt.cancelRun("cancel-next");
    release.resolve();
    const run = await p;
    expect(run.state).toBe("cancelled");
    expect(await actions(w, "cancel-next")).toEqual([{ invoice: "INV-A", state: "confirmed" }]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 1]);
  });

  it("a write that settles after the cancel was asked while another stays open: the run needs attention, for the open one", async () => {
    // In a par: both in flight when the cancel is asked; the posting's answer is lost, then the deletion is confirmed.
    const w = await ordersWorld();
    const releaseA = deferred<void>();
    const releaseD = deferred<void>();
    const a = holdWrite(w, "INV-A", releaseA.promise, "lose_response");
    const d = holdWrite(w, "D-OLD", releaseD.promise);
    const p = postAndDelete(w, "cancel-open");
    await until(() => a.held() && d.held(), "both writes in flight");
    expect((await w.rt.cancelRun("cancel-open")).cancel_requested).toBe(true);
    releaseA.resolve();
    await until(() => w.s.erp.postings === 1, "the posting applied");
    await flush();
    releaseD.resolve();
    const run = await p;
    const posting = (await w.rt.journal.actions("cancel-open")).find((x) => x.effect === POST)!;
    expect(run.state).toBe("attention_required");
    expect(run.attention).toEqual({ state: "unknown_outcome", effect: POST, operation: posting.operation_key });
    expect(await actions(w, "cancel-open")).toEqual([
      { invoice: "D-OLD", state: "confirmed" },
      { invoice: "INV-A", state: "unknown_outcome" },
    ]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 1]);
  });

  it("mandate cancel: a run that needs attention with an unknown outcome stays so, with its open action", async () => {
    const w = await ordersWorld();
    w.s.erp.writeFaults.push("lose_response");
    expect((await postOne(w, "unknown")).state).toBe("attention_required");
    const cancelled = await w.rt.cancelRun("unknown");
    expect(cancelled.state).toBe("attention_required");
    expect(cancelled.attention).toMatchObject({ open_actions: [{ effect: POST, state: "unknown_outcome" }] });
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 1]);
  });

  it("mandate cancel: a run that needs attention with no open action is cancelled", async () => {
    // The write was not applied (network), a reconciliation found so, and the resume it drives stops at the
    // connector's protocol: the run needs attention, its action prepared again and its outbox row pending.
    const w = await ordersWorld();
    w.s.erp.writeFaults.push("network");
    const run = await postOne(w, "stopped");
    expect(run.state).toBe("attention_required");
    const [action] = await w.rt.journal.actions("stopped");
    const signed = await reconciliation(w, w.alice!, "stopped", action!.operation_key);
    // The list of the resume that follows the reconciliation's own list and its question.
    let asked = false;
    w.s.before = (sent, erp) => {
      if (sent.tool === "find_draft_invoice") asked = true;
      else if (asked && sent.method === "tools/list") erp.faults.push("network");
    };
    const stopped = await w.rt.reconcileAction("stopped", action!.operation_key, signed);
    w.s.before = undefined;
    expect(stopped.state).toBe("attention_required");
    expect(stopped.attention).not.toHaveProperty("open_actions");
    expect(await actions(w, "stopped")).toEqual([{ invoice: "INV-1", state: "prepared" }]);
    expect(await outbox(w, "stopped")).toEqual(["pending"]);
    const cancelled = await w.rt.cancelRun("stopped");
    expect(cancelled.state).toBe("cancelled");
    expect(await actions(w, "stopped")).toEqual([{ invoice: "INV-1", state: "prepared" }]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 0]);
  });
});

// ── 2. an event of a type the verifier does not know ──────────────────────

describe("first task 2: a journal with an event of an unknown type verifies", () => {
  it("as any event does, anchored by the state events after it, and the export carries it as it is", async () => {
    const w = await world(ASK);
    await w.rt.startRun({ pkg: w.pkg, workflow: "Ask", runId: "unknown-type", input: ISSUE });
    const run = await w.rt.getRun("unknown-type");
    await w.db.tx(async (tx) => void (await w.rt.journal.event(tx, "unknown-type", "operation_claimed", { operation: "sha256:made-up", claim: "made-up" })));
    const done = await w.rt.submitInput("unknown-type", { sender: "ann", messageId: "m-1" }, { commandId: String((run.waiting as { command: string }).command), revision: run.revision, value: "yes" });
    expect(done.state).toBe("succeeded");
    const x = await w.rt.exportJournal("unknown-type");
    const at = x.events.findIndex((e) => e.type === "operation_claimed");
    expect(at).toBeGreaterThan(0);
    expect(x.events[at]!.data).toEqual({ operation: "sha256:made-up", claim: "made-up" });
    const r = verifyExport(JSON.stringify(x), w.rt.trusted.publicKeys());
    expect(r).toMatchObject({ status: "verified", unanchored: 0, findings: [] });
    expect(await w.rt.verifyJournal("unknown-type")).toEqual(r);
  });
});

// ── 3. the gateway's endpoint is the one the client connects to ─────────

describe("first task 3: connectorGateway(...).endpoint is the URL the client connects to", () => {
  // Every form of a lock's URL that is valid (test/egress-connector.test.ts holds those refused): the path, none, a
  // root, a trailing slash, dot segments and an IPv4 address. The lock's URL is the one the connector declares
  // (connectors.ts), so a form is valid when the compiler takes it in a declaration too.
  const forms = ["https://erp.acme.example/mcp", "https://erp.acme.example", "https://erp.acme.example/", "https://erp.acme.example/mcp/", "https://erp.acme.example/a/../mcp", "https://erp.acme.example/./mcp", "https://10.0.0.7/mcp"];

  /** The program declaring its connector at `url`, linked; `as`, when given, is written for it in its IR. */
  function linked(url: string, as?: string): Program {
    const r = check(ordersSource("0.7", url), "mdt", { linked: true });
    expect(r.diagnostics.filter((d) => d.severity === "error")).toEqual([]);
    return (as === undefined ? r.linked : JSON.parse(JSON.stringify(r.linked).split(JSON.stringify(url)).join(JSON.stringify(as)))) as unknown as Program;
  }

  /** Each URL a client of the connector bound at `url` asked, for a list, a read and a write. */
  async function asked(program: Program, url: string): Promise<string[]> {
    const erp = declaredErp("erp.acme.example");
    const listed = await digests(erp);
    const lock = { modules: {}, connectors: { [ERP_KEY]: { credential: "acme_erp", url, tools: listed } } } as unknown as Lock;
    const seen: string[] = [];
    const transport = {
      fetch: () => async (to: string, init: RequestInit) => {
        seen.push(to);
        return erp.fetch("https://erp.acme.example/mcp", init);
      },
    };
    const c = new Connectors({ program, lock, transport: transport as never, callable: new Set([ERP_KEY]) });
    await c.verifySchemas("erp");
    await c.call(c.tool("erp", "find_draft_invoice"), { key: "made-up" });
    await c.call(c.tool("erp", "post_draft_invoice"), { m: match("INV-1"), key: "made-up" });
    expect(seen.length).toBeGreaterThanOrEqual(3);
    return seen;
  }

  it.each(forms)("%s: each request of a list, a read and a write goes to the endpoint", async (url) => {
    const gateway = connectorGateway(ERP_KEY, url, { credential: "acme_erp" });
    expect(new Set(await asked(linked(url), url))).toEqual(new Set([gateway.endpoint]));
    expect(gateway.endpoint).toBe(`https://${new URL(url).hostname}${new URL(url).pathname}`);
  });

  it("an uppercase host: the compiler refuses it in a declaration (E1402); bound all the same, it is asked as its endpoint, in lowercase", async () => {
    const upper = "https://ERP.Acme.Example/mcp";
    expect(check(ordersSource("0.7", upper), "mdt").diagnostics.map((d) => d.code)).toContain("MDT-E1402");
    const gateway = connectorGateway(ERP_KEY, upper, { credential: "acme_erp" });
    expect(gateway.endpoint).toBe("https://erp.acme.example/mcp");
    expect(new Set(await asked(linked("https://erp.acme.example/mcp", upper), upper))).toEqual(new Set([gateway.endpoint]));
  });

  it("forms the lock may write differently name one endpoint, and forms that differ name two", () => {
    const endpoint = (url: string): string => connectorGateway(ERP_KEY, url, { credential: "acme_erp" }).endpoint;
    expect(endpoint("https://erp.acme.example")).toBe(endpoint("https://erp.acme.example/"));
    expect(endpoint("https://ERP.Acme.Example/mcp")).toBe(endpoint("https://erp.acme.example/mcp"));
    expect(endpoint("https://erp.acme.example/a/../mcp")).toBe(endpoint("https://erp.acme.example/mcp"));
    expect(endpoint("https://erp.acme.example/mcp")).not.toBe(endpoint("https://erp.acme.example/mcp/"));
  });
});

// ── 4. a connector write reaches its adapter only through dispatchAction ─

describe("first task 4: a connector write reaches its adapter only through dispatchAction", () => {
  it("the runtime's code calls a tool adapter's execute in one place, dispatchAction", () => {
    const dir = here("../src");
    const calls: string[] = [];
    // Every file under src/, its folders (temporal/, egress/, ...) included.
    for (const f of readdirSync(dir, { recursive: true, encoding: "utf8" }).map((n) => n.split("\\").join("/")).filter((n) => n.endsWith(".ts"))) {
      const lines = readFileSync(join(dir, f), "utf8").split("\n");
      lines.forEach((line, i) => {
        // A sandbox host's `execute` (boundary.ts, loop.ts, onboard.ts, verifier.ts) runs a command, not a tool.
        if (/\.execute\(/.test(line) && !/\bhost\.execute\(|this\.execute\(cmd\)/.test(line)) calls.push(`${f}:${i + 1}`);
      });
    }
    expect(calls).toHaveLength(1);
    const [file, at] = calls[0]!.split(":");
    expect(file).toBe("interp.ts");
    const text = readFileSync(join(dir, "interp.ts"), "utf8").split("\n");
    const opened = text.slice(0, Number(at)).reverse().find((l) => /^ {2}(private |public )?async \w+\(/.test(l));
    expect(opened).toMatch(/async dispatchAction\(/);
  });

  it("every send of a run, its retries and its reconciliation's sends included, comes from dispatchAction", async () => {
    const stacks: string[] = [];
    const execute = ConnectorWrite.prototype.execute;
    ConnectorWrite.prototype.execute = function (this: ConnectorWrite, ...args: Parameters<typeof execute>) {
      stacks.push(new Error().stack ?? "");
      return execute.apply(this, args);
    };
    try {
      const w = await ordersWorld({ approve: true });
      // A write confirmed; a batch of two; a write lost on the network, reconciled as not applied and sent again.
      expect((await postOne(w, "one")).state).toBe("succeeded");
      expect((await postAll(w, "all", ["INV-A", "INV-B"])).state).toBe("succeeded");
      w.s.erp.writeFaults.push("network");
      expect((await postOne(w, "again", "INV-2")).state).toBe("attention_required");
      const [action] = await w.rt.journal.actions("again");
      expect((await w.rt.reconcileAction("again", action!.operation_key, await reconciliation(w, w.alice!, "again", action!.operation_key))).state).toBe("succeeded");
      expect(stacks).toHaveLength(5);
      expect(posts(w.s)).toHaveLength(5);
      expect(w.s.erp.postings).toBe(4);
      for (const s of stacks) expect(s).toMatch(/dispatchAction/);
    } finally {
      ConnectorWrite.prototype.execute = execute;
    }
  });
});

// ── 5. a run that has ended can keep a prepared action ───────────────────

describe("first task 5: a run that has ended can keep an action prepared", () => {
  it("cancelled while it waits for a person's authorization: prepared, with no outbox row, and nothing sent", async () => {
    const w = await ordersWorld();
    const run = await postOne(w, "auth", "INV-1", { authorize: { [POST]: { by: "human", role: "clerk" } } });
    expect(run.state).toBe("waiting");
    expect(await actions(w, "auth")).toEqual([{ invoice: "INV-1", state: "prepared" }]);
    expect((await w.rt.cancelRun("auth")).state).toBe("cancelled");
    expect(await actions(w, "auth")).toEqual([{ invoice: "INV-1", state: "prepared" }]);
    expect(await outbox(w, "auth")).toEqual([]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([0, 0]);
  });

  it("cancelled, then reconciled as not applied: prepared, with its outbox row pending, and not sent again", async () => {
    const w = await ordersWorld();
    w.s.erp.writeFaults.push("network");
    expect((await postOne(w, "late")).state).toBe("attention_required");
    expect((await w.rt.cancelRun("late")).state).toBe("attention_required");
    const [action] = await w.rt.journal.actions("late");
    const run = await w.rt.reconcileAction("late", action!.operation_key, await reconciliation(w, w.alice!, "late", action!.operation_key));
    expect(run.state).toBe("cancelled");
    expect(await actions(w, "late")).toEqual([{ invoice: "INV-1", state: "prepared" }]);
    expect(await outbox(w, "late")).toEqual(["pending"]);
    expect([posts(w.s).length, w.s.erp.postings]).toEqual([1, 0]);
  });
});
