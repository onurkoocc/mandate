// The run journal in PostgreSQL.
//
// Every write that must be atomic is one transaction that starts by locking
// the run's row and, for a worker, checking its fence:
//
//   dispatch   cancel check + budget reservation + dispatch record   (R07, R08)
//   complete   fence check + result + settlement                      (R06, R16)
//   commit     authorization check + single use + outbox record       (E0406, E0407, R15)
//
// Commands are keyed by a stable command id derived from the IR path, so a
// worker that re-runs the workflow body finds earlier results instead of
// calling the outside world again (R01, R13).

import { BUDGET_DIMENSIONS, budgetAmount, isProgram07OrLater, type Budget } from "@mandate/bridge";
import type { Cost, Outcome } from "./adapters.js";
import { ASKS, ASKS_EXHAUSTED, parentReservation, type AskFrom, type AskSite } from "./asks.js";
import { decisionId, type SignedDecision, type StoredDecision } from "./decisions.js";
import type { EvidenceRecord } from "./evidence.js";
import { num, type Db, type Row, type Tx } from "./db.js";
import { ANCHOR_FORMAT, anchorStatement, eventHash, type AnchorSigner } from "./journal-chain.js";
import { Attention, Cancelled, Fault, StaleFence, Violation } from "./signals.js";
import { digest, isObj, type Obj, type Value } from "./values.js";

export type RunState = "accepted" | "running" | "waiting" | "cancelling" | "attention_required" | "succeeded" | "failed" | "cancelled";

export const TERMINAL: ReadonlySet<RunState> = new Set(["succeeded", "failed", "cancelled"]);

/**
 * What a `violation` event records (spec/boundary.md "Violations and halt"): a tool call refused for an authority
 * reason (`authority_denied`), or a request the egress proxy denied (`egress_denied`).
 */
export type ViolationKind = "authority_denied" | "egress_denied";

/** What a halt covers: one tenant, or every tenant. */
export type HaltScope = { tenant: string } | { all: true };

/** A halt as `halts` keeps it (spec/boundary.md "Violations and halt"). `tenant` is null for a halt of all tenants. */
export interface HaltRow {
  halt_id: string;
  tenant: string | null;
  reason: string | null;
  halted_by: string | null;
  halted_at: number;
  lifted_by: string | null;
  lifted_at: number | null;
}

/** The advisory lock keys of halts (`holdOffHalts`, `lockHaltScope`): one for all tenants, one space for each tenant. */
const HALT_LOCK_ALL = 1835296876;
const HALT_LOCK_TENANT = 1835296884;

/** The refusal of a start or a resume in a halted scope. */
export function haltedRefusal(h: HaltRow, what: string): Violation {
  const scope = h.tenant === null ? "every tenant" : `tenant ${h.tenant}`;
  return new Violation("halted", `${what}: ${scope} is halted (${h.halt_id}${h.reason ? `: ${h.reason}` : ""}). Lift it with mandate halt --lift ${h.tenant === null ? "--all" : `--tenant ${h.tenant}`} --by <you>.`);
}

export interface RunRow {
  run_id: string;
  tenant: string;
  package_hash: string;
  workflow: string;
  input: Value;
  policy: Value;
  state: RunState;
  revision: number;
  fence: number;
  cancel_requested: boolean;
  waiting: Value;
  attention: Value;
  result: Value;
  error: Value;
  summary: Value;
  /** What the run started from: package, workflow, input, components at their base commits. */
  manifest: Value;
  /** R: the hash of the manifest. */
  manifest_hash: string | null;
}

export interface EvidenceRow {
  evidence_id: string;
  contract: string;
  criterion: string;
  method: string;
  passed: boolean;
  detail: Value;
  /** What the check ran against: the contract's arguments, and for a test the working copy's files (§10.3). */
  subject: Value;
  /** The signed evidence record (§10.3), and its signature by the control plane's key. */
  record: Value;
  key_id: string | null;
  signature: string | null;
}

export interface BudgetReport {
  dimensions: Array<{ dimension: string; limit: number; settled: number; reserved: number; available: number }>;
  /** Commands in command-id order. `reserved` is the upper bound taken at dispatch; `open` lists dimensions still reserved. */
  commands: Array<{ command: string; kind: string; label: string | null; state: string; reserved: Record<string, number>; open: string[]; cost: Cost | "unknown" | null }>;
}

export type CommandState = "dispatched" | "waiting" | "throttled" | "succeeded" | "failed";

export interface CommandRow {
  command_id: string;
  kind: string;
  state: CommandState;
  fence: number;
  request_digest: string;
  result: Value;
  error: Value;
  payload_purged: boolean;
  /** How often the command was throttled (§8.6); while it waits to be sent again, its error is the Throttled fault. */
  throttled: number;
  /**
   * The run's package when the command was first recorded (spec/envelope.md "Amendments"). A command stands under
   * that package for good: what is derived for it again, in a resumed run or a replay, is derived under it. Absent
   * on a row written before amendments were recorded, whose run had one package.
   */
  package: string | null;
}

export type ActionState = "prepared" | "dispatched" | "confirmed" | "rejected" | "unknown_outcome" | "cancelled" | "would_apply";

export interface ActionRow {
  operation_key: string;
  run_id: string;
  command_id: string;
  effect: string;
  action_digest: string;
  params: Value;
  retry_class: string;
  state: ActionState;
  receipt: Value;
  detail: Value;
  /** Files the action applies, frozen at prepare: path → { ref, digest }. */
  artifacts: Value;
}

export interface ChangesetRow {
  set_key: string;
  command_id: string;
  set_digest: string;
  /** In commit order: component, effect, operation, action digest, approver, and the evidence the member's change carries. */
  members: Value;
  /** `prepared`, `committed`, `partial`, `failed`; `would_apply` in a read_only run, `simulated` in a design run. */
  state: string;
  detail: Value;
  /** What the set lands and why: the plan, its digest and evidence, the order, the declared interface changes, the approver. */
  summary: Value;
}

export interface AuthorizationRow {
  authorization_id: string;
  action_digest: string;
  decided_by: string;
  expires_at: number | null;
  consumed_by: string | null;
}

/**
 * The ledger's dimensions of a cost or a budget: `tokens`, `steps`,
 * `spend:<currency>` in micro-units, and `agents`. `time` is not one: it is
 * held by deadlines, not by reservation.
 */
export function costDims(c: Cost | Budget | undefined): Record<string, number> {
  const out: Record<string, number> = {};
  for (const dim of BUDGET_DIMENSIONS) {
    const amount = budgetAmount(c, dim);
    if (amount === undefined || dim === "time") continue;
    out[dim === "spend" ? `spend:${c!.spend!.currency}` : dim] = amount;
  }
  return out;
}

/**
 * A caller's limits by dimension, as a run's `budgets` rows hold them: the ledger's (`costDims`), and (0.7) `asks`,
 * which is the runtime's own dimension and no part of a cost. Without `asks`, exactly `costDims`.
 */
export function limitDims(l: Limits | undefined): Record<string, number> {
  return { ...costDims(l), ...(l?.asks !== undefined ? { [ASKS]: l.asks } : {}) };
}

/**
 * An admitted sub-program, as `program_admitted` records it (spec/envelope.md
 * "Admission"): the `plan` node and the sub-program's number there, the step
 * of the lead's loop that submitted it, the command its workflow runs under,
 * its hash and the base its patch was written against, where its IR is in
 * the artifact store, the name of its workflow, and what was reserved. For a
 * sub-program that applies a pattern (0.6), also `running`: the hash of its
 * running program (expanded, with all its parent sees linked in) as its check
 * gave it, and where that is in the artifact store. Its run, its resumes and
 * its replays run that stored one, and never expand again. Under a parent whose
 * envelope has `shapes` (0.6), also `shape`: the pattern it applies and the
 * module that defines it, as its check named them. A parent without `shapes`
 * has none, and the event has no such member.
 */
export interface Admission {
  plan: string;
  number: number;
  step: string;
  command: string;
  hash: string;
  base: string;
  artifact: string;
  workflow: string;
  running?: { hash: string; artifact: string };
  shape?: { pattern: string; module: string };
  /** 0.7: the digest of its attention facts, stored with it, for a sub-program whose running program holds a stage or a report. */
  attention?: string;
  reservation?: Record<string, number>;
}

/** The sub-program a stage is of (0.7): its `plan` node and its number. Absent for a stage of the run's own program. */
export interface ProgramOf {
  plan: string;
  number: number;
}

/** `program_started` (spec/attention.md "Events", 0.7): the sub-program's `plan` node and number, its command, its workflow and the pattern it applies. */
export interface ProgramStarted {
  plan: string;
  number: number;
  command: string;
  workflow: string;
  shape?: { pattern: string; module: string };
  /** The class of what its lead received (plan.ts `leadClass`): what the lead wrote into it is a value of that class a model wrote. */
  class: string;
}

/** `stage_started` (spec/attention.md "Events"): the stage's node in the running program, its name, title and index. */
export interface StageStarted {
  node: string;
  stage: string;
  title: string;
  index: number;
  program?: ProgramOf;
}

/** One field of a `report` event: its value as the run evaluated it (or `$omitted`), and its class, level and type from the stored facts. */
export interface ReportFieldEvent {
  name: string;
  value: Value;
  class: string;
  known: string;
  type: string;
}

/** `report` (spec/attention.md "Events"): the report's node, its command id, the role it is addressed to, its title and fields. */
export interface ReportEvent {
  node: string;
  command: string;
  role: string;
  title: string;
  fields: ReportFieldEvent[];
}

const programKey = (p: ProgramOf | undefined): string => (p ? `${p.plan}#${p.number}` : "");
const stageKey = (node: string, program: string): string => `${program}|${node}`;

/** The stages of a run the journal holds: which began and which ended, by program and node, and those begun and not ended, in order. */
async function stagesIn(tx: Tx, runId: string): Promise<{ started: Set<string>; ended: Set<string>; open: Array<{ node: string; stage: string; program?: ProgramOf }> }> {
  const rows = await tx.query<Row>("select type, data from events where run_id = $1 and type in ('stage_started', 'stage_ended') order by seq", [runId]);
  const started = new Set<string>();
  const ended = new Set<string>();
  const begun: Array<{ key: string; node: string; stage: string; program?: ProgramOf }> = [];
  for (const r of rows) {
    const d = (r["data"] ?? {}) as { node?: unknown; stage?: unknown; program?: ProgramOf };
    const key = stageKey(String(d.node), programKey(d.program));
    if (r["type"] === "stage_ended") ended.add(key);
    else if (!started.has(key)) {
      started.add(key);
      begun.push({ key, node: String(d.node), stage: String(d.stage), ...(d.program ? { program: d.program } : {}) });
    }
  }
  return { started, ended, open: begun.filter((s) => !ended.has(s.key)).map(({ key: _key, ...s }) => s) };
}

/**
 * A run's limits as a caller gives them: a cost by dimension, and under an
 * envelope the delegation attempts the run may start (`agents`). 0.7: the
 * questions a run may put to people (`asks`), which only a run of 0.7 keeps.
 */
export type Limits = Cost & { agents?: number; asks?: number };

declare const STARTED: unique symbol;

/**
 * What `createRun` takes: a start that passed `Runtime.startRun`'s checks, the card and the ladder among them, for one
 * run id and one manifest hash. No object written out is one: the type has a member no code can name, and `createRun`
 * takes only a start the one minter made, once.
 */
export interface RunStart {
  readonly [STARTED]: true;
  readonly runId: string;
  readonly manifestHash: string;
}

/** The starts the minter made and `createRun` has not taken yet. */
const STARTS = new WeakSet<RunStart>();
let startsClaimed = false;

/**
 * Hands out the one function that makes a `RunStart`, once in a process: `runtime.ts` claims it when it loads, and
 * keeps it to itself, so that only `startRun` can create a run. A second claim throws.
 */
export function claimRunStarts(): (runId: string, manifestHash: string) => RunStart {
  if (startsClaimed) throw new Error("The starts of runs are claimed already: only Runtime.startRun creates a run.");
  startsClaimed = true;
  return (runId, manifestHash) => {
    const start = Object.freeze({ runId, manifestHash }) as unknown as RunStart;
    STARTS.add(start);
    return start;
  };
}

/** The wire format of claims across runs (language 0.8, spec/assurance.md "Wire format"). */
export const OPERATION_SCHEME = "mandate/operations/0.1";

/** What `Journal.prepare` records of an action. */
export interface PrepareArgs {
  operationKey: string;
  commandId: string;
  effect: string;
  actionDigest: string;
  params: Value;
  retryClass: string;
  artifacts?: Value;
}

/** A row of `operations`: one business intent at one destination of one tenant, and the action that owns it. */
export interface OperationRow {
  claim_key: string;
  tenant: string;
  destination: string;
  params_digest: string;
  effect: string;
  owner_run: string;
  owner_operation: string;
  state: "claimed" | "confirmed";
  receipt: Value;
  receipt_digest: string | null;
  confirmed_run: string | null;
  confirmed_seq: number | null;
  confirmed_hash: string | null;
}

