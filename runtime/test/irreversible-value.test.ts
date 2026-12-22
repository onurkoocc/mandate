// spec/assurance.md "A connector's irreversible write tool" and "E0405 in 0.8", spec/system.md "Environment tiers".

import { afterAll, expect, it } from "vitest";
import { signDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import type { Obj, Value } from "../src/values.js";
import { closeAll, world } from "./helpers.js";
import { match, ordersLock, ordersSource, posts, POST, servers } from "./operations-world.js";

afterAll(closeAll);

async function shop(withEnvironment = false) {
  const s = servers();
  const alice = EvidenceSigner.generate();
  let source = ordersSource("0.8").split("/// Posts two matches")[0]!
    .replace("use std.{tool}", "use std.{human, tool}")
    .replace("m: Match, key: Text", "m: Verified<Match>, key: Text")
    .replace("    critical", "    critical\n    irreversible")
    .replace("/// Posts one match", `contract Approved(m: Match) {
  accept approved "The clerk approves the match" by human.approve(role: clerk)
}

/// Posts one match`)
    .replace("  effect erp.post_draft_invoice(m)", "  let checked = verify m against Approved(m)\n  effect erp.post_draft_invoice(checked)");

  if (withEnvironment) {
    s.erp.changeSchema("post_draft_invoice", (schema) => ({
      ...schema,
      properties: { ...(schema["properties"] as Obj), target: { type: "string" } },
      required: [...(schema["required"] as Value[]), "target"],
    }));
    source = source
      .replace("m: Verified<Match>, key: Text", "m: Verified<Match>, target: Text, key: Text")
      .replace("post_draft_invoice(checked)", "post_draft_invoice(checked, prod)")
      .replace("contract Approved", `role release_manager "Release manager"

environment prod {
  class internal
  authorize erp.post_draft_invoice by human(role: "release_manager")
}

contract Approved`);
  }

  const lock = await ordersLock(s, alice.keyId);
  if (withEnvironment) {
    lock.roles = { ...lock.roles, release_manager: ["alice"] };
    lock.role_classes = { ...lock.role_classes, release_manager: "restricted" };
  }
  const w = await world(source, { lock, decisions: { keys: new TrustedKeys([alice.publicKey]) } });
  w.adapters.connectors = s.transport as never;
  const approve = async (runId: string, messageId: string) => {
    const signed = signDecision(alice, await w.rt.shown(runId, "wait"), {
      kind: "approve",
      member: "alice",
      at: new Date(w.adapters.clock.now()),
    });
    return w.rt.decideAction(runId, { sender: "alice", messageId: `${runId}-${messageId}` }, { signed });
  };
  return { ...w, s, approve };
}

it("policy authorization still requires a clerk to approve the exact value sent to an irreversible tool", async () => {
  const w = await shop();
  const m = match("INV-41", "PO-42");
  const run = await w.rt.startRun({
    pkg: w.pkg, workflow: "PostOne", input: { m }, runId: "checked", authorize: { [POST]: { by: "policy" } },
  });

  expect(run).toMatchObject({ state: "waiting", waiting: { request: { contract: "Approved", criterion: "approved", role: "clerk", subject: [m] } } });
  expect(posts(w.s)).toEqual([]);
  expect(await w.approve("checked", "approve-value")).toMatchObject({ state: "succeeded" });
  expect(posts(w.s)).toEqual([{ m, key: expect.any(String) }]);
});

it("an environment's human tier authorizes the irreversible tool ahead of the owner default and start policy", async () => {
  const w = await shop(true);
  for (const [runId, authorize] of [["default", undefined], ["policy", { [POST]: { by: "policy" as const } }]] as const) {
    const m = match(`INV-${runId}`);
    const run = await w.rt.startRun({ pkg: w.pkg, workflow: "PostOne", input: { m }, runId, authorize });
    expect(run).toMatchObject({ state: "waiting", waiting: { request: { contract: "Approved", role: "clerk" } } });
    const before = posts(w.s).length;
    const at = await w.approve(runId, "approve-value");
    expect(at).toMatchObject({
      state: "waiting",
      waiting: { request: { effect: POST, role: "release_manager", environment: "prod", tier: { by: "human", role: "release_manager" } } },
    });
    expect(posts(w.s)).toHaveLength(before);
    expect(await w.approve(runId, "authorize-effect")).toMatchObject({ state: "succeeded" });
    expect(posts(w.s).slice(before)).toEqual([{ m, target: "prod", key: expect.any(String) }]);
  }
});
