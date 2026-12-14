// Run-time values. Everything a run journals is plain JSON, so values are
// JSON with a few reserved `$` keys:
//
//   { "$tag": "Confident", "$args": [ … ] }            union variant
//   { "$money": 18500000, "$currency": "USD" }           money (micro-units)
//   { "$verified": v, "$contract": "C", "$evidence": [ids] }
//                                                        a value that passed C
//
// Types were checked by the compiler; the runtime only keeps what it needs to
// enforce: which contract a value was verified against, and its evidence.

import { createHash } from "node:crypto";
import type { HashDomain } from "@mandate/bridge";

export type Value = null | boolean | number | string | Value[] | { [k: string]: Value };

export type Obj = { [k: string]: Value };

export function isObj(v: Value | undefined): v is Obj {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function tag(name: string, ...args: Value[]): Value {
  return args.length ? { $tag: name, $args: args } : { $tag: name };
}

export function tagOf(v: Value): { tag: string; args: Value[] } | undefined {
  if (isObj(v) && typeof v["$tag"] === "string") {
    const args = v["$args"];
    return { tag: v["$tag"], args: Array.isArray(args) ? args : [] };
  }
  return undefined;
}

export function verified(value: Value, contract: string, evidence: string[]): Value {
  return { $verified: value, $contract: contract, $evidence: evidence };
}

/** The value inside a Verified wrapper, or the value itself. */
export function unwrap(v: Value): Value {
  return isObj(v) && "$verified" in v ? (v["$verified"] as Value) : v;
}

/** Evidence ids a value carries, at any depth. */
export function evidenceOf(v: Value): string[] {
  const out: string[] = [];
  const walk = (x: Value): void => {
    if (Array.isArray(x)) x.forEach(walk);
    else if (isObj(x)) {
      if (Array.isArray(x["$evidence"])) out.push(...(x["$evidence"] as string[]));
      Object.values(x).forEach(walk);
    }
  };
  walk(v);
  return [...new Set(out)].sort();
}

/** Value with every Verified wrapper removed, for canonical parameters. */
export function plain(v: Value): Value {
  const u = unwrap(v);
  if (Array.isArray(u)) return u.map(plain);
  if (isObj(u)) return Object.fromEntries(Object.entries(u).map(([k, x]) => [k, plain(x)]));
  return u;
}

/**
 * A run value's canonical JSON (RFC 8785): object keys sorted by UTF-16 code
 * units, numbers as ECMAScript prints them. A run value may hold any number a
 * model or an adapter returned, such as a confidence of 0.5, so this is not
 * the IR's canonical form, which admits integers only (S11). For a value of
 * integers it is the same bytes.
 */
export function canonical(v: Value): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (isObj(v)) {
    const keys = Object.keys(v)
      .filter((k) => v[k] !== undefined)
      .sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonical(v[k]!)}`).join(",")}}`;
  }
  return JSON.stringify(v) ?? "null";
}

/** Whether a text is kept as it is by the journal and by a text column: well-formed UTF-16 (no lone surrogate) and no U+0000, as a jsonb column takes it. */
export function storable(s: string): boolean {
  return (s as unknown as { isWellFormed(): boolean }).isWellFormed() && !s.includes(String.fromCharCode(0));
}

/**
 * `v` frozen at every depth (plain objects and arrays; a package is plain data). What the runtime holds of a package
 * is frozen, so that code handed a reference to it (a host's checker, the facts door) cannot change what a run runs
 * from. Gives `v` itself.
 */
export function deepFreeze<T>(v: T): T {
  if (v !== null && typeof v === "object" && !Object.isFrozen(v)) {
    Object.freeze(v);
    for (const k of Reflect.ownKeys(v)) deepFreeze((v as Record<PropertyKey, unknown>)[k]);
  }
  return v;
}

/** `o[k]` when `k` is a key of `o` itself: a host may be named `constructor`. */
export function own<T>(o: Record<string, T> | undefined, k: string): T | undefined {
  return o !== undefined && Object.hasOwn(o, k) ? o[k] : undefined;
}

/** The SHA-256 of raw bytes, or of a string's UTF-8 bytes, as lower-case hex (64 digits). */
export function sha256Hex(data: Uint8Array | string): string {
  return createHash("sha256").update(data).digest("hex");
}

/** Domain-separated SHA-256 of a value's canonical JSON, as `domainHash` in the runtime's 0.1 hash profile. */
export function digest(domain: HashDomain, v: Value): string {
  return `sha256:${sha256Hex(`mandate/${domain}/0.1\n${canonical(v)}`)}`;
}

/**
 * A JSON text with `<` and `>` written as JSON's own escapes (`\u003c`, `\u003e`): it reads back as the same value,
 * and holds no tag. In a 0.6 package the data a task hands a model is written so (spec/library.md "What reaches a
 * model", B28): a text in it cannot close the region it is quoted in, or open one of its own. Outside a string a JSON
 * text holds neither character, so only strings change.
 */
export function escapeAngles(json: string): string {
  return json.replace(/</g, "\\u003c").replace(/>/g, "\\u003e");
}

export function money(micros: number, currency: string): Value {
  return { $money: micros, $currency: currency };
}

export function show(v: Value): string {
  const t = tagOf(v);
  if (t) return t.args.length ? `${t.tag}(${t.args.map(show).join(", ")})` : t.tag;
  if (isObj(v) && "$money" in v) return `${Number(v["$money"]) / 1_000_000} ${String(v["$currency"])}`;
  if (isObj(v) && "$verified" in v) return show(unwrap(v));
  if (typeof v === "string") return v;
  return canonical(v);
}

export function equal(a: Value, b: Value): boolean {
  return canonical(plain(a)) === canonical(plain(b));
}

/** The last `max` characters of a text, marked with a leading `…` when it was cut. */
export function tail(text: string, max = 4000): string {
  return text.length > max ? `…${text.slice(-max)}` : text;
}