/** A claiming call of a 0.8 run, as the interpreter computes it (spec/assurance.md "Wire format"). */
export interface Claim {
  key: string;
  tenant: string;
  destination: string;
  paramsDigest: string;
  effect: string;
  /** The call's node: its `reuse` command is `<node>/reuse`. */
  node: string;
  /** The sub-program the call's commands belong to. */
  inside?: string;
  /** Whether a receipt is a result of the calling tool, carried back as the tool carries it (`Connectors.fits`). */
  fits: (receipt: Value) => boolean;
  /** Whether an owner run's effect has a connector of a higher data class than the calling tool's; read as `contractOf` is. */
  above: (ownerRun: string, effect: string) => Promise<boolean>;
  /** The calling tool's reconciliation contract (connectors.ts `reconcileContract`); none when it is not `reconcilable`. */
  contract: string | undefined;
  /** The same contract of an owner run's effect, read outside any transaction (its package does not change). */
  contractOf: (ownerRun: string, effect: string) => Promise<string | undefined>;
  /** Asks the owner's operation with the calling run's own bound tool, holding no lock (`ConnectorWrite.reconcile`). */
  ask: (operationKey: string) => Promise<Answer>;
}

/** What another run's query of an owner's operation answered. */
export type Answer = { applied: Value } | { notApplied: string } | { unknown: string };

/** The owner's operation a query asks, as the locked read found it. */
export interface Ask {
  claim: string;
  owner_run: string;
  owner_operation: string;
  effect: string;
}

/** What a claim's search decided, in one transaction. An `error` is thrown once that transaction has committed. */
export type ClaimStep = { step: "claim" | "take_over"; action: ActionRow } | { step: "reuse"; receipt: Value } | { step: "conflict" | "hold"; error: Error } | { step: "ask"; ask: Ask };

/** What a query's answer wrote: the row confirmed, a hold, or nothing, when the answer is stale. */
export type AnswerStep = { step: "reconcile" | "stale" } | { step: "hold"; error: Error };

/** What the ownership gate decided: send as before, the owner's confirmed receipt adopted, or an error to throw. */
export type GateStep = { step: "send" } | { step: "reuse"; receipt: Value; action: ActionRow } | { step: "conflict" | "hold"; error: Error };

/** An action's state as its writer read it, with the answers recorded for it by then (0.8). */
export type ActionAt = { state: ActionState; attempts?: number };

/** The gate outside a commit: a step of the gate, or the action as it is now when it left the state its caller read. */
export type OutsideGateStep = GateStep | { step: "settled"; action: ActionRow };

/** The request digest of a call's `<node>/reuse` command (spec/assurance.md "Command reuse"). */
function reuseDigest(c: Claim): string {
  return digest("request", { kind: "reuse", request: { claim: c.key, params_digest: c.paramsDigest } });
}

export class Journal {
  constructor(
    readonly db: Db,
    private readonly now: () => number,
    /** Signs the anchor of each state change (spec/journal.md "Anchors"); without one, nothing is anchored. */
    private readonly signer?: AnchorSigner,
  ) {}

  // ── runs and events ───────────────────────────────────────────────────

  /** Locks the run's row; with `fence`, also checks the caller still holds the lease (R06). */
  async lock(tx: Tx, runId: string, fence?: number): Promise<RunRow> {
    return (await this.locked(tx, runId, fence)).run;
  }

  /**
   * `lock`, with the run's operation scheme as the locked row holds it (language 0.8, spec/assurance.md): `null` for
   * every run whose main program is 0.7 or earlier, and for every run begun before the column was. It is not a member
   * of the run row (`RunRow`), so what a run reports is the same for every run.
   */
  private async locked(tx: Tx, runId: string, fence?: number): Promise<{ run: RunRow; scheme: string | null }> {
    const [row] = await tx.query<Row>("select * from runs where run_id = $1 for update", [runId]);
    if (!row) throw new Violation("unknown_run", `No run '${runId}'.`);
    const run = toRun(row);
    if (fence !== undefined && run.fence !== fence) throw new StaleFence(fence, run.fence);
    return { run, scheme: typeof row["operation_scheme"] === "string" ? row["operation_scheme"] : null };
  }

  /**
   * Appends an event to the run's journal: one read of the run's last event and one insert. Every caller holds the
   * run's row lock (`lock`), or writes in the transaction that creates the run, so two appends to one run never
   * interleave between the read and the insert. Returns what was written.
   *
   * The event of a chained run carries its hash (spec/journal.md), over its data as the database gives it back:
   * what `JSON.stringify` writes, read with `JSON.parse`. A run is chained when its first event has a hash, so a
   * new run is, and a run begun before the journal was chained, whose last event has none, stays as it was.
   */
  async event(tx: Tx, runId: string, type: string, data: Value): Promise<{ seq: number; at: number; hash: string | null }> {
    const [last] = await tx.query<Row>("select seq, hash from events where run_id = $1 order by seq desc limit 1", [runId]);
    const seq = last ? num(last["seq"]) + 1 : 1;
    const prev = last ? ((last["hash"] ?? null) as string | null) : null;
    const at = this.now();
    const text = json(data);
    const hash = !last || prev !== null ? eventHash({ run: runId, seq, type, data: JSON.parse(text) as Value, at, prev }) : null;
    await tx.query("insert into events (run_id, seq, type, data, at, hash) values ($1, $2, $3, $4, $5, $6)", [runId, seq, type, text, at, hash]);
    return { seq, at, hash };
  }

  /**
   * Anchors a chained run at the state event just written (spec/journal.md "Anchors"): the runtime's evidence key
   * signs the event's seq, hash and time, in the transaction that wrote it. An anchor is a row of its own, never an
   * event. An unchained run, whose event has no hash, has nothing to anchor.
   */
  private async anchor(tx: Tx, runId: string, e: { seq: number; at: number; hash: string | null }): Promise<void> {
    if (e.hash === null || !this.signer) return;
    const sig = this.signer(ANCHOR_FORMAT, anchorStatement(runId, e.seq, e.hash, e.at));
    await tx.query("insert into journal_anchors (run_id, seq, hash, at, key_id, signature) values ($1, $2, $3, $4, $5, $6)", [runId, e.seq, e.hash, e.at, sig.key_id, sig.signature]);
  }

