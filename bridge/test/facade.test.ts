// The facade (src/index.ts) and the block a test runs on another module (src/mode.ts): which functions the Rust
// compiler answers and which stay in TypeScript, the constants, and what the facade does with a module that fails.
// What the facade gives a caller is held by test/facade-shape.test.ts.

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";
import * as bridge from "../src/index.js";
import * as constants from "../src/lang/constants.js";
import * as rust from "../src/rust.js";
import { DOOR_BACKED, KEPT, RUST_ONLY } from "../src/doors.js";
import { adoptCompiler, compilerForWorker, compilerIdentity, withCompiler } from "../src/mode.js";
import { rustCall } from "../src/wasm/call.js";
import { CompilerFailure } from "../src/wasm/errors.js";
import { modulePath } from "../src/wasm/module.js";
import { REFERENCE_CODES, RUST_ONLY_LANGUAGES } from "./rust-only.js";
import { repoRoot } from "./tree.js";
import { MODULES } from "./wasm-bytes.js";

const there = existsSync(modulePath());
const needs = there ? describe : describe.skip;
const read = (p: string): string => readFileSync(join(repoRoot, p), "utf8");
const exported = bridge as unknown as Record<string, unknown>;

describe("what the Rust compiler answers and what stays in TypeScript", () => {
  const functions = Object.keys(bridge).filter((n) => typeof exported[n] === "function");

  it("every function the bridge exports is door-backed, Rust-only (0.6) or kept in TypeScript with a reason, in one list alone", () => {
    const lists = [Object.keys(DOOR_BACKED), Object.keys(RUST_ONLY), Object.keys(KEPT)];
    const neither = functions.filter((n) => !lists.some((l) => l.includes(n)));
    expect(neither, "a function with no door and no reason to stay in TypeScript").toEqual([]);
    const all = lists.flat();
    expect(all.filter((n, i) => all.indexOf(n) !== i)).toEqual([]);
    for (const n of all) expect(functions, n).toContain(n);
    for (const [n, k] of Object.entries(KEPT)) expect(Object.values(k)[0]!.length, n).toBeGreaterThan(10);
  });

  it("each door-backed function has its signature in lang/api.ts, with no more parameters than its door takes", () => {
    const file = join(repoRoot, "bridge", "src", "lang", "api.ts");
    const source = ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true);
    const params = new Map<string, number>();
    for (const s of source.statements) if (ts.isFunctionDeclaration(s) && s.name) params.set(s.name.text, Math.max(params.get(s.name.text) ?? 0, s.parameters.length));
    expect([...params.keys()].sort()).toEqual(Object.keys(DOOR_BACKED).sort());
    for (const [n, d] of Object.entries(DOOR_BACKED)) expect(params.get(n), n).toBeLessThanOrEqual(d.params.length);
  });

  it("every function kept in TypeScript is a helper", () => {
    for (const [n, k] of Object.entries(KEPT)) expect(Object.keys(k), n).toEqual(["helper"]);
  });

  it("the helpers the runtime and the command line do call are on the list as helpers", () => {
    for (const n of ["kindOf", "calleePath", "atLeast", "classRank", "budgetAmount", "formatDiagnostic", "hasErrors", "globRegExp"]) expect(KEPT[n], n).toHaveProperty("helper");
  });
});

describe("the exports", () => {
  it("a door-backed function is the facade's very function (src/rust.ts)", () => {
    for (const n of Object.keys(DOOR_BACKED)) expect(exported[n], n).toBe((rust as unknown as Record<string, unknown>)[n]);
  });

  it("the constants are the reference compiler's (lang/constants.ts), as they are", () => {
    for (const [n, v] of Object.entries(constants)) expect(exported[n], n).toBe(v);
  });
});

