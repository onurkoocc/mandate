// The facade: every door-backed function (doors.ts) with its name and its signature (lang/api.ts, which gives the
// signatures and nothing else here), answered by the door of the Rust compiler's module (wasm/call.ts). The
// signatures are those of the TypeScript reference compiler, retired at the tag `ts-reference-final`; the stored
// outputs it wrote (vectors/README.md) hold the Rust to what it gave.
//
// Its arguments become the door's input, one member a parameter, by the parameter's name: an argument that is
// undefined is left out (the door then takes the parameter's default), a Set is sent as an array and a Map as an
// object, as the door contract writes them. The door's output becomes what the signature returns: a Map where it
// returns a Map (a span table), a Set where a Set, undefined where it returns undefined, members in the order the
// door writes them. test/facade-shape.test.ts holds these conversions.
//
// A door that refuses its input (`bad_input`) stands for the function throwing on it: the function throws an Error
// with the door's message, which a caller may read (`checkSubprogram` and `checkAmendment` on a workflow with no
// envelope, whose message a sub-program's `check_failed` carries). Every other failure is a CompilerFailure
// (wasm/errors.ts), never an answer.
//
// What the request cannot carry is a CompilerFailure too (`unrepresentable`), and is never changed to fit, but in
// one place: a document given to `toMarkdown` or `toHtml` can hold text a model wrote, and a lone UTF-16 surrogate
// in it, which a request cannot hold, is sent as U+FFFD (the TypeScript reference wrote it through as it is). That
// is the one difference of the rendering functions, named in vectors/README.md ("A lone UTF-16 surrogate in a
// document").

import type * as api from "./lang/api.js";
import type { CodeTable } from "./lang/types.js";
import { DOOR_BACKED, type DoorBacked } from "./doors.js";
import { toWellFormed } from "./text.js";
import { rustCall } from "./wasm/call.js";
import { DoorRefusal } from "./wasm/errors.js";

type Output = (out: unknown, args: unknown[]) => unknown;
type Argument = (v: unknown) => unknown;

/** A function of the facade that asks `name`'s door: arguments by parameter, `prepare` per parameter, `output` after. */
function door<F>(name: DoorBacked, o: { prepare?: Record<string, Argument>; output?: Output } = {}): F {
  const { door: d, params } = DOOR_BACKED[name];
  const f = (...args: unknown[]): unknown => {
    const input: Record<string, unknown> = {};
    params.forEach((p, i) => {
      const v = args[i];
      if (v !== undefined) input[p] = o.prepare?.[p] ? o.prepare[p](v) : v;
    });
    let out: unknown;
    try {
      out = rustCall(d, input);
    } catch (e) {
      if (e instanceof DoorRefusal) throw new Error(e.detail);
      throw e;
    }
    return o.output ? o.output(out, args) : out;
  };
  Object.defineProperty(f, "name", { value: name });
  return f as F;
}

/** A Set or another iterable as the array the door takes. */
const asArray: Argument = (v) => (v instanceof Set || (typeof v === "object" && v !== null && !Array.isArray(v) && Symbol.iterator in v) ? [...(v as Iterable<unknown>)] : v);
/** A Map as the object the door takes, its entries in order. */
const asObject: Argument = (v) => (v instanceof Map ? Object.fromEntries(v) : v);
/** An object of the door's output as the Map the signature returns, in the order of its members. */
const asMap = (v: unknown): Map<string, unknown> => new Map(Object.entries((v ?? {}) as Record<string, unknown>));
/** The door's `null` for what the signature returns as undefined. */
const orUndefined: Output = (v) => (v === null ? undefined : v);
/** A result whose `spans` is a span table. */
const withSpans: Output = (v) => {
  const r = v as { spans?: unknown };
  return { ...r, spans: asMap(r.spans) };
};

/** Every string of a document well-formed: a lone surrogate as U+FFFD. Nothing else changes. */
export function wellFormed(v: unknown): unknown {
  if (typeof v === "string") return toWellFormed(v);
  if (Array.isArray(v)) return v.map(wellFormed);
  if (v && typeof v === "object" && Object.getPrototypeOf(v) === Object.prototype) return Object.fromEntries(Object.entries(v).map(([k, x]) => [toWellFormed(k), wellFormed(x)]));
  return v;
}

