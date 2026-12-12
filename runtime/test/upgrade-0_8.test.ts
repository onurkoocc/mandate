// The upgrade check of language 0.8 (work plan G0, "Yükseltme testleri"; spec/assurance.md "Acceptance"): what the
// release 1.0.0 stored and approved is read by the code with 0.8 in it as the release read it. The fixture
// (test/fixtures/upgrade-1.0.0.json) was recorded by the release itself, commit 3c4a87d (test/upgrade-record.test.ts):
//
// - a package of 0.7, locked, whose card the accountant approved (a signed decision), and a run of it that was waiting
//   on a question when the store was written out: every row of the store, as the release wrote it;
// - the answer to that question, signed by the accountant on the wait as it stood, and what the release did with it:
//   the run's state and result, its events by type, the status of its replay, and the state of a second run started
//   under the same approval;
// - what the compiler gave for the 0.7 program and for a 0.6 program (a check, the hashes, the card), and the digests
//   of both packages.
//
// Here the rows are written into an empty store (PGlite, or the PostgreSQL named by MANDATE_TEST_DATABASE_URL), and
// the code under test is made to start, resume and replay: the run goes on from where the release left it, ends as it
// ended, and replays; a second run starts under the approval of 1.0.0, which the runtime checks again as it does at
// every start. Nothing of the fixture is edited by hand: a change of what the code observes shows here, and the fixture
// is recorded again only by a commit that says why.

import { readFileSync } from "node:fs";
import { afterAll, describe, expect, it } from "vitest";
import { TrustedKeys } from "../src/evidence.js";
import { buildPackage, type Lock, type Package } from "../src/runtime.js";
import { closeAll, world } from "./helpers.js";
import { lockOf, observed, restoreBlobs, restoreRows, SOURCE_06, SOURCE_07, WORKFLOW, type Observed } from "./upgrade-fixture.js";

afterAll(closeAll);

interface Fixture {
  format: string;
  recorded_at: string;
  public_key: string;
  lock: Lock;
  package_07: Package;
  observed_07: Observed;
  approval: unknown;
  approved: string;
  rows: Record<string, unknown[]>;
  blobs: Record<string, string>;
  waiting: { state: string; revision: number };
  answer: never;
  outcome: { state: string; result: unknown; events: string[]; replay: string; second_state: string };
  package_06: Package;
  observed_06: Observed;
}

const fixture = JSON.parse(readFileSync(new URL("fixtures/upgrade-1.0.0.json", import.meta.url), "utf8")) as Fixture;

describe("what the release 1.0.0 recorded, under the code with 0.8", () => {
  it("is the fixture of the release 1.0.0", () => {
    expect(fixture.format).toBe("mandate/upgrade-fixture/0.1");
    expect(fixture.recorded_at).toBe("3c4a87d");
    expect(fixture.package_07.program.language).toBe("mandate/0.7");
    expect(fixture.package_06.program.language).toBe("mandate/0.6");
  });

  it("gives the same check, hashes, card and package digest for the 0.7 program under its lock", () => {
    const lock = lockOf(Object.values(fixture.lock.members!)[0]!.keys[0]!);
    expect(lock).toEqual(fixture.lock);
    const now = observed(SOURCE_07, lock);
    expect(now).toEqual(fixture.observed_07);
    expect(now.package).toBe(fixture.package_07.hash);
    // The package the code builds is the package the release stored, whole.
    expect(JSON.parse(JSON.stringify(buildPackage(JSON.parse(JSON.stringify(fixture.package_07.program)), lock)))).toEqual(JSON.parse(JSON.stringify(fixture.package_07)));
  });

  it("gives the same check, hashes and package digest for a 0.6 program under its lock", () => {
    const now = observed(SOURCE_06, fixture.lock);
    expect(now).toEqual(fixture.observed_06);
    expect(now.card).toBeNull();
    expect(now.package).toBe(fixture.package_06.hash);
  });

  it("starts, resumes and replays the 0.7 run the release left waiting, and starts another under the approval of 1.0.0", async () => {
    const keys = new TrustedKeys([fixture.public_key]);
    // The store is empty: `world` truncates it. Its own package is the one built from the text; the run is the release's.
    const w = await world(SOURCE_07, { lock: fixture.lock, decisions: { keys } });
    expect(w.pkg.hash).toBe(fixture.package_07.hash);
    await restoreRows(w.db, fixture.rows);
    await restoreBlobs(w.rt.artifacts.blobs, fixture.blobs);

    // The run is where the release left it, waiting on its question.
    const waiting = await w.rt.getRun("up-1");
    expect(waiting.state).toBe(fixture.waiting.state);
    expect(waiting.revision).toBe(fixture.waiting.revision);
    // The approval of 1.0.0 is stored and still holds: it is read back under the lock it was signed for.
    const approvals = await w.rt.journal.envelopeApprovals(fixture.package_07.hash);
    expect(approvals.map((a) => a.record.member)).toEqual(["ana"]);

    // It resumes with the answer the release was given, and ends as it ended.
    const after = await w.rt.submitInput("up-1", { sender: "upgrade", messageId: "m1" }, { value: "yes", signed: fixture.answer });
    expect(after.state, JSON.stringify(after.error ?? after.attention)).toBe(fixture.outcome.state);
    expect(after.result).toEqual(fixture.outcome.result);
    expect((await w.rt.journal.events("up-1")).map((e) => e.type)).toEqual(fixture.outcome.events);

    // It replays, reaching nothing outside.
    expect((await w.rt.replayRun("up-1")).status).toBe(fixture.outcome.replay);

    // A second run of the package starts under the approval the release took, as the release's did.
    const second = await w.rt.startRun({ pkg: fixture.package_07, workflow: WORKFLOW, input: { note: "made-up" }, runId: "up-2", mode: "design" });
    expect(second.state).toBe(fixture.outcome.second_state);
  }, 120_000);
});
