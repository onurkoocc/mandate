// A run that writes to a connector, as the tests of a write's idempotency across runs (work plan G3) and the record of
// the 1.0.0 upgrade fixture of connector runs (upgrade-connectors-record.test.ts) need it: a program of one module with
// an ERP connector of its own, whose write `post_draft_invoice` is keyed by an invoice number and reconciled by
// `find_draft_invoice`; a lock that binds it; and the ERP of fake-mcp.ts behind a transport that counts what is sent.
//
// It uses only what the release 1.0.0 (commit 3c4a87d) has: the recorder of the fixture runs it at that commit. The
// program's language is given: 0.7 for what 1.0.0 ran, 0.8 for a run of the rule. No network; the credential is a name.

import type { Lock } from "@mandate/bridge";
import type { Db, Row, Tx } from "../src/db.js";
import { payloadOf, shownPackage, signDecision, type SignedDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import type { McpFetch } from "../src/mcp-client.js";
import type { Obj, Value } from "../src/values.js";
import { declaredErp } from "./fake-mcp.js";
import { digests, world, type World } from "./helpers.js";

/** The ERP's host, and the URL its connector declares and the lock binds. */
export const ERP_HOST = "erp.acme.example";
export const ERP_URL = `https://${ERP_HOST}/mcp`;

/** The write, as an action's effect names it. */
export const POST = "erp.post_draft_invoice";
/** The other write: a deletion, idempotent. */
export const DELETE = "erp.delete_draft_invoice";

/** The connector's lock key: its module and its name. */
export const ERP_KEY = "test.orders.erp";

/**
 * The program, in `language`: `PostOne` posts one match as a draft, keyed by its invoice number; `PostAll` posts
 * each match of a list, a batch commit step under an envelope whose owner is `owner`; `PostTwo` posts two matches
 * one after the other; `PostAndDelete` posts a match and deletes an old draft at once, in a `par` (two writes of
 * one tool cannot be in one). The connector is declared at `url`.
 */
export function ordersSource(language: "0.7" | "0.8", url = ERP_URL): string {
  return `mandate @ ${language}

module test.orders @ 0.1

use std.{tool}

role owner "Owner"
role clerk "Clerk"

/// An open order of a vendor.
type Order = { order_no: Text, vendor_id: Text, total_cents: Int }

/// An invoice matched to an open order of its vendor.
type Match = { invoice_no: Text, order: Order }

/// A draft invoice in the ERP.
type DraftId = { draft_id: Text }

/// The ERP: finds and posts draft invoices.
connector erp = mcp("${url}")
  version "2.3"
  class   internal
{
  tool find_draft_invoice(key: Text) -> Untrusted<Option<DraftId>>
    read_only

  tool post_draft_invoice(m: Match, key: Text) -> Receipt<DraftId>
    critical
    idempotency key key
    retry_class reconcilable
    reconcile by find_draft_invoice

  tool delete_draft_invoice(id: DraftId, key: Text) -> Receipt<DraftId>
    critical
    idempotency key key
    retry_class idempotent
}

capability ErpDraft = tool.call(erp, post_draft_invoice)
capability ErpDelete = tool.call(erp, delete_draft_invoice)

/// Posts one match as a draft.
workflow PostOne(m: Match) -> Receipt<DraftId>
  caps   ErpDraft
  budget { time: 10m }
{
  effect erp.post_draft_invoice(m) idempotent_by m.invoice_no
}

/// Posts two matches as drafts, one after the other.
workflow PostTwo(a: Match, b: Match) -> Receipt<DraftId>
  caps   ErpDraft
  budget { time: 10m }
{
  let first = effect erp.post_draft_invoice(a) idempotent_by a.invoice_no
  effect erp.post_draft_invoice(b) idempotent_by b.invoice_no
}

/// Posts each match as a draft, every one an action of its own.
workflow PostAll(ms: List<Match>) -> Bool
  envelope {
    owner  owner
    caps   ErpDraft
    budget { time: 1h, agents: 1 }
  }
{
  let posted = map m in ms max 20 {
    effect erp.post_draft_invoice(m) idempotent_by m.invoice_no
  }
  true
}

/// Posts a match as a draft and deletes an old draft, at once.
workflow PostAndDelete(m: Match, old: DraftId) -> Bool
  caps   ErpDraft, ErpDelete
  budget { time: 10m }
{
  par {
    posted  = effect erp.post_draft_invoice(m) idempotent_by m.invoice_no
    deleted = effect erp.delete_draft_invoice(old) idempotent_by old.draft_id
  }
  true
}
`;
}

/** A match of invoice `invoice_no` to the one open order. */
export const match = (invoice_no: string, order_no = "PO-1"): Obj => ({ invoice_no, order: { order_no, vendor_id: "V1", total_cents: 1000 } });

/** A request the runtime's side handed to the ERP's gateway: its method, and for a call the tool and its arguments. */
export interface Sent {
  method: string;
  tool?: string;
  arguments?: Value;
}

export type Erp = ReturnType<typeof declaredErp>;

/** The ERP, and what reaches it. */
export interface Servers {
  erp: Erp;
  /** Every request handed to the ERP's gateway, in order. */
  sent: Sent[];
  /** Called before a request is handed on, with what it is: a test arms a fault for exactly that request, or holds it. */
  before?: (sent: Sent, erp: Erp) => void | Promise<void>;
  transport: { fetch(gateway: { spec: { host: string } }): McpFetch };
}

export function servers(): Servers {
  const erp = declaredErp(ERP_HOST);
  const s: Servers = {
    erp,
    sent: [],
    transport: {
      fetch: (gateway) => async (url, init) => {
        if (gateway.spec.host !== ERP_HOST) throw new Error(`no fake server at ${gateway.spec.host}`);
        const body = typeof init.body === "string" ? (JSON.parse(init.body) as Obj) : {};
        const params = (body["params"] ?? {}) as Obj;
        const sent: Sent = { method: String(body["method"]), ...(body["method"] === "tools/call" ? { tool: String(params["name"]), arguments: params["arguments"] ?? null } : {}) };
        s.sent.push(sent);
        await s.before?.(sent, erp);
        return erp.fetch(url, init);
      },
    },
  };
  return s;
}

/** The writes sent, as the ERP's gateway was handed them: each `post_draft_invoice` call's arguments, in order. */
export const posts = (s: Servers): Value[] => s.sent.filter((x) => x.tool === "post_draft_invoice").map((x) => x.arguments!);

/** The lock: the connector bound to the ERP with the digests its tools are listed with, and Alice as owner and clerk. */
export async function ordersLock(s: Servers, keyId: string): Promise<Lock> {
  const listed = await digests(s.erp);
  return {
    modules: {},
    connectors: { [ERP_KEY]: { credential: "acme_erp", url: ERP_URL, tools: { find_draft_invoice: listed["find_draft_invoice"]!, post_draft_invoice: listed["post_draft_invoice"]!, delete_draft_invoice: listed["delete_draft_invoice"]! } } },
    members: { alice: { keys: [keyId] } },
    roles: { owner: ["alice"], clerk: ["alice"] },
    role_classes: { owner: "restricted", clerk: "restricted" },
  } as unknown as Lock;
}

export interface OWorld extends World {
  s: Servers;
  alice: EvidenceSigner | undefined;
}

/**
 * The program in `language` on a runtime over an empty store, whose connector reaches the fake ERP and whose
 * decisions are signed: by Alice, whose key is `alice` (made here when not given), or, when only her public key is
 * known (`trusted`), by decisions signed before. With `approve`, Alice has approved PostAll's envelope.
 */
export async function ordersWorld(o: { language?: "0.7" | "0.8"; alice?: EvidenceSigner; trusted?: { publicKey: string; keyId: string }; lock?: Lock; s?: Servers; approve?: boolean } = {}): Promise<OWorld> {
  const s = o.s ?? servers();
  const alice = o.trusted ? undefined : (o.alice ?? EvidenceSigner.generate());
  const keys = o.trusted ? new TrustedKeys([o.trusted.publicKey]) : new TrustedKeys([alice!.publicKey]);
  const lock = o.lock ?? (await ordersLock(s, o.trusted ? o.trusted.keyId : alice!.keyId));
  const w = await world(ordersSource(o.language ?? "0.7"), { lock, decisions: { keys } });
  w.adapters.connectors = s.transport as never;
  s.sent.length = 0;
  if (o.approve && alice) await w.rt.approveEnvelope(w.pkg, signDecision(alice, shownPackage(w.pkg.hash, "owner"), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) }));
  return { ...w, s, alice };
}