needs("the facade on the Rust compiler", () => {
  const program = (): bridge.Program => bridge.check(read("fixtures/fixbug/fixbug.mdt"), "mdt").program!;

  it("a block on another module answers with it, puts everything back after it, also when it throws, and a promise is waited for", async () => {
    const p = program();
    const ref = bridge.programRef(p);
    expect(ref.module).toBe("company.devflow");
    const wrong = MODULES.answering('{"ok":true,"output":{"module":"fixbug","version":"0.1.0","hash":"sha256:wrong"}}');
    expect(bridge.programRef(p)).toEqual(ref);
    expect(withCompiler(() => bridge.programRef(p), { doors: { program_ref: wrong } })).toEqual({ module: "fixbug", version: "0.1.0", hash: "sha256:wrong" });
    expect(bridge.programRef(p)).toEqual(ref);
    expect(() =>
      withCompiler(() => {
        throw new Error("inside");
      }, { doors: { program_ref: wrong } }),
    ).toThrow("inside");
    expect(bridge.programRef(p)).toEqual(ref);
    const later = await withCompiler(
      async () => {
        await new Promise((r) => setTimeout(r, 5));
        return bridge.programRef(p).hash;
      },
      { doors: { program_ref: wrong } },
    );
    expect(later).toBe("sha256:wrong");
    expect(bridge.programRef(p)).toEqual(ref);
  });

  it("hands a worker process the bytes of the module that answers and of each door placed elsewhere, and what adopts them answers the same", () => {
    const p = program();
    const ref = bridge.programRef(p);
    const wrong = MODULES.answering('{"ok":true,"output":{"module":"fixbug","version":"0.1.0","hash":"sha256:wrong"}}');
    const own = compilerForWorker();
    expect(own.module.identity).toEqual(compilerIdentity().module);
    expect(own.module.bytes.length).toBe(own.module.identity.bytes);
    expect(own.doors).toBeUndefined();
    const placed = withCompiler(() => compilerForWorker(), { doors: { program_ref: wrong } });
    expect(placed.module.bytes).toBe(own.module.bytes);
    expect(placed.doors!["program_ref"]!.bytes).toBe(wrong);
    const adopting = <T>(c: typeof own, fn: () => T): T =>
      withCompiler(() => {
        adoptCompiler(c);
        return fn();
      }, { doors: {} });
    expect(adopting(placed, () => [bridge.programRef(p).hash, compilerIdentity().module])).toEqual(["sha256:wrong", own.module.identity]);
    expect(adopting(own, () => bridge.programRef(p))).toEqual(ref);
    expect(bridge.programRef(p)).toEqual(ref);
    const unread = new WebAssembly.Module(wrong as Uint8Array<ArrayBuffer>);
    expect(() => withCompiler(() => compilerForWorker(), { module: unread })).toThrow(/\(module_refused\)/);
  });

  it("checks the module's table of doors when it loads it: every door the facade calls, with the parameters it sends", () => {
    const table = rustCall("doors", {}) as { doors: Array<{ name: string; ts: string | null; params: string[] }> };
    for (const [n, d] of Object.entries(DOOR_BACKED)) expect(table.doors.find((r) => r.name === d.door), n).toEqual(expect.objectContaining({ ts: n, params: d.params }));
    // A Rust-only door stands for no TypeScript function.
    for (const [n, d] of Object.entries(RUST_ONLY)) expect(table.doors.find((r) => r.name === d.door), n).toEqual(expect.objectContaining({ ts: null, params: d.params }));
    // A module whose table lacks them answers no call.
    const bare = MODULES.answering('{"ok":true,"output":{"format":"mandate/doors/0.1","doors":[]}}');
    const e = (() => {
      try {
        withCompiler(() => bridge.programRef(program()), { module: bare });
      } catch (x) {
        return x;
      }
    })();
    expect(e).toBeInstanceOf(CompilerFailure);
    expect((e as CompilerFailure).kind).toBe("doors_mismatch");
    expect((e as CompilerFailure).message).toContain("program_ref is not in it");
  });

  it("the constants equal the `tables` door's output, but for the two rules of the versions only the Rust reads", () => {
    const tables = rustCall("tables", {}) as Record<string, unknown>;
    // The reference's constants the bridge does not use, which the door gives too, and CODES (the Rust's table, below).
    const unused = ["ACS_PROFILE", "BUILTIN_EFFECTS", "GOVERNANCE_FILES", "HTTP_METHODS", "LANGUAGE_VERSION", "LEGACY_VERSIONS", "MA_MAX_CLASS", "MODERN_VERSIONS", "RESERVED", "SYSTEM_KINDS", "TOOLS"];
    // The door gives them in the order of their names, by UTF-16 code unit.
    expect(Object.keys(tables)).toEqual([...Object.keys(constants), ...unused, "CODES"].sort());
    const differ: string[] = [];
    for (const [n, v] of Object.entries(constants)) {
      const ours = JSON.stringify(v, (_k, x: unknown) => (x instanceof Set ? [...x] : x instanceof Map ? Object.fromEntries(x) : x));
      if (ours !== JSON.stringify(tables[n])) differ.push(n);
    }
    // KNOWN_VERSIONS and NEWEST_VERSION of crates/mandate-testkit/src/rust_only.rs (vectors/README.md, "The versions
    // only the Rust compiler reads"): the Rust's list has the versions only it reads (mandate/0.6, mandate/0.7 and
    // mandate/0.8, test/rust-only.ts's RUST_ONLY_LANGUAGES, which this holds to the Rust's) at its end, and its newest
    // version is the last of them, 0.8, where the reference's was mandate/0.5.
    expect(differ).toEqual(["LANGUAGE_VERSIONS"]);
    expect(RUST_ONLY_LANGUAGES).toEqual(["mandate/0.6", "mandate/0.7", "mandate/0.8"]);
    expect(tables["LANGUAGE_VERSIONS"]).toEqual([...constants.LANGUAGE_VERSIONS, ...RUST_ONLY_LANGUAGES]);
    // The bridge's own list of the versions it reads (library.ts), which `atLeast` orders by, is the Rust's.
    expect(bridge.BRIDGE_LANGUAGE_VERSIONS).toEqual(tables["LANGUAGE_VERSIONS"]);
    expect(tables["LANGUAGE_VERSION"]).toBe(RUST_ONLY_LANGUAGES.at(-1));
  });

  it("CODES is the Rust's table of codes, which has every row of the reference's (vectors/codes.json)", () => {
    const rows = (JSON.parse(read("vectors/codes.json")) as { codes: Array<{ code: string; title: string; explain: string }> }).codes;
    expect(rows.length).toBe(REFERENCE_CODES.size);
    for (const { code, ...v } of rows) expect(bridge.CODES[code], code).toEqual(v);
    expect("MDT-E0130" in bridge.CODES).toBe(true);
    expect(bridge.CODES["MDT-E9999"]).toBeUndefined();
    expect(bridge.CODES["toString" as never]).toBeUndefined();
  });

  it("throws the module's failure as it is, never as an answer or a refusal", () => {
    const e = (() => {
      try {
        withCompiler(() => bridge.programRef(program()), { doors: { program_ref: MODULES.trap() } });
      } catch (x) {
        return x;
      }
    })();
    expect(e).toBeInstanceOf(CompilerFailure);
  });

  it("reads a program of language 0.6, which the reference compiler refused (E0103)", () => {
    const r = bridge.check(read("fixtures/library/minimal.mdt"), "mdt");
    expect(r.ok).toBe(true);
    expect(r.program?.language).toBe("mandate/0.6");
  });

  it("a document its door refuses is an Error", () => {
    expect(() => bridge.toMarkdown({ title: 5 } as never)).toThrow();
  });
});
