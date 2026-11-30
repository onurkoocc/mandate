// The compiled corpus in vectors/corpus/ (vectors/README.md, "corpus/"): the calls the TypeScript reference compiler's
// tests made to its front doors, with their inputs and results, which the Rust compiler makes again and matches
// (crates/mandate-testkit/tests/corpus.rs). The reference wrote it and checked it against its own suite until it was
// retired at the tag `ts-reference-final`; the corpus is frozen since. What stays checked here, as the reference's
// test/corpus.test.ts checked it: every file is within the Rust reader's limits and holds no credential-shaped
// string, and every code of the reference's table occurs in some stored result, but those no front door can give.

import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { parseStrictJson } from "../src/index.js";
import { isWellFormed } from "../src/text.js";
import { REFERENCE_CODES } from "./rust-only.js";
import { repoRoot } from "./tree.js";

type Obj = Record<string, unknown>;

const DIR = "vectors/corpus/";
/** The owner's limit for the corpus as a whole. */
const TOTAL_LIMIT = 3 * 1024 * 1024;

/**
 * The codes of the reference's table that no input of a front door can give, and why. Every other code must occur in
 * a stored result of the corpus or of vectors/diagnostics/.
 */
const NOT_REACHABLE: Record<string, string> = {
  "MDT-E0902":
    "Raised only by the runtime (runtime/src/sandbox.ts, runtime/src/loop.ts, runtime/src/mxc.ts) when a sandbox host cannot enforce an agent's requirement: it is a fact of the host a run starts on, and no front door of the compiler gives it.",
};

/** Credential-shaped strings, which the repository's secret scanner refuses in a commit. */
const SECRET_SHAPES: RegExp[] = [/\bsk-[A-Za-z0-9_-]{16,}/, /\bgh[pousr]_[A-Za-z0-9]{20,}/, /\bAKIA[0-9A-Z]{16}\b/, /-{5}BEGIN [A-Z ]*PRIVATE KEY-{5}/, /\bxox[abprs]-[A-Za-z0-9-]{10,}/, /\bey[A-Za-z0-9_-]{10,}\.ey[A-Za-z0-9_-]{10,}\./];

const utf16 = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);
const read = (p: string): string => readFileSync(repoRoot + p, "utf8");

function walk(v: unknown, f: (v: unknown) => void): void {
  f(v);
  if (Array.isArray(v)) v.forEach((x) => walk(x, f));
  else if (v && typeof v === "object") for (const [k, x] of Object.entries(v)) (f(k), walk(x, f));
}

const some = (v: unknown, p: (v: unknown) => boolean): boolean => {
  let found = false;
  walk(v, (x) => (found ||= p(x)));
  return found;
};

const otherNumber = (x: unknown): boolean => typeof x === "number" && !Number.isSafeInteger(x);
const loneSurrogate = (x: unknown): boolean => typeof x === "string" && !isWellFormed(x);
const secretShaped = (x: unknown): boolean => typeof x === "string" && SECRET_SHAPES.some((r) => r.test(x));

/** Every diagnostic in a value: an object with a `code` of the table's form and a `severity`. */
function diagnosticsIn(v: unknown): Array<{ code: string }> {
  const out: Array<{ code: string }> = [];
  walk(v, (x) => {
    if (x && typeof x === "object" && !Array.isArray(x) && typeof (x as Obj)["code"] === "string" && /^MDT-[EW]\d{4}$/.test((x as Obj)["code"] as string) && typeof (x as Obj)["severity"] === "string") out.push(x as { code: string });
  });
  return out;
}

/** Every code that some stored result of vectors/diagnostics/ holds. */
function diagnosticVectorCodes(): Set<string> {
  const out = new Set<string>();
  const dir = "vectors/diagnostics/";
  for (const f of readdirSync(repoRoot + dir).sort(utf16)) {
    if (f === "summary.json") continue;
    const v = JSON.parse(read(dir + f)) as { cases?: Obj[]; programs?: Obj[] };
    // A result is a value, or (a vector's `text`, a program's `texts`) the exact text of one.
    const results = [...(v.cases ?? []).map((c) => (typeof c["text"] === "string" ? JSON.parse(c["text"]) : c["result"])), ...(v.programs ?? []).flatMap((p) => [...Object.values(p["results"] as Obj), ...Object.values(p["texts"] as Obj).map((t) => JSON.parse(t as string))])];
    for (const d of diagnosticsIn(results)) out.add(d.code);
  }
  return out;
}

describe("the compiled corpus", () => {
  const texts = new Map(
    readdirSync(repoRoot + DIR)
      .map((f) => DIR + f)
      .sort(utf16)
      .map((f) => [f, read(f)]),
  );
  const entries: Array<{ result?: unknown; result_text?: string }> = [];
  for (const [f, t] of texts) if (f.startsWith(`${DIR}entries-`)) entries.push(...((JSON.parse(t) as Obj)["entries"] as typeof entries));

  it("every file is ASCII strict JSON within the Rust reader's limits: under 900 KB, nesting up to 64, integers only, no lone surrogate, no duplicate key, no credential-shaped string; 3 MiB in all", () => {
    expect(texts.size).toBeGreaterThan(0);
    let total = 0;
    const depthOf = (v: unknown): number => (v && typeof v === "object" ? 1 + Math.max(0, ...Object.values(v).map(depthOf)) : 0);
    for (const [file, content] of texts) {
      expect(/^[\x20-\x7e\n]*$/.test(content), `${file} is not ASCII`).toBe(true);
      expect(Buffer.byteLength(content), `${file} is over the limit`).toBeLessThan(900_000);
      total += Buffer.byteLength(content);
      expect(parseStrictJson(content).ok, file).toBe(true);
      const value = JSON.parse(content) as unknown;
      expect(depthOf(value), `${file}: nesting`).toBeLessThanOrEqual(64);
      expect(some(value, otherNumber), `${file}: a number that is not an integer`).toBe(false);
      expect(some(value, loneSurrogate), `${file}: a lone surrogate`).toBe(false);
      expect(some(value, secretShaped), `${file}: a credential-shaped string`).toBe(false);
    }
    expect(total, "the corpus is over 3 MiB").toBeLessThanOrEqual(TOTAL_LIMIT);
  });

  it("holds a result with every code of the reference's table (vectors/codes.json) but those no front door can give", () => {
    expect(entries.length).toBeGreaterThan(0);
    const seen = diagnosticVectorCodes();
    for (const e of entries) for (const d of diagnosticsIn(e.result_text !== undefined ? JSON.parse(e.result_text) : e.result)) seen.add(d.code);
    for (const code of Object.keys(NOT_REACHABLE)) {
      expect(REFERENCE_CODES.has(code), code).toBe(true);
      expect(seen.has(code), `${code} is listed as not reachable, but a result holds it`).toBe(false);
    }
    expect([...REFERENCE_CODES].filter((c) => !seen.has(c) && !(c in NOT_REACHABLE)).sort(utf16)).toEqual([]);
  });
});
