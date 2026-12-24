// The calls test/facade-shape.test.ts gives every door-backed function: every recorded call of the two crates' doors
// (crates/*/tests/json_doors/inputs.json), every case of the run-time authority decisions (vectors/authority/
// cases.json), and every program of fixtures/ and of the compile cases of conformance/, with what each is read with
// (its modules, its lock), through each function that takes a program, its parts, its lock, its views and its
// documents. These are the inputs test/roundtrip.test.ts compared the facade with the TypeScript reference compiler
// on, until the reference was retired (tag `ts-reference-final`).
//
// What a call gives is kept as its shape (`shape`): the value as a caller can tell it apart, a Map from an object, a
// Set from an array, a member that is undefined from one that is not there, members in their order; or what it threw.

import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { DOOR_BACKED, type DoorBacked } from "../src/doors.js";
import { atLeast, LANGUAGE_08, type LanguageVersion } from "../src/library.js";
import { CompilerFailure } from "../src/wasm/errors.js";
import { argumentsOf, callsOf, CRATES, doorsOf } from "./calls.js";
import { repoRoot } from "./tree.js";

export type Fn = (...a: unknown[]) => unknown;

/** What the calls of one function gave: how many answered, how many threw, and the SHA-256 of their shapes in order. */
export interface Seen {
  answered: number;
  threw: number;
  sha256: string;
}

/** A value as a caller can tell it apart, as text. Numbers as `===` sees them (0 and -0 the same). */
export function shape(v: unknown): string {
  if (v === undefined) return "undefined";
  if (v === null || typeof v === "boolean") return String(v);
  if (typeof v === "number") return Object.is(v, -0) ? "0" : String(v);
  if (typeof v === "string") return JSON.stringify(v);
  if (typeof v === "bigint") return `${v}n`;
  if (Array.isArray(v)) return `[${v.map(shape).join(",")}]`;
  if (v instanceof Map) return `Map{${[...v].map(([k, x]) => `${shape(k)}=>${shape(x)}`).join(",")}}`;
  if (v instanceof Set) return `Set[${[...v].map(shape).join(",")}]`;
  if (typeof v === "object") {
    const p = Object.getPrototypeOf(v) as unknown;
    const name = p === Object.prototype || p === null ? "" : ((v as { constructor?: { name?: string } }).constructor?.name ?? "?");
    const o = v as Record<string, unknown>;
    return `${name}{${Object.keys(o).map((k) => `${JSON.stringify(k)}:${shape(o[k])}`).join(",")}}`;
  }
  return typeof v;
}

const read = (p: string): string => readFileSync(join(repoRoot, p), "utf8");

/** conformance/ as it was before the cases of 0.1 to 0.7 were written in 0.8. */
const BEFORE_08 = join("history", "pre-0.8", "conformance");

/** The cases of text that does not read: of no version, so not in that copy, and unchanged in conformance/. */
const OF_NO_VERSION = ["E0108", "S02b", "S11j"];

/** A program's source with what it is read with. */
interface Source {
  label: string;
  text: string;
  kind: "mdt" | "json";
  modules: Record<string, unknown>;
  lock?: Record<string, unknown>;
}

type Program = { language: string; module: string; defs: Record<string, { kind: string; caps?: unknown[]; envelope?: unknown }>; uses?: Array<{ module: string }> };

