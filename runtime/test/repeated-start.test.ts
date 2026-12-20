// Repeating a start across a failed hand-off, and what makes it the same request (spec/runtime.md).

import { afterAll, describe, expect, it, vi } from "vitest";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { buildPackage, Runtime, type Driver, type StartOptions } from "../src/runtime.js";
import { SimTool } from "../src/sim.js";
import { acmeModules, lockFor, TWO_COMPONENTS } from "./acme.js";
import { declaredErp, declaredMailbox } from "./fake-mcp.js";
import { digest, type Obj, type Value } from "../src/values.js";
import { closeAll, digests, fixtureLibrary, pinOf, read, UNSIGNED, world } from "./helpers.js";
import { FOLLOW, ISSUE } from "./programs.js";

afterAll(closeAll);

describe("repeating a start", () => {
  it("picks up an accepted run with the working copies prepared before the hand-off was lost", async () => {
    const modules = acmeModules();
    const w = await world(TWO_COMPONENTS, { modules, lock: lockFor(modules) });
    const request = { pkg: w.pkg, workflow: "Change", input: { task: "fix" }, runId: "components" };
    const acquire = vi.spyOn(w.rt.journal, "acquire").mockRejectedValueOnce(new Error("the hand-off was lost"));
    try {
      await expect(w.rt.startRun(request)).rejects.toThrow("the hand-off was lost");
    } finally {
      acquire.mockRestore();
    }
    const accepted = await w.rt.getRun(request.runId);
    expect(accepted.state).toBe("accepted");
    expect(w.workspace.prepared).toHaveLength(1);
    expect(w.agents.count()).toBe(0);

    w.workspace.advance("mcp");
    const other = new Runtime(w.db, w.adapters, w.faults, undefined, UNSIGNED);
    const finished = await other.startRun(request);
    expect(finished).toMatchObject({ run_id: request.runId, state: "succeeded", result: "done", manifest_hash: accepted.manifest_hash });
    expect(w.workspace.prepared).toHaveLength(1);
    expect(w.agents.count()).toBe(2);
    const [row] = await w.db.query<{ n: unknown }>("select count(*) as n from runs");
    expect(Number(row?.n)).toBe(1);
  });

  it("starts another run when the caller gives no id", async () => {
    const tool = new SimTool("git.comment", "non_retryable");
    const w = await world(FOLLOW, { tools: [tool] });
    const request = { pkg: w.pkg, workflow: "Follow", input: ISSUE };
    const first = await w.rt.startRun(request);
    const second = await w.rt.startRun(request);
    expect(first.state).toBe("succeeded");
    expect(second.state).toBe("succeeded");
    expect(first.run_id).not.toBe(second.run_id);
    const [row] = await w.db.query<{ n: unknown }>("select count(*) as n from runs");
    expect(Number(row?.n)).toBe(2);
    expect(tool.executions).toHaveLength(2);
    expect(tool.appliedCount()).toBe(2);
  });

  it("returns the same run with explicit defaults and input object members in another order", async () => {
    const tool = new SimTool("git.comment", "non_retryable");
    const w = await world(FOLLOW, { tools: [tool] });
    const request = { pkg: w.pkg, workflow: "Follow", input: ISSUE, runId: "defaults" };
    const first = await w.rt.startRun(request);
    expect(first.state).toBe("succeeded");
    const { id, reproducible, scope } = ISSUE.issue;
    const again = await w.rt.startRun({ ...request, input: { issue: { scope, reproducible, id } }, tenant: "default", mode: "live", limits: { steps: 20, tokens: 10_000 } });
    expect(again).toEqual(first);
    expect(tool.executions).toHaveLength(1);
  });

  it("refuses another package under the same run id even when the workflow and input match", async () => {
    const tool = new SimTool("git.comment", "non_retryable");
    const w = await world(FOLLOW, { tools: [tool] });
    const request = { pkg: w.pkg, workflow: "Follow", input: ISSUE, runId: "package" };
    const first = await w.rt.startRun(request);
    expect(first.state).toBe("succeeded");
    const other = buildPackage({ ...w.pkg.program, version: "0.2" }, w.pkg.lock, w.pkg.modules);
    expect(other.hash).not.toBe(w.pkg.hash);
    await expect(w.rt.startRun({ ...request, pkg: other })).rejects.toMatchObject({ code: "run_id_taken", message: expect.stringContaining("differs in its package.") });
    expect(await w.rt.getRun(request.runId)).toEqual(first);
    expect(tool.executions).toHaveLength(1);
  });

  it("keeps one reservation of the run's questions when an accepted start is handed over again", async () => {
    const key = EvidenceSigner.generate();
    const roles = ["accountant", "finance_lead", "code_owner", "release_manager", "platform_lead", "api_owner", "web_owner", "architect", "owner"];
    const lock = { modules: {}, members: { ana: { keys: [key.keyId] } }, roles: Object.fromEntries(roles.map((role) => [role, ["ana"]])) };
    const decisions = { keys: new TrustedKeys([key.publicKey]) };
    const w = await world(read("fixtures/attention/asks.mdt"), { lock, decisions });
    const start = vi.fn<Driver["start"]>().mockRejectedValueOnce(new Error("the scheduler did not answer")).mockResolvedValue(undefined);
    const caller = new Runtime(w.db, w.adapters, w.faults, { start, wake: async () => undefined }, { decisions });
    const request = { pkg: w.pkg, workflow: "Asking", input: { note: "a note" }, runId: "questions" };
    const reservations = async () => {
      const rows = await w.db.query<{ amount: unknown }>("select amount from reservations where run_id = $1 and dimension = 'asks' and state = 'active'", [request.runId]);
      return rows.map((row) => Number(row.amount));
    };

    await expect(caller.startRun(request)).rejects.toThrow("the scheduler did not answer");
    const accepted = await w.rt.getRun(request.runId);
    expect(accepted.state).toBe("accepted");
    expect(await reservations()).toEqual([9]);
    expect(await caller.startRun(request)).toEqual(accepted);
    expect(start.mock.calls.map(([id]) => id)).toEqual([request.runId, request.runId]);
    expect(await reservations()).toEqual([9]);
  });

  it("refuses a repeat when a connector's pinned schema has changed and leaves the run untouched", async () => {
    const erp = declaredErp();
    const mailbox = declaredMailbox();
    const library = fixtureLibrary("acme.connectors");
    const lock = {
      modules: {},
      libraries: { "acme.connectors": pinOf(library) },
      connectors: {
        "acme.connectors.erp": { credential: "erp", url: `https://${erp.host}/mcp`, tools: await digests(erp) },
        "acme.connectors.mailbox": { credential: "mailbox", url: `https://${mailbox.host}/mcp`, tools: await digests(mailbox) },
      },
    };
    const w = await world(`mandate @ 0.6
module test.repeat @ 0.1
use std.{tool}
use acme.connectors.{mailbox}
use acme.connectors.types.{Invoice}

capability Inbox = tool.call(mailbox, list_invoices)

workflow ReadInbox() -> Untrusted<List<Invoice>>
  caps Inbox
{
  mailbox.list_invoices()
}
`, { libraries: [library], lock, decisions: { keys: new TrustedKeys([EvidenceSigner.generate().publicKey]) } });
    w.adapters.connectors = { fetch: ({ spec }) => spec.host === mailbox.host ? mailbox.fetch : erp.fetch };
    const request = { pkg: w.pkg, workflow: "ReadInbox", input: {}, runId: "connector" };
    const finished = await w.rt.startRun(request);
    expect(finished).toMatchObject({ state: "succeeded", result: [] });
    const before = await w.db.query("select * from events where run_id = $1 order by seq", [request.runId]);
    mailbox.dropTool("list_invoices");
    await expect(w.rt.startRun(request)).rejects.toMatchObject({ code: "tool_schema_mismatch", message: expect.stringContaining("list_invoices") });
    expect(await w.rt.getRun(request.runId)).toEqual(finished);
    expect(await w.db.query("select * from events where run_id = $1 order by seq", [request.runId])).toEqual(before);
  });
});

