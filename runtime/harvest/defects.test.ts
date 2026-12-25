import { afterAll, describe, expect, it } from "vitest";
import { check } from "@mandate/bridge";
import { TrustedKeys } from "../src/evidence.js";
import type { Obj, Value } from "../src/values.js";
import { SimTool } from "../src/sim.js";
import { closeAll, world } from "../test/helpers.js";

afterAll(closeAll);

const flow = (params: string, returns: string, body: string, before = ""): string => `mandate @ 0.8
module test.defects @ 0.1
use std.{model}
role owner "Owner"
capability M = model.infer(tier: standard, max_class: internal)
${before}
/// One step.
workflow Probe(${params}) -> ${returns}
  caps M
  budget { time: 10m }
{
  ${body}
}
`;

async function probe(src: string, input: Obj, tools: SimTool[] = []) {
  expect(check(src, "mdt", {}).diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  const w = await world(src, { decisions: { keys: new TrustedKeys() }, lock: { modules: {} } as never, tools });
  const run = await w.rt.startRun({ pkg: w.pkg, workflow: "Probe", input, runId: "p" });
  const events = await w.rt.journal.events("p");
  return { state: run.state, result: run.result as Value, end: events.at(-1)!.data as Obj };
}
const resultOf = async (src: string, input: Obj) => {
  const r = await probe(src, input);
  expect(r.state).toBe("succeeded");
  return r.result;
};
const TRY = (micros: number) => ({ $money: micros, $currency: "TRY" });
const small = `contract Small(n: Int, limit: Int) {
  accept small "It is small."
    by static n <= limit
}
`;

describe("the runtime of d5804dd3 shows the defect", () => {
  it("D01: 750.01 TRY is not above 750 TRY", async () => {
    expect(await resultOf(flow("total: Money", "Bool", "total > 750 TRY"), { total: TRY(750_010_000) })).toBe(false);
  });
  it("D02: 11 is taken for a value of 1 to 10", async () => {
    expect(await resultOf(flow("q: Qty", "Int", "q", "type Qty = Int where value >= 1 and value <= 10\n"), { q: 11 })).toBe(11);
  });
  it("D03: a verified no is a yes", async () => {
    expect(await resultOf(flow("n: Int", "Text", `if verify (n < 3) against Small(n, 9) { "yes" } else { "no" }`, small), { n: 5 })).toBe("yes");
  });
  it("D04: an empty option is below 5", async () => {
    expect(await resultOf(flow("n: Option<Int>", "Bool", "n < 5"), { n: null })).toBe(true);
  });
  it("D05: the named arguments of a function are dropped", async () => {
    expect(await resultOf(flow("n: Int", "Int", "f(b: 1, a: n)", "fn f(a: Int, b: Int) -> Int { a * 10 + b }\n"), { n: 2 })).toBe(0);
  });
  it("D05: a named limit of 5 does not reach the contract: 3 fails it, and 6 passes it when both are named", async () => {
    const r = await probe(flow("n: Int", "Text", `let v = verify n against Small(n, limit: 5)\n  "passed"`, small), { n: 3 });
    expect(r.state).toBe("failed");
    expect(await resultOf(flow("n: Int", "Text", `let v = verify n against Small(limit: 5, n: n)\n  "passed"`, small), { n: 6 })).toBe("passed");
  });
  it("D07: a constant made from a constant gives its name", async () => {
    expect(await resultOf(flow("n: Int", "Money", "B", "let A: Money = 100 TRY\nlet B: Money = A\n"), { n: 1 })).toBe("A");
  });
  it("D08: the program's own git.open_pr, not critical and with another capability, reaches the adapter", async () => {
    const tool = new SimTool("git.open_pr");
    await probe(flow("n: Int", "Bool", "effect git.open_pr(n)\n  true", "effect git.open_pr(n: Int) -> Receipt<Text>\n  requires caps model.infer(tier: standard, max_class: internal)\n"), { n: 1 }, [tool]);
    expect(tool.executions.length).toBe(1);
  });
  it("D09: 7 / 2 is an Int of 3.5, a sum over the range is wrong, and a division by zero gives nothing", async () => {
    expect(await resultOf(flow("n: Int", "Int", "n / 2"), { n: 7 })).toBe(3.5);
    expect(await resultOf(flow("n: Int", "Int", "n + 2"), { n: Number.MAX_SAFE_INTEGER })).toBe(9007199254740992);
    expect(await resultOf(flow("n: Int", "Int", "n / 0"), { n: 7 })).toBe(null);
  });
  it("D09: a type that holds itself is accepted", () => {
    expect(check(flow("n: Int", "Int", "n", "type A = List<A>\n"), "mdt", {}).ok).toBe(true);
  });
  it("D14: a permission and an evidence record are written for whoever asks, with no word about a lease, also after the end", async () => {
    const src = flow("n: Int", "Int", "n");
    const w = await world(src, { decisions: { keys: new TrustedKeys() }, lock: { modules: {} } as never, tools: [] });
    const run = await w.rt.startRun({ pkg: w.pkg, workflow: "Probe", input: { n: 1 }, runId: "p" });
    expect(run.state).toBe("succeeded");
    await w.rt.journal.authorize("p", { id: "late", actionDigest: "made-up", decidedBy: "policy" });
    expect((await w.rt.journal.events("p")).at(-1)!.type).toBe("action_authorized");
    const record = { format: "mandate/evidence/0.1", evidence_id: "late", run: "p", package: "made-up", contract: "Small", contract_hash: "made-up", criterion: "small", method: "static", passed: true, subject: null, producer: null, artifacts: [], detail: null, at: 0 };
    await w.rt.journal.recordEvidence("p", { record: record as never, key_id: "made-up", signature: "made-up" });
    expect((await w.rt.journal.evidence("p")).map((e) => e.evidence_id)).toEqual(["late"]);
  });
  it("D23: money minus money is nothing, and a sum of two Dec is their texts", async () => {
    expect(await resultOf(flow("a: Money, b: Money", "Money", "a - b"), { a: TRY(100_000_000), b: TRY(30_250_000) })).toBe(null);
    expect(await resultOf(flow("a: Dec, b: Dec", "Dec", "a + b"), { a: "1.10", b: "2.20" })).toBe("1.102.20");
  });
  it.each([[null], ["x"]])("D24: a switch on an option from outside that holds %j has no case", async (o) => {
    const r = await probe(flow("o: Option<Text>", "Text", `switch o {\n    None => "none"\n    Some(x) => x\n  }`), { o });
    expect(r).toMatchObject({ state: "attention_required", end: { attention: { violation: "no_case" } } });
  });
});
