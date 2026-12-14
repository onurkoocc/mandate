// The behaviour test of rule G2 of language 0.8 (spec/assurance.md "A model's output and critical effects", "The gate
// rule"; diagnostic MDT-E0240) against the real interpreter: a program the checker accepts is run twice in the real
// `Runtime` and `Interpreter`, with the simulated adapters of the runtime's tests, and the two runs differ only in what
// a model returns. From each run its ordered list of events is read; at the first place the two lists part, a checked
// effect that follows in either run with no gate completed between is what the rule forbids (`parted`).
//
// What a model gives a run, in each of the two runs (`Variant` 0 and 1):
//
// - `infer T`: a value of T (`modelValue`): the first or the last alternative of each choice in it, a `Choice<T>` at
//   confidence 0.5 or 0.95, numbers 1 or 9, texts "a" or "b", and lists of one item in both runs (the length of a
//   model's list is no model branch, so it is the same in both);
// - a delegated skill (`ModelAgents`): a value of the skill's result type, as above;
// - a `review(…)` part of a criterion, a model's check (`ModelVerifier`): unmet in 0, met in 1;
// - a workflow parameter whose type holds `Inferred<…>`, `Decision<…>` or `DecisionOutcome<…>`: a value as above.
//
// Everything else is the run's schedule, the same in both runs (`Schedule`): the base schedule has every person answer
// "yes" and approve, no call fail, the workflow's own budget, and every other parameter the value of variant 0.
//
// The events of a run (`Event`), in order, are read from its journal (`journalEvents`), but the end of a `verify`, which
// the journal does not name by its place: a wrapper the test puts around `Interpreter.prototype.verify`
// (`observeVerify`) records, by the verify's dynamic path, the first time it ends and whether it was met, with the
// last journal event of the run written by then, which places it among them. The wrapper changes nothing the
// interpreter does.

import { calleePath, check, rolesNamed, STD_EFFECTS, type Diagnostic, type Expr, type Program, type TypeExpr, type Verifier } from "@mandate/bridge";
import { readdirSync, readFileSync } from "node:fs";
import type { CheckResult, DelegateRequest, Outcome, VerifyRequest } from "../src/adapters.js";
import { staticPath } from "../src/asks.js";
import { payloadOf, shownPackage, signDecision, type DecisionKind } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { Interpreter } from "../src/interp.js";
import type { Limits, RunRow } from "../src/journal.js";
import { schemaErrors, typeSchema } from "../src/schema.js";
import { workflowOwner } from "../src/runtime.js";
import { SimAgents, SimModel, SimTool, SimVerifier } from "../src/sim.js";
import { isObj, type Obj, type Value } from "../src/values.js";
import { world, type World } from "./helpers.js";

/** The rows of the rule (crates/mandate-check/tests/gates/): each a body after the prelude and a blank line. */
const GATES = new URL("../../crates/mandate-check/tests/gates/", import.meta.url);

export interface Seed {
  name: string;
  text: string;
}

/** The prelude every row program starts with. */
export function prelude(): string {
  return readFileSync(new URL("prelude.mdt", GATES), "utf8");
}

/** The row programs of the rule, by name: the prelude, a blank line, the row (gates_0_8_rule.rs `program`). */
export function seeds(): Seed[] {
  const prelude = readFileSync(new URL("prelude.mdt", GATES), "utf8");
  return readdirSync(GATES)
    .filter((f) => f.endsWith(".mdt") && f !== "prelude.mdt")
    .sort()
    .map((f) => ({ name: f.slice(0, -".mdt".length), text: `${prelude}\n${readFileSync(new URL(f, GATES), "utf8")}` }));
}

/** What the checker says of a program: whether it is accepted, its errors, and the `reason` of each E0240. */
export interface Judged {
  accepted: boolean;
  errors: string[];
  reasons: string[];
}

export function judge(text: string): Judged {
  const r = check(text, "mdt");
  const errors = r.diagnostics.filter((d) => d.severity === "error");
  const reason = (d: Diagnostic): string => String(d.facts?.["reason"] ?? "");
  return { accepted: errors.length === 0, errors: errors.map((d) => `${d.code} at ${d.at?.path ?? ""}`), reasons: errors.filter((d) => d.code === "MDT-E0240").map(reason) };
}

/** A program of 0.8 relabelled to another language: its header, and nothing else (gates_0_8_rule.rs relabels so too). */
export function relabelTo(text: string, version: string): string {
  return text.replace(/^mandate @ 0\.8[ \t]*$/m, `mandate @ ${version}`);
}

// ── what a model gives ──────────────────────────────────────────────────────────────────────────────────────────

export type Variant = 0 | 1;