  /**
   * Records that a map began to run its items (spec/envelope.md "map"): once for a map node, however often the run
   * is resumed and comes to it again. Only the lease holder may write (R06).
   */
  async mapStarted(runId: string, fence: number, data: { map: string; items: number; par: number }): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [seen] = await tx.query<Row>("select 1 as seen from events where run_id = $1 and type = 'map_started' and data->>'map' = $2 limit 1", [runId, data.map]);
      if (!seen) await this.event(tx, runId, "map_started", data);
    });
  }

  /**
   * Records how a map ended (spec/envelope.md "map"): each item's outcome by input index, `Ok` or its fault's tag,
   * and `null` for an item a failed map did not start or did not let end. Once for a map node, like `map_started`:
   * the outcomes are what the journal's commands decided, so a resumed run that comes to the map again would say
   * the same.
   */
  async mapEnded(runId: string, fence: number, data: { map: string; outcomes: Array<string | null>; failed?: string }): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [seen] = await tx.query<Row>("select 1 as seen from events where run_id = $1 and type = 'map_ended' and data->>'map' = $2 limit 1", [runId, data.map]);
      if (!seen) await this.event(tx, runId, "map_ended", data);
    });
  }

  /**
   * Records that the run came to a stage (spec/attention.md "Events", 0.7): `stage_started` once for a stage node of a
   * program (the run's own, or a sub-program's, which `program` names), however often the run is resumed and comes to
   * it again; and, in the same transaction, `stage_ended` of the stage before it (`ended`) once, when it has not been
   * written. Only the lease holder may write (R06).
   */
  async stageStarted(runId: string, fence: number, data: StageStarted, ended?: { node: string; stage: string }): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const seen = await stagesIn(tx, runId);
      const of = programKey(data.program);
      if (ended && !seen.ended.has(stageKey(ended.node, of))) await this.event(tx, runId, "stage_ended", { node: ended.node, stage: ended.stage, ...(data.program ? { program: data.program as unknown as Value } : {}) });
      if (!seen.started.has(stageKey(data.node, of))) await this.event(tx, runId, "stage_started", data as unknown as Value);
    });
  }

  /**
   * Writes `stage_ended` of each stage begun and not ended (0.7), in the order they began: before the run's
   * `run_succeeded`, in its transaction (`tx`, which holds the run's lock), or, with `program`, at the successful end of
   * that sub-program, for its stages alone.
   */
  async endStages(tx: Tx, runId: string, program?: { plan: string; number: number }): Promise<void> {
    const seen = await stagesIn(tx, runId);
    const only = program ? programKey(program) : undefined;
    for (const s of seen.open) {
      if (only !== undefined && programKey(s.program) !== only) continue;
      await this.event(tx, runId, "stage_ended", { node: s.node, stage: s.stage, ...(s.program ? { program: s.program as unknown as Value } : {}) });
    }
  }

  /** `endStages` of a sub-program, in a transaction of its own under the lease (R06). */
  async endProgramStages(runId: string, fence: number, program: { plan: string; number: number }): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      await this.endStages(tx, runId, program);
    });
  }

  /**
   * Records a report (spec/attention.md "Events", 0.7): once for a report's command id, however often the run is
   * resumed and comes to it again. Only the lease holder may write (R06).
   */
  async report(runId: string, fence: number, data: ReportEvent): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [seen] = await tx.query<Row>("select 1 as seen from events where run_id = $1 and type = 'report' and data->>'command' = $2 limit 1", [runId, data.command]);
      if (!seen) await this.event(tx, runId, "report", data as unknown as Value);
    });
  }

  async run(runId: string): Promise<RunRow> {
    const [row] = await this.db.query<Row>("select * from runs where run_id = $1", [runId]);
    if (!row) throw new Violation("unknown_run", `No run '${runId}'.`);
    return toRun(row);
  }

  /** The run's operation scheme (language 0.8), as its row holds it; `null` for a run without one. It reads `runs` only. */
  async operationScheme(runId: string): Promise<string | null> {
    const [row] = await this.db.query<Row>("select operation_scheme from runs where run_id = $1", [runId]);
    return typeof row?.["operation_scheme"] === "string" ? row["operation_scheme"] : null;
  }

  /** When the run was accepted, by the runtime's clock. With an envelope's `time` it is the run's deadline. */
  async startedAt(runId: string): Promise<number> {
    const [row] = await this.db.query<Row>("select created_at from runs where run_id = $1", [runId]);
    if (!row) throw new Violation("unknown_run", `No run '${runId}'.`);
    return num(row["created_at"]);
  }

  async events(runId: string): Promise<Array<{ seq: number; type: string; data: Value }>> {
    const rows = await this.db.query<Row>("select seq, type, data from events where run_id = $1 order by seq", [runId]);
    return rows.map((r) => ({ seq: num(r["seq"]), type: String(r["type"]), data: r["data"] as Value }));
  }

  /** The latest time the run's budget ran out (its `budget_exceeded` episode), if it ever did. */
  async budgetEpisode(runId: string): Promise<number | null> {
    const [r] = await this.db.query<Row>("select max((data->>'episode')::int) as n from events where run_id = $1 and type = 'budget_exceeded'", [runId]);
    return r?.["n"] === null || r?.["n"] === undefined ? null : num(r["n"]);
  }

  /**
   * Raises the run's limits: a governance change made by a person (§8.6,
   * §13.2). Each dimension may only go up; returns the limits it replaced.
   */
  async raiseLimits(tx: Tx, runId: string, limits: Record<string, number>): Promise<Record<string, number>> {
    const before: Record<string, number> = {};
    for (const [dim, limit] of Object.entries(limits)) {
      const [b] = await tx.query<Row>("select limit_value from budgets where run_id = $1 and dimension = $2", [runId, dim]);
      if (!b) throw new Violation("not_a_raise", `The run has no ${dim} limit to raise.`);
      before[dim] = num(b["limit_value"]);
      if (limit < before[dim]!) throw new Violation("not_a_raise", `The ${dim} limit is ${before[dim]}; ${limit} would lower it.`);
      await tx.query("update budgets set limit_value = $3 where run_id = $1 and dimension = $2", [runId, dim, limit]);
    }
    await tx.query("update runs set revision = revision + 1, updated_at = $2 where run_id = $1", [runId, this.now()]);
    return before;
  }

  /**
   * Creates a run. It takes a `RunStart` for that run id and manifest hash, which only `Runtime.startRun` makes, after
   * the card and the ladder (spec/attention.md "Card approval", "Promotion"), and takes each once: no other code can
   * create a run, so none starts above its rung.
   */
  async createRun(
    tx: Tx,
    start: RunStart,
    r: { runId: string; tenant: string; packageHash: string; workflow: string; input: Value; policy: Value; limits: Record<string, number>; manifest: Value; manifestHash: string; asksReserved?: number; operationScheme?: string },
  ): Promise<void> {
    if (!STARTS.has(start) || start.runId !== r.runId || start.manifestHash !== r.manifestHash) throw new Error(`createRun takes only the start Runtime.startRun made for run ${r.runId} and its manifest`);
    STARTS.delete(start);
    const at = this.now();
    await tx.query(
      "insert into runs (run_id, tenant, package_hash, workflow, input, policy, state, created_at, updated_at, manifest, manifest_hash, operation_scheme) values ($1, $2, $3, $4, $5, $6, 'accepted', $7, $7, $8, $9, $10)",
      [r.runId, r.tenant, r.packageHash, r.workflow, json(r.input), json(r.policy), at, json(r.manifest), r.manifestHash, r.operationScheme ?? null],
    );
    for (const [dim, limit] of Object.entries(r.limits)) {
      await tx.query("insert into budgets (run_id, dimension, limit_value) values ($1, $2, $3)", [r.runId, dim, limit]);
    }
    // 0.7: a run with an `asks` limit reserves, with it, its own program's bound under the configuration: its own
    // questions are counted against that, and its sub-programs and amendment requests come out of what is left.
    if (r.asksReserved !== undefined && r.asksReserved > 0 && Object.hasOwn(r.limits, ASKS)) {
      await tx.query("insert into reservations (run_id, command_id, dimension, amount, state) values ($1, $2, $3, $4, 'active')", [r.runId, parentReservation(r.workflow), ASKS, r.asksReserved]);
    }
    // The run's first state is anchored like every later one, so a chained run has an anchor from its first event on.
    await this.anchor(tx, r.runId, await this.event(tx, r.runId, "run_accepted", { workflow: r.workflow, package: r.packageHash, limits: r.limits, manifest: r.manifestHash }));
    // Language 0.8: the run's writes are claimed across runs under this scheme (spec/assurance.md).
    if (r.operationScheme !== undefined) await this.event(tx, r.runId, "operation_scope", { scheme: r.operationScheme });
  }

  /**
   * Takes the run's lease for a new worker: the fence goes up, so older workers' writes are refused (R06). A run that
   * has not ended takes no lease in a halted scope (`halted`, spec/boundary.md "Violations and halt"): that is read
   * in this transaction, before the lease is taken, under the lock a halt of the run's tenant takes, so a halt either
   * committed before and is seen here, or waits for this transaction and then ends the run it leased.
   *
   * With `first`, it is a start's claim of the run's first drive (spec/runtime.md "Repeating a start"): the lease is
   * taken only when the run, read under its row lock, is still `accepted`. Otherwise nothing is written and there is no
   * lease: a worker has moved the run on, or it ended. Nothing external happens before a worker writes `running`
   * under its fence (`Runtime.resume`), so of the starts that claim one run, only the one whose fence is still the
   * run's when it writes `running` drives it; an earlier claim writes nothing more.
   */
  async acquire(runId: string): Promise<{ run: RunRow; fence: number; scheme: string | null }>;
  async acquire(runId: string, first: boolean): Promise<{ run: RunRow; fence: number; scheme: string | null } | undefined>;
  async acquire(runId: string, first = false): Promise<{ run: RunRow; fence: number; scheme: string | null } | undefined> {
    return this.db.tx(async (tx) => {
      // The tenant first, without the row lock: the halt's lock is taken before the row's, as a halt takes them.
      const [seen] = await tx.query<Row>("select tenant, state from runs where run_id = $1", [runId]);
      if (!seen) throw new Violation("unknown_run", `No run '${runId}'.`);
      const halt = TERMINAL.has(seen["state"] as RunState) ? undefined : await this.holdOffHalts(tx, String(seen["tenant"]));
      const { run, scheme } = await this.locked(tx, runId);
      if (first && run.state !== "accepted") return undefined;
      if (halt && !TERMINAL.has(run.state)) throw haltedRefusal(halt, `Run ${runId} is not resumed`);
      const fence = run.fence + 1;
      await tx.query("update runs set fence = $2, updated_at = $3 where run_id = $1", [runId, fence, this.now()]);
      await this.event(tx, runId, "lease_acquired", { fence });
      return { run: { ...run, fence }, fence, scheme };
    });
  }

  async setState(
    tx: Tx,
    runId: string,
    state: RunState,
    fields: Partial<Pick<RunRow, "waiting" | "attention" | "result" | "error" | "summary">> = {},
  ): Promise<void> {
    await tx.query(
      `update runs set state = $2, waiting = $3, attention = $4, result = $5, error = $6, summary = coalesce($7, summary),
         revision = revision + 1, updated_at = $8 where run_id = $1`,
      [runId, state, json(fields.waiting ?? null), json(fields.attention ?? null), json(fields.result ?? null), json(fields.error ?? null), fields.summary === undefined ? null : json(fields.summary), this.now()],
    );
    await this.anchor(tx, runId, await this.event(tx, runId, `run_${state}`, { ...fields } as Value));
    // A finished run gives its components' working copies back (B3).
    if (TERMINAL.has(state)) await tx.query("delete from workspace_claims where run_id = $1", [runId]);
  }

  // ── commands ──────────────────────────────────────────────────────────

  async command(runId: string, commandId: string): Promise<CommandRow | undefined> {
    const [row] = await this.db.query<Row>("select * from commands where run_id = $1 and command_id = $2", [runId, commandId]);
    return row ? toCommand(row) : undefined;
  }

  /**
   * Records that a command is about to be sent, reserving its upper-bound cost
   * in the same transaction. Returns the earlier row when the command already
   * has a result (replay). Refuses when the run was cancelled (R08) or the
   * reservation does not fit (R07).
   *
   * `within` names the command whose reservation pays for this one: a step of
   * an agent loop is charged to its delegation (§8.2). For each dimension the
   * parent reserved, the step must fit in what is left of that reservation,
   * or it is refused with `SkillFailed(StepLimit)`; a dimension the parent did
   * not reserve is reserved from the run as usual.
   *
   * `inside` names the sub-program the command belongs to (`admitProgram`).
   * What it reserves is then a share of what the program reserved when it
   * was admitted: the share must fit in what is left of the program's
   * reservation and comes out of it, so the run as a whole holds no more
   * than it did (N02, INV-15). One that does not fit is `BudgetExceeded`
   * naming the program. That holds in every dimension the run is limited
   * in, also one the program reserved nothing of: nothing inside a
   * sub-program is taken from the run.
   */
  async dispatch(
    runId: string,
    fence: number,
    cmd: { id: string; kind: string; digest: string; label?: string },
    reserve: Cost | Budget | undefined,
    within?: string,
    inside?: string,
  ): Promise<CommandRow | undefined> {
    return this.db.tx(async (tx) => this.dispatchIn(tx, await this.lock(tx, runId, fence), fence, cmd, reserve, within, inside));
  }

  /**
   * `dispatch` in a transaction that holds the run's lock. `whenCancelled` records the command in a run whose cancel
   * was requested too: a branch of a commit made before the cancel (rule G3's `reuse`, spec/assurance.md).
   */
  private async dispatchIn(
    tx: Tx,
    run: RunRow,
    fence: number,
    cmd: { id: string; kind: string; digest: string; label?: string },
    reserve: Cost | Budget | undefined,
    within?: string,
    inside?: string,
    whenCancelled = false,
  ): Promise<CommandRow | undefined> {
    const runId = run.run_id;
    const [row] = await tx.query<Row>("select * from commands where run_id = $1 and command_id = $2", [runId, cmd.id]);
    const existing = row ? toCommand(row) : undefined;
    if (existing && existing.request_digest !== cmd.digest) {
      throw new Violation("nondeterministic_replay", `Command ${cmd.id} was recorded with a different request; the program or its inputs changed under a running workflow.`);
    }
    if (existing && (existing.state === "succeeded" || existing.state === "failed")) return existing;
    if (run.cancel_requested && !whenCancelled) throw new Cancelled();
    // A worker died between dispatch and result; release what it reserved before reserving again.
    if (existing) await this.release(tx, runId, cmd.id);
    let dims = costDims(reserve);
    if (within) {
      const parent = await this.activeReservations(tx, runId, within);
      for (const [dim, amount] of Object.entries(dims)) {
        if (!(dim in parent)) continue;
        if (amount > parent[dim]!) {
          throw new Fault("SkillFailed", [{ kind: "StepLimit", detail: `the step needs ${amount} ${dim} and ${parent[dim]} is left of the agent's budget` }]);
        }
      }
      dims = Object.fromEntries(Object.entries(dims).filter(([dim]) => !(dim in parent)));
    }
    await this.reserve(tx, runId, cmd.id, dims, inside);
    // The package is written with the row and never again: a command sent again keeps the one it was first recorded under.
    await tx.query(
      `insert into commands (run_id, command_id, kind, state, fence, request_digest, label, inside, package) values ($1, $2, $3, 'dispatched', $4, $5, $6, $7, $8)
       on conflict (run_id, command_id) do update set state = 'dispatched', fence = $4`,
      [runId, cmd.id, cmd.kind, fence, cmd.digest, cmd.label ?? null, inside ?? null, run.package_hash],
    );
    await this.event(tx, runId, "command_dispatched", { command: cmd.id, kind: cmd.kind, reserved: costDims(reserve) });
    return undefined;
  }

  /**
   * available = limit − settled − active reservations; reserve only if it fits (§8.6). Inside a sub-program, a
   * dimension the run is limited in, or the program holds, is taken from the program's reservation and never
   * from the run: a program that holds none of it has none to give.
   */
  private async reserve(tx: Tx, runId: string, commandId: string, dims: Record<string, number>, inside?: string): Promise<void> {
    const held = inside ? await this.activeReservations(tx, runId, inside) : {};
    for (const [dim, amount] of Object.entries(dims)) {
      if (amount <= 0) continue;
      const [b] = await tx.query<Row>("select limit_value, settled from budgets where run_id = $1 and dimension = $2", [runId, dim]);
      if (inside && (b || Object.hasOwn(held, dim))) {
        const left = held[dim] ?? 0;
        if (amount > left) throw new Fault("BudgetExceeded", [{ dimension: dim, requested: amount, available: left, program: inside }]);
        await this.giveBack(tx, runId, inside, dim, -amount);
      } else if (b) {
        const [r] = await tx.query<Row>("select coalesce(sum(amount), 0) as active from reservations where run_id = $1 and dimension = $2 and state = 'active'", [runId, dim]);
        const available = num(b["limit_value"]) - num(b["settled"]) - num(r?.["active"]);
        if (amount > available) {
          throw new Fault("BudgetExceeded", [{ dimension: dim, requested: amount, available }]);
        }
      }
      await tx.query(
        `insert into reservations (run_id, command_id, dimension, amount, state) values ($1, $2, $3, $4, 'active')
         on conflict (run_id, command_id, dimension) do update set amount = $4, state = 'active'`,
        [runId, commandId, dim, amount],
      );
    }
  }

  /**
   * Records a command's outcome. A known cost is settled and the reservation
   * closed; an unknown cost keeps the reservation until the charge arrives (R16).
   * Only the lease holder may write (R06).
   */
  async complete(runId: string, fence: number, commandId: string, outcome: Outcome, within?: string): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      await this.completeIn(tx, runId, commandId, outcome, within);
    });
  }

  /** `complete` in a transaction that holds the run's lock. */
  private async completeIn(tx: Tx, runId: string, commandId: string, outcome: Outcome, within?: string): Promise<void> {
    const [row] = await tx.query<Row>("select state from commands where run_id = $1 and command_id = $2", [runId, commandId]);
    // A command throttled too often is completed with its last Throttled fault.
    if (!row || (row["state"] !== "dispatched" && row["state"] !== "throttled")) throw new Violation("not_dispatched", `Command ${commandId} is not in flight.`);
    const cost = outcome.cost;
    if (cost === "unknown") {
      await this.event(tx, runId, "charge_pending", { command: commandId });
    } else {
      await this.settle(tx, runId, commandId, costDims(cost), within);
    }
    const ok = "ok" in outcome;
    await tx.query("update commands set state = $3, result = $4, error = $5, cost = $6 where run_id = $1 and command_id = $2", [
      runId,
      commandId,
      ok ? "succeeded" : "failed",
      json(ok ? outcome.ok : null),
      json(ok ? null : (outcome.error as unknown as Value)),
      json((cost ?? null) as Value),
    ]);
    await this.event(tx, runId, "command_completed", { command: commandId, ok, cost: (cost ?? null) as Value, ...(outcome.meta !== undefined ? { meta: outcome.meta } : {}) });
  }

  private async activeReservations(tx: Tx, runId: string, commandId: string): Promise<Record<string, number>> {
    const rows = await tx.query<Row>("select dimension, amount from reservations where run_id = $1 and command_id = $2 and state = 'active'", [runId, commandId]);
    return Object.fromEntries(rows.map((r) => [String(r["dimension"]), num(r["amount"])]));
  }

  /** The sub-program a command belongs to, when it runs inside one. */
  private async programOf(tx: Tx, runId: string, commandId: string): Promise<string | undefined> {
    const [row] = await tx.query<Row>("select inside from commands where run_id = $1 and command_id = $2", [runId, commandId]);
    return typeof row?.["inside"] === "string" ? row["inside"] : undefined;
  }

  /**
   * Moves `amount` of a dimension into a sub-program's reservation, or out of it when negative. Only while the
   * program is in flight: once it has ended, what comes back is the run's again.
   */
  private async giveBack(tx: Tx, runId: string, program: string, dim: string, amount: number): Promise<void> {
    if (!amount) return;
    await tx.query("update reservations set amount = greatest(amount + $4, 0) where run_id = $1 and command_id = $2 and dimension = $3 and state = 'active'", [runId, program, dim, amount]);
  }

  /** Releases what a command still holds. A share of a sub-program's reservation goes back to it. */
  private async release(tx: Tx, runId: string, commandId: string): Promise<void> {
    const program = await this.programOf(tx, runId, commandId);
    if (program) {
      for (const [dim, amount] of Object.entries(await this.activeReservations(tx, runId, commandId))) await this.giveBack(tx, runId, program, dim, amount);
    }
    await tx.query("update reservations set state = 'released' where run_id = $1 and command_id = $2 and state = 'active'", [runId, commandId]);
  }

  /**
   * What the finished steps below `commandId` (`commandId/…`) have cost, by dimension. A lead's sub-programs run
   * below its delegation (`commandId/program/<n>/…`) and are not its steps: they are paid from the envelope, by
   * their own reservation.
   */
  async childCost(runId: string, commandId: string): Promise<Record<string, number>> {
    const below = commandId.replaceAll("%", "\\%").replaceAll("_", "\\_");
    const rows = await this.db.query<Row>("select cost from commands where run_id = $1 and command_id like $2 and command_id not like $3 and state in ('succeeded', 'failed')", [runId, `${below}/%`, `${below}/program/%`]);
    const out: Record<string, number> = {};
    for (const r of rows) {
      const c = r["cost"];
      if (!c || c === "unknown" || typeof c !== "object") continue;
      for (const [dim, v] of Object.entries(costDims(c as Cost))) out[dim] = (out[dim] ?? 0) + v;
    }
    return out;
  }

  private async settle(tx: Tx, runId: string, commandId: string, cost: Record<string, number>, within?: string): Promise<void> {
    // A delegation attempt is spent once it is sent, whatever came of it (spec/envelope.md "The ledger"): what the
    // command reserved of `agents` is what it settles. No adapter reports it as a cost.
    const own = await this.activeReservations(tx, runId, commandId);
    const dims = Object.hasOwn(own, "agents") ? { ...cost, agents: own["agents"]! } : cost;
    for (const [dim, amount] of Object.entries(dims)) {
      await tx.query("update budgets set settled = settled + $3 where run_id = $1 and dimension = $2", [runId, dim, amount]);
    }
    // What a step spent comes out of its delegation's reservation, which then holds only what is left.
    const paid = within ? await this.activeReservations(tx, runId, within) : {};
    const program = await this.programOf(tx, runId, commandId);
    for (const [dim, amount] of Object.entries(cost)) {
      if (!Object.hasOwn(paid, dim)) continue;
      await this.giveBack(tx, runId, within!, dim, -amount);
      // A step that spent more than its delegation had left: the rest comes out of the sub-program's reservation.
      if (program && amount > paid[dim]!) await this.giveBack(tx, runId, program, dim, paid[dim]! - amount);
    }
    // Inside a sub-program the command's share came out of the program's reservation. What it did not spend goes
    // back there; what it spent beyond its share, or without one, comes out of it. So the program's reservation and
    // its commands' shares together never hold more of the run than the program was admitted with.
    if (program) {
      for (const dim of new Set([...Object.keys(own), ...Object.keys(dims)])) {
        if (!Object.hasOwn(paid, dim)) await this.giveBack(tx, runId, program, dim, (own[dim] ?? 0) - (dims[dim] ?? 0));
      }
    }
    await tx.query("update reservations set state = 'settled' where run_id = $1 and command_id = $2 and state = 'active'", [runId, commandId]);
  }

  /** A charge reported after the fact, e.g. after a timeout or a cancellation (R16). */
  async settleCharge(runId: string, commandId: string, cost: Cost): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId);
      await this.settle(tx, runId, commandId, costDims(cost));
      await tx.query("update commands set cost = $3 where run_id = $1 and command_id = $2", [runId, commandId, json(cost as unknown as Value)]);
      await this.event(tx, runId, "charge_settled", { command: commandId, cost: cost as unknown as Value });
    });
  }

  /**
   * A command was throttled (§8.6): a rate limit or the provider's quota said
   * not now. Its reservation is released, so nothing is held while it waits,
   * and it waits to be sent again under the same id. Returns how often it has
   * been throttled. Only the lease holder may write (R06).
   */
  async throttle(runId: string, fence: number, commandId: string, fault: Value): Promise<number> {
    return this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      await this.release(tx, runId, commandId);
      const [row] = await tx.query<Row>(
        "update commands set state = 'throttled', error = $3, throttled = throttled + 1 where run_id = $1 and command_id = $2 and state = 'dispatched' returning throttled",
        [runId, commandId, json(fault)],
      );
      if (!row) throw new Violation("not_dispatched", `Command ${commandId} is not in flight.`);
      await this.event(tx, runId, "command_throttled", { command: commandId, fault, times: num(row["throttled"]) });
      return num(row["throttled"]);
    });
  }

  /**
   * Opens a wait for a person (input or decision); returns the earlier row if it exists.
   *
   * 0.7 (spec/attention.md "`asks` at run time"): `site` is the wait's static site, recorded in `wait_opened` as
   * `site`, and what its question counts against. In the transaction that holds the run's lock and opens the wait,
   * after the check for an existing row (a wait the journal holds is not counted again, and a replay opens none), a
   * run with an `asks` limit counts the question (`countAsk`). One past what it may take is not asked: its command is
   * recorded as failed, `Rejected(asks_exhausted)`, with one `asks_exhausted` event and nothing else (no `wait_opened`,
   * nothing `before` writes), and that row is returned. A run of 0.1 to 0.6 is given no site, and its wait is
   * written as it always was.
   */
  async openWait(runId: string, fence: number, cmd: { id: string; kind: string; digest: string }, request: Value, before?: (tx: Tx, run: RunRow) => Promise<void>, site?: AskSite, guard?: (run: RunRow) => void): Promise<CommandRow> {
    return this.db.tx(async (tx) => {
      const run = await this.lock(tx, runId, fence);
      const [row] = await tx.query<Row>("select * from commands where run_id = $1 and command_id = $2", [runId, cmd.id]);
      if (row) return toCommand(row);
      guard?.(run);
      const inside = site?.count?.from === "program" ? site.count.program : null;
      const out = site?.count ? await this.countAsk(tx, run, site.count) : undefined;
      if (out) {
        await tx.query(
          "insert into commands (run_id, command_id, kind, state, fence, request_digest, error, package, inside) values ($1, $2, $3, 'failed', $4, $5, $6, $7, $8)",
          [runId, cmd.id, cmd.kind, fence, cmd.digest, json({ tag: "Rejected", args: [ASKS_EXHAUSTED] }), run.package_hash, inside],
        );
        await this.event(tx, runId, "asks_exhausted", { command: cmd.id, kind: site!.tag.kind, limit: out.limit, settled: out.settled, ...(inside !== null ? { inside } : {}) });
      } else {
        // What belongs to the wait is written with it, or not at all.
        await before?.(tx, run);
        await tx.query(
          site
            ? "insert into commands (run_id, command_id, kind, state, fence, request_digest, result, package, inside) values ($1, $2, $3, 'waiting', $4, $5, $6, $7, $8)"
            : "insert into commands (run_id, command_id, kind, state, fence, request_digest, result, package) values ($1, $2, $3, 'waiting', $4, $5, $6, $7)",
          [runId, cmd.id, cmd.kind, fence, cmd.digest, json(request), run.package_hash, ...(site ? [inside] : [])],
        );
        await this.event(tx, runId, "wait_opened", { command: cmd.id, kind: cmd.kind, request, ...(site ? { site: site.tag as unknown as Value } : {}) });
      }
      const [created] = await tx.query<Row>("select * from commands where run_id = $1 and command_id = $2", [runId, cmd.id]);
      return toCommand(created!);
    });
  }

  /**
   * Counts one question of a run with an `asks` limit (0.7), inside the caller's transaction, which holds the run's
   * row lock: from the run's own reservation (`parent`, its program's questions), from a sub-program's (`program`), or
   * from what is left of the run's `asks` (`left`: the limit less what was settled and what is still reserved, a
   * lead's amendment request). Counted, the budget's `asks` row settles one more and the reservation holds one less;
   * one that has none left is not counted, and the run's limit and what it has settled are returned. A run without
   * an `asks` row counts nothing.
   */
  async countAsk(tx: Tx, run: Pick<RunRow, "run_id" | "workflow">, from: AskFrom): Promise<{ limit: number; settled: number } | undefined> {
    const runId = run.run_id;
    const [b] = await tx.query<Row>("select limit_value, settled from budgets where run_id = $1 and dimension = $2", [runId, ASKS]);
    if (!b) return undefined;
    const out = { limit: num(b["limit_value"]), settled: num(b["settled"]) };
    if (from.from === "left") {
      const [r] = await tx.query<Row>("select coalesce(sum(amount), 0) as active from reservations where run_id = $1 and dimension = $2 and state = 'active'", [runId, ASKS]);
      if (out.limit - out.settled - num(r?.["active"]) < 1) return out;
    } else {
      const holder = from.from === "parent" ? parentReservation(run.workflow) : from.program;
      const [hit] = await tx.query<Row>("update reservations set amount = amount - 1 where run_id = $1 and command_id = $2 and dimension = $3 and state = 'active' and amount >= 1 returning amount", [runId, holder, ASKS]);
      if (!hit) return out;
    }
    await tx.query("update budgets set settled = settled + 1 where run_id = $1 and dimension = $2", [runId, ASKS]);
    return undefined;
  }

  /**
   * Moves the run's own reservation of `asks` by `delta` (0.7: an amendment that changes its program's bound),
   * in the caller's transaction: up by what is left of the run's `asks` at most, down to none at least.
   * The caller checks under the same lock that a move up fits (`Runtime.decideAmendment`), so it is not cut short.
   * Returns how far it moved. A run without an `asks` row has none.
   */
  async moveParentAsks(tx: Tx, run: Pick<RunRow, "run_id" | "workflow">, delta: number): Promise<number> {
    const runId = run.run_id;
    const [b] = await tx.query<Row>("select limit_value, settled from budgets where run_id = $1 and dimension = $2", [runId, ASKS]);
    if (!b || delta === 0) return 0;
    const holder = parentReservation(run.workflow);
    const [own] = await tx.query<Row>("select amount from reservations where run_id = $1 and command_id = $2 and dimension = $3 and state = 'active'", [runId, holder, ASKS]);
    const held = own ? num(own["amount"]) : 0;
    let by = delta;
    if (delta > 0) {
      const [r] = await tx.query<Row>("select coalesce(sum(amount), 0) as active from reservations where run_id = $1 and dimension = $2 and state = 'active'", [runId, ASKS]);
      by = Math.min(delta, Math.max(num(b["limit_value"]) - num(b["settled"]) - num(r?.["active"]), 0));
    } else by = Math.max(delta, -held);
    if (by === 0) return 0;
    await tx.query(
      `insert into reservations (run_id, command_id, dimension, amount, state) values ($1, $2, $3, $4, 'active')
       on conflict (run_id, command_id, dimension) do update set amount = $4, state = 'active'`,
      [runId, holder, ASKS, held + by],
    );
    return by;
  }

  /**
   * Opens a review's wait (0.6; spec/library.md "The wait and the decision"): `review_requested` is written with it,
   * in one transaction. Once for a wait: a resumed run that comes to it again gets the row as it is.
   */
  async openReview(runId: string, fence: number, cmd: { id: string; digest: string }, request: Value, requested: Value, site?: AskSite): Promise<CommandRow> {
    return this.openWait(
      runId,
      fence,
      { ...cmd, kind: "review" },
      request,
      async (tx) => {
        await this.event(tx, runId, "review_requested", requested);
      },
      site,
    );
  }

  /**
   * The request each wait of `kind` was opened with, by its command, as its `wait_opened` recorded it: the first, for
   * a wait opens once. With `tx`, read inside that transaction.
   */
  async waitsOpened(runId: string, kind: string, tx?: Tx): Promise<Map<string, Value>> {
    const rows = await (tx ?? this.db).query<Row>("select data from events where run_id = $1 and type = 'wait_opened' and data->>'kind' = $2 order by seq", [runId, kind]);
    const out = new Map<string, Value>();
    for (const r of rows) {
      const data = (r["data"] ?? null) as Value;
      if (data === null || typeof data !== "object" || Array.isArray(data) || typeof data["command"] !== "string") continue;
      if (!out.has(data["command"])) out.set(data["command"], data["request"] ?? null);
    }
    return out;
  }

  // ── amendments (spec/envelope.md "Amendments") ────────────────────────

  /**
   * Opens the wait of an amendment a lead asked for (N04): the package with the new envelope is stored under its
   * hash, `amendment_requested` is written, and the run waits for a member of its envelope's owner role, all in one
   * transaction. Once for a wait: a resumed run that comes to it again gets the row as it is.
   */
  async openAmendment(runId: string, fence: number, cmd: { id: string; digest: string }, request: Value, pkg: { hash: string; program: Value; lock: Value; modules: Value }, requested: Value, site?: AskSite, store?: (tx: Tx) => Promise<void>): Promise<CommandRow> {
    return this.openWait(
      runId,
      fence,
      { ...cmd, kind: "amendment" },
      request,
      async (tx) => {
        // With whether it holds anything of 0.7 (package.ts `isPackage07OrLater`, which notify.ts reads as `is_07`).
        const modules = typeof pkg.modules === "object" && pkg.modules !== null && !Array.isArray(pkg.modules) ? Object.values(pkg.modules) : [];
        const is07 = [pkg.program, ...modules].some(isProgram07OrLater);
        await tx.query("insert into packages (package_hash, program, lock, modules, is_07) values ($1, $2, $3, $4, $5) on conflict (package_hash) do nothing", [pkg.hash, json(pkg.program), json(pkg.lock), json(pkg.modules), is07]);
        // 0.7: the attention facts of the amended package's workflow, which the run reads once the owner approves it.
        await store?.(tx);
        await this.event(tx, runId, "amendment_requested", requested);
      },
      site,
      (run) => {
        if (run.cancel_requested) throw new Cancelled();
      },
    );
  }

  /** The packages a run moved between, oldest first, as `package_amended` records them. A run nobody amended has none. */
  async amendments(runId: string): Promise<Array<{ from: string; to: string }>> {
    const rows = await this.db.query<Row>("select data from events where run_id = $1 and type = 'package_amended' order by seq", [runId]);
    return rows.map((r) => ({ from: String((r["data"] as Obj)["from"]), to: String((r["data"] as Obj)["to"]) }));
  }

  /**
   * Moves a run to its amended package (INV-02 as 0.4 refines it), inside the transaction of the owner's decision:
   *
   * - the run's package is `to`;
   * - each limit in `limits`, the dimensions the amendment raises, rises to the amount given, and none is lowered
   *   or added;
   * - the lease ends, so a worker that drove the run under the old package writes nothing after this (R06);
   * - every other amendment the run still waits for was asked of the old package, and ends unanswered.
   *
   * Returns the limits it replaced and the waits it ended.
   */
  async amendRun(tx: Tx, runId: string, wait: string, to: string, limits: Record<string, number>): Promise<{ limits: Record<string, number>; superseded: string[] }> {
    const before: Record<string, number> = {};
    for (const [dim, limit] of Object.entries(limits).sort(([a], [b]) => (a < b ? -1 : 1))) {
      const [b] = await tx.query<Row>("select limit_value from budgets where run_id = $1 and dimension = $2", [runId, dim]);
      if (!b || num(b["limit_value"]) >= limit) continue;
      before[dim] = num(b["limit_value"]);
      await tx.query("update budgets set limit_value = $3 where run_id = $1 and dimension = $2", [runId, dim, limit]);
    }
    await tx.query("update runs set package_hash = $2, fence = fence + 1, updated_at = $3 where run_id = $1", [runId, to, this.now()]);
    const others = await tx.query<Row>(
      "update commands set state = 'failed', error = $3 where run_id = $1 and kind = 'amendment' and state = 'waiting' and command_id <> $2 returning command_id",
      [runId, wait, json({ tag: "Rejected", args: ["superseded"] })],
    );
    return { limits: before, superseded: others.map((r) => String(r["command_id"])).sort() };
  }

  // ── sub-programs (spec/envelope.md "plan") ────────────────────────────

  /**
   * Records what a lead did with a sub-program at one step of its loop: `program_submitted` or `program_refused`.
   * Once for a step and a type, however often the run is resumed and comes to the step again. Only the lease
   * holder may write (R06).
   */
  async programEvent(runId: string, fence: number, type: "program_submitted" | "program_refused", data: { step: string; [k: string]: Value }): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [seen] = await tx.query<Row>("select 1 as seen from events where run_id = $1 and type = $2 and data->>'step' = $3 limit 1", [runId, type, data.step]);
      if (!seen) await this.event(tx, runId, type, data);
    });
  }

  // ── violations and halts (spec/boundary.md "Violations and halt") ─────

  /**
   * Records a violation: an agent's attempt the runtime refused, at one step of its loop. Once for a step, however
   * often the run is resumed and comes to the step again: a step that has its violation already returns `undefined`,
   * and nothing is counted. Otherwise the event is written with `count`, the run's violations with this one, which
   * is returned. The count is taken under the run's row lock, so two violations of one run never share a count.
   * Only the lease holder may write (R06).
   */
  async violation(runId: string, fence: number, v: { kind: ViolationKind; delegate: string; agent: string; step: string; detail: Value }): Promise<number | undefined> {
    return this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [seen] = await tx.query<Row>("select 1 as seen from events where run_id = $1 and type = 'violation' and data->>'step' = $2 limit 1", [runId, v.step]);
      if (seen) return undefined;
      const [n] = await tx.query<Row>("select count(*) as n from events where run_id = $1 and type = 'violation'", [runId]);
      const count = num(n?.["n"]) + 1;
      await this.event(tx, runId, "violation", { kind: v.kind, delegate: v.delegate, agent: v.agent, step: v.step, detail: v.detail, count });
      return count;
    });
  }

  /**
   * Holds off every halt that would cover `tenant` until this transaction ends, and returns the one that holds now,
   * if any: the oldest halt of the tenant or of all tenants that was not lifted. A start creates its run, and a
   * resume takes its lease, in the transaction that called this, so neither can slip between a halt's record and its
   * sweep of the open runs (`lockHaltScope`). It takes advisory locks, shared, before any row lock.
   */
  async holdOffHalts(tx: Tx, tenant: string): Promise<HaltRow | undefined> {
    await tx.query(`select pg_advisory_xact_lock_shared(${HALT_LOCK_ALL}, 0)`);
    await tx.query(`select pg_advisory_xact_lock_shared(${HALT_LOCK_TENANT}, hashtext($1))`, [tenant]);
    return this.openHalt(tenant, tx);
  }

  /**
   * Takes the lock a halt or a lift of `scope` holds while it runs, exclusive: a start or a resume in the scope waits
   * for it, and every one that came before has committed (`holdOffHalts`). Taken before any row lock.
   */
  async lockHaltScope(tx: Tx, scope: HaltScope): Promise<void> {
    if ("all" in scope) await tx.query(`select pg_advisory_xact_lock(${HALT_LOCK_ALL}, 0)`);
    else await tx.query(`select pg_advisory_xact_lock(${HALT_LOCK_TENANT}, hashtext($1))`, [scope.tenant]);
  }

  /** The oldest halt that covers `tenant` and was not lifted: of the tenant, or of all tenants. Takes no lock. */
  async openHalt(tenant: string, tx: Tx = this.db): Promise<HaltRow | undefined> {
    const [row] = await tx.query<Row>("select * from halts where lifted_at is null and (tenant is null or tenant = $1) order by halted_at, halt_id limit 1", [tenant]);
    return row ? toHalt(row) : undefined;
  }

  /** Every halt, lifted or not, oldest first. */
  async halts(): Promise<HaltRow[]> {
    return (await this.db.query<Row>("select * from halts order by halted_at, halt_id")).map(toHalt);
  }

  /** The run's violations, oldest first, as their events record them. */
  async violations(runId: string): Promise<Array<{ kind: ViolationKind; delegate: string; agent: string; step: string; detail: Value; count: number }>> {
    const rows = await this.db.query<Row>("select data from events where run_id = $1 and type = 'violation' order by seq", [runId]);
    return rows.map((r) => r["data"] as never);
  }

  /** The sub-programs admitted at a `plan` node, in the order of their numbers. */
  async admissions(runId: string, plan: string): Promise<Admission[]> {
    const rows = await this.db.query<Row>("select data from events where run_id = $1 and type = 'program_admitted' and data->>'plan' = $2 order by seq", [runId, plan]);
    return rows.map((r) => r["data"] as unknown as Admission);
  }

  /**
   * The sub-programs of a run that were admitted and have not ended, in the order they were admitted. One that
   * waits, for a person or for the run to be resumed, is among them.
   */
  async inFlight(runId: string): Promise<Admission[]> {
    const rows = await this.db.query<Row>(
      `select e.data from events e join commands c on c.run_id = e.run_id and c.command_id = e.data->>'command'
       where e.run_id = $1 and e.type = 'program_admitted' and c.state = 'dispatched' order by e.seq`,
      [runId],
    );
    return rows.map((r) => r["data"] as unknown as Admission);
  }

  /**
   * Admits a sub-program (spec/envelope.md "Admission"): its whole budget is reserved from the run, its command is
   * recorded, `store` puts its IR into the artifact store, and `program_admitted` is written, all in one
   * transaction. Its commands then draw their shares from that reservation (`dispatch` with `inside`).
   *
   * When the budget does not fit in what the run has left, nothing is recorded and the fault is `BudgetExceeded`:
   * the check that came before saw a remainder that something else has taken since. A step whose sub-program was
   * admitted before is not admitted again: the earlier admission is returned.
   */
  async admitProgram(runId: string, fence: number, a: Admission, budget: Budget | undefined, digest: string, store: (tx: Tx) => Promise<void>, asks?: number): Promise<Admission> {
    return this.db.tx(async (tx) => {
      const run = await this.lock(tx, runId, fence);
      const [earlier] = await tx.query<Row>("select data from events where run_id = $1 and type = 'program_admitted' and data->>'step' = $2 limit 1", [runId, a.step]);
      if (earlier) return earlier["data"] as unknown as Admission;
      if (run.cancel_requested) throw new Cancelled();
      // 0.7: under a run with an `asks` limit, what the sub-program may ask (`asks`, plan.ts) is reserved with the
      // rest, out of what is left of the run's: the limit less what was settled and what is still reserved, the run's
      // own reservation among it. It is named in the admission, also when it is none.
      const [limited] = asks === undefined ? [] : await tx.query<Row>("select 1 as limited from budgets where run_id = $1 and dimension = $2", [runId, ASKS]);
      const reservation = { ...costDims(budget), ...(limited ? { [ASKS]: asks! } : {}) };
      await this.reserve(tx, runId, a.command, reservation);
      await tx.query("insert into commands (run_id, command_id, kind, state, fence, request_digest, label, package) values ($1, $2, 'program', 'dispatched', $3, $4, $5, $6)", [runId, a.command, fence, digest, `sub-program ${a.number}`, run.package_hash]);
      await store(tx);
      const admitted = { ...a, reservation };
      await this.event(tx, runId, "program_admitted", admitted as unknown as Value);
      return admitted;
    });
  }

  /**
   * A sub-program ended, with a value or a fault. What is left of its reservation is released: its commands have
   * settled what they spent, and the rest is the run's again. A program that has ended stays as it ended.
   */
  async closeProgram(runId: string, fence: number, command: string, outcome: { ok: Value } | { error: { tag: string; args?: Value[] } }, program?: ProgramOf): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [row] = await tx.query<Row>("select kind, state from commands where run_id = $1 and command_id = $2", [runId, command]);
      if (!row || row["kind"] !== "program") throw new Violation("not_dispatched", `${command} is not an admitted sub-program.`);
      if (row["state"] !== "dispatched") return;
      await tx.query("update reservations set state = 'released' where run_id = $1 and command_id = $2 and state = 'active'", [runId, command]);
      const ok = "ok" in outcome;
      await tx.query("update commands set state = $3, result = $4, error = $5 where run_id = $1 and command_id = $2", [runId, command, ok ? "succeeded" : "failed", json(ok ? outcome.ok : null), json(ok ? null : (outcome.error as unknown as Value))]);
      await this.event(tx, runId, "command_completed", { command, ok, cost: null });
      // 0.7: the sub-program's end, with the end of its command (`program`, given in a run of 0.7 alone), once.
      if (program) await this.event(tx, runId, "program_ended", { plan: program.plan, number: program.number, ok });
    });
  }

  /**
   * Records that a sub-program starts to run (spec/attention.md "Events", 0.7): `program_started` once for its `plan`
   * node and number, however often the run is resumed and runs it again. Only the lease holder may write (R06).
   */
  async programStarted(runId: string, fence: number, data: ProgramStarted): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [seen] = await tx.query<Row>("select 1 as seen from events where run_id = $1 and type = 'program_started' and data->>'plan' = $2 and data->>'number' = $3 limit 1", [runId, data.plan, String(data.number)]);
      if (!seen) await this.event(tx, runId, "program_started", data as unknown as Value);
    });
  }

  /** A run's budget rows, per dimension: the limit, what was settled and what is reserved; in `tx` when one is given. */
  async budget(runId: string, tx?: Tx): Promise<Record<string, { limit: number; settled: number; reserved: number }>> {
    const rows = await (tx ?? this.db).query<Row>(
      `select b.dimension, b.limit_value, b.settled,
         coalesce((select sum(amount) from reservations r where r.run_id = b.run_id and r.dimension = b.dimension and r.state = 'active'), 0) as reserved
       from budgets b where b.run_id = $1 order by b.dimension`,
      [runId],
    );
    return Object.fromEntries(rows.map((r) => [String(r["dimension"]), { limit: num(r["limit_value"]), settled: num(r["settled"]), reserved: num(r["reserved"]) }]));
  }

  /**
   * The run's budget table (§8.6): per dimension, the limit, what was settled,
   * what is still reserved and what is left; and per command that reserved or
   * spent anything, its reservation and its reported cost.
   */
  async budgetReport(runId: string): Promise<BudgetReport> {
    const dims = await this.budget(runId);
    const rows = await this.db.query<Row>(
      `select c.command_id, c.kind, c.label, c.state, c.cost, r.dimension, r.amount, r.state as reservation
       from commands c left join reservations r on r.run_id = c.run_id and r.command_id = c.command_id
       where c.run_id = $1
       order by c.command_id, r.dimension`,
      [runId],
    );
    const commands = new Map<string, BudgetReport["commands"][number]>();
    for (const r of rows) {
      const id = String(r["command_id"]);
      let c = commands.get(id);
      if (!c) {
        c = { command: id, kind: String(r["kind"]), label: (r["label"] ?? null) as string | null, state: String(r["state"]), reserved: {}, open: [], cost: (r["cost"] ?? null) as Cost | "unknown" | null };
        commands.set(id, c);
      }
      if (r["dimension"] !== null && r["dimension"] !== undefined) {
        const dim = String(r["dimension"]);
        c.reserved[dim] = num(r["amount"]);
        if (r["reservation"] === "active") c.open.push(dim);
      }
    }
    return {
      dimensions: Object.entries(dims).map(([dimension, d]) => ({ dimension, ...d, available: d.limit - d.settled - d.reserved })),
      commands: [...commands.values()].filter((c) => Object.keys(c.reserved).length || c.cost !== null),
    };
  }

  // ── external actions: prepare → authorize → commit (§8.8) ─────────────

  async action(operationKey: string): Promise<ActionRow | undefined> {
    const [row] = await this.db.query<Row>("select * from actions where operation_key = $1", [operationKey]);
    return row ? (row as unknown as ActionRow) : undefined;
  }

  async actions(runId: string): Promise<ActionRow[]> {
    return (await this.db.query<Row>("select * from actions where run_id = $1 order by command_id", [runId])) as unknown as ActionRow[];
  }

  /** Freezes the action's parameters. Idempotent: the operation key names the action. */
  async prepare(runId: string, fence: number, a: PrepareArgs): Promise<ActionRow> {
    return this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      return this.prepareIn(tx, runId, a);
    });
  }

  /** `prepare` in a transaction that holds the run's lock. */
  private async prepareIn(tx: Tx, runId: string, a: PrepareArgs): Promise<ActionRow> {
    {
      const [row] = await tx.query<Row>("select * from actions where operation_key = $1", [a.operationKey]);
      if (row) return row as unknown as ActionRow;
      await tx.query(
        "insert into actions (operation_key, run_id, command_id, effect, action_digest, params, retry_class, state, artifacts) values ($1, $2, $3, $4, $5, $6, $7, 'prepared', $8)",
        [a.operationKey, runId, a.commandId, a.effect, a.actionDigest, json(a.params), a.retryClass, json(a.artifacts ?? null)],
      );
      await this.event(tx, runId, "action_prepared", { operation: a.operationKey, effect: a.effect, digest: a.actionDigest });
      const [created] = await tx.query<Row>("select * from actions where operation_key = $1", [a.operationKey]);
      return created as unknown as ActionRow;
    }
  }

  /** An authorization bound to one action digest (by policy or by a person). */
  async authorize(runId: string, auth: { id: string; actionDigest: string; decidedBy: string; expiresAt?: number }): Promise<AuthorizationRow> {
    return this.db.tx(async (tx) => {
      await this.lock(tx, runId);
      const [row] = await tx.query<Row>("select * from authorizations where authorization_id = $1", [auth.id]);
      if (!row) {
        await tx.query("insert into authorizations (authorization_id, run_id, action_digest, decided_by, expires_at) values ($1, $2, $3, $4, $5)", [
          auth.id,
          runId,
          auth.actionDigest,
          auth.decidedBy,
          auth.expiresAt ?? null,
        ]);
        await this.event(tx, runId, "action_authorized", { authorization: auth.id, digest: auth.actionDigest, by: auth.decidedBy });
      }
      return toAuth((await tx.query<Row>("select * from authorizations where authorization_id = $1", [auth.id]))[0]!);
    });
  }

  /**
   * Commit: the authorization must exist and match the action digest (E0406),
   * may be consumed once (E0407, G13), must not have expired (R15), and the
   * run must not be cancelled (R08). Consuming it and writing the outbox
   * record happen in one transaction.
   */
  async commit(runId: string, fence: number, operationKey: string, authorizationId: string, set?: { key: string; digest: string; authorizationId: string }): Promise<ActionRow> {
    return (await this.committed(runId, fence, operationKey, authorizationId, set)).action;
  }

  /**
   * `commit` of an action that holds a claim across runs (language 0.8, spec/assurance.md "Ownership gate"): the gate,
   * in the commit's transaction, after the action's state is read and before the authorization is checked. The action
   * is sent only when its claim is still `claimed` and its own; otherwise nothing of the commit is written, and the
   * gate's step says what was (`reuse`), or what to throw once the transaction has committed (`conflict`, `hold`).
   */
  async commitClaimed(runId: string, fence: number, operationKey: string, authorizationId: string, claim: Claim): Promise<{ action: ActionRow; gate: GateStep }> {
    const out = await this.committed(runId, fence, operationKey, authorizationId, undefined, claim);
    return { action: out.action, gate: out.gate ?? { step: "send" } };
  }

  private async committed(runId: string, fence: number, operationKey: string, authorizationId: string, set?: { key: string; digest: string; authorizationId: string }, claim?: Claim): Promise<{ action: ActionRow; gate?: GateStep }> {
    return this.db.tx(async (tx) => {
      const { run, scheme } = await this.locked(tx, runId, fence);
      const [arow] = await tx.query<Row>("select * from actions where operation_key = $1 and run_id = $2", [operationKey, runId]);
      if (!arow) throw new Violation("unknown_action", `No prepared action ${operationKey}.`);
      const action = arow as unknown as ActionRow;
      if (action.state !== "prepared") return { action };
      if (claim) {
        const gate = await this.gateIn(tx, run, scheme, action, claim, false);
        if (gate.step !== "send") return { action: gate.step === "reuse" ? gate.action : action, gate };
      }
      const [authRow] = await tx.query<Row>("select * from authorizations where authorization_id = $1", [authorizationId]);
      if (!authRow) throw new Violation("MDT-E0406", `Commit of ${action.effect} without an authorization.`);
      const auth = toAuth(authRow);
      if (auth.action_digest !== action.action_digest) {
        throw new Violation("MDT-E0406", `The authorization was given for a different action (digest ${auth.action_digest}, action ${action.action_digest}).`);
      }
      if (auth.consumed_by !== null && auth.consumed_by !== operationKey) {
        throw new Violation("MDT-E0407", `Authorization ${authorizationId} was already consumed by ${auth.consumed_by}.`);
      }
      if (auth.expires_at !== null && this.now() >= auth.expires_at) {
        throw new Fault("Rejected", ["authorization_expired"]);
      }
      if (run.cancel_requested) throw new Cancelled();
      // A change set member also needs the set's authorization, bound to the set digest S.
      // The first member's commit consumes it for this set; it never authorizes another set (G13).
      if (set) {
        const [s] = await tx.query<Row>("select * from authorizations where authorization_id = $1", [set.authorizationId]);
        if (!s) throw new Violation("MDT-E0406", `Commit of a change set member without the set's authorization.`);
        const sa = toAuth(s);
        if (sa.action_digest !== set.digest) throw new Violation("MDT-E0406", `The set authorization was given for another change set (digest ${sa.action_digest}, set ${set.digest}).`);
        if (sa.consumed_by !== null && sa.consumed_by !== set.key) throw new Violation("MDT-E0407", `Authorization ${set.authorizationId} was already consumed by ${sa.consumed_by}.`);
        if (sa.consumed_by === null) {
          if (sa.expires_at !== null && this.now() >= sa.expires_at) throw new Fault("Rejected", ["authorization_expired"]);
          await tx.query("update authorizations set consumed_by = $2 where authorization_id = $1", [set.authorizationId, set.key]);
          await tx.query("update changesets set state = 'committing' where set_key = $1", [set.key]);
        }
      }
      await tx.query("update authorizations set consumed_by = $2 where authorization_id = $1", [authorizationId, operationKey]);
      if (scheme === null) await tx.query("update actions set state = 'dispatched' where operation_key = $1", [operationKey]);
      else {
        // 0.8: conditional on the state read above, under the same lock.
        const moved = await tx.query("update actions set state = 'dispatched' where operation_key = $1 and state = 'prepared' returning operation_key", [operationKey]);
        if (moved.length === 0) throw new Error(`The action ${operationKey} left prepared under its run's lock.`);
      }
      await tx.query(
        "insert into outbox (operation_key, run_id, state) values ($1, $2, 'pending') on conflict (operation_key) do update set state = 'pending'",
        [operationKey, runId],
      );
      await this.event(tx, runId, "action_committed", { operation: operationKey, authorization: authorizationId });
      return { action: { ...action, state: "dispatched" }, ...(claim ? { gate: { step: "send" } as GateStep } : {}) };
    });
  }

  /**
   * Records what the adapter said. With `fence`, only the lease holder may write.
   *
   * Language 0.8 (spec/assurance.md "Confirmation"): in a run with an operation scheme the action's claim is locked
   * first, by its owner's key, and the action is written only when it is still in the state `from` names, the one its
   * writer read, and, when `from` gives them, after as many recorded answers (its outbox row's `attempts`) as its
   * writer read: an action that left that state and came back to it is another visit of it. Otherwise nothing is
   * written and the answer is `false`. `from` is required in such a run. `claim_confirmed` says the action's claim
   * was confirmed with it. An action confirmed while its claim is
   * `claimed` and its own confirms the claim too, with `operation_confirmed` right after `action_confirmed`. A run
   * without a scheme writes as before and sends no query to `operations`.
   */
  async finishAction(
    runId: string,
    fence: number | undefined,
    operationKey: string,
    state: Exclude<ActionState, "dispatched">,
    data: { receipt?: Value; detail?: Value },
    from?: ActionState | ActionAt,
  ): Promise<false | "written" | "claim_confirmed"> {
    return this.db.tx(async (tx) => {
      const { scheme } = await this.locked(tx, runId, fence);
      let claim: OperationRow | undefined;
      if (scheme !== null) {
        if (from === undefined) throw new Error(`The action ${operationKey} of run ${runId}, a run with an operation scheme, is written only from the state its writer read.`);
        claim = await this.operationOwnedBy(tx, operationKey);
        // The write is conditional on the state the caller read, and on the visit of it: a writer that lost the action
        // to another writes nothing.
        const at = typeof from === "string" ? { state: from } : from;
        const moved =
          at.attempts === undefined
            ? await tx.query("update actions set state = $2 where operation_key = $1 and state = $3 returning operation_key", [operationKey, state, at.state])
            : await tx.query(
                "update actions set state = $2 where operation_key = $1 and state = $3 and coalesce((select attempts from outbox where operation_key = $1), 0) = $4 returning operation_key",
                [operationKey, state, at.state, at.attempts],
              );
        if (moved.length === 0) return false;
      }
      await tx.query("update actions set state = $2, receipt = coalesce($3, receipt), detail = $4 where operation_key = $1", [
        operationKey,
        state,
        data.receipt === undefined ? null : json(data.receipt),
        json(data.detail ?? null),
      ]);
      await tx.query("update outbox set state = $2, attempts = attempts + 1 where operation_key = $1", [operationKey, state === "prepared" ? "pending" : "done"]);
      await this.event(tx, runId, `action_${state}`, { operation: operationKey, ...(data.detail !== undefined ? { detail: data.detail } : {}) });
      if (state === "confirmed" && claim?.state === "claimed") {
        await this.confirmClaim(tx, runId, claim, data.receipt ?? null);
        return "claim_confirmed";
      }
      return "written";
    });
  }

  // ── claims across runs (language 0.8, spec/assurance.md) ─────────────
  //
  // Every step is one transaction under the run's lock and fence, then the claim's row (`for update`): the lock order
  // is the run's, then the row's, everywhere. A run whose operation scheme is null never reaches these.

  /** The run, locked, when it has an operation scheme; a run without one never reads or writes a claim. */
  private async schemed(tx: Tx, runId: string, fence: number): Promise<RunRow> {
    const { run, scheme } = await this.locked(tx, runId, fence);
    if (scheme === null) throw new Error(`Run ${runId} has no operation scheme: it never reads or writes a claim.`);
    return run;
  }

  /** An action's state and the answers recorded for it (its outbox row's `attempts`, 0 without one), read together. */
  async actionAt(operationKey: string): Promise<ActionAt | undefined> {
    const [a] = await this.db.query<Row>("select a.state, coalesce(o.attempts, 0) as attempts from actions a left join outbox o on o.operation_key = a.operation_key where a.operation_key = $1", [operationKey]);
    return a ? { state: a["state"] as ActionState, attempts: Number(a["attempts"]) } : undefined;
  }

  /** An action's state as `tx` reads it: under the run's lock, the state no other writer of the run can move. */
  async actionState(tx: Tx, operationKey: string): Promise<ActionState | undefined> {
    const [a] = await tx.query<Row>("select state from actions where operation_key = $1", [operationKey]);
    return a ? (a["state"] as ActionState) : undefined;
  }

  /** The claim `key`, locked until the transaction ends. */
  private async operationFor(tx: Tx, key: string): Promise<OperationRow | undefined> {
    const [row] = await tx.query<Row>("select * from operations where claim_key = $1 for update", [key]);
    return row ? toOperation(row) : undefined;
  }

  /** The claim the action `operationKey` owns, locked until the transaction ends. */
  private async operationOwnedBy(tx: Tx, operationKey: string): Promise<OperationRow | undefined> {
    const [row] = await tx.query<Row>("select * from operations where owner_operation = $1 for update", [operationKey]);
    return row ? toOperation(row) : undefined;
  }

  private async ownerAction(tx: Tx, row: OperationRow): Promise<ActionRow> {
    const [a] = await tx.query<Row>("select * from actions where operation_key = $1", [row.owner_operation]);
    if (!a) throw new Error(`The claim ${row.claim_key} names an owner with no action, ${row.owner_operation}.`);
    return a as unknown as ActionRow;
  }

  /**
   * The claim's search for a call that has no action of its own (spec/assurance.md "Second run"): the row is
   * inserted, or, when it is there, locked and decided on with the owner's action, its outbox record and its run's
   * state read under that lock. The run's cancel, once requested, ends the call before the row is looked at.
   */
  async claim(runId: string, fence: number, c: Claim, a: PrepareArgs): Promise<ClaimStep> {
    // A confirmed claim keeps its owner, so the class read between two searches is still the class of its receipt.
    let judged: { owner: string; above: boolean } | undefined;
    for (;;) {
      const step = await this.claimIn(runId, fence, c, a, judged);
      if (step.step !== "judge") return step;
      judged = { owner: step.row.owner_operation, above: await c.above(step.row.owner_run, step.row.effect) };
    }
  }

  private async claimIn(runId: string, fence: number, c: Claim, a: PrepareArgs, judged: { owner: string; above: boolean } | undefined): Promise<ClaimStep | { step: "judge"; row: OperationRow }> {
    return this.db.tx(async (tx) => {
      const run = await this.schemed(tx, runId, fence);
      const recorded = await this.recordedReuse(tx, run, c);
      if (recorded) return recorded;
      if (run.cancel_requested) throw new Cancelled();
      const legacy = await this.legacyOpen(tx, c);
      if (legacy) return this.heldIn(tx, runId, legacy.row, legacy.state, c, "legacy_open");
      const [inserted] = await tx.query<Row>(
        `insert into operations (claim_key, tenant, destination, params_digest, effect, owner_run, owner_operation, state)
         values ($1, $2, $3, $4, $5, $6, $7, 'claimed') on conflict (claim_key) do nothing returning claim_key`,
        [c.key, c.tenant, c.destination, c.paramsDigest, c.effect, runId, a.operationKey],
      );
      if (inserted) {
        await this.event(tx, runId, "operation_claimed", { claim: c.key, operation: a.operationKey, destination: c.destination, effect: c.effect, params_digest: c.paramsDigest });
        return { step: "claim", action: await this.prepareIn(tx, runId, a) };
      }
      const row = await this.operationFor(tx, c.key);
      if (!row) throw new Error(`The claim ${c.key} was neither inserted nor found.`);
      const owner = await this.ownerAction(tx, row);
      if (row.state === "confirmed") {
        if (row.params_digest !== c.paramsDigest) return this.conflictIn(tx, run, row, owner.state, c);
        if (!c.fits(row.receipt)) return this.heldIn(tx, runId, row, owner.state, c, "receipt_incompatible");
        if (judged?.owner !== row.owner_operation) return { step: "judge", row };
        // Shown under a lower class than it was obtained under, it would reach readers its own run masks it from.
        if (judged.above) return this.heldIn(tx, runId, row, owner.state, c, "receipt_incompatible");
        await this.reuseIn(tx, run, row, c);
        return { step: "reuse", receipt: row.receipt };
      }
      // Taking over: the owner's operation is proven not applied, by another run or by a node of this one.
      const why = owner.state === "rejected" ? "rejected" : owner.state === "cancelled" ? "cancelled" : undefined;
      if (why) return this.takeOverIn(tx, runId, row, c, a, why);
      if (row.owner_run === runId) return this.conflictIn(tx, run, row, owner.state, c);
      const [sent] = await tx.query<Row>("select 1 as sent from outbox where operation_key = $1", [row.owner_operation]);
      if (!sent) {
        // Never left the runtime: it never can once the owner's run has ended; while that runs, it still may.
        const [o] = await tx.query<Row>("select state from runs where run_id = $1", [row.owner_run]);
        if (o && TERMINAL.has(o["state"] as RunState)) return this.takeOverIn(tx, runId, row, c, a, "never_committed");
        return this.heldIn(tx, runId, row, owner.state, c, "owner_active");
      }
      // The owner's operation may have left and has not settled: it is asked by its key (spec/assurance.md "Another
      // run's query"). Step 1 writes nothing: it names the operation to ask, its run and its effect.
      return { step: "ask", ask: { claim: c.key, owner_run: row.owner_run, owner_operation: row.owner_operation, effect: row.effect } };
    });
  }

  /**
   * Step 3 of another run's query (spec/assurance.md "Another run's query"), under the same locks as step 1. In a
   * run whose cancel was requested nothing is written and the call is `Cancelled`. The answer is written only while
   * the row is still claimed by the operation that was asked; otherwise it is stale, proves nothing of any other
   * key, writes nothing, and the call is evaluated again. `applied` confirms the row with `operation_reconciled`;
   * `not_applied` and `unknown` are written with the hold. Without an answer (the two runs' contracts differ, or
   * one cannot be read: nothing was asked) the hold is `not_reconcilable`, under the same condition.
   */
  async answered(runId: string, fence: number, c: Claim, ask: Ask, answer: Answer | undefined): Promise<AnswerStep> {
    return this.db.tx(async (tx) => {
      const run = await this.schemed(tx, runId, fence);
      if (run.cancel_requested) throw new Cancelled();
      const row = await this.operationFor(tx, c.key);
      if (!row || row.state !== "claimed" || row.owner_operation !== ask.owner_operation) return { step: "stale" };
      const asked = { claim: c.key, owner_run: row.owner_run, owner_operation: row.owner_operation };
      if (answer === undefined) return this.heldIn(tx, runId, row, (await this.ownerAction(tx, row)).state, c, "not_reconcilable");
      if ("applied" in answer) {
        const receiptDigest = digest("request", answer.applied);
        const e = await this.event(tx, runId, "operation_reconciled", { ...asked, answer: "applied", receipt_digest: receiptDigest });
        await this.confirmRow(tx, row, answer.applied, receiptDigest, runId, e);
        return { step: "reconcile" };
      }
      const owner = await this.ownerAction(tx, row);
      const why = "notApplied" in answer ? "not_applied" : "unknown";
      await this.event(tx, runId, "operation_reconciled", { ...asked, answer: why });
      return this.heldIn(tx, runId, row, owner.state, c, why);
    });
  }

  /**
   * The check of old actions (spec/assurance.md "Old actions"), while the claim has no row: an action of the same
   * effect name, in the same tenant, of a run without an operation scheme, that can still send (`dispatched` or
   * `unknown_outcome` whatever its run's state, or `prepared` in a run that has not ended); the least operation key
   * when there are several. Old rows hold no business key, so the check is by tenant and effect name. The claim's
   * absence and the old action are decided in one statement, so in one snapshot: a claim confirmed between two reads
   * cannot be held `legacy_open` by an old action prepared after it.
   */
  private async legacyOpen(tx: Tx, c: Claim): Promise<{ row: OperationRow; state: string } | undefined> {
    const [old] = await tx.query<Row>(
      `select a.operation_key, a.run_id, a.state from actions a join runs r on r.run_id = a.run_id
       where not exists (select 1 from operations where claim_key = $4)
         and r.tenant = $1 and r.operation_scheme is null and a.effect = $2
         and (a.state in ('dispatched', 'unknown_outcome') or (a.state = 'prepared' and not (r.state = any($3::text[]))))
       order by a.operation_key limit 1`,
      [c.tenant, c.effect, [...TERMINAL], c.key],
    );
    if (!old) return undefined;
    return { row: { owner_run: String(old["run_id"]), owner_operation: String(old["operation_key"]) } as OperationRow, state: String(old["state"]) };
  }

  /**
   * The ownership gate outside a commit (spec/assurance.md "Ownership gate"), in a transaction of its own: before a
   * recovery sends a `dispatched` action again, and, with `adoptOnly`, before an `unknown_outcome` action stops the
   * run, where only the adoption branch is taken and every other case goes on as before (`send`). It acts only from
   * the state `from` its caller read: an action that has left it since is returned as it is now (`settled`), and
   * the gate writes nothing.
   */
  async gate(runId: string, fence: number, operationKey: string, c: Claim, adoptOnly: boolean, from: ActionRow["state"]): Promise<OutsideGateStep> {
    return this.db.tx(async (tx) => {
      const { run, scheme } = await this.locked(tx, runId, fence);
      const [arow] = await tx.query<Row>("select * from actions where operation_key = $1 and run_id = $2", [operationKey, runId]);
      if (!arow) throw new Violation("unknown_action", `No action ${operationKey}.`);
      const action = arow as unknown as ActionRow;
      if (action.state !== from) return { step: "settled", action };
      return this.gateIn(tx, run, scheme, action, c, adoptOnly);
    });
  }

  private async gateIn(tx: Tx, run: RunRow, scheme: string | null, action: ActionRow, c: Claim, adoptOnly: boolean): Promise<GateStep> {
    if (scheme === null) throw new Error(`Run ${run.run_id} has no operation scheme: it never reads or writes a claim.`);
    const recorded = await this.recordedReuse(tx, run, c);
    if (recorded) return "receipt" in recorded ? { ...recorded, action } : recorded;
    const row = await this.operationFor(tx, c.key);
    // No row under the key this drive computes. The key comes from the run's package, lock and tenant, which the run
    // keeps, so the store was changed outside the runtime. Nothing is sent; the run stops for a person.
    if (!row) throw new Violation("bad_connector", `The action ${action.operation_key} holds no claim ${c.key} in the store: the claim it was made under was removed or changed outside the runtime, so it is not sent (spec/assurance.md "Errors").`);
    if (row.owner_operation === action.operation_key) {
      if (row.state === "claimed") return { step: "send" };
      // Confirmed under this action's own key, by another run's query or before a late "not applied": adopted.
      if (!c.fits(row.receipt)) return this.heldIn(tx, run.run_id, row, action.state, c, "receipt_incompatible");
      await this.reuseIn(tx, run, row, c, action);
      return { step: "reuse", receipt: row.receipt, action: { ...action, state: "confirmed", receipt: row.receipt } };
    }
    if (adoptOnly) return { step: "send" };
    return this.conflictIn(tx, run, row, (await this.ownerAction(tx, row)).state, c);
  }

  /**
   * The owner's confirmed receipt, used: the call's `reuse` command and `operation_reused`. With `adopt`, the call's
   * own action is confirmed with it too, in the state it was read in, before `operation_reused`.
   */
  private async reuseIn(tx: Tx, run: RunRow, row: OperationRow, c: Claim, adopt?: ActionRow): Promise<void> {
    const established = { run: row.confirmed_run, seq: row.confirmed_seq, hash: row.confirmed_hash };
    const result = { receipt: row.receipt, owner_run: row.owner_run, owner_operation: row.owner_operation, established_by: established };
    await this.reuseCommand(tx, run, c, { ok: result }, async () => {
      if (adopt) {
        const adopted = await tx.query("update actions set state = 'confirmed', receipt = $2 where operation_key = $1 and state = $3 returning operation_key", [adopt.operation_key, json(row.receipt), adopt.state]);
        if (adopted.length === 0) throw new Error(`The action ${adopt.operation_key} left ${adopt.state} under its run's lock.`);
        // Its outbox row is settled with it, as `finishAction` settles a sent one: nothing is left that could send it.
        await tx.query("update outbox set state = 'done' where operation_key = $1", [adopt.operation_key]);
        await this.event(tx, run.run_id, "action_confirmed", { operation: adopt.operation_key });
      }
      await this.event(tx, run.run_id, "operation_reused", { claim: c.key, owner_run: row.owner_run, owner_operation: row.owner_operation, receipt_digest: row.receipt_digest, established_by: established });
    });
  }

  /** A conflict: `operation_conflict` and the call's `reuse` command, failed; the fault is thrown after the commit. */
  private async conflictIn(tx: Tx, run: RunRow, row: OperationRow, ownerState: string, c: Claim): Promise<{ step: "conflict"; error: Error }> {
    const detail = { claim: c.key, owner_run: row.owner_run, owner_operation: row.owner_operation, claim_params_digest: row.params_digest, run_params_digest: c.paramsDigest };
    await this.reuseCommand(tx, run, c, { error: { tag: "Rejected", args: ["idempotency_conflict", detail] } }, async () => {
      await this.event(tx, run.run_id, "operation_conflict", {
        claim: c.key,
        owner_run: row.owner_run,
        owner_operation: row.owner_operation,
        owner_state: ownerState,
        claim_params_digest: row.params_digest,
        run_params_digest: c.paramsDigest,
        ...(row.state === "confirmed" ? { receipt_digest: row.receipt_digest } : {}),
      });
    });
    return { step: "conflict", error: new Fault("Rejected", ["idempotency_conflict", detail]) };
  }

  /** A hold: `operation_held`; the run stops for a person once the transaction has committed. */
  private async heldIn(tx: Tx, runId: string, row: OperationRow, ownerState: string, c: Claim, reason: string): Promise<{ step: "hold"; error: Error }> {
    const held = { claim: c.key, owner_run: row.owner_run, owner_operation: row.owner_operation, owner_state: ownerState, reason };
    await this.event(tx, runId, "operation_held", held);
    return { step: "hold", error: new Attention({ operation_held: held }) };
  }

  /** A take-over: the row's owner becomes this call's action, prepared in the same transaction. */
  private async takeOverIn(tx: Tx, runId: string, row: OperationRow, c: Claim, a: PrepareArgs, why: "rejected" | "cancelled" | "never_committed"): Promise<ClaimStep> {
    const moved = await tx.query("update operations set owner_run = $2, owner_operation = $3, params_digest = $4, effect = $5 where claim_key = $1 and owner_operation = $6 and state = 'claimed' returning claim_key", [
      c.key,
      runId,
      a.operationKey,
      c.paramsDigest,
      c.effect,
      row.owner_operation,
    ]);
    // The row is locked for this transaction, so its owner cannot have moved; were it to, nothing is written.
    if (moved.length === 0) throw new Error(`The claim ${c.key} moved under its lock.`);
    await this.event(tx, runId, "operation_taken_over", { claim: c.key, previous_run: row.owner_run, previous_operation: row.owner_operation, why, operation: a.operationKey, params_digest: c.paramsDigest });
    return { step: "take_over", action: await this.prepareIn(tx, runId, a) };
  }

  /** The owner confirms its claim: `operation_confirmed`, whose seq and hash the row keeps as what established it. */
  private async confirmClaim(tx: Tx, runId: string, row: OperationRow, receipt: Value): Promise<void> {
    const receiptDigest = digest("request", receipt);
    const e = await this.event(tx, runId, "operation_confirmed", { claim: row.claim_key, operation: row.owner_operation, receipt_digest: receiptDigest });
    await this.confirmRow(tx, row, receipt, receiptDigest, runId, e);
  }

  /** The claim confirmed with `receipt`, by the event `e` of `runId`, only while it is claimed by its owner. */
  private async confirmRow(tx: Tx, row: OperationRow, receipt: Value, receiptDigest: string, runId: string, e: { seq: number; hash: string | null }): Promise<void> {
    const confirmed = await tx.query(
      "update operations set state = 'confirmed', receipt = $2, receipt_digest = $3, confirmed_run = $4, confirmed_seq = $5, confirmed_hash = $6 where claim_key = $1 and state = 'claimed' and owner_operation = $7 returning claim_key",
      [row.claim_key, json(receipt), receiptDigest, runId, e.seq, e.hash, row.owner_operation],
    );
    if (confirmed.length === 0) throw new Error(`The claim ${row.claim_key} moved under its lock.`);
  }

  /**
   * The call's `<node>/reuse` command (spec/assurance.md "Command reuse"), as `dispatch` and `complete` write a
   * command, in this transaction: no reservation and no cost, and written in a run whose cancel was requested too
   * (a gate's branches are the outcome of a commit made before). `between` writes the events between the two.
   */
  /**
   * The call's `<node>/reuse`, when it is recorded and completed: what it decided, and nothing is written. Each path
   * that reaches the claim or the gate reads it first, so a second arrival records nothing again (`dispatch`'s
   * idempotence). One recorded with another request is `nondeterministic_replay`, as in `dispatch`.
   */
  private async recordedReuse(tx: Tx, run: RunRow, c: Claim): Promise<{ step: "reuse"; receipt: Value } | { step: "conflict"; error: Error } | undefined> {
    const id = `${c.node}/reuse`;
    const [row] = await tx.query<Row>("select * from commands where run_id = $1 and command_id = $2", [run.run_id, id]);
    if (!row) return undefined;
    const earlier = toCommand(row);
    if (earlier.request_digest !== reuseDigest(c)) {
      throw new Violation("nondeterministic_replay", `Command ${id} was recorded with a different request; the program or its inputs changed under a running workflow.`);
    }
    if (earlier.state === "succeeded") return { step: "reuse", receipt: isObj(earlier.result) ? ((earlier.result as Obj)["receipt"] ?? null) : null };
    if (earlier.state === "failed") {
      const e = (earlier.error ?? {}) as { tag?: unknown; args?: unknown };
      return { step: "conflict", error: new Fault(e.tag as never, (Array.isArray(e.args) ? e.args : []) as never) };
    }
    return undefined;
  }

  private async reuseCommand(tx: Tx, run: RunRow, c: Claim, outcome: { ok: Value } | { error: Value }, between: () => Promise<void>): Promise<void> {
    const id = `${c.node}/reuse`;
    const requestDigest = reuseDigest(c);
    // No reservation and no cost; recorded in a run whose cancel was requested too (spec/assurance.md "Command reuse").
    const done = await this.dispatchIn(tx, run, run.fence, { id, kind: "reuse", digest: requestDigest }, undefined, undefined, c.inside, true);
    if (done) throw new Error(`The command ${id} is recorded already: the search reads it before the claim.`);
    await between();
    await this.completeIn(tx, run.run_id, id, "ok" in outcome ? { ok: outcome.ok, cost: {} } : { error: outcome.error as never, cost: {} });
  }

  // ── change sets ─────────────────────────────────────

  /** Records a prepared change set once: its digest S and its members in commit order. */
  async prepareChangeset(runId: string, fence: number, c: { setKey: string; commandId: string; setDigest: string; members: Value; summary: Value; state?: "prepared" | "would_apply" | "simulated" }): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      const [row] = await tx.query<Row>("select set_key from changesets where set_key = $1", [c.setKey]);
      if (row) return;
      const state = c.state ?? "prepared";
      await tx.query("insert into changesets (set_key, run_id, command_id, set_digest, members, state, summary) values ($1, $2, $3, $4, $5, $6, $7)", [c.setKey, runId, c.commandId, c.setDigest, json(c.members), state, json(c.summary)]);
      await this.event(tx, runId, `changeset_${state}`, { set: c.setDigest, command: c.commandId, members: c.members });
    });
  }

  /** A change set's state: `committing`, `committed`, `partial` (some members applied) or `failed` (none). */
  async changesetState(runId: string, fence: number, setKey: string, state: "committed" | "partial" | "failed", detail: Value): Promise<void> {
    await this.db.tx(async (tx) => {
      await this.lock(tx, runId, fence);
      await tx.query("update changesets set state = $2, detail = $3 where set_key = $1", [setKey, state, json(detail)]);
      await this.event(tx, runId, `changeset_${state}`, detail);
    });
  }

  async changesets(runId: string): Promise<ChangesetRow[]> {
    const rows = await this.db.query<Row>("select * from changesets where run_id = $1 order by command_id", [runId]);
    return rows.map((r) => ({
      set_key: String(r["set_key"]),
      command_id: String(r["command_id"]),
      set_digest: String(r["set_digest"]),
      members: (r["members"] ?? []) as Value,
      state: String(r["state"]),
      detail: (r["detail"] ?? null) as Value,
      summary: (r["summary"] ?? null) as Value,
    }));
  }

  /** The run's evidence rows, or those of `ids`; with `tx`, read inside that transaction. */
  async evidence(runId: string, ids?: string[], tx?: Tx): Promise<EvidenceRow[]> {
    const rows = await (tx ?? this.db).query<Row>(
      `select * from evidence where run_id = $1${ids ? " and evidence_id = any($2)" : ""} order by criterion, method, evidence_id`,
      ids ? [runId, ids] : [runId],
    );
    return rows.map(toEvidence);
  }

  /** Records a signed evidence record once; a record for the same check is never replaced. With `tx`, inside that transaction. */
  async recordEvidence(runId: string, e: { record: EvidenceRecord; key_id: string; signature: string }, tx?: Tx): Promise<void> {
    const r = e.record;
    await (tx ?? this.db).query(
      `insert into evidence (evidence_id, run_id, contract, criterion, method, passed, detail, subject, record, key_id, signature)
       values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) on conflict (evidence_id) do nothing`,
      [r.evidence_id, runId, r.contract, r.criterion, r.method, r.passed, json(r.detail), json(r.subject), json(r as unknown as Value), e.key_id, e.signature],
    );
  }

  /**
   * Keeps an accepted decision with its signature, under its record's digest
   * (spec/envelope.md "Signed decisions"). Returns that digest.
   */
  async recordDecision(tx: Tx, d: SignedDecision): Promise<string> {
    const r = d.record;
    const id = decisionId(r);
    await tx.query(
      `insert into decisions (decision_id, package_hash, run_id, command_id, kind, member, role, key_id, record, signature, accepted_at)
       values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) on conflict (decision_id) do nothing`,
      [id, r.package, r.run ?? null, r.command ?? null, r.kind, r.member, r.role ?? null, r.key, json(r as unknown as Value), d.signature, this.now()],
    );
    return id;
  }

  /**
   * The stored approvals of a package's envelope, oldest first (spec/envelope.md "Approving an envelope"). They are
   * about the package and name no run. Whoever reads them checks each one again: a row is not a decision until its
   * record and signature say so.
   */
  async envelopeApprovals(packageHash: string): Promise<StoredDecision[]> {
    const rows = await this.db.query<Row>("select decision_id, record, signature from decisions where package_hash = $1 and kind = 'envelope' and run_id is null order by accepted_at, decision_id", [packageHash]);
    return rows.map((r) => ({ decision_id: String(r["decision_id"]), record: r["record"] as StoredDecision["record"], signature: String(r["signature"]) }));
  }

  /**
   * The stored promotions of a package's workflow, oldest first (spec/attention.md "Promotion"): decisions of kind
   * `promote` for the package hash whose from-run is a run of that package and workflow. As with an approval, whoever
   * reads them checks each one again.
   */
  async promotions(packageHash: string, workflow: string): Promise<StoredDecision[]> {
    const rows = await this.db.query<Row>(
      "select d.decision_id, d.record, d.signature from decisions d join runs r on r.run_id = d.run_id where d.package_hash = $1 and d.kind = 'promote' and r.package_hash = $1 and r.workflow = $2 order by d.accepted_at, d.decision_id",
      [packageHash, workflow],
    );
    return rows.map((r) => ({ decision_id: String(r["decision_id"]), record: r["record"] as StoredDecision["record"], signature: String(r["signature"]) }));
  }

  /** A stored decision by its digest, whatever it is about. */
  async decision(decisionId: string): Promise<StoredDecision | undefined> {
    const [r] = await this.db.query<Row>("select decision_id, record, signature from decisions where decision_id = $1", [decisionId]);
    return r ? { decision_id: String(r["decision_id"]), record: r["record"] as StoredDecision["record"], signature: String(r["signature"]) } : undefined;
  }

  /**
   * The accepted decisions of a run, oldest first; with `tx`, read inside that transaction. The order is that of the
   * revisions they were made on, which is the order they were taken in: a clock may not move between two of them.
   */
  async decisions(runId: string, tx?: Tx): Promise<StoredDecision[]> {
    const rows = await (tx ?? this.db).query<Row>("select decision_id, record, signature from decisions where run_id = $1 order by (record->>'revision')::bigint nulls last, accepted_at, decision_id", [runId]);
    return rows.map((r) => ({ decision_id: String(r["decision_id"]), record: r["record"] as StoredDecision["record"], signature: String(r["signature"]) }));
  }

  /**
   * Records an inbound message once. The same key with the same payload is a
   * duplicate and returns false; the same key with a different payload is a
   * security error, never a silent choice (R03).
   */
  async inbox(tx: Tx, msg: { tenant: string; sender: string; messageId: string; payloadDigest: string }): Promise<boolean> {
    const [row] = await tx.query<Row>("select payload_digest from inbox where tenant = $1 and sender = $2 and message_id = $3", [msg.tenant, msg.sender, msg.messageId]);
    if (row) {
      if (row["payload_digest"] !== msg.payloadDigest) {
        throw new Violation("inbox_payload_mismatch", `Message ${msg.messageId} from ${msg.sender} was received before with a different payload.`);
      }
      return false;
    }
    await tx.query("insert into inbox (tenant, sender, message_id, payload_digest, received_at) values ($1, $2, $3, $4, $5)", [
      msg.tenant,
      msg.sender,
      msg.messageId,
      msg.payloadDigest,
      this.now(),
    ]);
    return true;
  }

  /** Retention: drops result payloads but keeps the record that they existed (R14). */
  async purgePayloads(runId: string): Promise<void> {
    await this.db.query("update commands set result = null, payload_purged = true where run_id = $1 and state = 'succeeded'", [runId]);
  }
}

