// What only the Rust compiler reads or has, as the recorded answers of the doors leave it out: the language versions
// only the Rust reads and the codes only it has (vectors/README.md, "The versions only the Rust compiler reads" and
// "The codes only the Rust compiler has"; crates/mandate-testkit/src/rust_only.rs, the same rules). The recorded
// answers were written by the TypeScript reference compiler, last at the tag `ts-reference-final`.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { repoRoot } from "./tree.js";

/** The language versions only the Rust compiler reads, in order: its newest version is the last. */
export const RUST_ONLY_LANGUAGES: readonly string[] = ["mandate/0.6", "mandate/0.7", "mandate/0.8"];

/** The codes of the reference compiler's table (vectors/codes.json, its rows alone). */
export const REFERENCE_CODES: ReadonlySet<string> = new Set(
  (JSON.parse(readFileSync(join(repoRoot, "vectors", "codes.json"), "utf8")) as { codes: Array<{ code: string }> }).codes.map((c) => c.code),
);

const obj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** A copy of `v` with `f` applied to every diagnostic in it (an object with a string `code` and `message`). */
function mapDiagnostics(v: unknown, f: (d: Record<string, unknown>) => Record<string, unknown>): unknown {
  const walk = (x: unknown): unknown => {
    if (Array.isArray(x)) return x.map(walk);
    if (x instanceof Map) return new Map([...x].map(([k, y]) => [k, walk(y)]));
    if (!obj(x)) return x;
    if (typeof x["code"] === "string" && typeof x["message"] === "string") return f(x);
    return Object.fromEntries(Object.keys(x).map((k) => [k, walk(x[k])]));
  };
  return walk(v);
}

/**
 * The Rust's E0103 without the versions only it reads, every one of RUST_ONLY_LANGUAGES. The message of a JSON IR
 * with no `language` ("Missing "language" field; expected …") is an E0103 too, and loses them the same way.
 */
export function e0103AsReference(v: unknown): unknown {
  return mapDiagnostics(v, (d) => {
    if (d["code"] !== "MDT-E0103") return d;
    let message = d["message"] as string;
    for (const l of RUST_ONLY_LANGUAGES) message = message.replaceAll(` or "${l}"`, "").replaceAll(` or '${l}'`, "");
    const out: Record<string, unknown> = { ...d, message };
    if (obj(out["facts"]) && Array.isArray(out["facts"]["expected"])) out["facts"] = { ...out["facts"], expected: out["facts"]["expected"].filter((e) => !RUST_ONLY_LANGUAGES.includes(e as string)) };
    return out;
  });
}