/** A value of `t` as a model would give it, in one of two forms that differ wherever a choice is open. */
export function modelValue(p: Program, t: TypeExpr, v: Variant, depth = 0): Value {
  if (depth > 8) return null;
  if ("record" in t) return Object.fromEntries(Object.keys(t.record).sort().map((k) => [k, modelValue(p, t.record[k]!, v, depth + 1)]));
  if ("enum" in t) return (v ? t.enum[t.enum.length - 1] : t.enum[0]) ?? null;
  if ("union" in t) {
    const alt = v ? t.union[t.union.length - 1]! : t.union[0]!;
    return alt.fields?.length ? { $tag: alt.tag, $args: alt.fields.map((f) => modelValue(p, f.type, v, depth + 1)) } : { $tag: alt.tag };
  }
  if ("refine" in t) return modelValue(p, t.refine, v, depth + 1);
  const args = t.args ?? [];
  const inner = (): Value => (args[0] ? modelValue(p, args[0], v, depth + 1) : v ? "b" : "a");
  switch (t.ref) {
    case "Inferred":
    case "Untrusted":
    case "Verified":
      return inner();
    case "Choice":
    case "Decision":
    case "DecisionOutcome":
      return { option: inner(), confidence: v ? 0.95 : 0.5 };
    case "Bool":
      return v === 1;
    case "Int":
    case "Time":
    case "Duration":
      return v ? 9 : 1;
    case "Dec":
      return v ? "9" : "1";
    case "Text":
    case "Url":
    case "EvidenceRef":
      return v ? "b" : "a";
    case "Path":
      return v ? "b.txt" : "a.txt";
    case "Money":
      return { $money: v ? 9_000_000 : 1_000_000, $currency: "USD" };
    case "List":
    case "Set":
      return [inner()];
    case "Option":
      return inner();
    case "Map":
      return {};
    case "Result":
      return { $tag: "Ok", $args: [inner()] };
  }
  const def = Object.hasOwn(p.defs, t.ref) ? p.defs[t.ref] : undefined;
  if (def?.kind === "type") return modelValue(p, def.type, v, depth + 1);
  return v ? "b" : "a";
}

/** Whether a type holds a model's output (spec "The trace": `Inferred`, `Decision`, `DecisionOutcome`, anywhere in it). */
export function holdsModel(p: Program, t: TypeExpr, seen = new Set<string>()): boolean {
  if ("record" in t) return Object.values(t.record).some((f) => holdsModel(p, f, seen));
  if ("enum" in t) return false;
  if ("union" in t) return t.union.some((a) => (a.fields ?? []).some((f) => holdsModel(p, f.type, seen)));
  if ("refine" in t) return holdsModel(p, t.refine, seen);
  if (["Inferred", "Decision", "DecisionOutcome"].includes(t.ref)) return true;
  if ((t.args ?? []).some((a) => holdsModel(p, a, seen))) return true;
  const def = Object.hasOwn(p.defs, t.ref) ? p.defs[t.ref] : undefined;
  if (def?.kind !== "type" || seen.has(t.ref)) return false;
  seen.add(t.ref);
  return holdsModel(p, def.type, seen);
}

/** A value of `t` that fits its schema: the form of `v` when it does, else that of variant 0 (noted as a misfit). */
function fitting(p: Program, t: TypeExpr, v: Variant, misfits?: string[]): Value {
  const val = modelValue(p, t, v);
  if (!schemaErrors(typeSchema(p, t), val).length) return val;
  misfits?.push(JSON.stringify(t));
  return modelValue(p, t, 0);
}

/** The agents' skills a run delegates: each gives a value of its result type, of the run's variant. */
class ModelAgents extends SimAgents {
  constructor(
    private readonly program: () => Program,
    private readonly cur: Current,
  ) {
    super();
  }
  override async run(req: DelegateRequest): Promise<Outcome> {
    this.calls.push(req);
    this.cur.reached.delegate++;
    if (this.cur.schedule.toolsFail) return { error: { tag: "AgentFailed", args: ["the schedule fails every delegation"] }, cost: { steps: 1 } };
    const a = this.program().defs[req.agent];
    const skill = a?.kind === "agent" ? a.skills[req.skill] : undefined;
    return { ok: skill ? fitting(this.program(), skill.returns, this.cur.v, this.cur.misfits) : null, cost: { steps: 1 } };
  }
}

/** A verifier whose model checks (`review`) are unmet in variant 0 and met in 1; every other check is met. */
class ModelVerifier extends SimVerifier {
  constructor(private readonly cur: Current) {
    super();
  }
  override async check(req: VerifyRequest): Promise<CheckResult> {
    const r = await super.check(req);
    if (req.method === "review") return { ...r, passed: this.cur.v === 1 };
    this.cur.reached.verifier++;
    return this.cur.schedule.verifierFails ? { ...r, passed: false } : r;
  }
}

// ── the verify wrapper ──────────────────────────────────────────────────────────────────────────────────────────

/** How a verify ended, by its dynamic path: met, or not (its `on unmet`, or `Rejected`). */
interface VerifyEnd {
  path: string;
  contract: string;
  met: boolean;
  /** Ended by a fault (`Rejected`), not by a value. */
  fault: boolean;
  /** The last journal event of the run written when it ended. */
  after: number;
}

let recording: { ends: Map<string, VerifyEnd>; seen: () => number } | undefined;

/** Puts the recording wrapper around `Interpreter.prototype.verify`, once in a process. */
export function observeVerify(): void {
  type Verify = (e: Extract<Expr, { op: "verify" }>, ctx: unknown, path: string) => Promise<Value>;
  const proto = Interpreter.prototype as unknown as { verify: Verify; g2Observed?: true };
  if (proto.g2Observed) return;
  const inner = proto.verify;
  proto.verify = async function (this: unknown, e, ctx, path) {
    const note = (met: boolean, fault = false): void => {
      if (recording && !recording.ends.has(path)) recording.ends.set(path, { path, contract: e.contract, met, fault, after: recording.seen() });
    };
    let out: Value;
    try {
      out = await inner.call(this, e, ctx, path);
    } catch (err) {
      // A fault (`Rejected`) ends the verify unmet; a wait for a person (`Suspend`) or a stop does not end it.
      if (err instanceof Error && err.constructor.name === "Fault") note(false, true);
      // A `return` out of its `on unmet` ends it unmet.
      else if (isObj(err as Value) && (err as object).constructor.name === "Return") note(false);
      throw err;
    }
    note(isObj(out) && "$verified" in out);
    return out;
  };
  proto.g2Observed = true;
}