function json(v: Value): string {
  return JSON.stringify(v);
}

function toRun(r: Row): RunRow {
  return {
    run_id: String(r["run_id"]),
    tenant: String(r["tenant"]),
    package_hash: String(r["package_hash"]),
    workflow: String(r["workflow"]),
    input: r["input"] as Value,
    policy: r["policy"] as Value,
    state: r["state"] as RunState,
    revision: num(r["revision"]),
    fence: num(r["fence"]),
    cancel_requested: Boolean(r["cancel_requested"]),
    waiting: (r["waiting"] ?? null) as Value,
    attention: (r["attention"] ?? null) as Value,
    result: (r["result"] ?? null) as Value,
    error: (r["error"] ?? null) as Value,
    summary: (r["summary"] ?? null) as Value,
    manifest: (r["manifest"] ?? null) as Value,
    manifest_hash: (r["manifest_hash"] ?? null) as string | null,
  };
}

function toHalt(r: Row): HaltRow {
  const text = (v: unknown): string | null => (v === null || v === undefined ? null : String(v));
  return {
    halt_id: String(r["halt_id"]),
    tenant: text(r["tenant"]),
    reason: text(r["reason"]),
    halted_by: text(r["halted_by"]),
    halted_at: num(r["halted_at"]),
    lifted_by: text(r["lifted_by"]),
    lifted_at: r["lifted_at"] === null || r["lifted_at"] === undefined ? null : num(r["lifted_at"]),
  };
}