describe("the values a start was given", () => {
  it("are the ones it was called with, whatever the caller's objects become while the start waits", async () => {
    const tool = new SimTool("git.comment", "non_retryable");
    const w = await world(FOLLOW, { tools: [tool] });
    const options: StartOptions = {
      pkg: w.pkg,
      workflow: "Follow",
      input: structuredClone(ISSUE) as unknown as Obj,
      runId: "held",
      tenant: "acme",
      mode: "live",
      limits: { steps: 20 },
      authorize: { "git.comment": { by: "policy" } },
      priority: "high",
    };
    const asked = structuredClone(options.input);
    const change = (n: number): void => {
      (options.input["issue"] as Obj)["id"] = `changed-${n}`;
      options.limits!.steps = n;
      options.authorize!["git.comment"] = { by: "human", role: "clerk" };
      Object.assign(options, { workflow: "Other", tenant: "other", mode: "design", priority: "normal", runId: `other-${n}` });
    };
    const j = w.rt.journal;
    const openHalt = j.openHalt.bind(j);
    const holdOffHalts = j.holdOffHalts.bind(j);
    const early = vi.spyOn(j, "openHalt").mockImplementation(async (...a) => (change(1), openHalt(...a)));
    const late = vi.spyOn(j, "holdOffHalts").mockImplementation(async (...a) => (change(2), holdOffHalts(...a)));
    const started = w.rt.startRun(options);
    change(0);
    const run = await started;
    expect(early).toHaveBeenCalled();
    expect(late).toHaveBeenCalled();
    early.mockRestore();
    late.mockRestore();
    expect(run).toMatchObject({ run_id: "held", state: "succeeded", workflow: "Follow", input: asked });
    expect(run.policy).toEqual({ tenant: "acme", authorize: { "git.comment": { by: "policy" } }, priority: "high" });
    expect(run.manifest).toMatchObject({ workflow: "Follow", tenant: "acme", mode: "live", input: digest("request", asked as Value) });
    expect(tool.executions).toHaveLength(1);
  });
});
