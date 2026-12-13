// The upgrade fixture of connector runs (work plan, "Yükseltme testleri"; rule G3): runs of a 0.7 program that writes to
// a connector (operations-world.ts), stopped in each state rule G3 must read after the upgrade, and what the release
// 1.0.0 did from there for each stimulus. Shared by the recorder (upgrade-connectors-record.test.ts), which ran it at
// the release (commit 3c4a87d), and the check (upgrade-connectors.test.ts), which runs it under the code of now; it uses
// only what 1.0.0 has.
//
// A case starts its runs on an empty store and stops them; then the store's rows and what the ERP holds are written
// out. A stimulus is given to a fresh runtime over those rows and an ERP holding those drafts (or, for a
// reconciliation that must find the write not applied, none of them): a resume, a replay, a person's signed
// reconciliation, or a person's signed approval. What it is observed by is in `Outcome`.

import { expect } from "vitest";
import type { SignedDecision } from "../src/decisions.js";
import { signDecision } from "../src/decisions.js";
import type { EvidenceSigner } from "../src/evidence.js";
import { Crash, Violation } from "../src/signals.js";
import type { Value } from "../src/values.js";
import { applied, holding, match, ordersWorld, POST, reconciliation, servers, type OWorld } from "./operations-world.js";
import { dumpBlobs, dumpRows, restoreBlobs, restoreRows } from "./upgrade-fixture.js";

/** The format of the fixture. */
export const FORMAT = "mandate/upgrade-fixture-connectors/0.1";

export type StimulusKind = "resume" | "replay" | "reconcile_applied" | "reconcile_not_applied" | "approve";

/** The drafts an ERP holds, by key. */
export type Drafts = Array<{ key: string; draft: Value }>;

/** One kind of run, stopped in one state. */
export interface Case {
  name: string;
  /** What the case's runs are, in words. */
  about: string;
  /** Whether PostAll's envelope is approved before the runs start. */
  approve?: boolean;
  /** The runs the stimuli are given to. */
  runs: string[];
  stimuli: StimulusKind[];
  /** Starts the runs and leaves them where the case says. */
  setup(w: OWorld): Promise<void>;
}

const at = (w: OWorld): Date => new Date(w.adapters.clock.now());
const posted = (w: OWorld, runId: string, invoice: string, o: Record<string, unknown> = {}) => w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m: match(invoice) }, runId, ...o });
const byClerk = { authorize: { [POST]: { by: "human" as const, role: "clerk" } } };

/** Its one action of the write. */
async function actionOf(w: OWorld, runId: string): Promise<string> {
  const [a] = (await w.rt.journal.actions(runId)).filter((x) => x.effect === POST);
  return a!.operation_key;
}

/** Alice's reconciliation of the run's write, given now. */
async function reconciled(w: OWorld, runId: string): Promise<void> {
  const op = await actionOf(w, runId);
  await w.rt.reconcileAction(runId, op, await reconciliation(w, w.alice!, runId, op));
}