function toCommand(r: Row): CommandRow {
  return {
    command_id: String(r["command_id"]),
    kind: String(r["kind"]),
    state: r["state"] as CommandState,
    fence: num(r["fence"]),
    request_digest: String(r["request_digest"]),
    result: (r["result"] ?? null) as Value,
    error: (r["error"] ?? null) as Value,
    payload_purged: Boolean(r["payload_purged"]),
    throttled: num(r["throttled"]),
    package: (r["package"] ?? null) as string | null,
  };
}

function toEvidence(r: Row): EvidenceRow {
  return {
    evidence_id: String(r["evidence_id"]),
    contract: String(r["contract"]),
    criterion: String(r["criterion"]),
    method: String(r["method"]),
    passed: Boolean(r["passed"]),
    detail: (r["detail"] ?? null) as Value,
    subject: (r["subject"] ?? null) as Value,
    record: (r["record"] ?? null) as Value,
    key_id: (r["key_id"] ?? null) as string | null,
    signature: (r["signature"] ?? null) as string | null,
  };
}

function toAuth(r: Row): AuthorizationRow {
  return {
    authorization_id: String(r["authorization_id"]),
    action_digest: String(r["action_digest"]),
    decided_by: String(r["decided_by"]),
    expires_at: r["expires_at"] === null || r["expires_at"] === undefined ? null : num(r["expires_at"]),
    consumed_by: (r["consumed_by"] ?? null) as string | null,
  };
}

function toOperation(r: Row): OperationRow {
  const text = (v: unknown): string | null => (v === null || v === undefined ? null : String(v));
  return {
    claim_key: String(r["claim_key"]),
    tenant: String(r["tenant"]),
    destination: String(r["destination"]),
    params_digest: String(r["params_digest"]),
    effect: String(r["effect"]),
    owner_run: String(r["owner_run"]),
    owner_operation: String(r["owner_operation"]),
    state: r["state"] === "confirmed" ? "confirmed" : "claimed",
    receipt: (r["receipt"] ?? null) as Value,
    receipt_digest: text(r["receipt_digest"]),
    confirmed_run: text(r["confirmed_run"]),
    confirmed_seq: r["confirmed_seq"] === null || r["confirmed_seq"] === undefined ? null : num(r["confirmed_seq"]),
    confirmed_hash: text(r["confirmed_hash"]),
  };
}
