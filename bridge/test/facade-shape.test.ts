// The facade's conversions at the JavaScript boundary (src/rust.ts): what each door-backed function gives a caller,
// beyond the bytes its door writes (test/host.test.ts holds those). A Map where the signature returns a Map (a span
// table), a Set where a Set, undefined where it returns undefined, a member that is undefined told apart from one that
// is not there, members in their order; an Error where the door refuses its input; the one fix-up of E0104.
//
// Every door-backed function is called on the inputs of test/facade-calls.ts, and what its calls gave, as shapes
// (facade-calls.ts, `shape`), is held to facade-shape.json: per function, how many calls answered, how many threw,
// and the SHA-256 of their shapes in order. That file was recorded from this facade at the commit where
// test/roundtrip.test.ts last held it, call for call, to the TypeScript reference compiler (release/1.0 at 3e61a5a,
// before the reference was retired at the tag `ts-reference-final`), so it is what the reference gave, but for the
// differences vectors/README.md names, the inputs of 0.6 and later (which only the Rust reads), and the message of
// what threw (where both threw, the reference's was its own JavaScript error, the facade's is the door's). The tests
// below say the same of a few calls in the open.

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import * as rust from "../src/rust.js";
import { DOOR_BACKED } from "../src/doors.js";
import { CompilerFailure } from "../src/wasm/errors.js";
import { modulePath } from "../src/wasm/module.js";
import { runCalls, shape, type Fn, type Seen } from "./facade-calls.js";
import { repoRoot } from "./tree.js";

const needs = existsSync(modulePath()) ? describe : describe.skip;
const R = rust as unknown as Record<string, Fn>;
const read = (p: string): string => readFileSync(join(repoRoot, p), "utf8");
const recorded = JSON.parse(read("bridge/test/facade-shape.json")) as { functions: Record<string, Seen> };

type Program = { defs: Record<string, { kind: string; envelope?: unknown; caps?: unknown[] }> };
const fixbug = (): Program => rust.check(read("fixtures/fixbug/fixbug.mdt"), "mdt").program as unknown as Program;

needs("every door-backed function, on every input it was compared with the reference on", () => {
  const { seen, failures } = runCalls(R);

  it("answers, without a failure of the module", () => {
    expect(failures, failures.join("\n")).toEqual([]);
    expect(Object.keys(seen).sort()).toEqual(Object.keys(DOOR_BACKED).sort());
    expect(Object.entries(seen).filter(([, n]) => n.answered === 0).map(([n]) => n)).toEqual([]);
    expect(Object.values(seen).reduce((s, n) => s + n.answered + n.threw, 0)).toBeGreaterThan(5000);
  }, 300_000);

  it("gives what was recorded: the same number of answers and of throws, and the same shapes in the same order", () => {
    expect(Object.keys(recorded.functions).sort()).toEqual(Object.keys(DOOR_BACKED).sort());
    const wrong = Object.keys(DOOR_BACKED).filter((n) => shape(seen[n]) !== shape(recorded.functions[n]));
    expect(wrong.map((n) => `${n}: ${JSON.stringify(seen[n])} against ${JSON.stringify(recorded.functions[n])}`)).toEqual([]);
  });

  it("throws where the reference threw, an Error and never a failure of the module", () => {
    expect(Object.entries(recorded.functions).filter(([, n]) => n.threw > 0).length).toBeGreaterThan(0);
  });
});

needs("the conversions, call by call", () => {
  it("a span table is a Map, in the order of the door's members", () => {
    const text = read("fixtures/fixbug/fixbug.mdt");
    for (const r of [rust.load(text, "mdt"), rust.check(text, "mdt")]) {
      expect(r.spans).toBeInstanceOf(Map);
      expect(r.spans.size).toBeGreaterThan(0);
      expect([...r.spans.keys()][0]).toBe("");
    }
    const parsed = rust.parseStrictJson('{"b": 1, "a": [2]}');
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(parsed.value.spans).toBeInstanceOf(Map);
      // A member's span is written when its value ends, so a container comes after what it holds.
      expect([...parsed.value.spans.keys()]).toEqual(["/b", "/a/0", "/a", ""]);
    }
  });

  it("a Set where the signature returns a Set, and a Set or an array taken alike where it takes one", () => {
    const p = fixbug();
    const agent = Object.values(p.defs).find((d) => d.kind === "agent" && (d.caps ?? []).length > 0)!;
    expect(rust.references(agent as never)).toBeInstanceOf(Set);
    expect(rust.modelTiers(p as never)).toBeInstanceOf(Set);
    const files = ["CODEOWNERS", "src/a.ts", ".github/workflows/ci.yml"];
    expect(shape(rust.governanceFiles(new Set(files), ["docs/**"]))).toBe(shape(rust.governanceFiles(files as never, ["docs/**"])));
    const within = Object.keys(p.defs);
    const cap = agent.caps![0];
    expect(shape(rust.capsOf(p.defs as never, cap as never, undefined, new Set(within)))).toBe(shape(rust.capsOf(p.defs as never, cap as never, undefined, within as never)));
  });

  it("a Map or an object taken alike where it takes a span table", () => {
    const text = read("fixtures/fixbug/fixbug.mdt");
    const lock = JSON.parse(read("fixtures/fixbug/mandate.lock.json")) as Record<string, unknown>;
    const r = rust.check(text, "mdt");
    const p = r.program!;
    const asObject = Object.fromEntries(r.spans);
    expect(shape(rust.bindingChecks(p, lock as never, r.spans))).toBe(shape(rust.bindingChecks(p, lock as never, asObject as never)));
    const linked = rust.link(p, {});
    expect(shape(rust.roleLockChecks(p, linked, { lock: "mandate/lock/0.5", ...lock } as never, r.spans))).toBe(shape(rust.roleLockChecks(p, linked, { lock: "mandate/lock/0.5", ...lock } as never, asObject as never)));
  });

  it("undefined where the signature returns undefined, and an argument that is undefined left out", () => {
    const p = fixbug();
    const plain = Object.entries(p.defs).find(([, d]) => d.kind === "workflow" && d.envelope === undefined);
    expect(plain).toBeDefined();
    expect(rust.card(p as never, plain![0], {})).toBeUndefined();
    expect(rust.cardDoc(p as never, plain![0], {})).toBeUndefined();
    const text = read("fixtures/fixbug/fixbug.mdt");
    expect(shape(rust.check(text, "mdt", undefined))).toBe(shape(rust.check(text, "mdt")));
  });

  it("an Error with the door's message where the door refuses its input, never a failure of the module", () => {
    const e = (() => {
      try {
        rust.toMarkdown({ title: 5 } as never);
      } catch (x) {
        return x;
      }
    })();
    expect(e).toBeInstanceOf(Error);
    expect(e).not.toBeInstanceOf(CompilerFailure);
    expect((e as Error).message.length).toBeGreaterThan(0);
  });

  it("E0104 of a report with no program has `report: undefined` first in its facts, as the reference's had", () => {
    const p = fixbug();
    const ds = rust.denialDiagnostics(p as never, { format: "mandate/sandbox-denials/0.1", denials: [] } as never);
    expect(ds).toHaveLength(1);
    expect(ds[0]!.code).toBe("MDT-E0104");
    expect(Object.keys(ds[0]!.facts!)[0]).toBe("report");
    expect("report" in ds[0]!.facts!).toBe(true);
    expect(ds[0]!.facts!["report"]).toBeUndefined();
  });
});