export const CASES: Case[] = [
  {
    name: "confirmed",
    about: "PostOne: the write sent once and confirmed; the run succeeded",
    runs: ["confirmed"],
    stimuli: ["resume", "replay"],
    setup: async (w) => {
      expect((await posted(w, "confirmed", "INV-1")).state).toBe("succeeded");
    },
  },
  {
    name: "unknown_outcome",
    about: "PostOne: the write applied by the ERP and its answer lost; the run needs attention, the action unknown_outcome",
    runs: ["unknown"],
    stimuli: ["resume", "replay", "reconcile_applied", "reconcile_not_applied"],
    setup: async (w) => {
      w.s.erp.writeFaults.push("lose_response");
      expect((await posted(w, "unknown", "INV-1")).state).toBe("attention_required");
    },
  },
  {
    name: "awaiting_authorization",
    about: "PostOne under a clerk's authorization: the action prepared, no outbox row; the run waits for the clerk",
    runs: ["awaiting"],
    stimuli: ["resume", "replay", "approve"],
    setup: async (w) => {
      expect((await posted(w, "awaiting", "INV-1", byClerk)).state).toBe("waiting");
    },
  },
  {
    name: "prepared_after_not_applied",
    about:
      "PostOne: the write lost on the network (not applied), a reconciliation found it not applied, and the resume it drove stopped at the connector's list (network): the action prepared again with its outbox row pending; the run needs attention",
    runs: ["pending"],
    stimuli: ["resume", "replay"],
    setup: async (w) => {
      w.s.erp.writeFaults.push("network");
      expect((await posted(w, "pending", "INV-1")).state).toBe("attention_required");
      let asked = false;
      w.s.before = (sent, erp) => {
        if (sent.tool === "find_draft_invoice") asked = true;
        else if (asked && sent.method === "tools/list") erp.faults.push("network");
      };
      await reconciled(w, "pending");
      w.s.before = undefined;
      expect((await w.rt.getRun("pending")).state).toBe("attention_required");
    },
  },
  {
    name: "read_only",
    about: "PostOne in read_only mode: the write not sent, its value would_apply; the run succeeded",
    runs: ["read-only"],
    stimuli: ["resume", "replay"],
    setup: async (w) => {
      expect((await posted(w, "read-only", "INV-1", { mode: "read_only" })).state).toBe("succeeded");
    },
  },
  {
    name: "batch",
    about: "PostAll of two matches: a batch commit step of two actions, each sent once and confirmed; the run succeeded",
    approve: true,
    runs: ["batch"],
    stimuli: ["resume", "replay"],
    setup: async (w) => {
      expect((await w.rt.startRun({ pkg: w.pkg, workflow: "PostAll", input: { ms: [match("INV-A"), match("INV-B")] }, runId: "batch" })).state).toBe("succeeded");
    },
  },
  {
    name: "two_open",
    about: "Two runs of PostOne for two invoices, each write applied and its answer lost: two open actions of one effect, each run needing attention",
    runs: ["open-a", "open-b"],
    stimuli: ["resume", "replay", "reconcile_applied"],
    setup: async (w) => {
      for (const [run, invoice] of [
        ["open-a", "INV-A"],
        ["open-b", "INV-B"],
      ] as const) {
        w.s.erp.writeFaults.push("lose_response");
        expect((await posted(w, run, invoice)).state).toBe("attention_required");
      }
    },
  },
  {
    name: "dispatched",
    about: "PostOne: the write applied by the ERP and the worker crashed before its answer was recorded; the action dispatched, its outbox row pending, the run running",
    runs: ["dispatched"],
    stimuli: ["resume", "replay", "reconcile_applied", "reconcile_not_applied"],
    setup: async (w) => {
      w.faults.arm("after_execute");
      await expect(posted(w, "dispatched", "INV-1")).rejects.toBeInstanceOf(Crash);
    },
  },
  {
    name: "ended_prepared",
    about: "PostOne under a clerk's authorization, cancelled while it waited: a cancelled run whose action is prepared, with no outbox row",
    runs: ["ended-prepared"],
    stimuli: ["resume", "replay"],
    setup: async (w) => {
      expect((await posted(w, "ended-prepared", "INV-1", byClerk)).state).toBe("waiting");
      expect((await w.rt.cancelRun("ended-prepared")).state).toBe("cancelled");
    },
  },
  {
    name: "ended_pending",
    about:
      "PostOne: the write lost on the network (not applied), the run cancelled (it stays needing attention), then a reconciliation found the write not applied: a cancelled run whose action is prepared, with its outbox row pending",
    runs: ["ended-pending"],
    stimuli: ["resume", "replay"],
    setup: async (w) => {
      w.s.erp.writeFaults.push("network");
      expect((await posted(w, "ended-pending", "INV-1")).state).toBe("attention_required");
      expect((await w.rt.cancelRun("ended-pending")).state).toBe("attention_required");
      await reconciled(w, "ended-pending");
      expect((await w.rt.getRun("ended-pending")).state).toBe("cancelled");
    },
  },
];

/** A stimulus as the fixture holds it: to which run, the ERP's drafts when it is given, and a person's decision. */
export interface Stimulus {
  kind: StimulusKind;
  run: string;
  server: Drafts;
  decision: SignedDecision | null;
}

/** What a stimulus was observed by. */
export interface Outcome {
  /** What the call gave: the run's row in part, a replay's result, or what it threw. */
  result: Value;
  /** The run's actions and outbox rows afterwards. */
  actions: Value[];
  outbox: Value[];
  /** The events the stimulus added to the run, with their data. */
  events: Value[];
  /** Each request handed to the ERP's gateway: a list, a read, a write with its arguments (the write's key in them). */
  sent: Value[];
  /** What the ERP holds afterwards, and how many writes it applied during the stimulus. */
  server: Drafts;
  applied: number;
}

/** A case as the fixture holds it. */
export interface RecordedCase {
  about: string;
  runs: string[];
  rows: Record<string, unknown[]>;
  blobs: Record<string, string>;
  /**
   * The public key of the runtime that wrote the rows, which signed its journal's anchors (only the public key: the
   * private key is made by the runtime and never leaves it).
   */
  runtime_key: string;
  /** What the ERP held when the rows were written out. */
  server: Drafts;
  stimuli: Array<Stimulus & { outcome: Outcome }>;
}

