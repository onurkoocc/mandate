// The upgrade check of connector runs (work plan, "Yükseltme testleri"; rule G3): runs of a 0.7 program that writes to
// a connector, stopped by the release 1.0.0 in each state rule G3 must read, are given the stimuli the release was
// given, and the code of now does what the release did. The fixture (test/fixtures/upgrade-1.0.0-connectors.json) was
// recorded by the release itself, commit 3c4a87d (test/upgrade-connectors-record.test.ts); its cases and stimuli are
// in test/upgrade-connectors.ts. Nothing of the fixture is edited by hand: it is recorded again only by a commit that
// says why.

import { readFileSync } from "node:fs";
import { afterAll, describe, expect, it } from "vitest";
import { verifyExport } from "../src/journal-chain.js";
import type { Lock } from "../src/runtime.js";
import { closeAll } from "./helpers.js";
import { logged, ordersLock, ordersSource, servers, type OWorld } from "./operations-world.js";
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
      }
    }, 120_000);
  }
});
