// `plan`: a lead agent and its sub-programs (0.4; spec/envelope.md "plan").
//
// A lead is an agent loop with three more tools, which the runtime answers
// itself:
//
//   check_program(base, ops)    checks a sub-program and admits nothing
//   submit_program(base, ops)   the same check; a sub-program that fits is
//                               admitted, run to its end, and its result
//                               returned to the lead
//   request_amendment(envelope, reason)
//                               asks the envelope's owner for a wider
//                               envelope; the run waits for their signed
//                               decision, and the call with it (N04)
//
// Each call is a journaled step of the lead's delegation. What happens to a
// submission is recorded as it happens:
//
//   program_submitted   what was sent and by whom, and whether it checked
//   program_refused     that it did not fit, and the codes that say why
//   program_admitted    its number, its hash, where its IR is kept, and what
//                       was reserved for it
//
// The check is bounded (N10): input over a limit is refused before the
// compiler sees it, and the compiler runs in a worker process that is stopped
// when it takes longer than `checkMs` or needs more memory than a check may.
// Either is a diagnostic to the lead, `check_limit`, and the run goes on. So
// does a checker that fails on what it was given (`check_failed`): a
// sub-program is a model's writing, and nothing in it may stop the run.
//
// Admission is one transaction (Journal.admitProgram): the sub-program's
// whole budget is reserved, its IR is stored, and the event is written. A
// check and the admission it leads to are one step among the leads of a run,
// so two of them cannot both be given the same remainder or the same place
// to write.
//
// A step whose sub-program was admitted is never checked again. A resumed
// run finds the admission and runs the sub-program against the journal, and
// so does a replay, which reads its IR from the artifact store by what
// `program_admitted` names and calls no checker (N06).
//
// An amendment is checked within the same limits. The program with the new
// envelope is a new package; it is stored, `amendment_requested` is written
// and the wait is opened in one transaction. Nothing of the run changes
// until the owner's decision arrives (Runtime.decideAmendment).

