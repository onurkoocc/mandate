// The upgrade check of connector runs (work plan, "Yükseltme testleri"; rule G3): runs of a 0.7 program that writes to
// a connector, stopped by the release 1.0.0 in each state rule G3 must read, are given the stimuli the release was
// given, and the code of now does what the release did. The fixture (test/fixtures/upgrade-1.0.0-connectors.json) was
// recorded by the release itself, commit 3c4a87d (test/upgrade-connectors-record.test.ts); its cases and stimuli are
// in test/upgrade-connectors.ts. Nothing of the fixture is edited by hand: it is recorded again only by a commit that
// says why.

import { readFileSync } from "node:fs";
import { afterAll, describe, expect, it } from "vitest";
import { verifyExport } from "../src/journal-chain.js";
import { check } from "@mandate/bridge";
import { buildPackage, type Lock } from "../src/runtime.js";
import type { Obj } from "../src/values.js";
import { closeAll } from "./helpers.js";
import { logged, match, ordersLock, ordersSource, servers, type OWorld } from "./operations-world.js";
import { CASES, FORMAT, give, restored, type RecordedCase } from "./upgrade-connectors.js";

afterAll(closeAll);

interface Fixture {
  format: string;
  recorded_at: string;
  store: string;
  public_key: string;
  key_id: string;
  source: string;
  lock: Lock;
  cases: Record<string, RecordedCase>;
}

/** The run's events as the store holds them, each row whole. */
async function stored(w: OWorld, runId: string): Promise<string[]> {
  return (await w.db.query("select * from events where run_id = $1 order by seq", [runId])).map((r) => JSON.stringify(r));
}

const fixture = JSON.parse(readFileSync(new URL("fixtures/upgrade-1.0.0-connectors.json", import.meta.url), "utf8")) as Fixture;
const trusted = { trusted: { publicKey: fixture.public_key, keyId: fixture.key_id } };

describe("what the release 1.0.0 did with runs of a connector write, under the code of now", () => {
  it("is the fixture of the release 1.0.0, of the program and the lock of now", async () => {
    expect([fixture.format, fixture.recorded_at]).toEqual([FORMAT, "3c4a87d"]);
    expect(fixture.source).toBe(ordersSource("0.7"));
    expect(JSON.parse(JSON.stringify(await ordersLock(servers(), fixture.key_id)))).toEqual(fixture.lock);
    expect(Object.keys(fixture.cases)).toEqual(CASES.map((c) => c.name));
  });

  for (const c of CASES) {
    const recorded = fixture.cases[c.name]!;
    it(`${c.name}: ${c.about}; each stimulus ends as it ended`, async () => {
      expect(recorded.stimuli.map((s) => `${s.kind} ${s.run}`)).toEqual(c.stimuli.flatMap((kind) => c.runs.map((run) => `${kind} ${run}`)));
      for (const { outcome, ...st } of recorded.stimuli) {
        const w = await restored(recorded.rows, recorded.blobs, st.server, trusted);
        // The restored journal verifies with the key of the runtime that wrote it, and its events are what that runtime wrote.
        const report = verifyExport(JSON.stringify(await w.rt.exportJournal(st.run)), [recorded.runtime_key]);
        // (A run its worker's crash stopped has a tail that no anchor covers yet: that, and nothing else, is allowed.)
        expect(report.status, `${st.kind} ${st.run}: the journal as restored`).toBe("verified");
        expect(report.findings.filter((f) => f.code !== "unanchored_tail" || st.run !== "dispatched"), `${st.kind} ${st.run}: findings`).toEqual([]);
        const before = await stored(w, st.run);
        // A run without an operation scheme (each of these: their program is 0.7) never reaches the claims of rule G3.
        const { log, restore } = logged(w.db);
        expect(await give(w, st), `${st.kind} ${st.run}`).toEqual(outcome);
        restore();
        expect(log.filter((q) => /\boperations\b/.test(q)), `${st.kind} ${st.run}: statements on operations`).toEqual([]);
        // A stimulus adds events; it changes none of those there were.
        expect((await stored(w, st.run)).slice(0, before.length), `${st.kind} ${st.run}: the events there were`).toEqual(before);
        // And the journal the runtime of now drove verifies: the release's anchors with its key, what was added with ours.
        const after = verifyExport(JSON.stringify(await w.rt.exportJournal(st.run)), [recorded.runtime_key, w.rt.signer.publicKeyPem()]);
        expect(after.status, `${st.kind} ${st.run}: the journal after the stimulus`).toBe("verified");
        // A tail no anchor covers is allowed only where it was before, or where it starts at an event the stimulus added
        // and no state change followed (a resume of a run that has ended takes the lease, `lease_acquired`, and does nothing more).
        const tail = (await w.rt.journal.events(st.run)).slice(before.length).map((e) => `${e.seq} ${e.type}`);
        const allowed = (f: { code: string; seq?: number }): boolean => f.code === "unanchored_tail" && (st.run === "dispatched" || (f.seq ?? 0) > before.length);
        expect(after.findings.filter((f) => !allowed(f as never)), `${st.kind} ${st.run}: findings after the stimulus, tail ${tail.join(", ")}`).toEqual([]);
      }
    }, 120_000);
  }
});