export const load = door<typeof api.load>("load", { output: withSpans });
export const check = door<typeof api.check>("check", { output: withSpans });
export const loadModules = door<typeof api.loadModules>("loadModules");
export const parseStrictJson = door<typeof api.parseStrictJson>("parseStrictJson", {
  output: (v) => {
    const r = v as { ok: boolean; value?: { value: unknown; spans: unknown } };
    return r.ok && r.value ? { ...r, value: { ...r.value, spans: asMap(r.value.spans) } } : r;
  },
});
export const canonicalize = door<typeof api.canonicalize>("canonicalize");
export const hashProgram = door<typeof api.hashProgram>("hashProgram");
export const packageHash = door<typeof api.packageHash>("packageHash");
export const domainHash = door<typeof api.domainHash>("domainHash");
export const printProgram = door<typeof api.printProgram>("printProgram");
export const link = door<typeof api.link>("link");
export const linkedProgram = door<typeof api.linkedProgram>("linkedProgram");
export const references = door<typeof api.references>("references", { output: (v) => new Set(v as string[]) });
export const rolesNamed = door<typeof api.rolesNamed>("rolesNamed");
export const programRef = door<typeof api.programRef>("programRef");
export const leadClasses = door<typeof api.leadClasses>("leadClasses");
export const workflowBounds = door<typeof api.workflowBounds>("workflowBounds");
export const capsOf = door<typeof api.capsOf>("capsOf", { prepare: { within: asArray } });
export const showCap = door<typeof api.showCap>("showCap");
export const governanceFiles = door<typeof api.governanceFiles>("governanceFiles", { prepare: { files: asArray } });
export const skeleton = door<typeof api.skeleton>("skeleton");
export const subprogramLinked = door<typeof api.subprogramLinked>("subprogramLinked");
export const validateLock = door<typeof api.validateLock>("validateLock");
export const roleLockChecks = door<typeof api.roleLockChecks>("roleLockChecks", { prepare: { spans: asObject } });
export const sandboxLockChecks = door<typeof api.sandboxLockChecks>("sandboxLockChecks");
export const bindingChecks = door<typeof api.bindingChecks>("bindingChecks", { prepare: { spans: asObject } });
export const modelTiers = door<typeof api.modelTiers>("modelTiers", { output: (v) => new Set(v as string[]) });
export const packagedLock = door<typeof api.packagedLock>("packagedLock");
export const agentModels = door<typeof api.agentModels>("agentModels");
export const sandboxRequirements = door<typeof api.sandboxRequirements>("sandboxRequirements");
export const requirementFor = door<typeof api.requirementFor>("requirementFor");
export const denialDiagnostics = door<typeof api.denialDiagnostics>("denialDiagnostics", {
  // A report with no `program`: the reference's E0104 has `report: undefined` in its facts, which the door leaves out.
  output: (v, [, report]) => {
    const ds = v as Array<{ code?: string; facts?: Record<string, unknown> }>;
    const r = report as { program?: unknown } | null | undefined;
    const one = ds.length === 1 ? ds[0] : undefined;
    if (r && typeof r === "object" && r.program === undefined && one?.code === "MDT-E0104" && one.facts && !("report" in one.facts)) one.facts = { report: undefined, ...one.facts };
    return ds;
  },
});
export const applyPatch = door<typeof api.applyPatch>("applyPatch");
export const checkPatch = door<typeof api.checkPatch>("checkPatch");
export const checkSubprogram = door<typeof api.checkSubprogram>("checkSubprogram");
export const checkAmendment = door<typeof api.checkAmendment>("checkAmendment");
export const semanticDiff = door<typeof api.semanticDiff>("semanticDiff");
export const governanceChanges = door<typeof api.governanceChanges>("governanceChanges");
export const envelopeChanges = door<typeof api.envelopeChanges>("envelopeChanges");
export const grant = door<typeof api.grant>("grant");
export const narrow = door<typeof api.narrow>("narrow");
export const mapScopes = door<typeof api.mapScopes>("mapScopes");
export const inFlightOverlap = door<typeof api.inFlightOverlap>("inFlightOverlap");
export const architecture = door<typeof api.architecture>("architecture");
export const architectureBlocks = door<typeof api.architectureBlocks>("architectureBlocks");
export const authority = door<typeof api.authority>("authority");
export const authorityBlocks = door<typeof api.authorityBlocks>("authorityBlocks");
export const cost = door<typeof api.cost>("cost");
export const programDoc = door<typeof api.programDoc>("programDoc");
export const diffDoc = door<typeof api.diffDoc>("diffDoc");
export const envelopeWorkflows = door<typeof api.envelopeWorkflows>("envelopeWorkflows");
export const card = door<typeof api.card>("card", { output: orUndefined });
export const cardDoc = door<typeof api.cardDoc>("cardDoc", { output: orUndefined });
export const acsTarget = door<typeof api.acsTarget>("acsTarget");
export const toMarkdown = door<typeof api.toMarkdown>("toMarkdown", { prepare: { doc: wellFormed } });
export const toHtml = door<typeof api.toHtml>("toHtml", { prepare: { doc: wellFormed } });

/**
 * CODES: the module's table of codes (the door `codes`), which explains every code the Rust gives, those it has from
 * language 0.6 on included; read when it is first looked into, and kept.
 */
export function rustCodes(): CodeTable {
  let table: Record<string, unknown> | undefined;
  const rows = (): Record<string, unknown> => (table ??= rustCall("codes", {}) as Record<string, unknown>);
  return new Proxy({} as CodeTable, {
    get: (_t, k) => (typeof k === "string" && Object.hasOwn(rows(), k) ? rows()[k] : undefined),
    has: (_t, k) => typeof k === "string" && Object.hasOwn(rows(), k),
    ownKeys: () => Reflect.ownKeys(rows()),
    getOwnPropertyDescriptor: (_t, k) => {
      const d = Reflect.getOwnPropertyDescriptor(rows(), k);
      return d ? { ...d, configurable: true } : undefined;
    },
  });
}