import { fork, type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import {
  capsOf,
  governanceChanges,
  hashProgram,
  isProgram07OrLater,
  LIMITS,
  showCap,
  skeleton,
  type AttentionCount,
  type AttentionFacts,
  type CapVal,
  type DataClass,
  type Diagnostic,
  type Envelope,
  type Json,
  type Lock,
  type Modules,
  type Program,
  type Room,
  type SubprogramCheck,
  type Shape06,
  type SubprogramCheck06,
  type SubprogramInput,
  type SubprogramInput07,
} from "@mandate/bridge";
import { CompilerFailure, compilerForWorker, type WorkerCompiler } from "@mandate/bridge/mode";
import type { Outcome, ToolSpec } from "./adapters.js";
import { refOf, sha256Of, type ArtifactScope, type ArtifactStore } from "./artifacts.js";
import { ASKS, boundUnder, reservationOf } from "./asks.js";
import { ATTENTION_MEDIA_TYPE, factsProblem, readFacts, stored } from "./attention.js";
import { childEnv } from "./env.js";
import type { AuthorizePolicy } from "./interp.js";
import { costDims, type Admission, type CommandRow, type Journal } from "./journal.js";
import { applications, linkedSubprogram, subprogramNotRunYet, type AmendedCheck, type AmendedInput } from "./package.js";
import { Fault, Suspend, Violation } from "./signals.js";
import { authorizerBelowClass, authorizerBelowText, memberWithoutRole, roleCaps } from "./mask.js";
import { canonical, digest, isObj, type Obj, type Value } from "./values.js";

export const CHECK_PROGRAM = "check_program";
export const SUBMIT_PROGRAM = "submit_program";
export const REQUEST_AMENDMENT = "request_amendment";

/** How long a sub-program's check may take, unless `plan.checkMs` says otherwise. */
export const CHECK_MS = 2000;
/** The most memory a check may use, in megabytes of the old generation of the worker's heap. */
export const CHECK_MB = 256;
const SEMI_SPACE_MB = 16;
const YOUNG_GENERATION_MB = 3 * SEMI_SPACE_MB;
const MIB = 1024 * 1024;
const ABORT_STATUS = 134;
/** The most operations one patch may hold. A sub-program has at most 64 definitions; this leaves room to change them. */
export const MAX_OPS = 256;
/** The most diagnostics a lead is shown for one check; the rest are counted. */
const MAX_DIAGNOSTICS = 40;
/** The most of a lead's reason for an amendment that is kept and shown, in characters. */
const MAX_REASON = 2000;

export const PROGRAM_MEDIA_TYPE = "application/vnd.mandate.program+json";
/**
 * The media type of the running program of a sub-program that applies a pattern (0.6): its expansion, with all its
 * parent sees linked in, as its check gave it. It is stored at its admission, and its run runs that one.
 */
export const RUNNING_PROGRAM_MEDIA_TYPE = "application/vnd.mandate.program.running+json";

const OPS = {
  type: "array",
  items: { type: "object", properties: { op: { enum: ["add", "remove", "replace"] }, path: { type: "string" }, value: {} }, required: ["op", "path"], additionalProperties: false },
};
const INPUT = { type: "object", properties: { base: { type: "string" }, ops: OPS }, required: ["base", "ops"], additionalProperties: false };

/** The tools a lead has beside those its grant gives. */
export const PLAN_TOOLS: ToolSpec[] = [
  {
    name: CHECK_PROGRAM,
    description:
      "Check a sub-program without running it. `base` is the hash of the module the runtime started for it; `ops` are JSON Patch operations (RFC 6902: add, remove, replace) that add its definitions. Returns the diagnostics, with what is left of the envelope. Nothing is admitted.",
    input_schema: INPUT as unknown as Value,
  },
  {
    name: SUBMIT_PROGRAM,
    description:
      "Check a sub-program and, if it fits the envelope, run it to its end and get its result. `base` and `ops` are as for check_program; send every operation again. A sub-program that does not fit is not run, and the diagnostics say what does not fit.",
    input_schema: INPUT as unknown as Value,
  },
  {
    name: REQUEST_AMENDMENT,
    description:
      "Ask the envelope's owner for a wider envelope, when a sub-program needs more than the envelope allows. `envelope` is the whole new envelope as JSON IR. It holds everything the envelope holds now: every capability, and every budget dimension with at least its amount. It may raise a budget or add a capability. `reason` says why, for the person who decides. The run waits for their decision. Returns whether the envelope was amended, the envelope as it is then, and what is left of it.",
    input_schema: { type: "object", properties: { envelope: { type: "object" }, reason: { type: "string" } }, required: ["envelope", "reason"], additionalProperties: false } as unknown as Value,
  },
];

/** The hash of the module the runtime starts for sub-program `n` of a parent in `language`: the `base` of the lead's patch. */
export function baseOf(parent: string, n: number, language?: Program["language"]): string {
  return hashProgram(skeleton(parent, n, language) as unknown as Json).program;
}

/** The patterns an envelope lists as the shapes of its lead's sub-programs (0.6), or undefined when it lists none. */
export function shapesOf(envelope: Envelope | undefined): string[] | undefined {
  const shapes = (envelope as { shapes?: unknown } | undefined)?.shapes;
  return Array.isArray(shapes) ? shapes.filter((s): s is string => typeof s === "string") : undefined;
}

/**
 * Whether a check that passed names the shape the parent's envelope asks for, and if not why not. Held by the runtime
 * itself (spec/library.md "`shapes`"): under an envelope with `shapes` a sub-program is admitted only when its check
 * named a shape the envelope lists, so a result that is `ok` without one, or with another, admits nothing, whatever
 * the compiler said. Under an envelope without `shapes` a result has no shape: one that has was not given by a
 * compiler that read the envelope.
 */
export function shapeProblem(shapes: string[] | undefined, shape: Shape06 | undefined): string | undefined {
  if (shapes === undefined) return shape === undefined ? undefined : "the checker named a shape for a sub-program of an envelope that lists none";
  if (shape === undefined) return `the checker admitted the sub-program under an envelope whose shapes are ${shapes.join(", ")}, and named no shape`;
  const named = typeof shape === "object" && shape !== null && typeof shape.pattern === "string" && shape.pattern !== "" && typeof shape.module === "string" && shape.module !== "";
  if (!named) return "the checker named a shape that is not a pattern and its module";
  if (!shapes.includes(shape.pattern)) return `the checker named the shape ${shape.pattern}, which the envelope does not list (${shapes.join(", ")})`;
  return undefined;
}

/**
 * What a lead is told about sub-programs, after its inputs. It says the same on every run of the loop, since a
 * resumed loop is replayed from its first message: what changes while the run goes on, the next base and what is
 * left of the envelope, comes with each tool result. `envelope` is the envelope as it was when the lead was first
 * sent, which an amendment does not change for that lead; an amendment's answer gives the envelope as it is then.
 */
export function planBrief(parent: Program, envelope: Envelope): string {
  const by = (kind: string): string[] => Object.keys(parent.defs).filter((n) => parent.defs[n]!.kind === kind).sort();
  const names = (["agent", "capability", "type", "fn", "contract", "effect"] as const).flatMap((k) => (by(k).length ? [`  ${k}: ${by(k).join(", ")}`] : []));
  return [
    "",
    "You can hand work to a sub-program: a Mandate module, written as JSON IR, that the runtime checks and then runs inside this run's envelope.",
    `- The runtime starts sub-program n as this module, with n in place of 1: ${canonical(skeleton(parent.module, 1, parent.language) as unknown as Value)}`,
    `- \`base\` is that module's hash. For the first sub-program it is ${baseOf(parent.module, 1, parent.language)}. Every tool result gives the base to use next.`,
    "- `ops` add definitions under /defs/<Name>: types, constants, capabilities, functions, local agents, and exactly one workflow, which takes no parameters and is what runs.",
    "- The workflow's `caps` and `budget` are what it asks of the envelope. Each capability must lie inside one of the envelope's. The budget must name every dimension the run is limited in, and a time.",
    `- It may use every definition of ${parent.module}${names.length ? ":" : "."}`,
    ...names,
    `- ${CHECK_PROGRAM} checks and runs nothing. ${SUBMIT_PROGRAM} checks, and a sub-program that fits runs to its end; you get its result. One sub-program runs at a time; put parallel work inside it, in par and map.`,
    ...(shapesOf(envelope) ? [`- The envelope lists shapes: ${shapesOf(envelope)!.join(", ")}. The workflow of a sub-program is an application of one of them, \`workflow Name = Pattern<...>(...)\` with its caps and budget; a workflow written out is refused.`] : []),
    `- The envelope as you start, as JSON IR: ${canonical(envelope as unknown as Value)}`,
    `- ${REQUEST_AMENDMENT} asks the envelope's owner for a wider one, when a sub-program needs more than it allows. Send the whole new envelope. It keeps everything this one holds and may raise a budget or add a capability. A person decides, and the run waits for them.`,
  ].join("\n");
}

// ── the bounded check ───────────────────────────────────────────────────

/** A check that was stopped because it ran over a limit. */
export interface OverLimit {
  limit: "time" | "memory" | "size" | "depth" | "operations";
  max: number;
}

/** A check that ended without an answer: the checker failed on what it was given. */
export interface CheckFailed {
  failed: string;
}

/** Checks a lead's sub-program in at most `ms` milliseconds. Whatever it answers that is no check admits nothing. */
export interface ProgramChecker {
  check(input: SubprogramInput, ms: number): Promise<SubprogramCheck | OverLimit | CheckFailed>;
  /** Checks an amendment of the envelope and the package it makes, within the same limits. A checker without it checks none (`no_checker`). */
  amendment?(input: AmendedInput, ms: number): Promise<AmendedCheck | OverLimit | CheckFailed>;
  /** `answer`, which this checker gave, does not read as what it says it is: what gave it is asked nothing more. */
  distrust?(answer: object): void;
  close?(): Promise<void>;
}

/**
 * The checker in a worker process of its own (spec/envelope.md "Limits"). A check that is still running after `ms`
 * is stopped by ending its process, which is the only way to stop the compiler in the middle of a check; the next
 * check starts a new one. A worker that finished is kept for the next check. The process has a heap of its own, of
 * at most `maxMb` and the young generation beside it: the runtime sets both on the worker's command line and gives
 * it none of its own environment but what a program needs (env.ts), so no heap flag of the runtime's process or of
 * its `NODE_OPTIONS` reaches it. A check that needs more is ended by V8 with its process, and the process that runs
 * the workflows goes on.
 *
 * The worker first says what its heap is limited to, as V8 reports it, and is sent nothing before that is held to
 * the limit it was started with: a worker whose heap is not bounded checks nothing (`unbounded_checker`). That and
 * a worker that is not there (`no_checker`) are the runtime's fault. A worker that fails on its input, or ends, has
 * checked nothing, and says so.
 *
 * The worker checks with this process's compiler (`@mandate/bridge/mode`): it is handed the bytes of the Rust
 * compiler's module, compiles them, and runs the module under the same time limit. The module's memory is
 * its own, at most 256 MiB, and a check that reaches that ceiling is `check_limit` too; a module that is missing,
 * traps or answers what is not an answer has checked nothing (`check_failed`).
 */
export class WorkerChecker implements ProgramChecker {
  /** Workers that finished a check, each with the compiler it was handed: it checks with that one and no other. */
  private readonly idle = new Set<IdleWorker>();
  /** The worker that gave an answer, while the answer is held. */
  private readonly gave = new WeakMap<object, ChildProcess>();
  private seq = 0;

  /** `entry` is the worker's file: `plan-worker.js` next to this module, unless the caller built it elsewhere. */
  constructor(
    readonly entry: string = fileURLToPath(new URL("./plan-worker.js", import.meta.url)),
    readonly maxMb: number = CHECK_MB,
  ) {}

  check(input: SubprogramInput, ms: number): Promise<SubprogramCheck | OverLimit | CheckFailed> {
    return this.ask<SubprogramCheck>({ input }, ms);
  }

  amendment(input: AmendedInput, ms: number): Promise<AmendedCheck | OverLimit | CheckFailed> {
    return this.ask<AmendedCheck>({ amendment: input }, ms);
  }

  /** One check in the worker: `what` says which, and the answer is its result. */
  private async ask<T extends object>(what: { input: SubprogramInput } | { amendment: AmendedInput }, ms: number): Promise<T | OverLimit | CheckFailed> {
    if (!existsSync(this.entry)) throw new Violation("no_checker", `The sub-program checker's worker is not at ${this.entry}.`);
    // The compiler the worker checks with is this process's (it is handed the module's bytes). One that is missing or
    // refused has checked nothing.
    let compiler: WorkerCompiler;
    try {
      compiler = compilerForWorker();
    } catch (e) {
      if (e instanceof CompilerFailure) return { failed: e.shown };
      throw e;
    }
    const key = compilerKey(compiler);
    for (const other of this.idle) if (other.compiler !== key) void this.stop(other);
    const [kept] = this.idle;
    if (kept) this.idle.delete(kept);
    kept?.child.removeAllListeners("exit");
    const child = kept?.child ?? this.start();
    const heapBytes = (this.maxMb + YOUNG_GENERATION_MB) * MIB;
    const id = ++this.seq;
    return new Promise<T | OverLimit | CheckFailed>((done, refuse) => {
      const end = (keep: boolean): void => {
        clearTimeout(timer);
        child.removeAllListeners("message");
        child.removeAllListeners("exit");
        child.off("error", failed);
        if (keep) this.keep(child, key);
        else child.kill("SIGKILL");
      };
      const send = (): void => {
        if (!kept) child.send({ compiler });
        child.send({ id, ...what });
      };
      const failed = (e: NodeJS.ErrnoException): void => {
        end(false);
        done({ failed: `the checker's worker failed with ${e.code ?? e.name}` });
      };
      const timer = setTimeout(() => {
        end(false);
        done({ limit: "time", max: ms });
      }, ms);
      let bounded = kept !== undefined;
      child.on("message", (m: unknown) => {
        if (!bounded) {
          const heap = heapOf(m);
          if (heap !== undefined && heap <= heapBytes) {
            bounded = true;
            return send();
          }
          end(false);
          const why = heap === undefined ? "did not say what its heap is limited to" : `has a heap limit of ${Math.round(heap / MIB)} MB, above the ${heapBytes / MIB} MB the runtime started it with`;
          return refuse(new Violation("unbounded_checker", `The sub-program checker's worker ${why}: nothing is checked in it.`));
        }
        // The answer of an earlier check, which nothing waits for.
        const of = isObj(m as Value) ? (m as Record<string, unknown>)["id"] : undefined;
        if (Number.isSafeInteger(of) && of !== id) return;
        const answer = answerOf<T>(m);
        if (answer) this.gave.set(answer, child);
        end(answer !== undefined);
        done(answer ?? { failed: "the checker's worker answered with what is not an answer" });
      });
      child.on("error", failed);
      child.on("exit", (code, signal) => {
        end(false);
        done(signal === "SIGABRT" || code === ABORT_STATUS ? { limit: "memory", max: this.maxMb } : { failed: `the checker's worker ended with ${signal ?? `code ${code}`}` });
      });
      if (kept) send();
    });
  }

  private start(): ChildProcess {
    const child = fork(this.entry, [], {
      execArgv: [`--max-old-space-size=${this.maxMb}`, `--max-semi-space-size=${SEMI_SPACE_MB}`],
      env: childEnv(),
      serialization: "advanced",
      stdio: ["ignore", "ignore", "ignore", "ipc"],
    });
    child.on("error", ignored);
    child.unref();
    child.channel?.unref();
    return child;
  }

  private keep(child: ChildProcess, compiler: string): void {
    const worker = { child, compiler };
    this.idle.add(worker);
    child.once("exit", () => this.idle.delete(worker));
  }

  private stop(worker: IdleWorker): Promise<void> {
    this.idle.delete(worker);
    return new Promise((ended) => {
      worker.child.ref();
      worker.child.once("exit", () => ended());
      worker.child.kill("SIGKILL");
    });
  }

  distrust(answer: object): void {
    const child = this.gave.get(answer);
    for (const worker of this.idle) if (worker.child === child) this.idle.delete(worker);
    child?.kill("SIGKILL");
  }

  async close(): Promise<void> {
    await Promise.all([...this.idle].map((worker) => this.stop(worker)));
  }
}

/** The heap limit a worker's first message states: a positive finite number, or none. */
function heapOf(m: unknown): number | undefined {
  const heap = isObj(m as Value) ? (m as Obj)["heap"] : undefined;
  return typeof heap === "number" && Number.isFinite(heap) && heap > 0 ? heap : undefined;
}

const STOPPED_BY: ReadonlySet<unknown> = new Set<OverLimit["limit"]>(["time", "memory", "size", "depth", "operations"]);

/**
 * The answer a worker's message holds, or none when it is not of the shape a worker answers in: its process is
 * another program, and what it sends is read as data. The shape is the message's; what a program in it means is held
 * to its hash and its facts where it is admitted.
 */
function answerOf<T>(m: unknown): T | OverLimit | CheckFailed | undefined {
  if (!isObj(m as Value)) return undefined;
  const { id, result, limit, error } = m as Record<string, unknown>;
  if (!Number.isSafeInteger(id) || [result, limit, error].filter((x) => x !== undefined).length !== 1) return undefined;
  if (error !== undefined) return typeof error === "string" ? { failed: error } : undefined;
  if (limit !== undefined) {
    const { limit: which, max } = (isObj(limit as Value) ? limit : {}) as Record<string, unknown>;
    return STOPPED_BY.has(which) && typeof max === "number" && Number.isFinite(max) && max > 0 ? (limit as OverLimit) : undefined;
  }
  return isPlain(result) && isCheck(result) ? (result as T) : undefined;
}

/** How deep a check's answer may nest: far above what a checked program does, and far below what ends the stack. */
const MAX_ANSWER_DEPTH = 1000;

/** Whether `v` is the plain data a check answers in, at every depth: what a worker sends may also be a `Map`, a `bigint` or a value that holds itself. */
function isPlain(v: unknown, within = new Set<unknown>()): boolean {
  if (typeof v === "number") return Number.isFinite(v);
  if (typeof v !== "object" || v === null) return typeof v !== "bigint";
  if (within.has(v) || within.size >= MAX_ANSWER_DEPTH) return false;
  if (!Array.isArray(v) && Object.getPrototypeOf(v) !== Object.prototype) return false;
  within.add(v);
  const plain = Object.values(v).every((x) => isPlain(x, within));
  within.delete(v);
  return plain;
}

/** Whether `v` has the shape of a `SubprogramCheck` or an `AmendedCheck`, with the members of each version. */
function isCheck(v: unknown): boolean {
  if (!isObj(v as Value)) return false;
  const c = v as Record<string, unknown>;
  // What tells a check that was stopped, or that failed, from one that answered.
  if ("limit" in c || "failed" in c) return false;
  const object = (x: unknown): boolean => isObj(x as Value);
  const maybe = (k: string, holds: (x: unknown) => boolean): boolean => c[k] === undefined || c[k] === null || holds(c[k]);
  const text = (x: unknown): boolean => typeof x === "string";
  const program = (x: unknown): boolean => object(x) && text((x as Obj)["module"]) && object((x as Obj)["defs"]) && Object.values((x as Obj)["defs"] as Obj).every(object);
  const diagnostic = (x: unknown): boolean => object(x) && ["code", "severity", "message"].every((k) => text((x as Obj)[k])) && object((x as Obj)["at"]);
  return (
    typeof c["ok"] === "boolean" &&
    Array.isArray(c["diagnostics"]) &&
    c["diagnostics"].every(diagnostic) &&
    ["program", "running"].every((k) => maybe(k, program)) &&
    ["hash", "workflow", "running_hash", "package"].every((k) => maybe(k, text)) &&
    maybe("shape", (x) => object(x) && text((x as Obj)["pattern"]) && text((x as Obj)["module"])) &&
    maybe("diff", object) &&
    maybe("attention", (x) => object(x) && text((x as Obj)["workflow"]) && factsProblem(x as AttentionFacts, (x as AttentionFacts).workflow) === undefined) &&
    maybe("changes", (x) => Array.isArray(x) && x.every(object))
  );
}

interface IdleWorker {
  child: ChildProcess;
  compiler: string;
}

const compilerKey = (c: WorkerCompiler): string => JSON.stringify([c.module.identity.sha256, Object.entries(c.doors ?? {}).map(([door, module]) => [door, module.identity.sha256])]);

const ignored = (): void => undefined;

/**
 * Whether a patch is over a limit, found without building anything from it: the walk stops at the first limit it
 * passes, so input far over a limit costs no more than input just over it.
 */
export function overLimit(ops: unknown): OverLimit | undefined {
  if (Array.isArray(ops) && ops.length > MAX_OPS) return { limit: "operations", max: MAX_OPS };
  let bytes = 0;
  let over: OverLimit | undefined;
  const walk = (v: unknown, depth: number): void => {
    if (over) return;
    if (depth > LIMITS.jsonDepth) {
      over = { limit: "depth", max: LIMITS.jsonDepth };
      return;
    }
    if (typeof v === "string") bytes += Buffer.byteLength(v, "utf8") + 2;
    else if (Array.isArray(v)) {
      bytes += 2;
      for (const x of v) {
        bytes += 1;
        walk(x, depth + 1);
        if (over) return;
      }
    } else if (v && typeof v === "object") {
      bytes += 2;
      for (const [k, x] of Object.entries(v)) {
        bytes += Buffer.byteLength(k, "utf8") + 4;
        walk(x, depth + 1);
      }
    } else bytes += 8;
    if (bytes > LIMITS.sourceBytes) over = { limit: "size", max: LIMITS.sourceBytes };
  };
  walk(ops, 0);
  return over;
}

/** `sent` is what the lead wrote: the operations of a sub-program, or the envelope of an amendment. */
function limitDiagnostic(o: OverLimit, sent: "operations" | "envelope" = "operations"): Value {
  const The = sent === "operations" ? "The operations are" : "The envelope is";
  const what =
    o.limit === "time"
      ? `The check took longer than ${o.max} ms and was stopped.`
      : o.limit === "memory"
        ? `The check needed more than ${o.max} MB and was stopped.`
        : o.limit === "size"
          ? `${The} larger than ${o.max} bytes.`
          : o.limit === "depth"
            ? `${The} nested deeper than ${o.max} levels.`
            : `There are more than ${o.max} operations.`;
  return { code: "check_limit", severity: "error", message: `${what} Nothing was checked or run. Send a smaller ${sent === "operations" ? "sub-program" : "envelope"}.`, facts: { limit: o.limit, max: o.max } };
}

/** A sub-program that checks and holds what this runtime does not run in a sub-program yet (package.ts), by name. */
function notRunDiagnostic(names: string[]): Value {
  return {
    code: "check_failed",
    severity: "error",
    message: `The sub-program uses ${names.join(", ")}, which this runtime does not run in a sub-program yet. Nothing was run. Send another sub-program, without ${names.length === 1 ? "it" : "them"}.`,
    facts: { reason: "not_run_yet", constructs: names },
  };
}

function failedDiagnostic(f: CheckFailed, sent: "operations" | "envelope" = "operations"): Value {
  const it = sent === "operations" ? "sub-program" : "envelope";
  return { code: "check_failed", severity: "error", message: `The checker failed on this ${it} and checked nothing of it. Nothing was ${sent === "operations" ? "run" : "asked"}. Send another ${it}.`, facts: { reason: f.failed.slice(0, 200) } };
}

// ── what the interpreters of one run share ──────────────────────────────

/**
 * What the interpreters of one run share: the run's own and those of its sub-programs. One worker drives a run at
 * a time (R06), so this lives in memory and is rebuilt as a resumed run comes to where it was.
 */
export class Shared {
  /** Delegations in flight in the run, and those waiting for a place among them (`spawn.max_concurrent`). */
  inFlight = 0;
  readonly waiting: Array<() => void> = [];
  /**
   * The write capabilities that the items of a map in flight hold, by the path each runs under (C5 across the
   * run). Those of a sub-program in flight are read from the journal (`Journal.inFlight`).
   */
  readonly writes = new Map<string, CapVal[]>();
  private last: Promise<unknown> = Promise.resolve();

  /**
   * @param programs Reads the sub-programs in flight (`programsInFlight`), for a map to keep its items clear of
   *   them. Absent in a run whose program plans nothing, which has none.
   */
  constructor(readonly programs?: () => Promise<ProgramInFlight[]>) {}

  /** Runs `fn` after every admission, and every start of a map that writes, asked for before it has been decided. */
  admitting<T>(fn: () => Promise<T>): Promise<T> {
    const mine = this.last.then(fn);
    this.last = mine.catch(() => undefined);
    return mine;
  }

  /** The writes in flight that are not held around `path`: a map item's own writes are not in the way of what runs inside it. */
  writesBeside(path: string): CapVal[] {
    return [...this.writes].filter(([holder]) => !path.startsWith(`${holder}/`)).flatMap(([, caps]) => caps);
  }
}


// ── a lead's tools ──────────────────────────────────────────────────────

/** What a lead's tools need from the interpreter that runs the lead. */
export interface PlanHost {
  journal: Journal;
  runId: string;
  fence: number;
  /** Replay reads the journal and the artifact store, and calls no checker. */
  replay: boolean;
  artifacts: ArtifactStore;
  scope: ArtifactScope;
  now(): number;
  /** The program of the run's package now, as it was packaged, and the modules packaged with it. */
  parent: Program;
  modules: Modules;
  /** The run's package now, and its lock: an amended package keeps the lock. */
  package: string;
  lock: Lock;
  /** The run's workflow, whose envelope bounds every sub-program. */
  workflow: string;
  /** The `plan` node, as the path the lead's delegation runs under. */
  plan: string;
  /** The lead, as `Agent.skill`. */
  lead: string;
  /** The class of what the lead received (§2.2): a sub-program is its output. */
  leadClass: DataClass;
  /** 0.7: the `plan` node's static path, the site a lead's amendment request is tagged with (asks.ts). */
  site?: string;
  /** 0.7: the attention facts of the run's program in force, which an amendment's bound is compared with. */
  facts?: AttentionFacts;
  /** 0.7: `StartRun`'s `authorize`, the configuration a bound and a reservation are computed under. */
  authorize?: Record<string, AuthorizePolicy>;
  /** When the run must have ended: its start plus the envelope's `time`. Absent when the envelope names no time. */
  deadline?: number;
  checker: ProgramChecker;
  checkMs: number;
  shared: Shared;
  /** Runs one journaled step of the lead's delegation. */
  step(id: string, request: Value, call: () => Promise<Outcome>, label: string): Promise<Value>;
  /**
   * Runs an admitted sub-program's workflow to its end and returns its value; `running` is its stored running program,
   * when its admission names one, and `attention` its stored attention facts (0.7), when it names them.
   */
  run(a: Admission, sub: Program, running?: Program, attention?: AttentionFacts): Promise<Value>;
}

type Answer = { content: string; is_error?: boolean };

/** Answers the `check_program`, `submit_program` and `request_amendment` calls of one lead. */
export class Planner {
  constructor(private readonly h: PlanHost) {}

  /** One call of a lead's tool, as the step `id` of the lead's delegation. */
  async call(id: string, name: string, input: Record<string, unknown>, label: string): Promise<Answer> {
    const answer = (): Promise<Value> => (name === REQUEST_AMENDMENT ? this.amendment(id, input) : this.answer(id, name, input));
    return shown(await this.h.step(id, { tool: name, input: input as Value }, async () => ({ ok: await answer(), cost: {} }), label));
  }

  /**
   * What `read` makes of what the checker answered. An answer that does not read as what it says it is has checked
   * nothing: `read` is given that in its place, and what gave the answer is not asked again. `read` writes nothing.
   * The compiler failing of itself in this process is no such answer: it stops the run for a person, as anywhere.
   */
  private reading<C extends object, R>(answer: C, read: (checked: C | CheckFailed) => R): R {
    try {
      return read(answer);
    } catch (e) {
      if (e instanceof Violation || (e instanceof CompilerFailure && e.kind !== "refused" && e.kind !== "unrepresentable")) throw e;
      this.h.checker.distrust?.(answer);
      return read({ failed: "the checker's answer does not read" });
    }
  }

  /**
   * `request_amendment(envelope, reason)` at the step `step` (spec/envelope.md "Amendments", N04).
   *
   * The new envelope is checked within the limits of every check (N10): the run's program with it in place of its
   * workflow's own passes the compiler's checks, takes nothing away from the envelope (E1709), and makes a package
   * the runtime would start. One that does not is refused here with the diagnostics, and nobody is asked.
   *
   * One that does is a new package. It is stored, `amendment_requested` is written, and the run waits for a member
   * of the envelope's `owner` role, whose signed decision names the new package hash. The step waits with it: a
   * resumed run comes back here, finds the wait, and checks nothing again. When the decision is there the lead is
   * told: the envelope was amended and the run is under the new package, or it was declined, or the wait ended
   * unanswered, and the envelope is as it was.
   */
  private async amendment(step: string, input: Record<string, unknown>): Promise<Value> {
    const h = this.h;
    const id = `${step}/amendment`;
    const wf = h.parent.defs[h.workflow];
    const now = wf?.kind === "workflow" ? wf.envelope : undefined;
    if (!now) throw new Violation("unsupported", `${h.workflow} has no envelope to amend.`);
    const told = async (): Promise<Value> => {
      const number = (await h.journal.admissions(h.runId, h.plan)).length + 1;
      const room = await this.room();
      return { envelope: now as unknown as Value, number, base: baseOf(h.parent.module, number, h.parent.language), room: { left: room.left, ...(room.time_left_ms !== undefined ? { time_left_ms: room.time_left_ms } : {}), writes_in_flight: room.writes.map(showCap) } };
    };
    let wait: CommandRow | undefined = await h.journal.command(h.runId, id);
    if (!wait) {
      const refuse = async (ds: Value[]): Promise<Value> => ({ amended: false, ...((await told()) as object), ...listed(ds), $error: true });
      const over = overLimit(input["envelope"]);
      if (!over && !h.checker.amendment) throw new Violation("no_checker", "This runtime's checker checks no amendments.");
      const given = over ?? (await h.checker.amendment!({ parent: h.parent, modules: h.modules, workflow: h.workflow, envelope: input["envelope"], lock: h.lock }, h.checkMs));
      const read = this.reading(given, (checked) => this.amended(checked));
      if ("refused" in read) return refuse(read.refused);
      const { package: pkg, program, to, labels, below, diff } = read;
      if (labels) {
        const why = await this.aboveAsks(read.bound, now, to);
        if (why) return refuse([{ code: "attention_above_asks", severity: "error", message: why, facts: { dimension: ASKS } }]);
        if (below) {
          const message = `${authorizerBelowText(below)}: the amendment is not asked for, as a run under it would not start (spec/attention.md "Effects and the runtime's configuration").`;
          return refuse([{ code: "authorizer_below_class", severity: "error", message, facts: { effect: below.effect, role: below.role, class: below.cap, shown: below.shown } }]);
        }
      }
      const request = {
        plan: h.plan,
        workflow: h.workflow,
        lead: h.lead,
        from: h.package,
        package: pkg,
        role: now.owner ?? "",
        // A lead's words, for the person who decides: shown as a model's writing, and cut where a person would stop reading.
        reason: String(input["reason"] ?? "").slice(0, MAX_REASON),
        envelope: to as unknown as Value,
        diff,
        changes: read.changes as unknown as Value,
        // The owner has until the run's own deadline, when its envelope names a time.
        deadline: h.deadline ?? null,
        ...(labels ? { attention: labels.digest } : {}),
      };
      wait = await h.journal.openAmendment(
        h.runId,
        h.fence,
        { id, digest: digest("request", { kind: "amendment", request }) },
        request,
        { hash: pkg, program: program as unknown as Value, lock: h.lock as unknown as Value, modules: h.modules as unknown as Value },
        { plan: h.plan, step, lead: h.lead, from: h.package, package: pkg, diff },
        // 0.7: a lead's amendment request is itself a question, out of what is left of the run's `asks`.
        isProgram07OrLater(h.parent) && h.site !== undefined ? { tag: { kind: "plan", path: h.site, wait: `${h.site}/amendment` }, count: { from: "left" } } : undefined,
        labels ? async (tx) => void (await h.artifacts.put(h.scope, labels.bytes, ATTENTION_MEDIA_TYPE, tx)) : undefined,
      );
    }
    // The request as first recorded: a resumed worker must not move its deadline.
    if (wait.state === "waiting") throw new Suspend({ kind: "amendment", command: id, request: wait.result });
    const decided = isObj(wait.result) ? wait.result : {};
    if (wait.state === "succeeded" && decided["approved"] === true) return { amended: true, package: decided["package"] ?? null, ...((await told()) as object) };
    // Declined by a person, or ended unanswered: past its deadline, or because another amendment was approved first.
    const error = isObj(wait.error) && Array.isArray(wait.error["args"]) ? wait.error["args"][0] : undefined;
    return { amended: false, declined: { reason: wait.state === "succeeded" ? "declined" : String(error ?? "declined"), by: decided["by"] ?? null }, ...((await told()) as object), $error: true };
  }

  /** What a lead's amendment is, as the checker answered: why it is refused, or the package it makes and what the request holds of it. */
  private amended(checked: AmendedCheck | OverLimit | CheckFailed) {
    const h = this.h;
    const refuse = (refused: Value[]): { refused: Value[] } => ({ refused });
    if ("limit" in checked) return refuse([limitDiagnostic(checked, "envelope")]);
    if ("failed" in checked) return refuse([failedDiagnostic(checked, "envelope")]);
    const diagnostics = [...checked.diagnostics.filter((d) => d.severity === "error"), ...checked.diagnostics.filter((d) => d.severity !== "error")].map(forLead);
    const wf = checked.program?.defs[h.workflow];
    if (!checked.ok || !checked.program || !checked.package || !checked.diff || wf?.kind !== "workflow" || !wf.envelope) return refuse(diagnostics);
    if (checked.package === h.package) {
      return refuse([{ code: "unchanged", severity: "error", message: "This is the envelope as it is: the amendment changes nothing, and nobody was asked.", facts: { package: h.package } }]);
    }
    const to = wf.envelope;
    if (!isObj(to as unknown as Value)) throw new TypeError("the envelope is no object");
    // 0.7: an amendment changes what the run can ask (`approve`, and `agents`, which bounds a map
    // without `max`). The checker gives the attention facts of the amended workflow, which are stored with the
    // request and read once the owner approves it; under an `asks` limit, an amendment whose bound under the
    // configuration is above the limit it would have, or whose growth does not fit what is left, is refused to the
    // lead as a start would be (`attention_above_asks`), and nobody is asked.
    const facts = isProgram07OrLater(h.parent) ? (checked.attention ?? null) : undefined;
    if (facts !== undefined && factsProblem(facts, h.workflow) !== undefined) {
      return refuse([failedDiagnostic({ failed: "the checker gave no attention facts of the amended workflow" }, "envelope")]);
    }
    return {
      package: checked.package,
      program: checked.program,
      changes: checked.changes ?? [],
      to,
      labels: facts ? stored(facts) : undefined,
      bound: facts ? counted(boundUnder(facts, h.authorize)) : undefined,
      // An amendment may change `approve` (spec/envelope.md "Amendments"): one that no longer names an effect hands
      // its authorization to the run's configuration from then on, which the start held to the cap of the role it
      // names only where `approve` did not override it. It is held so now, under the run's configuration and lock,
      // and refused to the lead as a start would be (`authorizer_below_class`): nobody is asked, nothing changes.
      below: facts ? authorizerBelowClass(facts, h.authorize, h.lock, to.approve) : undefined,
      diff: digest("request", checked.diff as unknown as Value),
    };
  }

  /**
   * 0.7: why an amendment whose workflow has the bound `bound` under the run's configuration is refused under the run's
   * `asks` limit, or undefined when the run has none or it fits. The limit it would have is the run's, raised to the
   * new envelope's `asks` when the amendment raises that (as `Runtime.decideAmendment` raises it). Its bound under the
   * configuration is held to that limit, as a start's is; and what it adds to the run's own reservation, with the one
   * question the request is, to what is left of the run's `asks` under that limit. The first check decides only the
   * reason the lead is given: the run's own reservation and what it asked are its bound now, so a bound above the limit
   * is a growth that does not fit either. `Runtime.decideAmendment` checks the growth again when the owner approves.
   */
  private async aboveAsks(bound: AttentionCount | undefined, was: Envelope, to: Envelope): Promise<string | undefined> {
    const h = this.h;
    const row = (await h.journal.budget(h.runId))[ASKS];
    if (!row) return undefined;
    const before = (was.budget as { asks?: unknown } | undefined)?.asks;
    const after = (to.budget as { asks?: unknown } | undefined)?.asks;
    const limit = typeof after === "number" && typeof before === "number" && after > before ? Math.max(row.limit, after) : row.limit;
    if (typeof bound !== "number") return `The amended workflow can ask more questions than the bound can count, under the run's configuration, and the run has an asks limit of ${limit}: it is not asked for (spec/attention.md "\`asks\` at run time").`;
    if (bound > limit) return `The amended workflow can ask ${bound} questions under the run's configuration, above the run's asks limit of ${limit}: it is not asked for, as a run with that bound would not start (attention_above_asks).`;
    const now = h.facts ? boundUnder(h.facts, h.authorize) : undefined;
    const grows = typeof now === "number" ? bound - now : bound;
    // What is left under the limit it would have: an approval raises the limit before the reservation moves.
    const left = limit - row.settled - row.reserved;
    if (grows > 0 && grows > left - 1) return `The amended workflow can ask ${grows} more questions than the run's program can now, and the run has ${Math.max(left, 0)} left of its asks, one of which this request would take: it is not asked for (attention_above_asks).`;
    return undefined;
  }

  /**
   * A replay of the lead (N06). The lead's loop is not run again: its result is in the journal, and so is every
   * check and every refused submission, as a tool result. Each sub-program it had admitted is read from the
   * artifact store and run against the journal, in the order they were admitted, and must end as it did.
   */
  async replay(): Promise<void> {
    for (const a of await this.h.journal.admissions(this.h.runId, this.h.plan)) await this.result(a);
  }

  private async admittedAt(step: string): Promise<Admission | undefined> {
    return (await this.h.journal.admissions(this.h.runId, this.h.plan)).find((a) => a.step === step);
  }

  private async answer(step: string, name: string, input: Record<string, unknown>): Promise<Value> {
    const h = this.h;
    const submit = name === SUBMIT_PROGRAM;
    // A resumed run comes back to a step whose sub-program was admitted: it runs on, and is not checked again.
    const earlier = submit ? await this.admittedAt(step) : undefined;
    if (earlier) return this.result(earlier);
    const decided = await h.shared.admitting(async (): Promise<{ answer: Value } | { admitted: Admission; sub: Program }> => {
      const number = (await h.journal.admissions(h.runId, h.plan)).length + 1;
      const base = baseOf(h.parent.module, number, h.parent.language);
      const room = await this.room();
      const told = { number, base, room: { left: room.left, ...(room.time_left_ms !== undefined ? { time_left_ms: room.time_left_ms } : {}), writes_in_flight: room.writes.map(showCap) } };
      const over = overLimit(input["ops"]);
      // 0.7: the check, given no lock, reads std.patterns at the version the package's lock pins, and holds what the
      // sub-program shows each role to the cap of every role the lock binds (E1909; internal for one its role_classes
      // does not name), a question that names no role to the lowest of them, and to internal when a member the lock
      // lists holds no role (the first such member is passed; any of them may answer it).
      const from07 = isProgram07OrLater(h.parent);
      const pin = from07 ? h.lock.libraries?.["std.patterns"]?.version : undefined;
      const unroled = from07 ? memberWithoutRole(h.lock) : undefined;
      const classes = from07 ? { role_classes: roleCaps(h.lock), ...(unroled !== undefined ? { member_without_role: unroled } : {}) } : {};
      const asked: SubprogramInput07 = { parent: h.parent, modules: h.modules, workflow: h.workflow, number, base: String(input["base"]), ops: input["ops"] as SubprogramInput["ops"], lead: h.leadClass, room, ...(pin !== undefined ? { std_patterns: pin } : {}), ...classes };
      const given = over ?? (await h.checker.check(asked, h.checkMs));
      const { ok, diagnostics, admits } = this.reading(given, (checked) => this.checked(checked, { number, step, base: String(input["base"]), submit }));
      if (!submit) return { answer: { ok, ...told, ...listed(diagnostics) } };
      const record = { plan: h.plan, number, step };
      const refuse = async (ds: Value[]): Promise<{ answer: Value }> => {
        // The codes are those of the errors: a warning refuses nothing. The digest is of all the lead was shown.
        const errors = ds.filter((d) => (d as { severity?: Value }).severity === "error");
        await h.journal.programEvent(h.runId, h.fence, "program_refused", { ...record, diagnostics: digest("request", ds), codes: [...new Set(errors.map((d) => String((d as { code?: Value }).code)))].sort() });
        return { answer: { admitted: false, ...told, ...listed(ds), $error: true } };
      };
      await h.journal.programEvent(h.runId, h.fence, "program_submitted", {
        ...record,
        lead: h.lead,
        base: String(input["base"]),
        patch: digest("request", { base: String(input["base"]), ops: input["ops"] as Value }),
        ok,
        // What the lead's patch makes of the module it was given, and what in it a person would have had to approve
        // in a program of their own. Here the envelope's owner approved it beforehand, within the envelope.
        ...(admits?.admission.shape ? { shape: admits.admission.shape } : {}),
        ...(admits ? { hash: admits.admission.hash, governance: admits.governance } : {}),
      });
      if (!admits) return refuse(diagnostics);
      const { sub, admission: a, bytes, runs, labels, below, claim } = admits;
      if (below) {
        return refuse([
          {
            code: "authorizer_below_class",
            severity: "error",
            message: `${authorizerBelowText(below)}: the sub-program is not admitted, as a run that held it would not start (spec/attention.md "Effects and the runtime's configuration").`,
            path: below.path,
            facts: { effect: below.effect, role: below.role, class: below.cap, shown: below.shown },
          },
        ]);
      }
      if (Object.hasOwn(room.left, ASKS) && typeof claim !== "number") {
        return refuse([
          {
            code: "MDT-E1706",
            severity: "error",
            message: `${a.workflow} can ask more questions than the bound can count, under the run's configuration, and the run has ${String(room.left[ASKS])} left of its asks (spec/attention.md "Sub-programs and amendments").`,
            path: `/defs/${a.workflow}`,
            facts: { dimension: ASKS, asked: null, total: "unbounded", left: room.left[ASKS] ?? null },
          },
        ]);
      }
      try {
        const admitted = await h.journal.admitProgram(
          h.runId,
          h.fence,
          a,
          admits.budget,
          digest("request", { kind: "program", request: { plan: a.plan, number, hash: a.hash } }),
          async (tx) => {
            await h.artifacts.put(h.scope, bytes, PROGRAM_MEDIA_TYPE, tx);
            if (runs) await h.artifacts.put(h.scope, runs.bytes, RUNNING_PROGRAM_MEDIA_TYPE, tx);
            if (labels) await h.artifacts.put(h.scope, labels.bytes, ATTENTION_MEDIA_TYPE, tx);
          },
          typeof claim === "number" ? claim : undefined,
        );
        return { admitted, sub };
      } catch (e) {
        // Something reserved what the check saw as left, between the check and the admission.
        if (!(e instanceof Fault) || e.tag !== "BudgetExceeded") throw e;
        const f = isObj(e.args[0] ?? null) ? (e.args[0] as { dimension?: Value; requested?: Value; available?: Value }) : {};
        return refuse([
          {
            code: "MDT-E1706",
            severity: "error",
            message:
              f.dimension === ASKS
                ? `${a.workflow} can ask ${String(f.requested)} questions under the run's configuration, and the run has ${String(f.available)} left of its asks (spec/attention.md "Sub-programs and amendments").`
                : `${a.workflow} asks for ${String(f.requested)} ${String(f.dimension)}, and the envelope has ${String(f.available)} left.`,
            path: `/defs/${a.workflow}/budget`,
            facts: { dimension: f.dimension ?? null, asked: f.requested ?? null, left: f.available ?? null },
          },
        ]);
      }
    });
    return "answer" in decided ? decided.answer : this.result(decided.admitted, decided.sub);
  }

  /**
   * What a lead's sub-program is, as the checker answered: whether it passed, what the lead is told of it and, for a
   * submission that passed, all its admission holds and is decided by.
   */
  private checked(checked: SubprogramCheck | OverLimit | CheckFailed, at: { number: number; step: string; base: string; submit: boolean }) {
    const h = this.h;
    const { number } = at;
    // A check that was stopped, or that failed, is no check: it admits nothing, and the lead is told which.
    // So is one of a sub-program that holds what this runtime does not run in a sub-program yet (0.6): it is refused
    // by name, `check_failed`, and not run. A sub-program that applies a pattern is read as its check gave it to
    // run: its running program, which is held to the hash the check named it by.
    const result: (SubprogramCheck06 & { attention?: AttentionFacts | null }) | undefined = "limit" in checked || "failed" in checked ? undefined : checked;
    const running = result?.ok && result.running ? { program: result.running as unknown as Program, hash: hashProgram(result.running as unknown as Json).program } : undefined;
    const misnamed = running !== undefined && running.hash !== result!.running_hash;
    // A running program is what a sub-program that applies a pattern runs as, and nothing else: one given for a
    // sub-program that applies none would run in place of what the lead wrote.
    const unasked = running !== undefined && !!result?.program && applications(result.program).length === 0;
    const unrun = result?.ok && result.program && !misnamed && !unasked ? subprogramNotRunYet(result.program, h.parent, h.modules, running?.program, h.lock) : [];
    // 0.6: under an envelope with `shapes` the check names the shape the sub-program applies, and only that admits it.
    const parentWf = Object.hasOwn(h.parent.defs, h.workflow) ? h.parent.defs[h.workflow] : undefined;
    const shapes = parentWf?.kind === "workflow" ? shapesOf(parentWf.envelope) : undefined;
    const unshaped = result?.ok && !misnamed && !unasked && !unrun.length ? shapeProblem(shapes, result.shape) : undefined;
    // 0.7: every sub-program of a parent of 0.7 is admitted only with its attention facts: they label its stages and
    // reports (a shape's, through its expansion), tag its waits and give what its admission reserves of the run's
    // `asks`. The checker must give them, of its workflow.
    const labelled = !!(result?.ok && result.program && result.workflow && isProgram07OrLater(h.parent));
    const facts = labelled && factsProblem(result!.attention ?? null, result!.workflow!) === undefined ? result!.attention : undefined;
    const unlabelled = labelled && !facts;
    const stopped =
      "limit" in checked
        ? limitDiagnostic(checked)
        : "failed" in checked
          ? failedDiagnostic(checked)
          : misnamed
            ? failedDiagnostic({ failed: "the running program of the sub-program does not hash to what the checker named it by" })
            : unasked
              ? failedDiagnostic({ failed: "the checker gave a running program for a sub-program that applies no pattern" })
            : unrun.length
              ? notRunDiagnostic(unrun)
              : unshaped !== undefined
                ? failedDiagnostic({ failed: unshaped })
                : unlabelled
                  ? failedDiagnostic({ failed: "the checker gave no attention facts of a sub-program of a parent of 0.7" })
                  : undefined;
    const r = stopped ? undefined : result;
    // The errors come first: they are what the lead must act on, and a long list is cut at its end.
    const diagnostics = stopped ? [stopped] : [...r!.diagnostics.filter((d) => d.severity === "error"), ...r!.diagnostics.filter((d) => d.severity !== "error")].map(forLead);
    const ok = !!r?.ok && !!r.program && !!r.hash && !!r.workflow;
    if (ok && hashProgram(r!.program as unknown as Json).program !== r!.hash) throw new TypeError("the sub-program does not hash to what the checker named it by");
    if (!ok || !at.submit) return { ok, diagnostics };
    const sub = r!.program!;
    const bytes = canonical(sub as unknown as Value);
    const wf = sub.defs[r!.workflow!];
    // What it runs as, when it applies a pattern: stored with it, and named by its admission.
    const runs = running ? { ...running, bytes: canonical(running.program as unknown as Value) } : undefined;
    // 0.7: its attention facts, stored with it and named by its admission, which its run reads and never asks again.
    const labels = facts ? stored(facts) : undefined;
    const admission: Admission = { plan: h.plan, number, step: at.step, command: `${h.plan}/program/${number}`, hash: r!.hash!, base: at.base, artifact: refOf(sha256Of(bytes)), workflow: r!.workflow!, ...(runs ? { running: { hash: runs.hash, artifact: refOf(sha256Of(runs.bytes)) } } : {}), ...(r!.shape ? { shape: { pattern: r!.shape.pattern, module: r!.shape.module } } : {}), ...(labels ? { attention: labels.digest } : {}) };
    // 0.7: a sub-program may hold an effect that asks a person for its authorization: the envelope's `approve E by r`
    // (the parent's, under which it runs), an irreversible action's `owner`, or the run's configuration (N05). E1909
    // held the role its row names to that role's cap; the configuration may hand it to another role where the
    // envelope's `approve` does not name it, which is held so here, as a start holds the run's own
    // (`authorizer_below_class`): the sub-program is refused to the lead, and nothing of it runs.
    const below = facts ? authorizerBelowClass(facts, h.authorize, h.lock, parentWf?.kind === "workflow" ? parentWf.envelope?.approve : undefined) : undefined;
    // 0.7: under a run with an `asks` limit, what the admission reserves of it (spec/attention.md "Sub-programs and
    // amendments"): the sub-program's declared `asks`, else its static total, plus the effect sites
    // the run's configuration hands to a person and its total does not count. One whose count is unbounded fits in
    // no room (E1706, dimension `asks`); one that does not fit what is left is refused by the admission below.
    const claim = facts ? counted(reservationOf(facts, h.authorize)) : undefined;
    const budget = wf?.kind === "workflow" ? wf.budget : undefined;
    if (!Object.values(costDims(budget)).every(Number.isFinite)) throw new TypeError("the budget holds what is no amount");
    const governance = [...new Set(governanceChanges(skeleton(h.parent.module, number, h.parent.language), r!.program!, { ...h.modules, [h.parent.module]: h.parent }).map((c) => c.kind))].sort();
    return { ok, diagnostics, admits: { sub, admission, bytes, runs, labels, below, claim, budget, governance } };
  }

  /** What is left of the envelope now (spec/envelope.md "Containment"). */
  private async room(): Promise<Room> {
    const h = this.h;
    const left = Object.fromEntries(Object.entries(await h.journal.budget(h.runId)).map(([dim, b]) => [dim, b.limit - b.settled - b.reserved]));
    const programs = (await programsInFlight(h)).flatMap((p) => p.writes);
    return { left, ...(h.deadline !== undefined ? { time_left_ms: h.deadline - h.now() } : {}), writes: [...h.shared.writesBeside(h.plan), ...programs] };
  }

  /**
   * Runs an admitted sub-program to its end, or finds how it ended, and says it as the lead is told. A fault of
   * the sub-program is its result: the lead is told, and may plan again. Anything else that stops it stops the
   * lead's step where it is.
   */
  private async result(a: Admission, sub?: Program): Promise<Value> {
    const h = this.h;
    const row = await h.journal.command(h.runId, a.command);
    const next = { number: a.number + 1, base: baseOf(h.parent.module, a.number + 1, h.parent.language) };
    const told = (o: { ok: Value } | { error: Value }): Value => ({ admitted: true, number: a.number, hash: a.hash, ...("ok" in o ? { result: o.ok } : { error: o.error, $error: true }), next });
    const ended = row && (row.state === "succeeded" || row.state === "failed") ? (row.state === "succeeded" ? { ok: row.result } : { error: faultValue(row.error) }) : undefined;
    // A replay runs it against the journal even when the journal says how it ended, and holds the two to each other.
    if (ended && !h.replay) return told(ended);
    sub ??= await loadProgram(h, a);
    // What it runs as, when it applies a pattern: what was stored at its admission, and never an expansion made again.
    const running = a.running ? await loadRunning(h, a, a.running) : undefined;
    // 0.7: its attention facts, as stored at its admission (`facts_mismatch` when they are missing or another).
    const attention = a.attention !== undefined ? await readFacts(h.artifacts, h.scope, a.attention, `Sub-program ${a.number} of ${a.plan}'s admission`) : undefined;
    // 0.7: that it starts, once (never in a replay, which writes nothing); its end is written with its command's.
    const is07 = isProgram07OrLater(h.parent);
    if (is07 && !h.replay) await h.journal.programStarted(h.runId, h.fence, { plan: a.plan, number: a.number, command: a.command, workflow: a.workflow, ...(a.shape ? { shape: a.shape } : {}), class: h.leadClass });
    let outcome: { ok: Value } | { error: { tag: string; args: Value[] } };
    try {
      outcome = { ok: await h.run(a, sub, running, attention) };
    } catch (e) {
      // A fault is how the sub-program ended, a budget that ran out among them: what runs inside it is paid from
      // its own reservation and never from the run's (N02). Anything else stops the lead's step where it is.
      if (!(e instanceof Fault)) throw e;
      outcome = { error: { tag: e.tag, args: e.args } };
    }
    const now = "ok" in outcome ? { ok: outcome.ok } : { error: new Fault(outcome.error.tag, outcome.error.args).value() };
    if (h.replay) {
      if (ended && canonical(ended as unknown as Value) !== canonical(now as unknown as Value)) {
        throw new Violation("nondeterministic_replay", `Sub-program ${a.number} of ${a.plan} ended differently in the replay than the journal recorded.`);
      }
      return told(now);
    }
    await h.journal.closeProgram(h.runId, h.fence, a.command, "ok" in outcome ? outcome : { error: outcome.error }, is07 ? { plan: a.plan, number: a.number } : undefined);
    return told(now);
  }
}

// ── the sub-programs in flight ──────────────────────────────────────────

/** What reads a run's sub-programs: its journal and artifact store, and its program as packaged, which they are linked against. */
export interface ProgramReader {
  journal: Journal;
  runId: string;
  artifacts: ArtifactStore;
  scope: ArtifactScope;
  parent: Program;
  modules: Modules;
  /** The package's lock: for a parent of 0.7, the version of std.patterns a sub-program is linked with (`linkedSubprogram`). */
  lock?: Lock;
}

/** A sub-program in flight, and the write capabilities its workflow holds while it runs. */
export interface ProgramInFlight {
  admission: Admission;
  writes: CapVal[];
}

/**
 * The sub-programs of the run in flight (C5 across the run), in the order they were admitted. A sub-program that was
 * admitted and has not ended holds its writes, whether it runs now or waits, for a person or for the run to be
 * resumed. The journal says which those are, so no order of events hides one.
 */
export async function programsInFlight(r: ProgramReader): Promise<ProgramInFlight[]> {
  const out: ProgramInFlight[] = [];
  for (const a of await r.journal.inFlight(r.runId)) {
    const defs = linkedSubprogram(await loadProgram(r, a), r.parent, r.modules, r.lock).defs;
    const wf = Object.hasOwn(defs, a.workflow) ? defs[a.workflow] : undefined;
    out.push({ admission: a, writes: wf?.kind === "workflow" ? wf.caps.flatMap((c) => capsOf(defs, c)).filter((c) => c.write) : [] });
  }
  return out;
}

/** An admitted sub-program's IR, from the artifact store, held to the hash it was admitted with (INV-02). */
async function loadProgram(r: Pick<ProgramReader, "artifacts" | "scope">, a: Admission): Promise<Program> {
  const sub = JSON.parse(await r.artifacts.text(r.scope, a.artifact)) as Program;
  const hash = hashProgram(sub as unknown as Json).program;
  if (hash !== a.hash) throw new Violation("program_hash_mismatch", `Sub-program ${a.number} of ${a.plan} was admitted as ${a.hash}, and what is stored hashes to ${hash}.`);
  return sub;
}

/**
 * The running program of an admitted sub-program that applies a pattern (0.6), from the artifact store, held to the
 * hash its admission names it by. One that is missing, or is another, is not run: `expansion_mismatch`, as for a
 * run's own.
 */
async function loadRunning(r: Pick<ProgramReader, "artifacts" | "scope">, a: Admission, named: { hash: string; artifact: string }): Promise<Program> {
  const refusal = (what: string): Violation =>
    new Violation("expansion_mismatch", `Sub-program ${a.number} of ${a.plan} was admitted to run as ${named.hash}, and ${what}: a sub-program runs the running program stored at its admission, and no other (spec/library.md).`);
  let text: string;
  try {
    text = await r.artifacts.text(r.scope, named.artifact);
  } catch (e) {
    if (!(e instanceof Violation)) throw e;
    throw refusal(e.code === "artifact_not_found" ? "none is stored with the run" : "the bytes stored are not the ones stored then");
  }
  let running: Program;
  try {
    running = JSON.parse(text) as Program;
  } catch {
    throw refusal("what is stored does not read");
  }
  const hash = hashProgram(running as unknown as Json).program;
  if (hash !== named.hash) throw refusal(`what is stored hashes to ${hash}`);
  return running;
}

/** The count of questions a checker's facts gave, when it is one. */
function counted(n: AttentionCount | undefined): AttentionCount | undefined {
  if (n === undefined || n === "unbounded" || (Number.isInteger(n) && n >= 0)) return n;
  throw new TypeError("a count of questions is no count");
}

/** A diagnostic as a lead is shown it: what it is, where, and the facts to act on. */
function forLead(d: Diagnostic): Value {
  return { code: d.code, severity: d.severity, message: d.message, ...(d.at.path !== undefined ? { path: d.at.path } : {}), ...(d.facts ? { facts: d.facts as unknown as Value } : {}) };
}

function listed(ds: Value[]): { diagnostics: Value[]; more?: number } {
  return ds.length > MAX_DIAGNOSTICS ? { diagnostics: ds.slice(0, MAX_DIAGNOSTICS), more: ds.length - MAX_DIAGNOSTICS } : { diagnostics: ds };
}

/** A recorded answer as the model is shown it. `$error` marks an answer that is an error to the model. */
function shown(v: Value): Answer {
  if (!isObj(v)) return { content: canonical(v) };
  const { $error, ...rest } = v;
  return { content: canonical(rest), ...($error === true ? { is_error: true } : {}) };
}

/** A recorded fault, `{ tag, args }`, as the value a program sees. */
function faultValue(e: Value): Value {
  const f = isObj(e) ? e : {};
  return new Fault(String(f["tag"] ?? "SkillFailed"), Array.isArray(f["args"]) ? f["args"] : []).value();
}