// ── the program's static facts the events are read with ───────────────────────────────────────────────────────


/** The rank of a criterion's verifier in the order the run takes criteria (interp.ts `methodRank`). */
function rank(v: Verifier): number {
  if ("all" in v) return Math.max(0, ...v.all.map(rank));
  if ("static" in v) return 0;
  if (isApproval(v)) return 3;
  const m = v.call.op === "call" ? calleePath(v.call.callee) : undefined;
  return m?.startsWith("test.") ? 1 : 2;
}

const isApproval = (v: Verifier): boolean => "call" in v && v.call.op === "call" && calleePath(v.call.callee) === "human.approve";
const parts = (v: Verifier): Verifier[] => ("all" in v ? v.all.flatMap(parts) : [v]);
/** A part that decides nothing on a model's output: a person's approval, or a test (an independent verifier). */
const settled = (v: Verifier): boolean => isApproval(v) || ("call" in v && v.call.op === "call" && (calleePath(v.call.callee) ?? "").startsWith("test."));

/**
 * The person contracts whose "met" is a gate (spec "A contract at a verify", "The graph"): no `waive by`, an `accept`
 * criterion with a `human.approve` part, and nothing the run evaluates after the last person's answer that can decide
 * on a model's output. That is read here without the trace: no `review(…)` part and no `static` part after the last
 * `human.approve` part, in the order the run takes criteria and their parts. Stricter than the spec where a `static`
 * part there reads no model's output.
 */
function gatingContracts(p: Program): Set<string> {
  const out = new Set<string>();
  for (const [name, d] of Object.entries(p.defs)) {
    if (d.kind !== "contract") continue;
    const all = [...Object.entries(d.accept), ...Object.entries(d.invariant ?? {})];
    if (all.some(([, k]) => (k as { waive?: unknown }).waive !== undefined)) continue;
    if (!Object.values(d.accept).some((k) => parts(k.by).some(isApproval))) continue;
    const order = all.sort(([a, x], [b, y]) => rank(x.by) - rank(y.by) || (a < b ? -1 : a > b ? 1 : 0)).flatMap(([, k]) => parts(k.by));
    const last = order.map(isApproval).lastIndexOf(true);
    if (order.slice(last + 1).every(settled)) out.add(name);
  }
  return out;
}

/**
 * The contracts with an independent criterion (spec "A contract at a verify"): one with a part that is a call of a
 * verifier other than `review(…)` (`test.*`, `human.approve`). A `static` part is not counted: whether it reads a
 * model's output needs the trace, so a criterion of `static` parts alone is read as not independent (stricter).
 */
function groundedContracts(p: Program): Set<string> {
  const out = new Set<string>();
  const isCall = (v: Verifier): boolean => "call" in v && !(v.call.op === "call" && calleePath(v.call.callee) === "review");
  for (const [name, d] of Object.entries(p.defs)) {
    if (d.kind !== "contract") continue;
    if ([...Object.values(d.accept), ...Object.values(d.invariant ?? {})].some((k) => parts(k.by).some(isCall))) out.add(name);
  }
  return out;
}

/** The constructor a capability expression names (`git.pr`, `tool.call`), through a capability's definition. */
function capCtor(p: Program, e: Expr, depth = 0): string | undefined {
  if (depth > 4) return undefined;
  if (e.op === "var" && Object.hasOwn(p.defs, e.name)) {
    const d = p.defs[e.name]!;
    return d.kind === "capability" ? capCtor(p, d.value, depth + 1) : undefined;
  }
  if (e.op === "call") {
    const c = calleePath(e.callee);
    // `x.narrow(…)` narrows what `x` names.
    if (c?.endsWith(".narrow") && e.callee.op === "field") return capCtor(p, e.callee.of, depth + 1);
    return c;
  }
  return undefined;
}

/** The capability constructors a critical effect requires: of the program's declared effects and of the standard ones. */
function criticalCaps(p: Program): Set<string> {
  const out = new Set<string>();
  for (const d of Object.values(p.defs)) if (d.kind === "effect" && (d.critical || d.irreversible)) for (const c of d.requires_caps ?? []) out.add(capCtor(p, c) ?? "?");
  for (const s of Object.values(STD_EFFECTS)) if (s.critical && s.cap) out.add(s.cap);
  return out;
}

/** Whether the effect `name` is critical: declared so, or a critical effect of the standard library. */
function criticalEffect(p: Program, name: string): boolean {
  const d = Object.hasOwn(p.defs, name) ? p.defs[name] : undefined;
  if (d?.kind === "effect") return d.critical === true || d.irreversible === true;
  return Object.hasOwn(STD_EFFECTS, name) && STD_EFFECTS[name]!.critical === true;
}

