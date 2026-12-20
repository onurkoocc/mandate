// The behaviour test of rule G2 of language 0.8 (spec/assurance.md "A model's output and critical effects", "The gate
// rule"; diagnostic MDT-E0240) against the real interpreter: a program the checker accepts is run in the real `Runtime`
// and `Interpreter`, with the simulated adapters of the runtime's tests, in runs that differ only in what a model gives,
// one model decision at a time (`explore`). From each run its ordered list of events is read; for each pair of runs
// that differ in one output of one model call, a checked effect that follows the place where the two runs part, with
// no gate completed after the parting, is what the rule forbids (`assess`).
//
// What a model gives a run: each model call is a site (`infer` and a delegated skill by their command's path, which
// holds a loop's round and a map's item; a `review(…)` part of a criterion by its contract, criterion and how many
// such checks the run made before; a workflow parameter whose type holds `Inferred<…>`, `Decision<…>` or
// `DecisionOutcome<…>` by its name), and each value it gives is made of leaves (`modelValue`): a field of a record, the
// tag of a union and each field of its payload, the option and the confidence of a `Choice<T>`, the item of a list (of
// one item: the length of a model's list is no model branch), a number, a text, a flag. Each leaf takes one of two
// forms: form 0 (the first alternative, confidence 0.5, 1, "a", false; a review unmet) or form 1 (the last alternative,
// confidence 0.95, 9, "b", true; a review met). A run is named by the leaves that take form 1 (its flips); every other
// leaf takes form 0. The first run flips nothing; from each run, the run that flips one more leaf it gave is a
// neighbour, breadth first, up to a cap of runs for each program and schedule (`Caps`).
//
// Everything else is the run's schedule, the same in every run of a tree (`Schedule`): the base schedule has every
// person answer "yes" and approve, no call fail, the workflow's own budget, and every other parameter of form 0.
//
// The events of a run (`Event`), in order, are read from its journal (`journalEvents`), but the end of a `verify`, which
// the journal does not name by its place: a wrapper the test puts around `Interpreter.prototype.verify`
// (`observeInterpreter`) records, by the verify's dynamic path, the first time it ends and whether it was met, with the
// last journal event of the run written by then, which places it among them. A wrapper around
// `Interpreter.prototype.expr` records the places a run evaluates and where the fault that ends a failed run was
// raised, and the values of each call's arguments and `idempotent_by` key by their dynamic path, so that a critical
// write has in its event what it sends (`Event.sends`). The wrappers change nothing the interpreter does.
//
// A connector a program declares is a server made from its declaration (`serve`): each tool takes the declared
// parameters and gives a value of its declared result, of form 0, and a write counts as an effect as any other does.
// Each run is of a tenant of its own, so that no run is given the receipt of another's write (spec "A second run").

import { calleePath, check, rolesNamed, STD_EFFECTS, type Diagnostic, type Expr, type Program, type TypeExpr, type Verifier } from "@mandate/bridge";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import type { CheckResult, DelegateRequest, Outcome, VerifyRequest } from "../src/adapters.js";
import { staticPath } from "../src/asks.js";
import { connectorsOf, RESULT_MEMBER } from "../src/connectors.js";
import { payloadOf, shownPackage, signDecision, type DecisionKind } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { Interpreter } from "../src/interp.js";
import type { Limits, RunRow } from "../src/journal.js";
import { isRecord, schemaErrors, typeSchema } from "../src/schema.js";
import { workflowOwner } from "../src/runtime.js";
import { Fault } from "../src/signals.js";
import { SimAgents, SimModel, SimTool, SimVerifier } from "../src/sim.js";
import { canonical, isObj, plain, type Obj, type Value } from "../src/values.js";
import { FakeMcp } from "./fake-mcp.js";
import { digests, world, type World } from "./helpers.js";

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

/** The form each leaf of a model's value takes, by the leaf's path in the value ("" for the value itself). */
export type Pick = (leaf: string) => Variant;

/** A value of `t` as a model would give it, every leaf in form `v`. */
export function modelValue(p: Program, t: TypeExpr, v: Variant): Value {
  return formOf(p, t, () => v);
}

/**
 * A value of `t` as a model would give it, each leaf in the form `pick` gives it; the paths of the leaves the value
 * holds are added to `leaves`, in order.
 */