// Rule G3's check of old actions (spec/assurance.md "Old actions"): a 0.8 run that would claim the effect while an
// action of a run without a scheme can still send stops for a person, naming the least such operation key.
const OPEN = new Set(["unknown_outcome", "awaiting_authorization", "prepared_after_not_applied", "two_open", "dispatched"]);

describe("a 0.8 run beside the runs the release 1.0.0 left", () => {
  for (const c of CASES) {
    const recorded = fixture.cases[c.name]!;
    it(`${c.name}: ${OPEN.has(c.name) ? "stops with operation_held (legacy_open)" : "claims and sends"}`, async () => {
      const w = await restored(recorded.rows, recorded.blobs, recorded.stimuli[0]!.server, trusted);
      const r = check(ordersSource("0.8"), "mdt");
      const pkg = buildPackage(r.program!, w.pkg.lock, undefined, undefined);
      const open = await w.db.query<{ operation_key: string; state: string; run_id: string }>(
        "select a.operation_key, a.state, a.run_id from actions a join runs r on r.run_id = a.run_id where a.state in ('dispatched', 'unknown_outcome') or (a.state = 'prepared' and r.state not in ('succeeded', 'failed', 'cancelled')) order by a.operation_key",
      );
      const run = await w.rt.startRun({ pkg, workflow: "PostOne", input: { m: match("INV-1") }, runId: "g3" });
      if (!OPEN.has(c.name)) {
        expect(open).toEqual([]);
        expect(run.state).toBe("succeeded");
        // One claim, the new run's, and one send; nothing of the old runs is sent again. The business key is the fixture's own
        // (INV-1: the confirmed action of the old run has it too), which the transition cannot tell: it sends once more, a known limit.
        expect(await w.db.query("select owner_run, state from operations")).toEqual([{ owner_run: "g3", state: "confirmed" }]);
        const sent = w.s.sent.filter((x) => x.tool === "post_draft_invoice").map((x) => x.arguments as Obj);
        expect(sent).toHaveLength(1);
        expect((sent[0]!["m"] as Obj)["invoice_no"]).toBe("INV-1");
        return;
      }
      expect(run.state).toBe("attention_required");
      const held = (run.attention as Obj)["operation_held"] as Obj;
      expect(held).toMatchObject({ reason: "legacy_open", owner_run: open[0]!.run_id, owner_operation: open[0]!.operation_key, owner_state: open[0]!.state });
      expect(await w.db.query("select * from operations")).toEqual([]);
      expect(w.s.sent.filter((x) => x.tool === "post_draft_invoice")).toEqual([]);
    }, 60_000);
  }
});