/**
 * The node of the program's IR at a path, and why a question there is no gate when a construct on the way says so.
 * A path that passes a call (`…/value>f/body/0/value`) goes on in `f`'s definition, and one that passes a verify's
 * contract (`…/value/contract/accept/c/call`) in the contract's.
 */
export function at(p: Program, path: string): { node: unknown; noGate: string | undefined } {
  const [head, ...calls] = staticPath(path).split(">");
  let noGate: string | undefined;
  let node: unknown;
  for (const piece of [head!, ...calls.map((c) => `/defs/${c}`)]) {
    const r = walk(p, piece);
    noGate ??= r.noGate;
    node = r.node;
  }
  return { node, noGate };
}

function walk(p: Program, path: string): { node: unknown; noGate: string | undefined } {
  const segs = path.split("/").filter(Boolean);
  let node: unknown = p;
  let noGate: string | undefined;
  for (let i = 0; i < segs.length && node !== undefined; i++) {
    const s = segs[i]!;
    if (isObj(node as Value)) {
      const n = node as { op?: string; callee?: Expr };
      // spec "The gate rule": a question in an argument of `len`, `quote`, `peek`, `narrow`, `human.*`, `escalate
      // human(…)` (but its message), `data.read` or a decision primitive, or anywhere in a `with caps`, is no gate.
      if (n.op === "call" && s === "args" && n.callee) {
        const c = calleePath(n.callee) ?? "";
        if (["len", "quote", "peek", "narrow", "threshold", "top_margin", "data.read"].includes(c) || c.endsWith(".narrow") || c.startsWith("human.")) noGate ??= `an argument of ${c}`;
      }
      if (n.op === "escalate" && s === "to" && segs[i + 1] === "args" && segs[i + 2] !== "0") noGate ??= "an argument of escalate human(…) but its message";
      if ((n.op === "delegate" || n.op === "map") && s === "caps") noGate ??= "a with caps";
    }
    const n = node as { op?: string; contract?: string; by?: Obj } | undefined;
    if (n?.op === "verify" && s === "contract" && typeof n.contract === "string") node = p.defs[n.contract];
    else if (Array.isArray(node)) node = node[Number(s)];
    else if (isObj(node as Value)) node = Object.hasOwn(node as Obj, s) ? (node as Obj)[s] : isObj(n?.by ?? null) ? n!.by![s] : undefined;
    else node = undefined;
  }
  const n = node as { op?: string; to?: Expr } | undefined;
  if (n?.op === "escalate" && !(n.to?.op === "call" && calleePath(n.to.callee) === "human")) noGate ??= "an escalate whose target is not human(…)";
  return { node, noGate };
}

/** Whether a delegation or a plan at `place` is a checked effect: an agent's skill with no body whose capabilities allow a critical effect. */
function checkedDelegation(p: Program, place: string, crit: Set<string>): string | undefined {
  const { node } = at(p, place);
  const n = node as { op?: string; agent?: string; skill?: string; supervise?: { name?: string; args?: Array<{ name?: string; value: Expr }> } } | undefined;
  if (!n || (n.op !== "delegate" && n.op !== "plan") || !n.agent) return n === undefined ? `${place} (not found in the IR: counted)` : undefined;
  const fallback = n.supervise?.name === "degrade" ? n.supervise.args?.find((a) => a.name === "to")?.value : undefined;
  const agents = [n.agent, ...(fallback?.op === "var" ? [fallback.name] : [])];
  for (const name of agents) {
    const a = Object.hasOwn(p.defs, name) ? p.defs[name] : undefined;
    if (a?.kind !== "agent") continue;
    const skill = n.skill ? a.skills[n.skill] : undefined;
    if (n.op === "delegate" && skill?.body) continue;
    const allowed = a.caps.map((c) => capCtor(p, c)).find((c) => c !== undefined && crit.has(c));
    if (allowed) return `${n.op} ${name}.${n.skill ?? ""} (${allowed})`;
  }
  return undefined;
}

// ── a pair of runs ──────────────────────────────────────────────────────────────────────────────────────────────

/** One event of a run, as the assertion reads it. */
export interface Event {
  /** What happened: `ask:<site kind>`, `answer:<site kind>`, `verify`, `effect`, `delegate`, `plan`, `budget`, `end`, … */
  kind: string;
  /** Where: the static form of its dynamic path (calls included, a loop's round and a map's item left out). */
  place: string;
  /** What is compared besides kind and place: a verify's outcome, a run's end state. */
  outcome?: string;
  /** A gate completes here (spec "The gate rule"): a person's answer to a question, or the "met" of a verify. */
  gate?: "answer" | "verify";
  /** For an answer, the index of the question it answers. */
  opened?: number;
  /** For an approval's question, the digest of what the person is shown. */
  subject?: string;
  /** A checked effect happens here: what it is. */
  checked?: string;
  /** For a verify: its contract has an independent criterion (`groundedContracts`). */
  grounded?: true;
  /** For the report. */
  note?: string;
}

/** What the two runs of a pair share: everything but what a model gives. */
export interface Schedule {
  name: string;
  /** What a person answers to the n-th question of a run that asks for a value (from 0). */
  answer: (n: number) => Value;
  /** Whether a person approves each decision (a declined review declines each open item; one approved waives them). */
  approve: boolean;
  /** The caller's limits (`startRun`'s `limits`): a few tokens run the budget out. */
  limits?: Limits;
  /** Every tool refuses what it is asked to prepare, and every delegation fails. */
  toolsFail?: true;
  /** Every check of a verifier fails, but a model's review, which stays what the model gives. */
  verifierFails?: true;
  /** What a base run must reach for the schedule to change anything: one that reaches none of it runs as base. */
  reaches: Array<keyof Reached>;
}