/** Every call of every door-backed function of `f`, in a fixed order: per function, its tally, and the failures of the module. */
export function runCalls(f: Record<string, Fn>): { seen: Record<string, Seen>; failures: string[]; shapes: Map<string, string[]> } {
  const hashes = new Map(Object.keys(DOOR_BACKED).map((n) => [n, createHash("sha256")]));
  const counts: Record<string, { answered: number; threw: number }> = Object.fromEntries(Object.keys(DOOR_BACKED).map((n) => [n, { answered: 0, threw: 0 }]));
  const shapes = new Map<string, string[]>(Object.keys(DOOR_BACKED).map((n) => [n, []]));
  const failures: string[] = [];

  /** One call of `fn`: its shape kept, its value given (undefined when it threw). */
  const call = (label: string, fn: DoorBacked, args: unknown[]): unknown => {
    let text: string;
    let value: unknown;
    try {
      value = f[fn]!(...structuredClone(args));
      text = shape(value);
      counts[fn]!.answered++;
    } catch (e) {
      if (e instanceof CompilerFailure) {
        failures.push(`${label}: ${fn}: ${e.message}`);
        return undefined;
      }
      text = `throws ${e instanceof Error ? `${e.constructor.name}: ${e.message}` : shape(e)}`;
      counts[fn]!.threw++;
    }
    hashes.get(fn)!.update(`${text}\n`, "utf8");
    shapes.get(fn)!.push(`${label}\t${text}`);
    return value;
  };

  /** The programs of fixtures/ (each with the modules of its directory and its lock). */
  const fixtures = (): Source[] => {
    const out: Source[] = [];
    const dirs = ["fixtures/boundary", "fixtures/envelope", "fixtures/fixbug", "fixtures/fixbug-target", "fixtures/library", "fixtures/attention", "fixtures/system", "fixtures/syntax"];
    for (const dir of dirs) {
      const files = readdirSync(join(repoRoot, dir))
        .filter((x) => x.endsWith(".mdt") || x.endsWith(".ir.json"))
        .sort();
      // The modules a program of the directory may import: the others, loaded.
      const { modules } = f["loadModules"]!(files.map((x) => ({ file: x, text: read(`${dir}/${x}`), kind: x.endsWith(".json") ? ("json" as const) : ("mdt" as const) }))) as { modules: Record<string, unknown> };
      for (const x of files) {
        const own = join(dir, `${basename(x).replace(/\.(mdt|ir\.json)$/, "")}.lock.json`);
        const shared = join(dir, "mandate.lock.json");
        const lockFile = existsSync(join(repoRoot, own)) ? own : existsSync(join(repoRoot, shared)) ? shared : undefined;
        const lock = lockFile ? (JSON.parse(read(lockFile)) as Record<string, unknown>) : undefined;
        out.push({ label: `${dir}/${x}`, text: read(`${dir}/${x}`), kind: x.endsWith(".json") ? "json" : "mdt", modules, ...(lock ? { lock } : {}) });
      }
    }
    return out;
  };

  /**
   * The programs of the compile cases of conformance/ as they were when the record was made (history/pre-0.8: the
   * cases of 0.1 to 0.7 are now written in 0.8), with their modules and lock. A case whose `language` is 0.8 or later
   * is left out (the program's header is not looked at): the facade's record is of the cases that were there when it
   * was recorded, and a case that adds 0.8 behaviour does not change it. An unknown version is in no order of
   * `atLeast`, so a case of one (S02a, `mandate/0.9`) stays in.
   */
  const cases = (): Source[] => {
    const out: Source[] = [];
    for (const id of [...readdirSync(join(repoRoot, BEFORE_08)), ...OF_NO_VERSION].sort()) {
      const file = join(OF_NO_VERSION.includes(id) ? "conformance" : BEFORE_08, id, "case.json");
      if (!existsSync(join(repoRoot, file))) continue;
      const c = JSON.parse(read(file)) as { kind: string; language?: string; input?: { file?: string; text?: string; kind: "mdt" | "json" }; modules?: string[]; lock?: string | null };
      if (c.kind !== "compile" || !c.input) continue;
      if (c.language !== undefined && atLeast(c.language as LanguageVersion, LANGUAGE_08)) continue;
      const dir = dirname(file);
      const text = c.input.text ?? read(join(dir, c.input.file!));
      const { modules } = f["loadModules"]!((c.modules ?? []).map((m) => ({ file: m, text: read(join(dir, m)), kind: m.endsWith(".json") ? ("json" as const) : ("mdt" as const) }))) as { modules: Record<string, unknown> };
      const lock = c.lock ? (JSON.parse(read(join(dir, c.lock))) as Record<string, unknown>) : undefined;
      out.push({ label: `conformance/${id}`, text, kind: c.input.kind, modules, ...(lock ? { lock } : {}) });
    }
    return out;
  };

  /** Every function that takes a program, its parts, its lock or what is made of them, on one program. */
  const program = (s: Source): void => {
    const opts = { modules: s.modules, ...(s.lock ? { lock: s.lock } : {}) };
    call(s.label, "load", [s.text, s.kind]);
    const r = call(s.label, "check", [s.text, s.kind, opts]) as { ok: boolean; program?: Program; hashes?: { program: string } } | undefined;
    call(s.label, "check", [s.text, s.kind]);
    if (!r?.ok || !r.program) return;
    const p = r.program;
    const used = Object.fromEntries(Object.entries(s.modules).filter(([m]) => (p.uses ?? []).some((u) => u.module === m)));
    const lock = s.lock;
    const shown: Record<string, unknown> = {};
    for (const fn of ["hashProgram", "printProgram", "canonicalize", "programRef", "leadClasses", "modelTiers", "envelopeWorkflows", "architecture", "authority"] as const) shown[fn] = call(s.label, fn, [p]);
    call(s.label, "rolesNamed", [p.defs]);
    const linked = call(s.label, "link", [p, used]) as { defs: Record<string, unknown> } | undefined;
    call(s.label, "linkedProgram", [p, used]);
    call(s.label, "cost", [p, lock]);
    call(s.label, "sandboxRequirements", [p, used, lock]);
    call(s.label, "acsTarget", [p, used, lock]);
    const doc = call(s.label, "programDoc", [p, lock, used]);
    call(s.label, "toMarkdown", [doc]);
    call(s.label, "toHtml", [doc]);
    if (shown["architecture"] !== undefined) call(s.label, "architectureBlocks", [shown["architecture"]]);
    if (shown["authority"] !== undefined) call(s.label, "authorityBlocks", [shown["authority"]]);
    call(s.label, "semanticDiff", [p, p, lock ? { before: lock, after: lock } : undefined]);
    const diff = call(s.label, "diffDoc", [p, p]);
    call(s.label, "toMarkdown", [diff]);
    call(s.label, "governanceChanges", [p, p, used]);
    const hash = r.hashes!.program;
    call(s.label, "applyPatch", [p, hash, [], used]);
    call(s.label, "checkPatch", [p, hash, [], used]);
    call(s.label, "checkPatch", [p, "sha256:stale", [], used]);
    call(s.label, "skeleton", [p.module, 1, p.language]);
    call(s.label, "parseStrictJson", [shown["canonicalize"]]);
    call(s.label, "loadModules", [[{ file: s.label, text: s.text, kind: s.kind }]]);
    call(s.label, "denialDiagnostics", [p, { format: "mandate/sandbox-denials/0.1", denials: [] }]);
    call(s.label, "domainHash", ["program", p]);
    if (lock) {
      const packaged = call(s.label, "packagedLock", [lock]);
      call(s.label, "packageHash", [hash, packaged]);
      call(s.label, "validateLock", [lock]);
      call(s.label, "sandboxLockChecks", [p, lock]);
      call(s.label, "bindingChecks", [p, lock]);
      if (linked) call(s.label, "roleLockChecks", [p, linked, { lock: "mandate/lock/0.5", ...lock }]);
    }
    for (const [name, d] of Object.entries(p.defs)) {
      call(`${s.label} ${name}`, "references", [d]);
      if (d.kind === "workflow") {
        call(`${s.label} ${name}`, "workflowBounds", [d]);
        call(`${s.label} ${name}`, "envelopeChanges", [p, p, name, used]);
        if (d.envelope) {
          call(`${s.label} ${name}`, "card", [p, name, opts]);
          const card = call(`${s.label} ${name}`, "cardDoc", [p, name, { ...(lock ? { lock } : {}), modules: used }]);
          call(`${s.label} ${name}`, "toHtml", [card]);
        }
      }
      if (d.kind === "agent") {
        call(`${s.label} ${name}`, "agentModels", [p, d]);
        for (const c of d.caps ?? []) {
          const caps = call(`${s.label} ${name}`, "capsOf", [linked?.defs ?? p.defs, c, { language: p.language }]) as unknown[] | undefined;
          for (const v of caps ?? []) call(`${s.label} ${name}`, "showCap", [v]);
          if (caps) call(`${s.label} ${name}`, "requirementFor", [{ agent: name, def: "sha256:def" }, caps, 60_000, { language: p.language, ...(lock ? { lock } : {}) }]);
        }
      }
    }
  };

  // Every recorded call of the doors.
  for (const crate of CRATES) {
    const doors = new Map(doorsOf(crate).map((d) => [d.name, d]));
    for (const c of callsOf(crate)) {
      const d = doors.get(c.door)!;
      if (d.ts) call(c.name, d.ts as DoorBacked, argumentsOf(d, c.input));
    }
  }
  // Every case of the run-time authority decisions.
  const authority = JSON.parse(read("vectors/authority/cases.json")) as { cases: Array<{ fn: DoorBacked; input: unknown }> };
  authority.cases.forEach((c, i) => call(`vectors/authority/cases.json ${i}`, c.fn, [c.input]));
  // Every program of fixtures/ and of the compile cases of conformance/.
  for (const s of [...fixtures(), ...cases()]) program(s);
  // Two versions of one program: a diff with something in it.
  const before = (f["check"]!(read("fixtures/fixbug/fixbug.mdt"), "mdt") as { program: Program }).program;
  const after = (f["check"]!(read("fixtures/fixbug-target/fixbug.mdt"), "mdt") as { program: Program }).program;
  for (const fn of ["semanticDiff", "diffDoc", "governanceChanges"] as const) call("fixbug to fixbug-target", fn, [before, after]);
  call("fixbug to fixbug-target", "governanceFiles", [new Set(["CODEOWNERS", "src/a.ts", ".github/workflows/ci.yml", "mandate.lock.json"]), ["docs/**"]]);

  const seen = Object.fromEntries(Object.keys(DOOR_BACKED).map((n) => [n, { ...counts[n]!, sha256: `sha256:${hashes.get(n)!.digest("hex")}` }]));
  return { seen, failures, shapes };
}
