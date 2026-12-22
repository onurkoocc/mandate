// spec/assurance.md "A model's output and critical effects" and "What the runtime does", docs/KNOWN-LIMITS.md "The length of a list".

import { check, hashProgram, LANGUAGE_08, type Json, type Lock, type Program } from "@mandate/bridge";
import { afterAll, expect, it } from "vitest";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { buildPackage, verifyPackage } from "../src/runtime.js";
import { SimModel, SimTool } from "../src/sim.js";
import { prelude, relabelTo } from "./g2-oracle.js";
import { closeAll, read, world } from "./helpers.js";

afterAll(closeAll);

const gateThatCanBeSkipped = read("crates/mandate-check/tests/gates/caught_review.mdt");

function errors(source: string) {
  return check(source, "mdt").diagnostics
    .filter((diagnostic) => diagnostic.severity === "error")
    .map(({ code, at, facts }) => ({ code, path: at?.path, facts }));
}

it("refuses to start a package when a model can decide whether a person is asked before a critical write", async () => {
  const source = `${prelude()}\n${gateThatCanBeSkipped}`;
  expect(errors(source)).toEqual([
    expect.objectContaining({ code: "MDT-E0240", facts: expect.objectContaining({ reason: "branch" }) }),
  ]);
  const alice = EvidenceSigner.generate();
  const lock: Lock = {
    modules: {},
    members: { alice: { keys: [alice.keyId] } },
    roles: { clerk: ["alice"] },
    role_classes: { clerk: "restricted" },
  };
  const pay = new SimTool("pay");
  const w = await world(relabelTo(source, "0.7"), { lock, tools: [pay], decisions: { keys: new TrustedKeys([alice.publicKey]) } });
  const pkg = buildPackage({ ...w.pkg.program, language: LANGUAGE_08 } as unknown as Program, w.pkg.lock);

  await expect(w.rt.startRun({ pkg, workflow: "Run", input: { flag: false }, runId: "refused" })).rejects.toMatchObject({
    code: "load_verification_failed",
    message: expect.stringContaining("MDT-E0240"),
  });
  expect(await w.db.query("select run_id from runs")).toEqual([]);
  expect(pay.executions).toEqual([]);
});

it("refuses a package whose unimported 0.8 module fails the gate check", () => {
  const moduleName = "example.assurance.g2";
  const text = `${prelude()}\n${gateThatCanBeSkipped}`;
  const prior = check(relabelTo(text, "0.7"), "mdt");
  const main = check(read("fixtures/attention/minimal.mdt"), "mdt");
  expect(prior.ok).toBe(true);
  expect(main.ok).toBe(true);
  const carried = { ...prior.program!, language: LANGUAGE_08 } as unknown as Program;
  const pkg = buildPackage(main.program!, { modules: { [moduleName]: hashProgram(carried as unknown as Json).program } }, { [moduleName]: carried });

  expect(() => verifyPackage(pkg)).toThrow(expect.objectContaining({
    code: "load_verification_failed",
    message: expect.stringContaining(`Module ${moduleName} does not pass the compiler's checks: MDT-E0240`),
  }));
});

it("stops a workflow at the gate check limit and still checks its sibling", () => {
  const chain = read("crates/mandate-check/tests/gates/chain_over.mdt");
  const sibling = gateThatCanBeSkipped.replace("workflow Run(", "workflow Sibling(");
  const baseline = errors(`${prelude()}\n${sibling}`);
  expect(baseline).toEqual([expect.objectContaining({ code: "MDT-E0240" })]);

  const together = errors(`${prelude()}\n${chain}\n${sibling}`);
  expect(together.filter((diagnostic) => diagnostic.path?.startsWith("/defs/Sibling/"))).toEqual(baseline);
  expect(together.filter((diagnostic) => !diagnostic.path?.startsWith("/defs/Sibling/"))).toEqual([
    expect.objectContaining({ code: "MDT-E0105", path: "/defs/Run", facts: expect.objectContaining({ limit: 500000 }) }),
  ]);
});

it("an empty model list skips human review and still sends the independent write", async () => {
  const source = `${prelude()}\n${read("crates/mandate-check/tests/gates/empty_list.mdt")}`;
  const alice = EvidenceSigner.generate();
  const lock: Lock = {
    modules: {},
    members: { alice: { keys: [alice.keyId] } },
    roles: { clerk: ["alice"] },
    role_classes: { clerk: "restricted" },
  };
  const model = new SimModel((_request, call) => ({ ok: call === 1 ? [] : [{ branch: "main", risk: 1 }], cost: { tokens: 1 } }));
  const pay = new SimTool("pay");
  const w = await world(source, { lock, model, tools: [pay], decisions: { keys: new TrustedKeys([alice.publicKey]) } });

  const empty = await w.rt.startRun({ pkg: w.pkg, workflow: "Run", input: { flag: false }, runId: "empty" });
  expect(empty).toMatchObject({ state: "succeeded", result: true });
  expect((await w.rt.journal.events("empty")).map((event) => event.type)).not.toContain("review_requested");
  expect(pay.executions).toHaveLength(1);

  const nonempty = await w.rt.startRun({ pkg: w.pkg, workflow: "Run", input: { flag: false }, runId: "nonempty" });
  expect(nonempty.state).toBe("waiting");
  expect((await w.rt.journal.events("nonempty")).map((event) => event.type)).toContain("review_requested");
  expect(model.calls).toHaveLength(2);
  expect(pay.executions).toHaveLength(1);
});