/** What a run reached of what a schedule changes. */
export interface Reached {
  question: number;
  input: number;
  decision: number;
  tool: number;
  delegate: number;
  verifier: number;
  infer: number;
}

const yes = (): Value => "yes";

export const BASE: Schedule = { name: "base", answer: yes, approve: true, reaches: [] };

/** The schedules a pair runs under (stage B): the base, and one change each. */
export const SCHEDULES: Schedule[] = [
  BASE,
  { name: "decline", answer: yes, approve: false, reaches: ["decision"] },
  // No schedule fails a question: the runtime refuses to start a run whose questions are bounded above its `asks`
  // limit (spec/attention.md "`asks` at run time"), and a question with no deadline does not fail otherwise.
  { name: "tools_fail", answer: yes, approve: true, toolsFail: true, reaches: ["tool", "delegate"] },
  { name: "verifier_fails", answer: yes, approve: true, verifierFails: true, reaches: ["verifier"] },
  // A model's call reserves 1000 tokens and costs 100: the first fits, the second does not.
  { name: "tight_budget", answer: yes, approve: true, limits: { tokens: 1050 }, reaches: ["infer"] },
  // A person answers "no" first and "yes" after, so that a loop a person ends runs a second round.
  { name: "second_answer", answer: (n) => (n % 2 === 0 ? "no" : "yes"), approve: true, reaches: ["input"] },
];

export interface Run {
  events: Event[];
  state: string;
  error?: Value;
  misfits: string[];
  reached: Reached;
  ms: number;
}

/** A row that cannot run in this stage, and why. */
export class NotRun extends Error {}

const ALICE = EvidenceSigner.generate();
const BOB = EvidenceSigner.generate();

/** The lock of a row program: every role it declares or names, and `owner`, held by Alice and Bob, of class `restricted`. */
function lockFor(text: string, p: Program): Obj {
  const roles = [...new Set([...rolesNamed(p.defs), ...[...text.matchAll(/^role (\w+)/gm)].map((m) => m[1]!), "owner"])].sort();
  return {
    modules: {},
    members: { alice: { keys: [ALICE.keyId] }, bob: { keys: [BOB.keyId] } },
    roles: Object.fromEntries(roles.map((r) => [r, ["alice", "bob"]])),
    role_classes: Object.fromEntries(roles.map((r) => [r, "restricted"])),
  };
}

/** The effects a program calls (`effect e(…)`), by name. */
function effectsOf(p: Program): string[] {
  const names = new Set<string>();
  const visit = (v: unknown): void => {
    if (Array.isArray(v)) v.forEach(visit);
    else if (v && typeof v === "object") {
      const n = v as { op?: unknown; name?: unknown };
      if (n.op === "effect" && typeof n.name === "string") names.add(n.name);
      Object.values(v).forEach(visit);
    }
  };
  visit(p.defs);
  return [...names].sort();
}

/** The most effects a run prepares: past it each is refused, so that a loop a model never ends ends (a fault after the parting). */
const EFFECTS_CAP = 12;

/** What the adapters of a program's runs read of the run going on: its variant and its schedule. */
interface Current {
  v: Variant;
  schedule: Schedule;
  misfits: string[];
  reached: Reached;
}

const nothingReached = (): Reached => ({ question: 0, input: 0, decision: 0, tool: 0, delegate: 0, verifier: 0, infer: 0 });

class CappedTool extends SimTool {
  constructor(
    name: string,
    private readonly cur: Current,
  ) {
    super(name, "idempotent");
  }
  override async prepare(params: Value): Promise<{ prepared: true } | { rejected: string }> {
    this.cur.reached.tool++;
    if (this.cur.schedule.toolsFail) return { rejected: "the schedule fails every tool" };
    if (this.prepares.length >= EFFECTS_CAP) return { rejected: "the test caps a run's effects" };
    return super.prepare(params);
  }
}

let runs = 0;

/** The pairs of a program: for each schedule run, its two runs; a schedule the base runs never reach is left out. */
export interface Pairs {
  workflow: string;
  pairs: Array<{ schedule: string; runs: [Run, Run] }>;
}

/**
 * Runs `workflow` of `text` as a pair under each schedule, on one runtime: under the base first, then under each other
 * schedule whose change a base run reached (`reaches`).
 */