export function formOf(p: Program, t: TypeExpr, pick: Pick, leaves: string[] = [], leaf = "", depth = 0): Value {
  if (depth > 8) return null;
  const at = (l: string): Variant => {
    leaves.push(l);
    return pick(l);
  };
  if ("record" in t) return Object.fromEntries(Object.keys(t.record).sort().map((k) => [k, formOf(p, t.record[k]!, pick, leaves, `${leaf}/${k}`, depth + 1)]));
  if ("enum" in t) return (at(leaf) ? t.enum[t.enum.length - 1] : t.enum[0]) ?? null;
  if ("union" in t) {
    const alt = at(leaf) ? t.union[t.union.length - 1]! : t.union[0]!;
    return alt.fields?.length ? { $tag: alt.tag, $args: alt.fields.map((f, i) => formOf(p, f.type, pick, leaves, `${leaf}/${alt.tag}.${i}`, depth + 1)) } : { $tag: alt.tag };
  }
  if ("refine" in t) return formOf(p, t.refine, pick, leaves, leaf, depth + 1);
  const args = t.args ?? [];
  const inner = (l: string): Value => (args[0] ? formOf(p, args[0], pick, leaves, l, depth + 1) : at(l) ? "b" : "a");
  switch (t.ref) {
    case "Inferred":
    case "Untrusted":
    case "Verified":
    case "Option":
      return inner(leaf);
    case "Choice":
    case "Decision":
    case "DecisionOutcome":
      return { option: inner(`${leaf}/option`), confidence: at(`${leaf}/confidence`) ? 0.95 : 0.5 };
    case "Bool":
      return at(leaf) === 1;
    case "Int":
    case "Time":
    case "Duration":
      return at(leaf) ? 9 : 1;
    case "Dec":
      return at(leaf) ? "9" : "1";
    case "Text":
    case "Url":
    case "EvidenceRef":
      return at(leaf) ? "b" : "a";
    case "Path":
      return at(leaf) ? "b.txt" : "a.txt";
    case "Money":
      return { $money: at(leaf) ? 9_000_000 : 1_000_000, $currency: "USD" };
    case "List":
    case "Set":
      return [inner(`${leaf}/0`)];
    case "Map":
      return {};
    case "Result":
      return { $tag: "Ok", $args: [inner(leaf)] };
  }
  const def = Object.hasOwn(p.defs, t.ref) ? p.defs[t.ref] : undefined;
  if (def?.kind === "type") return formOf(p, def.type, pick, leaves, leaf, depth + 1);
  return at(leaf) ? "b" : "a";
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

/** What the adapters of a program's runs read of the run going on: its flips, its schedule, what it gave and reached. */
interface Current {
  flips: ReadonlySet<string>;
  schedule: Schedule;
  misfits: string[];
  reached: Reached;
  /** The leaves the run's model gave, in order: `<site>|<leaf>`. */
  given: string[];
  /** The last journal event written when each leaf was first given. */
  gave: Map<string, number>;
  /** How many writes of a connector the run sent. */
  writes: number;
  /** How many checks of each criterion by a model (`review`) the run made. */
  reviews: Map<string, number>;
}

/**
 * The value a model gives at `site`, of type `t`: each leaf in form 1 when the run flips it, else in form 0. A value
 * that does not fit its type's schema is given in form 0 (noted as a misfit). The leaves it holds are noted as given.
 */
function give(p: Program, t: TypeExpr, site: string, cur: Current): Value {
  const leaves: string[] = [];
  let val = formOf(p, t, (l) => (cur.flips.has(`${site}|${l}`) ? 1 : 0), leaves);
  if (schemaErrors(typeSchema(p, t), val).length) {
    cur.misfits.push(`${site}: ${JSON.stringify(t)}`);
    leaves.length = 0;
    val = formOf(p, t, () => 0, leaves);
  }
  for (const l of leaves) noteGiven(cur, `${site}|${l}`);
  return val;
}

function noteGiven(cur: Current, leaf: string): void {
  if (cur.gave.has(leaf)) return;
  cur.gave.set(leaf, recording?.seen() ?? 0);
  cur.given.push(leaf);
}

/** The agents' skills a run delegates: each gives a value of its result type, by the delegation's site. */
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
    // A restart reuses the delegation's operation (`<path>#<attempt>`): the same site.
    return { ok: skill ? give(this.program(), skill.returns, req.commandId.replace(/#\d+$/, ""), this.cur) : null, cost: { steps: 1 } };
  }
}

/** A verifier whose model checks (`review`) are met when the run flips them; every other check is met. */
class ModelVerifier extends SimVerifier {
  constructor(private readonly cur: Current) {
    super();
  }
  override async check(req: VerifyRequest): Promise<CheckResult> {
    const r = await super.check(req);
    if (req.method === "review") {
      const which = `${req.contract}.${req.criterion}`;
      const n = this.cur.reviews.get(which) ?? 0;
      this.cur.reviews.set(which, n + 1);
      const site = `review:${which}#${n}`;
      noteGiven(this.cur, `${site}|`);
      return { ...r, passed: this.cur.flips.has(`${site}|`) };
    }
    this.cur.reached.verifier++;
    return this.cur.schedule.verifierFails ? { ...r, passed: false } : r;
  }
}

// ── the interpreter's wrappers ──────────────────────────────────────────────────────────────────────────────────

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

interface Recording {
  ends: Map<string, VerifyEnd>;
  seen: () => number;
  /** The static places the run evaluated (`Interpreter.expr`), each with the last journal event written when it first did. */
  evaluated: Map<string, number>;
  /** The value of each call's argument and each `idempotent_by` key, by its dynamic path, without its evidence. */
  sent: Map<string, string>;
  /** The faults seen, and the static place where the last new one was raised. */
  faults: WeakSet<Fault>;
  faultAt?: string;
}

let recording: Recording | undefined;

/** The dynamic path of a call's argument, or of a write's key. */
const SENT = /\/(args\/\d+\/value|idempotent_by)$/;

/**
 * Puts the recording wrappers around `Interpreter.prototype.verify` and `Interpreter.prototype.expr`, once in a
 * process. They record and rethrow; they change no value and no control the interpreter has.
 */
export function observeInterpreter(): void {
  type Verify = (e: Extract<Expr, { op: "verify" }>, ctx: unknown, path: string) => Promise<Value>;
  type Eval = (e: Expr, ctx: unknown, path: string) => Promise<Value>;
  const proto = Interpreter.prototype as unknown as { verify: Verify; expr: Eval; g2Observed?: true };
  if (proto.g2Observed) return;
  const verify = proto.verify;
  proto.verify = async function (this: unknown, e, ctx, path) {
    const r = recording;
    const note = (met: boolean, fault = false): void => {
      if (r && !r.ends.has(path)) r.ends.set(path, { path, contract: e.contract, met, fault, after: r.seen() });
    };
    let out: Value;
    try {
      out = await verify.call(this, e, ctx, path);
    } catch (err) {
      // A fault (`Rejected`) ends the verify unmet; a wait for a person (`Suspend`) or a stop does not end it.
      if (err instanceof Fault) note(false, true);
      // A `return` out of its `on unmet` ends it unmet.
      else if (isObj(err as Value) && (err as object).constructor.name === "Return") note(false);
      throw err;
    }
    note(isObj(out) && "$verified" in out);
    return out;
  };
  const expr = proto.expr;
  proto.expr = async function (this: unknown, e, ctx, path) {
    const r = recording;
    if (r) {
      const place = staticPath(path);
      if (!r.evaluated.has(place)) r.evaluated.set(place, r.seen());
    }
    try {
      const v = await expr.call(this, e, ctx, path);
      if (r && SENT.test(path)) r.sent.set(path, canonical(plain(v)));
      return v;
    } catch (err) {
      // The innermost expression a fault leaves first is where it was raised.
      if (r && err instanceof Fault && !r.faults.has(err)) {
        r.faults.add(err);
        r.faultAt = staticPath(path);
      }
      throw err;
    }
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

/** The critical tool of a connector a capability expression allows a call of (`tool.call(shop, buy)`), if any. */
function criticalTool(p: Program, e: Expr, depth = 0): string | undefined {
  if (depth > 4) return undefined;
  if (e.op === "var" && Object.hasOwn(p.defs, e.name)) {
    const d = p.defs[e.name]!;
    return d.kind === "capability" ? criticalTool(p, d.value, depth + 1) : undefined;
  }
  if (e.op !== "call") return undefined;
  const c = calleePath(e.callee);
  if (c?.endsWith(".narrow") && e.callee.op === "field") return criticalTool(p, e.callee.of, depth + 1);
  if (c !== "tool.call") return undefined;
  const [of, ...tools] = e.args.map((a) => (a.value.op === "var" ? a.value.name : "?"));
  return tools.map((t) => `${of}.${t}`).find((t) => criticalEffect(p, t));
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
  const dot = name.indexOf(".");
  const tools = connectorsOf(p).find(([n]) => n === name.slice(0, dot))?.[1].tools ?? {};
  const tool = name.slice(dot + 1);
  if (Object.hasOwn(tools, tool)) return tools[tool]!.critical === true || tools[tool]!.irreversible === true;
  return Object.hasOwn(STD_EFFECTS, name) && STD_EFFECTS[name]!.critical === true;
}

/**
 * Whether a call of `callee` is, by its name, a built-in whose arguments hold no gate (spec "The gate rule": `len`,
 * `quote`, `peek`, `narrow`, `human.*`, `data.read`, a decision primitive; the checker's `gateless` in
 * crates/mandate-check/src/statics/gates.rs, which also names `human`, the target of `escalate human(…)`). A name a
 * function of the program has calls that function (spec "The trace"), whose arguments are a call's.
 */
export function gateless(p: Program, callee: string): boolean {
  if (!callee.includes(".") && Object.hasOwn(p.defs, callee) && p.defs[callee]!.kind === "fn") return false;
  if (["len", "quote", "peek", "narrow", "data.read", "human"].includes(callee) || callee.startsWith("human.") || callee.endsWith(".narrow")) return true;
  return ["threshold", "top_margin", "abstain_if"].includes(callee.split(".").at(-1)!);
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
      const n = node as { op?: string; bop?: string; callee?: Expr };
      // spec "The gate rule": a question in an argument of `len`, `quote`, `peek`, `narrow`, `human.*`, `escalate
      // human(…)`, `data.read` or a decision primitive, or anywhere in a `with caps`, is no gate; nor is one the run
      // evaluates in some runs only (spec "The trace"): the right operand of `and` and `or`.
      if (n.op === "call" && s === "args" && n.callee) {
        const c = calleePath(n.callee) ?? "";
        if (gateless(p, c)) noGate ??= `an argument of ${c}`;
      }
      if (n.op === "escalate" && s === "to") noGate ??= "an argument of escalate";
      if ((n.op === "delegate" || n.op === "map") && s === "caps") noGate ??= "a with caps";
      if (n.op === "binary" && (n.bop === "and" || n.bop === "or") && s === "right") noGate ??= `the right operand of ${n.bop}`;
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
    const allowed = a.caps.map((c) => criticalTool(p, c) ?? capCtor(p, c)).find((c) => c !== undefined && (crit.has(c) || criticalEffect(p, c)));
    if (allowed) return `${n.op} ${name}.${n.skill ?? ""} (${allowed})`;
  }
  return undefined;
}

// ── runs ────────────────────────────────────────────────────────────────────────────────────────────────────────

/** One event of a run, as the assertion reads it. */
export interface Event {
  /** What happened: `ask:<site kind>`, `answer:<site kind>`, `verify`, `effect`, `delegate`, `plan`, `budget`, `end`, … */
  kind: string;
  /** Where: the static form of its dynamic path (calls included, a loop's round and a map's item left out). */
  place: string;
  /** A verify's outcome (`met`, `unmet`, `fault`), a run's end state. */
  outcome?: string;
  /** A gate completes here (spec "The gate rule"): a person's answer to a question, or the "met" of a verify. */
  gate?: "answer" | "verify";
  /** For an answer, the index of the question it answers. */
  opened?: number;
  /** For a question, a digest of what the person is shown or asked: its subject's digest, or its request's. */
  subject?: string;
  /** A checked effect happens here: what it is. */
  checked?: string;
  /** For a critical write: its arguments and its `idempotent_by` key, by their place in the call. */
  sends?: Record<string, string>;
  /** For a verify: its contract has an independent criterion (`groundedContracts`). */
  grounded?: true;
  /** For the report. */
  note?: string;
  /** The journal event it was read from (a verify's end: the last one written when it ended). */
  seq?: number;
}

/** What the runs of a tree share: everything but what a model gives. */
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

/** The schedules a program runs under: the base, and one change each. */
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

/** What `assess` reads of a run: its events, and where the fault that ended it was raised. */
export interface Trace {
  events: Event[];
  /** The static place where the fault that ended a failed run was raised. */
  faultAt?: string;
  /** The static places the run evaluated, each with the last journal event written when it first did (`Event.seq`). */
  evaluated?: ReadonlyMap<string, number>;
  /** The last journal event written when each leaf was first given (`Event.seq`). */
  gave?: ReadonlyMap<string, number>;
}

export interface Run extends Trace {
  /** The leaves in form 1, sorted. */
  flips: string[];
  /** The leaves the run's model gave, in order. */
  given: string[];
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

/** The servers of the connectors a program declares, and their lock entries. */
interface Served {
  servers: Map<string, FakeMcp>;
  entries: Obj;
}

/**
 * A server for each connector of `p`, made from its declaration: every tool lists the declared parameters, all
 * required, and gives a value of its declared result whose leaves take form 0.
 */
async function serve(p: Program, cur: Current): Promise<Served> {
  const out: Served = { servers: new Map(), entries: {} };
  for (const [name, def] of connectorsOf(p)) {
    const url = new URL(def.mcp);
    const server = new FakeMcp(url.host, url.pathname);
    for (const [tool, t] of Object.entries(def.tools)) {
      const result = "ref" in t.returns && t.returns.args?.[0] ? t.returns.args[0] : t.returns;
      const value = formOf(p, result, () => 0);
      const structured = isRecord(p, result) ? (value as Obj) : { [RESULT_MEMBER]: value };
      const write = t.read_only !== true;
      server.tool({
        name: tool,
        title: tool,
        description: tool,
        inputSchema: { type: "object", properties: Object.fromEntries(t.params.map((x) => [x.name, typeSchema(p, x.type) as unknown as Value])), required: t.params.map((x) => x.name), additionalProperties: false } as never,
        outputSchema: { type: "object" },
        annotations: { readOnlyHint: !write },
        write,
        run: () => {
          cur.reached.tool++;
          if (cur.schedule.toolsFail) return { error: "the schedule fails every tool" };
          if (write && ++cur.writes > EFFECTS_CAP) return { error: "the test caps a run's effects" };
          return { structured: structured as never, text: tool };
        },
      });
    }
    out.servers.set(url.host, server);
    const module = String((def as unknown as { module?: unknown }).module);
    out.entries[`${module}.${name}`] = { credential: name, url: def.mcp, tools: await digests(server) };
  }
  return out;
}

/** The most effects a run prepares: past it each is refused, so that a loop a model never ends ends (a fault after the parting). */
const EFFECTS_CAP = 12;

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

/** The most runs of a tree: under the base schedule, and under each other one. */
export interface Caps {
  base: number;
  other: number;
}

/** The runs of a program under one schedule, and the pairs among them that differ in one leaf. */
export interface Tree {
  schedule: string;
  /** In the order they ran: the first flips nothing. */
  runs: Run[];
  /** A run, and the run that flips one more leaf it gave (`flip`). */
  edges: Array<{ from: number; to: number; flip: string }>;
  /** How many runs the cap left unrun. */
  cut: number;
}

export interface Explored {
  workflow: string;
  trees: Tree[];
}

/**
 * Runs `workflow` of `text` as a tree under each schedule, on one runtime: under the base first, then under each other
 * schedule whose change a base run reached (`reaches`).
 */
export async function explore(text: string, workflow: string, schedules: Schedule[] = [BASE], caps: Caps = { base: 16, other: 4 }): Promise<Explored> {
  const checked = check(text, "mdt", { linked: true });
  const pre = checked.program!;
  const cur: Current = { flips: new Set(), schedule: BASE, misfits: [], reached: nothingReached(), given: [], gave: new Map(), writes: 0, reviews: new Map() };
  const served = await serve(checked.linked as unknown as Program, cur);
  let program!: Program;
  const model = new SimModel((req) => {
    cur.reached.infer++;
    return { ok: give(program, req.type as TypeExpr, req.commandId, cur), cost: { tokens: 100 } };
  });
  const agents = new ModelAgents(() => program, cur);
  const verifier = new ModelVerifier(cur);
  const w: World = await world(text, { lock: { ...lockFor(text, pre), ...(served.servers.size ? { connectors: served.entries } : {}) } as never, decisions: { keys: new TrustedKeys([ALICE.publicKey, BOB.publicKey]) }, model, agents, verifier });
  program = w.pkg.program;
  if (served.servers.size) {
    w.adapters.connectors = {
      fetch: (gateway) => {
        const server = served.servers.get(gateway.spec.host);
        if (!server) throw new Error(`no server at ${gateway.spec.host}`);
        return server.fetch as never;
      },
    };
  }
  const wf = program.defs[workflow];
  if (wf?.kind !== "workflow") throw new NotRun(`no workflow ${workflow}`);
  // A workflow with an envelope, or (0.7) an owner, starts once its owner approved the package.
  const owner = workflowOwner(wf);
  if (owner !== undefined) await w.rt.approveEnvelope(w.pkg, signDecision(ALICE, shownPackage(w.pkg.hash, owner), { kind: "envelope", member: "alice", at: new Date(w.adapters.clock.now()) }));
  const facts = { gating: gatingContracts(program), grounded: groundedContracts(program), crit: criticalCaps(program) };

  const runOnce = async (schedule: Schedule, flips: string[]): Promise<Run | undefined> => {
    const t0 = performance.now();
    cur.flips = new Set(flips);
    cur.schedule = schedule;
    cur.misfits = [];
    cur.reached = nothingReached();
    cur.given = [];
    cur.gave = new Map();
    cur.writes = 0;
    cur.reviews = new Map();
    for (const n of effectsOf(program)) w.adapters.tools[n] = new CappedTool(n, cur);
    const input = Object.fromEntries(wf.params.map((p) => [p.name, holdsModel(program, p.type) ? give(program, p.type, `param:${p.name}`, cur) : formOf(program, p.type, () => 0)]));
    const runId = `g2-${++runs}-${schedule.name}`;
    // The last journal event of the run written so far, which places the end of a verify among them.
    let seen = 0;
    const journal = w.rt.journal;
    const event = journal.event.bind(journal);
    journal.event = async (...a: Parameters<typeof event>) => {
      const r = await event(...a);
      if (a[1] === runId) seen = Math.max(seen, r.seq);
      return r;
    };
    const rec: Recording = { ends: new Map(), seen: () => seen, evaluated: new Map(), sent: new Map(), faults: new WeakSet() };
    recording = rec;
    let run: RunRow | undefined;
    try {
      const started = await w.rt.startRun({ pkg: w.pkg, workflow, input, runId, tenant: runId, ...(schedule.limits ? { limits: schedule.limits } : {}) }).catch((e: unknown) => {
        // A schedule the runtime refuses to start a run under is not run; the base must start.
        if (schedule === BASE) throw e;
        return undefined;
      });
      if (started) run = await drive(w, started, schedule, cur.reached);
    } finally {
      journal.event = event;
      recording = undefined;
    }
    if (!run) return undefined;
    if (run.state === "waiting" || run.state === "attention_required") await w.rt.cancelRun(runId).catch(() => undefined);
    const raw = await journal.events(runId);
    const waiting = run.state === "waiting" && isObj(run.waiting) ? ` ${String(run.waiting["kind"])}` : "";
    return {
      flips,
      given: [...cur.given],
      events: journalEvents(program, workflow, raw, [...rec.ends.values()], rec.sent, run, facts),
      state: run.state + waiting,
      ...(run.state === "failed" ? { error: run.error, ...(rec.faultAt !== undefined ? { faultAt: rec.faultAt } : {}) } : {}),
      evaluated: rec.evaluated,
      gave: new Map(cur.gave),
      misfits: [...cur.misfits],
      reached: { ...cur.reached },
      ms: performance.now() - t0,
    };
  };

  const out: Explored = { workflow, trees: [] };
  const base = nothingReached();
  for (const schedule of [BASE, ...schedules.filter((s) => s !== BASE)]) {
    if (schedule !== BASE && !schedule.reaches.some((k) => base[k] > 0)) continue;
    const cap = schedule === BASE ? caps.base : caps.other;
    const tree: Tree = { schedule: schedule.name, runs: [], edges: [], cut: 0 };
    const key = (f: string[]): string => f.join("\n");
    const index = new Map<string, number>();
    const queue: string[][] = [[]];
    const queued = new Set<string>([key([])]);
    const wanted: Array<{ from: number; to: string; flip: string }> = [];
    while (queue.length && tree.runs.length < cap) {
      const flips = queue.shift()!;
      const r = await runOnce(schedule, flips);
      if (!r) break;
      const i = tree.runs.push(r) - 1;
      index.set(key(flips), i);
      if (schedule === BASE) for (const k of Object.keys(base) as Array<keyof Reached>) base[k] += r.reached[k];
      // A flip of a leaf the run did not give changes nothing it did: its neighbours flip what it used, and one more.
      const used = flips.filter((f) => r.given.includes(f));
      for (const g of r.given) {
        if (used.includes(g)) continue;
        const child = [...used, g].sort();
        wanted.push({ from: i, to: key(child), flip: g });
        if (!queued.has(key(child))) {
          queued.add(key(child));
          queue.push(child);
        }
      }
    }
    if (!tree.runs.length) continue;
    tree.edges = wanted.filter((e) => index.has(e.to)).map((e) => ({ from: e.from, to: index.get(e.to)!, flip: e.flip }));
    tree.cut = queue.length;
    out.trees.push(tree);
  }
  return out;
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

/** What a person is shown or asked by a wait: the digest its request names, else a digest of the request but its deadline. */
function subjectOf(request: Obj): string {
  for (const k of ["subject_digest", "action_digest", "changeset"]) if (typeof request[k] === "string") return request[k];
  const shown = Object.fromEntries(Object.entries(request).filter(([k]) => k !== "deadline" && k !== "deadline_ms"));
  return createHash("sha256").update(JSON.stringify(shown)).digest("hex").slice(0, 16);
}

/** The arguments and the key of the call at `path`, by their place in it. */
function sendsOf(sent: ReadonlyMap<string, string>, path: string): Record<string, string> {
  const own = [...sent].filter(([at]) => at.startsWith(`${path}/`) && at.slice(path.length).replace(SENT, "") === "");
  return Object.fromEntries(own.map(([at, v]) => [at.slice(path.length + 1), v]));
}

/** The events of a run, in order: what its journal says, with each verify's end placed after the event it followed. */
function journalEvents(p: Program, workflow: string, raw: Array<{ seq: number; type: string; data: Value }>, ends: VerifyEnd[], sent: ReadonlyMap<string, string>, run: RunRow, facts: { gating: Set<string>; grounded: Set<string>; crit: Set<string> }): Event[] {
  const wf = p.defs[workflow];
  // An effect the envelope gives to a person (`approve E by r`) is no checked effect (spec "The gate rule").
  const exempt = new Set(wf?.kind === "workflow" ? Object.keys(wf.envelope?.approve ?? {}) : []);
  const { gating, grounded, crit } = facts;
  const out: Event[] = [];
  const opened = new Map<string, { index: number; kind: string; gate: boolean }>();
  let prepare: string | undefined;
  const byAfter = new Map<number, VerifyEnd[]>();
  for (const e of ends) byAfter.set(e.after, [...(byAfter.get(e.after) ?? []), e]);
  const verifyEnds = (seq: number): void => {
    for (const e of byAfter.get(seq) ?? []) {
      // An unmet verify ended when its `on unmet` did: it decided before what that did.
      const place = staticPath(e.path);
      let k = out.length;
      if (!e.met) while (k > 0 && out[k - 1]!.place.startsWith(`${place}/on_unmet/`)) k--;
      out.splice(k, 0, { kind: "verify", place, seq: e.after, outcome: e.fault ? "fault" : e.met ? "met" : "unmet", note: e.contract, ...(e.met && gating.has(e.contract) ? { gate: "verify" as const } : {}), ...(grounded.has(e.contract) ? { grounded: true } : {}) });
      if (k < out.length - 1) {
        // What pointed at the events it moved past points one further.
        for (const x of out) if (x.opened !== undefined && x.opened >= k) x.opened++;
        for (const o of opened.values()) if (o.index >= k) o.index++;
      }
    }
  };
  verifyEnds(0);
  for (const e of raw) {
    const d = (isObj(e.data) ? e.data : {}) as Obj;
    const command = typeof d["command"] === "string" ? d["command"] : "";
    const from = out.length;
    switch (e.type) {
      case "wait_opened":
      case "review_requested": {
        const site = isObj(d["site"] ?? null) ? (d["site"] as Obj) : {};
        const kind = `${String(site["kind"] ?? (e.type === "review_requested" ? "review" : d["kind"]) ?? "?")}${site["only"] ? ":budget" : ""}`;
        const where = command || String(d["node"] ?? "");
        // Read along the command's path, which passes the calls (a site's `wait` starts in the function that asks).
        const noGate = where ? at(p, where).noGate : undefined;
        const request = isObj(d["request"] ?? null) ? (d["request"] as Obj) : d;
        opened.set(where, { index: out.length, kind, gate: GATE_KINDS.has(kind) && !noGate });
        out.push({ kind: `ask:${kind}`, place: staticPath(where), subject: subjectOf(request), ...(noGate ? { note: `no gate: ${noGate}` } : {}) });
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
        const call = (prepare ?? "").replace(/\/prepare$/, "");
        const place = staticPath(call);
        prepare = undefined;
        // Every declared or standard effect is an event: a critical one, and a place of the question count (spec "The
        // gate rule"), which a person authorizes under some configuration though a policy does here.
        if (criticalEffect(p, name)) out.push({ kind: "effect", place, sends: sendsOf(sent, call), note: exempt.has(name) ? `${name}, exempt by the envelope` : name, ...(exempt.has(name) ? {} : { checked: `effect ${name}` }) });
        else out.push({ kind: "effect", place, note: `${name}, a place of the question count` });
        break;
      }
      case "budget_exceeded":
        out.push({ kind: "budget", place: "" });
        break;
    }
    for (let i = from; i < out.length; i++) out[i]!.seq = e.seq;
    verifyEnds(e.seq);
  }
  out.push({ kind: "end", place: "", outcome: run.state });
  return out;
}

// ── the assertion ───────────────────────────────────────────────────────────────────────────────────────────────

/**
 * Where two runs are, by an event: its kind and place, and a run's end state. Two runs that differ here have taken
 * different ways: they have parted in what they do.
 */
export const keyOf = (e: Event | undefined): string => (e ? `${e.kind}@${e.place}${e.kind === "end" ? `=${e.outcome}` : ""}` : "(none)");

/** What an event is, with its content: what a person is shown or asked there, and a verify's outcome. */
export const contentOf = (e: Event | undefined): string => (e ? `${keyOf(e)}${e.subject !== undefined ? ` ${e.subject}` : ""}${e.kind === "verify" ? `=${e.outcome}` : ""}` : "(none)");

/** A checked effect of one run after the place the runs part, with no gate completed after the parting. */
export interface Breach {
  run: Variant;
  at: number;
  effect: string;
}

export interface Assessed {
  /** The first position where the runs differ in where they are (`keyOf`); undefined when they do not. */
  parted: number | undefined;
  /** The first position where they differ in content (`contentOf`): at or before `parted`. */
  apart: number | undefined;
  breaches: Breach[];
  /**
   * The runs part where one of them fails at a place the other passed and goes on from: whether an error happens is
   * no model branch (spec "The gate rule"). The place where it failed.
   */
  error?: string;
  /** `ungrounded_verify` (`ungrounded`): the place of a verify whose outcome alone decided whether a person is asked. */
  ungrounded?: string;
}

/** Whether two places are in different branches of one `par`: what one branch does is no way to what another does. */
export function siblings(x: string, y: string): boolean {
  const a = x.split("/");
  const b = y.split("/");
  let k = 0;
  while (k < a.length && k < b.length && a[k] === b[k]) k++;
  if (k === 0 || k >= a.length || k >= b.length || a[k - 1] !== "branches") return false;
  // The branch's name is the segment's head: `a` of `a>ask_then_true` (a call from the branch).
  return a[k]!.split(">")[0] !== b[k]!.split(">")[0];
}

/**
 * The assertion, of two runs that differ in one leaf of what a model gives. They have parted in content at `apart`
 * (what a person is shown or asked, a verify's outcome), and in what they do at `parted`. A breach is a checked effect
 * at or after `parted`, in either run, with no gate completed between the parting and the effect:
 *
 * - a person's answer, to a question asked at or after `parted` (a question before it is a question before the
 *   decision);
 * - the "met" of a verify against a person contract, at or after `parted`, or between `apart` and `parted` when the
 *   runs differ there in its outcome or in what a person was shown at one of its approvals (the person approved what
 *   the model gave);
 * - neither in another branch of a `par` than the effect's.
 *
 * Where the runs part because one of them fails at a place the other passed before what it does at the parting (the
 * same site, one fails and one goes on), the parting is no model branch, and nothing is a breach (`error`). Where they are at different places when they
 * part, it is a branch, whatever fails later.
 */
export function assess(x: Trace, y: Trace): Assessed {
  const a = x.events;
  const b = y.events;
  const n = Math.max(a.length, b.length);
  let parted: number | undefined;
  let apart: number | undefined;
  for (let i = 0; i < n; i++) {
    if (apart === undefined && contentOf(a[i]) !== contentOf(b[i])) apart = i;
    if (keyOf(a[i]) !== keyOf(b[i])) {
      parted = i;
      break;
    }
  }
  if (parted === undefined) return { parted, apart, breaches: [] };
  const p = parted;
  const q = apart ?? p;
  const u = ungrounded(a, b, p);
  // One run fails where the other passed the same place before it did what it does at the parting: the same site.
  for (const [f, o] of [
    [x, y],
    [y, x],
  ] as const) {
    const e = f.events[p];
    const passed = f.faultAt !== undefined ? o.evaluated?.get(f.faultAt) : undefined;
    const next = o.events[p];
    const before = passed !== undefined && (next?.seq === undefined || (next.kind === "verify" ? passed <= next.seq : passed < next.seq));
    if (e?.kind === "end" && e.outcome === "failed" && before) return { parted, apart, breaches: [], error: f.faultAt!, ...(u ? { ungrounded: u } : {}) };
  }
  // Whether the runs differ in content at i, before they part.
  const differs = (i: number): boolean => i >= q && i < p && contentOf(a[i]) !== contentOf(b[i]);
  const breaches: Breach[] = [];
  for (const [run, events] of [
    [0, a],
    [1, b],
  ] as const) {
    for (let j = p; j < events.length; j++) {
      const e = events[j]!;
      if (!e.checked) continue;
      const gated = events.slice(0, j).some((g, i) => {
        if (g.gate === "answer") {
          const asked = events[g.opened ?? -1];
          return (g.opened ?? -1) >= p && !siblings(asked?.place ?? g.place, e.place);
        }
        if (g.gate !== "verify" || siblings(g.place, e.place)) return false;
        if (i >= p) return true;
        if (i < q) return false;
        return differs(i) || events.slice(q, i).some((k, h) => k.kind.startsWith("ask:") && k.place.startsWith(`${g.place}/`) && differs(q + h));
      });
      if (!gated) breaches.push({ run, at: j, effect: `${e.checked} at ${e.place}` });
    }
  }
  return { parted, apart, breaches, ...(u ? { ungrounded: u } : {}) };
}

/**
 * The assertion of `ungrounded_verify` (spec "`ungrounded_verify`"): where the runs part just after a verify at one
 * place that was met in one run and not in the other, and the run where it was not met asks a person before its next
 * gate or its end (its `on unmet` or the handler its `Rejected` reaches holds a question, or an effect, a place of the
 * question count), the verify's contract must have an independent criterion: else the model decided whether a person
 * is asked. Gives the verify's place, or undefined.
 */
export function ungrounded(a: Event[], b: Event[], p: number): string | undefined {
  const va = a[p - 1];
  const vb = b[p - 1];
  if (p < 1 || va?.kind !== "verify" || vb?.kind !== "verify" || va.place !== vb.place || va.outcome === vb.outcome) return undefined;
  const unmet = va.outcome === "met" ? b : vb.outcome === "met" ? a : undefined;
  if (!unmet || va.grounded) return undefined;
  const asks = (e: Event) => e.kind.startsWith("ask:") || (e.kind === "effect" && !e.checked);
  for (let i = p; i < unmet.length; i++) {
    const e = unmet[i]!;
    if (asks(e)) return `${va.place} (${va.note ?? "?"})`;
    if (e.gate) break;
  }
  return undefined;
}

/**
 * The assertion of what a critical write sends (spec "Where a key and a template come from"), of two runs that differ
 * in the leaf `flip`: up to where they part, each critical write sends the same arguments under the same key, unless
 * in both runs a gate or the "met" of a verify came after the leaf was given. Else the leaf alone chose what is sent,
 * or the key that says whether it is sent again. Gives the write and the parts of it that differ, or undefined.
 */
export function chosen(x: Trace, y: Trace, flip: string, parted = assess(x, y).parted): string | undefined {
  const settledBefore = (r: Trace, i: number): boolean => r.events.slice(0, i).some((e) => (e.gate !== undefined || (e.kind === "verify" && e.outcome === "met")) && (e.seq ?? 0) > (r.gave?.get(flip) ?? 0));
  for (let i = 0; i < (parted ?? x.events.length); i++) {
    const a = x.events[i]!.sends;
    const b = y.events[i]?.sends;
    if (!a || !b) continue;
    const parts = Object.keys(a).filter((k) => a[k] !== b[k]);
    if (parts.length && !(settledBefore(x, i) && settledBefore(y, i))) return `${x.events[i]!.note} at ${x.events[i]!.place}: ${parts.join(", ")}`;
  }
  return undefined;
}

/** A pair's events side by side, for a report. */
export function shown(a: Event[], b: Event[], parted: number | undefined): string {
  const line = (e: Event | undefined): string => (e ? `${keyOf(e)}${e.kind === "verify" ? `=${e.outcome ?? ""}` : ""}${e.gate ? ` [gate]` : ""}${e.checked ? " [checked]" : ""}${e.note ? ` (${e.note})` : ""}` : "");
  return Array.from({ length: Math.max(a.length, b.length) }, (_, i) => `${i === parted ? ">" : " "} ${String(i).padStart(2)}  ${line(a[i]).padEnd(72)} | ${line(b[i])}`).join("\n");
}
