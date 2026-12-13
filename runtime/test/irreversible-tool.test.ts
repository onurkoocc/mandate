// A connector's write tool marked `irreversible`, in a program of 0.8 (spec/assurance.md "A connector's irreversible
// write tool"): the runtime takes it as an effect that cannot be undone. Without a configuration a person of the role
// `owner` authorizes it, as the runtime's default for every irreversible effect; a start's `authorize` may hand it to a
// policy; an envelope's `approve E by r` takes precedence over both; and a value that rests on a waiver never reaches it.

import { type Lock } from "@mandate/bridge";
import { afterAll, describe, expect, it } from "vitest";
import { shownPackage, signDecision, type DecisionKind, type SignedDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import type { RunRow } from "../src/journal.js";
import type { McpFetch } from "../src/mcp-client.js";
import { isObj, type Obj } from "../src/values.js";
import { declaredErp } from "./fake-mcp.js";
import { closeAll, digests, world, type World } from "./helpers.js";

afterAll(closeAll);

const POST = "erp.post_draft_invoice";

/** The program, its ERP's post_draft_invoice marked irreversible unless `marked` is false. */
const program = (marked = true): string => `mandate @ 0.8

module acme.shop @ 0.1

use std.{human, tool}

role owner "Owner"
role clerk "Clerk"

type Order   = { order_no: Text, vendor_id: Text, total_cents: Int }
type Match   = { invoice_no: Text, order: Order }
type DraftId = { draft_id: Text }

/// The ERP, where a draft invoice is posted.
connector erp = mcp("https://erp.acme.example/mcp")
  version "2.3"
  class   internal
{
  tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>
    read_only

  tool post_draft_invoice(m: Verified<Match>, key: Text) -> Receipt<DraftId>
    critical
${marked ? "    irreversible\n" : ""}    idempotency key key
    retry_class reconcilable
    reconcile by find_draft_invoice
}

capability ErpDraft = tool.call(erp, post_draft_invoice)

/// A match the clerk approves.
contract Approved(m: Match) {
  accept approved "The clerk approves the match" by human.approve(role: clerk)
}

/// Posts one match once the clerk approved it.
workflow PostOne(m: Match) -> Receipt<DraftId>
  caps   ErpDraft
  budget { time: 10m }
{
  let checked = verify m against Approved(m)
  effect erp.post_draft_invoice(checked) idempotent_by m.invoice_no
}

/// Posts one match, under an envelope that names who authorizes the post.
workflow PostUnder(m: Match) -> Receipt<DraftId>
  envelope {
    owner   owner
    caps    ErpDraft
    budget  { time: 1h, agents: 1 }
    approve erp.post_draft_invoice by clerk
  }
{
  let checked = verify m against Approved(m)
  effect erp.post_draft_invoice(checked) idempotent_by m.invoice_no
}
`;

const MATCH: Obj = { invoice_no: "INV-1", order: { order_no: "PO-1", vendor_id: "V1", total_cents: 1000 } };

interface ShopWorld extends World {
  erp: ReturnType<typeof declaredErp>;
  alice: EvidenceSigner;
}

/** The program on a runtime whose ERP is the fake; Alice holds both roles, and has approved the envelope. */
/** A contract the clerk may waive part of, beside the program's own. */
const LOOSE = `
/// A match the clerk approves, its total near the order's unless waived.
contract Loose(m: Match) {
  accept approved "The clerk approves the match" by human.approve(role: clerk)
  accept near "The total is the order's"
    by static m.order.total_cents >= 0
    waive by clerk
}
`;

async function shop(marked = true, extra = ""): Promise<ShopWorld> {
  const erp = declaredErp();
  const alice = EvidenceSigner.generate();
  // The lock binds the tools the connector declares, and no other the server lists.
  const listed = await digests(erp);
  const tools = Object.fromEntries(["find_draft_invoice", "post_draft_invoice"].map((t) => [t, listed[t]!]));
  const lock = {
    modules: {},
    connectors: { "acme.shop.erp": { credential: "acme_erp", url: "https://erp.acme.example/mcp", tools } },
    members: { alice: { keys: [alice.keyId] } },
    roles: { owner: ["alice"], clerk: ["alice"] },
  } as unknown as Lock;
  const w = await world(program(marked) + extra, { lock, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
  const fetch: McpFetch = (url, init) => erp.fetch(url, init);
  w.adapters.connectors = { fetch: () => fetch } as never;
  await w.rt.approveEnvelope(w.pkg, signDecision(alice, shownPackage(w.pkg.hash, "owner"), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) }));
  return { ...w, erp, alice };
}

let n = 0;
const msg = () => ({ sender: "cli", messageId: `i${++n}` });

/** Alice's signed decision on what the run waits for now. */
async function sign(w: ShopWorld, runId: string, kind: DecisionKind): Promise<SignedDecision> {
  return signDecision(w.alice, await w.rt.shown(runId, "wait"), { kind, member: "alice", at: new Date(w.adapters.clock.now()) });
}

/** What the run waits for: the request of its wait. */
function request(r: RunRow): Obj {
  const v = r.waiting;
  if (r.state !== "waiting" || !isObj(v) || !isObj(v["request"])) throw new Error(`not waiting: ${r.state} ${JSON.stringify(r.error ?? r.attention ?? r.result ?? null)}`);
  return v["request"];
}

/** Starts `workflow`, and approves the match as the clerk: the run then stands at the post. */
async function approved(w: ShopWorld, workflow: string, runId: string, authorize?: Record<string, { by: "policy" }>): Promise<RunRow> {
  const asked = await w.rt.startRun({ pkg: w.pkg, workflow, input: { m: MATCH }, runId, ...(authorize ? { authorize } : {}) });
  expect(request(asked)).toMatchObject({ criterion: "approved", role: "clerk" });
  return w.rt.decideAction(runId, msg(), { signed: await sign(w, runId, "approve") });
}

describe("a connector's irreversible write tool (0.8)", () => {
  it("is authorized by the owner when nothing is configured: the run waits at the post's authorize, and nothing is sent until then", async () => {
    const w = await shop();
    const at = await approved(w, "PostOne", "o1");
    expect(request(at)).toMatchObject({ effect: POST, role: "owner" });
    expect(String((at.waiting as Obj)["command"])).toMatch(/\/authorize$/);
    expect(w.erp.postings).toBe(0);
    const done = await w.rt.decideAction("o1", msg(), { signed: await sign(w, "o1", "approve") });
    expect(done.state, JSON.stringify(done.error ?? done.attention)).toBe("succeeded");
    expect(w.erp.postings).toBe(1);
    const [auth] = await w.db.query<{ decided_by: string }>("select decided_by from authorizations where run_id = 'o1'");
    expect(auth).toMatchObject({ decided_by: "alice" });
  });

  it("the same tool unmarked is authorized by policy, as before 0.8", async () => {
    const w = await shop(false);
    const done = await approved(w, "PostOne", "o2");
    expect(done.state, JSON.stringify(done.error ?? done.attention ?? done.waiting)).toBe("succeeded");
    expect(w.erp.postings).toBe(1);
  });

  it("a start's authorize hands it to a policy", async () => {
    const w = await shop();
    const done = await approved(w, "PostOne", "o3", { [POST]: { by: "policy" } });
    expect(done.state, JSON.stringify(done.error ?? done.attention ?? done.waiting)).toBe("succeeded");
    expect(w.erp.postings).toBe(1);
  });

  it("an envelope's approve takes precedence over a start's authorize: the run waits for the envelope's role", async () => {
    const w = await shop();
    const at = await approved(w, "PostUnder", "o4", { [POST]: { by: "policy" } });
    expect(request(at)).toMatchObject({ effect: POST, role: "clerk" });
    expect(w.erp.postings).toBe(0);
  });

  it("is irreversible to the run, so a value a person may waive part of never reaches it (waived_irreversible)", async () => {
    // A program that gives the tool a waivable value does not check (E1505); the run holds the same line on its own: the
    // preparation of the marked tool refuses the value before anything is sent, and of the unmarked tool it does not.
    for (const marked of [true, false]) {
      const w = await shop(marked, LOOSE);
      await w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m: MATCH }, runId: `o5${marked}` });
      const run = await w.rt.getRun(`o5${marked}`);
      const rt = w.rt as unknown as { loaded(hash: string, run: RunRow): Promise<unknown>; interpreter(run: RunRow, loaded: unknown, fence: number, replay: boolean, adapters: unknown, startedAt: number, earlier: unknown[]): unknown };
      type Info = { params: unknown[]; irreversible?: boolean };
      const interp = rt.interpreter(run, await rt.loaded(run.package_hash, run), run.fence, false, w.adapters, await w.rt.journal.startedAt(run.run_id), []) as {
        effectInfo(name: string): Info;
        prepareAction(name: string, info: Info, pos: unknown[], params: unknown, key: unknown, ctx: unknown, path: string): Promise<unknown>;
      };
      expect(interp.effectInfo(POST).irreversible).toBe(marked);
      const loose = { $verified: MATCH, $contract: "Loose", $evidence: [] };
      const code = await interp.prepareAction(POST, interp.effectInfo(POST), [loose, "k"], {}, "k", {}, "/defs/PostOne/body/1").then(
        () => undefined,
        (e: unknown) => String((e as { code?: unknown }).code),
      );
      if (marked) expect(code).toBe("waived_irreversible");
      else expect(code).not.toBe("waived_irreversible");
      expect(w.erp.postings).toBe(0);
    }
  });
});