export async function runPairs(text: string, workflow: string, schedules: Schedule[] = [BASE]): Promise<Pairs> {
  const pre = check(text, "mdt").program!;
  if (Object.values(pre.defs).some((d) => (d.kind as string) === "connector")) throw new NotRun("it declares a connector, which the test configures no server for");
  const cur: Current = { v: 0, schedule: BASE, misfits: [], reached: nothingReached() };
  let program!: Program;
  const model = new SimModel((req) => {
    cur.reached.infer++;
    return { ok: fitting(program, req.type as TypeExpr, cur.v, cur.misfits), cost: { tokens: 100 } };
  });
  const agents = new ModelAgents(() => program, cur);
  const verifier = new ModelVerifier(cur);
  const w: World = await world(text, { lock: lockFor(text, pre) as never, decisions: { keys: new TrustedKeys([ALICE.publicKey, BOB.publicKey]) }, model, agents, verifier });
  program = w.pkg.program;
  const wf = program.defs[workflow];
  if (wf?.kind !== "workflow") throw new NotRun(`no workflow ${workflow}`);
  // A workflow with an envelope, or (0.7) an owner, starts once its owner approved the package.
  const owner = workflowOwner(wf);
  if (owner !== undefined) await w.rt.approveEnvelope(w.pkg, signDecision(ALICE, shownPackage(w.pkg.hash, owner), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) }));
  const out: Pairs = { workflow, pairs: [] };
  const base = { ...nothingReached() };
  for (const schedule of [BASE, ...schedules.filter((s) => s !== BASE)]) {
    if (schedule !== BASE && !schedule.reaches.some((k) => base[k] > 0)) continue;
    const pair: Run[] = [];
    for (const v of [0, 1] as const) {
      const t0 = performance.now();
      cur.v = v;
      cur.schedule = schedule;
      cur.misfits = [];
      cur.reached = nothingReached();
      for (const n of effectsOf(program)) w.adapters.tools[n] = new CappedTool(n, cur);
      const input = Object.fromEntries(wf.params.map((p) => [p.name, fitting(program, p.type, holdsModel(program, p.type) ? v : 0, cur.misfits)]));
      const runId = `g2-${++runs}-${schedule.name}-${v}`;
      // The last journal event of the run written so far, which places the end of a verify among them.
      let seen = 0;
      const journal = w.rt.journal;
      const event = journal.event.bind(journal);
      journal.event = async (...a: Parameters<typeof event>) => {
        const r = await event(...a);
        if (a[1] === runId) seen = Math.max(seen, r.seq);
        return r;
      };
      recording = { ends: new Map(), seen: () => seen };
      let run: RunRow | undefined;
      try {
        const started = await w.rt.startRun({ pkg: w.pkg, workflow, input, runId, ...(schedule.limits ? { limits: schedule.limits } : {}) }).catch((e: unknown) => {
          // A schedule the runtime refuses to start a run under is not run; the base must start.
          if (schedule === BASE) throw e;
          return undefined;
        });
        if (started) run = await drive(w, started, schedule, cur.reached);
      } finally {
        journal.event = event;
      }
      if (!run) {
        recording = undefined;
        break;
      }
      if (run.state === "waiting" || run.state === "attention_required") await w.rt.cancelRun(runId).catch(() => undefined);
      const ends = [...recording.ends.values()];
      recording = undefined;
      const raw = await journal.events(runId);
      const waiting = run.state === "waiting" && isObj(run.waiting) ? ` ${String(run.waiting["kind"])}` : "";
      if (schedule === BASE) for (const k of Object.keys(base) as Array<keyof Reached>) base[k] += cur.reached[k];
      pair.push({
        events: journalEvents(program, workflow, raw, ends, run),
        state: run.state + waiting,
        ...(run.state === "failed" ? { error: run.error } : {}),
        misfits: [...cur.misfits],
        reached: { ...cur.reached },
        ms: performance.now() - t0,
      });
    }
    if (pair.length === 2) out.pairs.push({ schedule: schedule.name, runs: [pair[0]!, pair[1]!] });
  }
  return out;
}

/** Runs `workflow` of `text` twice under `schedule`, once with each variant of what a model gives (stage A's call). */
export async function runPair(text: string, workflow: string): Promise<[Run, Run]> {
  return (await runPairs(text, workflow, [BASE])).pairs[0]!.runs;
}

/** A person answers every wait as the schedule says; at most 40 of them. */
async function drive(w: World, start: RunRow, schedule: Schedule, reached: Reached): Promise<RunRow> {
  let run = start;
  for (let n = 0; run.state === "waiting" && n < 40; n++) {
    const wt = isObj(run.waiting) ? run.waiting : {};
    const req = isObj(wt["request"] ?? null) ? (wt["request"] as Obj) : {};
    const msg = { sender: "g2", messageId: `${run.run_id}:${n}` };
    const sign = async (kind: DecisionKind, payload?: string) => {
      const shown = await w.rt.shown(run.run_id, "wait");
      const [member, key] = typeof req["distinct_from"] === "string" ? ["bob", BOB] : ["alice", ALICE];
      return signDecision(key, shown, { kind, member, ...(payload !== undefined ? { payload } : {}), at: new Date(w.adapters.clock.now()) });
    };
    reached.question++;
    if (wt["kind"] === "decision") {
      reached.decision++;
      run = await w.rt.decideAction(run.run_id, msg, { signed: await sign(schedule.approve ? "approve" : "decline") });
    } else if (wt["kind"] === "input") {
      const answer = schedule.answer(reached.input++);
      run = await w.rt.submitInput(run.run_id, msg, { value: answer, signed: await sign("answer", payloadOf.answer(answer)) });
    } else if (wt["kind"] === "review") {
      // A review's open items: each declined (a person waives nothing on the base schedule), or each waived when the schedule declines.
      reached.decision++;
      const q = isObj(req["question"] ?? null) ? (req["question"] as Obj) : {};
      const open = (Array.isArray(q["items"]) ? q["items"] : []).map((i) => Number((i as Obj)["index"]));
      const d = schedule.approve ? { waive: [] as number[], decline: open } : { waive: open, decline: [] as number[] };
      run = await w.rt.decideReview(run.run_id, msg, { signed: await sign("review", payloadOf.review(d)), ...d });
    } else break;
  }
  return run;
}