/** Alice's reconciliation of the action `operation` of run `runId`, signed on the run as it stands. */
export async function reconciliation(w: OWorld, alice: EvidenceSigner, runId: string, operation: string): Promise<SignedDecision> {
  return signDecision(alice, await w.rt.shown(runId, { reconcile: operation }), { kind: "reconcile", member: "alice", at: new Date(w.adapters.clock.now()), payload: payloadOf.reconcile(operation) } as never);
}

/** The drafts the ERP holds, by key: what it applied. */
export function applied(erp: Erp): Array<{ key: string; draft: Value }> {
  return [...erp.byKey.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([key, draft]) => ({ key, draft: draft as unknown as Value }));
}

/** Gives the ERP the drafts `applied` read from another, as if it had applied them. */
export function holding(erp: Erp, drafts: Array<{ key: string; draft: Value }>): void {
  for (const { key, draft } of drafts) {
    const d = draft as unknown as { invoice_no: string };
    erp.byKey.set(key, draft as never);
    erp.drafts.set(d.invoice_no, draft as never);
    erp.postings++;
  }
}

/** Logs every statement sent through `db`, in and out of its transactions. */
export function logged(db: Db): { log: string[]; restore: () => void } {
  const log: string[] = [];
  const wrap = (q: Tx["query"], self: Tx): Tx["query"] =>
    (<T extends Row>(sql: string, params?: unknown[]) => {
      log.push(sql);
      return q.call(self, sql, params) as Promise<T[]>;
    }) as Tx["query"];
  const query = db.query;
  const tx = db.tx;
  db.query = wrap(query, db);
  db.tx = <T>(fn: (t: Tx) => Promise<T>): Promise<T> => tx.call(db, (t: Tx) => fn({ query: wrap(t.query, t) })) as Promise<T>;
  return {
    log,
    restore: () => {
      db.query = query;
      db.tx = tx;
    },
  };
}