const plain = (v: unknown): Value => JSON.parse(JSON.stringify(v ?? null)) as Value;

async function seqOf(w: OWorld, runId: string): Promise<number> {
  const events = await w.rt.journal.events(runId);
  return events.length ? events[events.length - 1]!.seq : 0;
}

/** The world a stimulus is given in: a fresh store holding `rows`, and an ERP holding `server`. */
export async function restored(rows: Record<string, unknown[]>, blobs: Record<string, string>, server: Drafts, keys: { alice: EvidenceSigner } | { trusted: { publicKey: string; keyId: string } }): Promise<OWorld> {
  const s = servers();
  holding(s.erp, server);
  s.erp.postings = 0;
  const w = await ordersWorld({ s, ...keys });
  await restoreRows(w.db, rows);
  await restoreBlobs(w.rt.artifacts.blobs, blobs);
  s.sent.length = 0;
  return w;
}

/** The decision a stimulus takes, made by Alice on the run as it stands in `w`. */
export async function decisionFor(w: OWorld, kind: StimulusKind, runId: string, alice: EvidenceSigner): Promise<SignedDecision | null> {
  if (kind === "reconcile_applied" || kind === "reconcile_not_applied") return reconciliation(w, alice, runId, await actionOf(w, runId));
  if (kind === "approve") return signDecision(alice, await w.rt.shown(runId, "wait"), { kind: "approve", member: "alice", at: at(w) });
  return null;
}

/** Gives the stimulus in `w` and observes what follows. */
export async function give(w: OWorld, st: Stimulus): Promise<Outcome> {
  const from = await seqOf(w, st.run);
  const postings = w.s.erp.postings;
  let result: Value;
  try {
    if (st.kind === "replay") result = plain(await w.rt.replayRun(st.run));
    else {
      const run =
        st.kind === "resume"
          ? await w.rt.resume(st.run)
          : st.kind === "approve"
            ? await w.rt.decideAction(st.run, { sender: "alice", messageId: `m-${st.run}` }, { signed: st.decision! })
            : await w.rt.reconcileAction(st.run, await actionOf(w, st.run), st.decision!);
      result = plain({ state: run.state, result: run.result, error: run.error, attention: run.attention, waiting: run.waiting === null ? null : "waiting", cancel_requested: run.cancel_requested });
    }
  } catch (e) {
    if (!(e instanceof Violation)) throw e;
    result = { thrown: e.code, message: e.message };
  }
  const actions = (await w.rt.journal.actions(st.run)).map((a) => plain({ operation_key: a.operation_key, effect: a.effect, state: a.state, retry_class: a.retry_class, params: a.params, receipt: a.receipt, detail: a.detail }));
  const outbox = (await w.db.query("select operation_key, state, attempts from outbox where run_id = $1 order by operation_key", [st.run])).map((r) => plain({ ...r, attempts: Number((r as { attempts: unknown }).attempts) }));
  const events = (await w.rt.journal.events(st.run)).filter((e) => e.seq > from).map((e) => plain({ seq: e.seq, type: e.type, data: e.data }));
  return { result, actions, outbox, events, sent: w.s.sent.map((x) => plain(x)), server: applied(w.s.erp), applied: w.s.erp.postings - postings };
}

/**
 * Records a case: its runs stopped, the rows written out, then each stimulus given to a fresh store holding them, for
 * each of its runs. The decisions are Alice's, made on the restored run as it stands.
 */
export async function recordCase(c: Case, alice: EvidenceSigner): Promise<RecordedCase> {
  const w = await ordersWorld({ alice, ...(c.approve ? { approve: true } : {}) });
  await c.setup(w);
  const rows = await dumpRows(w.db);
  const blobs = await dumpBlobs(w.rt.artifacts.blobs, rows);
  const server = applied(w.s.erp);
  const stimuli: RecordedCase["stimuli"] = [];
  for (const kind of c.stimuli) {
    for (const run of c.runs) {
      const drafts = kind === "reconcile_not_applied" ? [] : server;
      const fresh = await restored(rows, blobs, drafts, { alice });
      const decision = await decisionFor(fresh, kind, run, alice);
      const st: Stimulus = { kind, run, server: drafts, decision };
      stimuli.push({ ...st, outcome: await give(fresh, st) });
    }
  }
  return { about: c.about, runs: c.runs, rows, blobs, runtime_key: w.rt.signer.publicKeyPem(), server, stimuli };
}