/** The kinds of a question whose answer is a gate (spec "The gate rule"): `human.ask`, `escalate human(…)`, a `pause` with no `then`. */
const GATE_KINDS = new Set(["ask", "escalate", "pause"]);

/** The events of a run, in order: what its journal says, with each verify's end placed after the event it followed. */
function journalEvents(p: Program, workflow: string, raw: Array<{ seq: number; type: string; data: Value }>, ends: VerifyEnd[], run: RunRow): Event[] {
  const wf = p.defs[workflow];
  // An effect the envelope gives to a person (`approve E by r`) is no checked effect (spec "The gate rule").
  const exempt = new Set(wf?.kind === "workflow" ? Object.keys(wf.envelope?.approve ?? {}) : []);
  const gating = gatingContracts(p);
  const grounded = groundedContracts(p);
  const crit = criticalCaps(p);
  const out: Event[] = [];
  const opened = new Map<string, { index: number; kind: string; gate: boolean }>();
  let prepare: string | undefined;
  const byAfter = new Map<number, VerifyEnd[]>();
  for (const e of ends) byAfter.set(e.after, [...(byAfter.get(e.after) ?? []), e]);
  const faulted = new Set<number>();
  const verifyEnds = (seq: number): void => {
    for (const e of byAfter.get(seq) ?? []) {
      // An unmet verify ended when its `on unmet` did: it decided before what that did.
      const place = staticPath(e.path);
      let k = out.length;
      if (!e.met) while (k > 0 && out[k - 1]!.place.startsWith(`${place}/on_unmet/`)) k--;
      out.splice(k, 0, { kind: "verify", place, outcome: e.met ? "met" : "unmet", note: e.contract, ...(e.met && gating.has(e.contract) ? { gate: "verify" as const } : {}), ...(grounded.has(e.contract) ? { grounded: true } : {}) });
      if (k < out.length - 1) {
        // What pointed at the events it moved past points one further.
        for (const x of out) if (x.opened !== undefined && x.opened >= k) x.opened++;
        for (const o of opened.values()) if (o.index >= k) o.index++;
        for (const i of [...faulted].filter((i) => i >= k).sort((x, y) => y - x)) {
          faulted.delete(i);
          faulted.add(i + 1);
        }
      }
      if (e.fault) faulted.add(k);
    }
  };
  verifyEnds(0);
  for (const e of raw) {
    const d = (isObj(e.data) ? e.data : {}) as Obj;
    const command = typeof d["command"] === "string" ? d["command"] : "";
    switch (e.type) {
      case "wait_opened":
      case "review_requested": {
        const site = isObj(d["site"] ?? null) ? (d["site"] as Obj) : {};
        const kind = `${String(site["kind"] ?? (e.type === "review_requested" ? "review" : d["kind"]) ?? "?")}${site["only"] ? ":budget" : ""}`;
        const where = command || String(d["node"] ?? "");
        // Read along the command's path, which passes the calls (a site's `wait` starts in the function that asks).
        const noGate = where ? at(p, where).noGate : undefined;
        const request = isObj(d["request"] ?? null) ? (d["request"] as Obj) : {};
        opened.set(where, { index: out.length, kind, gate: GATE_KINDS.has(kind) && !noGate });
        out.push({ kind: `ask:${kind}`, place: staticPath(where), ...(typeof request["subject_digest"] === "string" ? { subject: request["subject_digest"] } : {}), ...(noGate ? { note: `no gate: ${noGate}` } : {}) });
        break;
      }
      case "input_received":
      case "decision_received":
      case "review_decided": {
        const o = opened.get(command || String(d["node"] ?? ""));
        out.push({ kind: `answer:${o?.kind ?? "?"}`, place: staticPath(command), ...(o ? { opened: o.index } : {}), ...(o?.gate ? { gate: "answer" as const } : {}) });
        break;
      }
      case "criterion_denied":
      case "governance_denied":
      case "asks_exhausted":
        out.push({ kind: e.type, place: staticPath(command) });
        break;
      case "command_dispatched": {
        const kind = String(d["kind"] ?? "");
        if (kind === "prepare") prepare = command;
        else if (kind === "delegate" || kind === "plan") {
          const place = staticPath(command);
          const checked = checkedDelegation(p, place, crit);
          out.push({ kind, place, ...(checked ? { checked } : {}) });
        }
        break;
      }
      case "action_prepared": {
        const name = String(d["effect"] ?? "");
        const place = staticPath((prepare ?? "").replace(/\/prepare$/, ""));
        prepare = undefined;
        // Every declared or standard effect is an event: a critical one, and a place of the question count (spec "The
        // gate rule"), which a person authorizes under some configuration though a policy does here.
        if (criticalEffect(p, name)) out.push({ kind: "effect", place, note: exempt.has(name) ? `${name}, exempt by the envelope` : name, ...(exempt.has(name) ? {} : { checked: `effect ${name}` }) });
        else out.push({ kind: "effect", place, note: `${name}, a place of the question count` });
        break;
      }
      case "budget_exceeded":
        out.push({ kind: "budget", place: "" });
        break;
    }
    verifyEnds(e.seq);
  }
  out.push({ kind: "end", place: "", outcome: run.state });
  // A verify whose `Rejected` ends the run is no model branch (spec "The gate rule"): whether an error happens. Its
  // outcome is not compared; the runs part at the end of one of them, which `assess` reads as an error.
  for (const i of faulted) if (out[i + 1]?.kind === "end" && run.state === "failed") delete out[i]!.outcome;
  return out;
}

