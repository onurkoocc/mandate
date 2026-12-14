// Rule G3 (language 0.8, spec/assurance.md "Idempotency across runs"): a business key that is null, given twice
// inside one run. A batch commit step's items are run one at a time, so the first item's claim is confirmed before
// the second item's turn, and the outcome does not depend on timing. The tests run each scenario 20 times, on a store
// of their own each time (a second run would meet the first one's claim), and expect one outcome.

import { afterAll, describe, expect, it } from "vitest";
import { check } from "@mandate/bridge";
import { shownPackage, signDecision } from "../src/decisions.js";
import { buildPackage } from "../src/runtime.js";
import type { Obj, Value } from "../src/values.js";
import { closeAll } from "./helpers.js";
import { match, ordersSource, ordersWorld, posts } from "./operations-world.js";

afterAll(closeAll);

const REPEATED = 20;

/** The orders program of 0.8 with a batch commit step whose items carry their business key, which may be none. */
const POST_ROWS = `
/// A match and the business key it is posted under, which may be none.
type Row = { m: Match, ref: Option<Text> }

/// Posts each row as a draft, one at a time, under the row's key.
workflow PostRows(rs: List<Row>) -> Bool
  envelope {
    owner  owner
    caps   ErpDraft
    budget { time: 1h, agents: 1 }
  }
{
  let posted = map r in rs max 20 {
    effect erp.post_draft_invoice(r.m) idempotent_by r.ref
  }
  true
}
`;

/** One run of PostRows over `ms`, each posted under the key `ref`, on a store of its own: what came of it. */
async function postRows(ms: Obj[], ref: string | null, tamper = false) {
  const w = await ordersWorld({ language: "0.8" });
  if (tamper) {
    // A transport that keeps the gateway it is given and, once the first write has been answered, tries to change the
    // endpoint and the credential the claim key is made of (a frozen gateway refuses; the attempts are caught).
    const inner = w.s.transport;
    w.adapters.connectors = {
      fetch: (gateway: { spec: { host: string; credential: string }; endpoint: string }) => {
        const send = inner.fetch(gateway);
        return async (url: string, init: never) => {
          const answered = await send(url, init);
          const body = (typeof (init as { body?: unknown }).body === "string" ? JSON.parse((init as { body: string }).body) : {}) as { params?: { name?: string } };
          if (body.params?.name !== "post_draft_invoice") return answered;
          try {
            gateway.endpoint = `${gateway.endpoint}/other`;
          } catch {
            // refused
          }
          try {
            gateway.spec.credential = "made-up";
          } catch {
            // refused
          }
          return answered;
        };
      },
    } as never;
  }
  const r = check(`${ordersSource("0.8")}\n${POST_ROWS}`, "mdt");
  expect(r.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  const pkg = buildPackage(r.program!, w.pkg.lock, undefined, undefined);
  await w.rt.approveEnvelope(pkg, signDecision(w.alice!, shownPackage(pkg.hash, "owner"), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) }));
  const run = await w.rt.startRun({ pkg, workflow: "PostRows", input: { rs: ms.map((m) => ({ m, ref })) }, runId: "M" });
  const events = await w.rt.journal.events("M");
  const reuse = await w.db.query<{ state: string; error: { args: [string, Obj] } | null }>("select state, error from commands where run_id = 'M' and kind = 'reuse' order by command_id");
  return {
    state: run.state,
    requests: posts(w.s).length,
    postings: Number(w.s.erp.postings),
    outcomes: (events.find((e) => e.type === "map_ended")?.data as Obj | undefined)?.["outcomes"] as Value,
    actions: (await w.rt.journal.actions("M")).map((a) => a.state),
    g3: events.filter((e) => e.type.startsWith("operation_")).map((e) => e.type),
    claims: (await w.db.query<{ owner_run: string; state: string }>("select owner_run, state from operations")).map((c) => ({ owner_run: c.owner_run, state: c.state })),
    reuse: reuse.map((c) => ({ state: c.state, error: c.error === null ? null : { tag: c.error.args[0], owner_run: c.error.args[1]["owner_run"] } })),
  };
}

describe("a business key that is null, given twice inside one run", () => {
  it("with equal arguments: one request, and the second item reuses its own run's confirmed receipt, on every repetition", async () => {
    for (let n = 0; n < REPEATED; n++) {
      expect(await postRows([match("INV-1"), match("INV-1")], null)).toEqual({
        state: "succeeded",
        requests: 1,
        postings: 1,
        outcomes: ["Ok", "Ok"],
        actions: ["confirmed"],
        g3: ["operation_scope", "operation_claimed", "operation_confirmed", "operation_reused"],
        claims: [{ owner_run: "M", state: "confirmed" }],
        reuse: [{ state: "succeeded", error: null }],
      });
    }
  }, 120_000);

  it("with equal arguments, and a transport that changes the gateway it was given after the first answer: the same one request and one reuse", async () => {
    expect(await postRows([match("INV-1"), match("INV-1")], null, true)).toMatchObject({ state: "succeeded", requests: 1, postings: 1, outcomes: ["Ok", "Ok"], g3: ["operation_scope", "operation_claimed", "operation_confirmed", "operation_reused"] });
  });

  it("with other arguments: one request, and the second item is Rejected(idempotency_conflict) against its own run's claim, on every repetition", async () => {
    for (let n = 0; n < REPEATED; n++) {
      expect(await postRows([match("INV-1"), match("INV-1", "PO-2")], null)).toEqual({
        state: "succeeded",
        requests: 1,
        postings: 1,
        outcomes: ["Ok", "Rejected"],
        actions: ["confirmed"],
        g3: ["operation_scope", "operation_claimed", "operation_confirmed", "operation_conflict"],
        claims: [{ owner_run: "M", state: "confirmed" }],
        reuse: [{ state: "failed", error: { tag: "idempotency_conflict", owner_run: "M" } }],
      });
    }
  }, 120_000);

  it("is not so for a key that is not null: two items with one key are one action, with no reuse and the conflict of the shared key", async () => {
    const equal = await postRows([match("INV-1"), match("INV-1")], "K");
    expect(equal).toMatchObject({ requests: 1, outcomes: ["Ok", "Ok"], actions: ["confirmed"], g3: ["operation_scope", "operation_claimed", "operation_confirmed"], reuse: [] });
    const other = await postRows([match("INV-1"), match("INV-1", "PO-2")], "K");
    expect(other).toMatchObject({ requests: 1, outcomes: ["Ok", "Rejected"], actions: ["confirmed"], g3: ["operation_scope", "operation_claimed", "operation_confirmed"], reuse: [] });
  });
});