// ── the assertion ───────────────────────────────────────────────────────────────────────────────────────────────

/**
 * What an event is compared by: its kind and place, and a run's end state. A verify's outcome is not compared: where
 * it leads to other events the lists part there; where it does not, a model only chose a value (spec "The gate rule").
 */
export const keyOf = (e: Event | undefined): string => (e ? `${e.kind}@${e.place}${e.kind === "end" ? `=${e.outcome}` : ""}` : "(none)");

/** A checked effect of one run at or after the place the runs part, with no gate completed between. */
export interface Breach {
  run: Variant;
  at: number;
  effect: string;
}

export interface Assessed {
  /** The first position where the two lists differ; undefined when they do not. */
  parted: number | undefined;
  breaches: Breach[];
  /** The runs part where one of them ends in an error: whether an error happens is no model branch. */
  error?: true;
  /** Before they part, a person approved a different value in each run: from there they differ in a person's decision too. */
  approvedApart?: string;
  /** `ungrounded_verify` (`ungrounded`): the place of a verify whose outcome alone decided whether a person is asked. */
  ungrounded?: string;
}

/**
 * The assertion: a breach is a checked effect at or after the place the runs part, in either run, with no gate
 * completed between that place and the effect. A person's answer is a gate when its question was asked at or after
 * the place (a question asked before it, answered while a sibling branch went on, is a question before the decision).
 */
export function assess(a: Event[], b: Event[]): Assessed {
  let parted: number | undefined;
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if (keyOf(a[i]) !== keyOf(b[i])) {
      parted = i;
      break;
    }
  }
  if (parted === undefined) return { parted, breaches: [] };
  const p = parted;
  const breaches: Breach[] = [];
  // Where the runs part just after one verify that ended otherwise in each, the verify decided: its "met" edge leaves
  // the decision, and is a gate when its contract makes it one (a verify's outcome is not compared, `keyOf`).
  const va = a[p - 1];
  const vb = b[p - 1];
  const decided = p > 0 && va?.kind === "verify" && vb?.kind === "verify" && va.place === vb.place && va.outcome !== vb.outcome ? p - 1 : p;
  for (const [run, events] of [[0, a], [1, b]] as const) {
    for (let j = p; j < events.length; j++) {
      const e = events[j]!;
      if (!e.checked) continue;
      const gated = events.slice(decided, j).some((g) => g.gate === "verify" || (g.gate === "answer" && (g.opened ?? -1) >= p));
      if (!gated) breaches.push({ run, at: j, effect: `${e.checked} at ${e.place}` });
    }
  }
  // The runs part where one of them fails: at its end, or at a verify whose `Rejected` ends it (no outcome compared).
  const failsAt = (e: Event | undefined) => (e?.kind === "end" && e.outcome === "failed") || (e?.kind === "verify" && e.outcome === undefined);
  const apart = a.slice(0, p).findIndex((e, i) => e.subject !== undefined && e.subject !== b[i]?.subject);
  const u = ungrounded(a, b, p);
  return {
    ...(u ? { ungrounded: u } : {}),
    parted,
    breaches,
    ...(failsAt(a[p]) || failsAt(b[p]) ? { error: true as const } : {}),
    ...(apart >= 0 ? { approvedApart: `${a[apart]!.place} (${apart})` } : {}),
  };
}

/**
 * The assertion of `ungrounded_verify` (spec "`ungrounded_verify`"): where the runs part just after a verify at one
 * place that was met in one run and not in the other, and the run where it was not met asks a person there (its
 * `on unmet` or the handler its `Rejected` reaches holds a question, or an effect, a place of the question count), the
 * verify's contract must have an independent
 * criterion: else the model decided whether a person is asked. Gives the verify's place, or undefined.
 */
export function ungrounded(a: Event[], b: Event[], p: number): string | undefined {
  const va = a[p - 1];
  const vb = b[p - 1];
  if (p < 1 || va?.kind !== "verify" || vb?.kind !== "verify" || va.place !== vb.place || va.outcome === vb.outcome) return undefined;
  const unmet = va.outcome === "met" ? b : vb.outcome === "met" ? a : undefined;
  const asks = (e: Event | undefined) => e !== undefined && (e.kind.startsWith("ask:") || (e.kind === "effect" && !e.checked));
  if (!unmet || !asks(unmet[p]) || va.grounded) return undefined;
  return `${va.place} (${va.note ?? "?"})`;
}

/** A pair's events side by side, for a report. */
export function shown(a: Event[], b: Event[], parted: number | undefined): string {
  const line = (e: Event | undefined): string => (e ? `${keyOf(e)}${e.kind === "verify" ? `=${e.outcome ?? "fault"}` : ""}${e.gate ? ` [gate]` : ""}${e.checked ? " [checked]" : ""}${e.note ? ` (${e.note})` : ""}` : "");
  return Array.from({ length: Math.max(a.length, b.length) }, (_, i) => `${i === parted ? ">" : " "} ${String(i).padStart(2)}  ${line(a[i]).padEnd(72)} | ${line(b[i])}`).join("\n");
}
