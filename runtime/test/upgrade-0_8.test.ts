// The upgrade check of language 0.8 (work plan G0, "Yükseltme testleri"; spec/assurance.md "Acceptance"): what the
// release 1.0.0 stored and approved is read by the code with 0.8 in it as the release read it. The fixture
// (test/fixtures/upgrade-1.0.0.json) was recorded by the release itself, commit 3c4a87d (test/upgrade-record.test.ts),
// for a package of 0.7 and a package of 0.6, each locked, and each with:
//
// - a run of it that was waiting on a question when the store was written out: every row of the store, and the bytes
//   of its artifacts, as the release wrote them (for the package of 0.7, also the approval of its card, a signed
//   decision by the accountant: a program of 0.6 has no owner and no card);
// - the answer to that question, signed by the accountant on the wait as it stood, and what the release did with it:
//   the run's state and result, its events by type, the status of its replay, and the state of a second run started
//   under the same package;
// - what the compiler gave for the program under its lock (a check with the diagnostics whole, the hashes, and for the
//   program of 0.7 its card in Markdown and in HTML), and the digest of the package.
//
// Here the rows are written into an empty store (PGlite, or the PostgreSQL named by MANDATE_TEST_DATABASE_URL), and
// the code under test is made to start, resume and replay: the run goes on from where the release left it, ends as it
// ended, and replays; a second run starts under the package of 1.0.0 (for 0.7, under its approval, which the runtime
// checks again as it does at every start). Nothing of the fixture is edited by hand: a change of what the code
// observes shows here, and the fixture is recorded again only by a commit that says why.

import { readFileSync } from "node:fs";
import { afterAll, describe, expect, it } from "vitest";
import { TrustedKeys } from "../src/evidence.js";
import { buildPackage, type Lock, type Package } from "../src/runtime.js";
import { closeAll, world } from "./helpers.js";
import { lockOf, observed, restoreBlobs, restoreRows, SOURCE_06, SOURCE_07, WORKFLOW, type Observed } from "./upgrade-fixture.js";

afterAll(closeAll);

interface Recorded {
  package: Package;
  observed: Observed;
  approval: unknown;
  approved: string | null;
  rows: Record<string, unknown[]>;
  blobs: Record<string, string>;
  waiting: { state: string; revision: number };
  answer: never;
  outcome: { state: string; result: unknown; events: string[]; replay: string; second_state: string };
}

interface Fixture {
  format: string;
  recorded_at: string;
  public_key: string;
  lock: Lock;
  "0.7": Recorded;
  "0.6": Recorded;
}

const fixture = JSON.parse(readFileSync(new URL("fixtures/upgrade-1.0.0.json", import.meta.url), "utf8")) as Fixture;

const CASES = [
  { language: "0.7" as const, source: SOURCE_07, approved: true },
  { language: "0.6" as const, source: SOURCE_06, approved: false },
];

describe("what the release 1.0.0 recorded, under the code with 0.8", () => {
  it("is the fixture of the release 1.0.0", () => {
    expect(fixture.format).toBe("mandate/upgrade-fixture/0.2");
    expect(fixture.recorded_at).toBe("3c4a87d");
    expect(fixture["0.7"].package.program.language).toBe("mandate/0.7");
    expect(fixture["0.6"].package.program.language).toBe("mandate/0.6");
  });

  for (const { language, source, approved } of CASES) {
    const recorded = fixture[language];

    it(`gives the same check, hashes, card and package digest for the ${language} program under its lock`, () => {
      const lock = lockOf(Object.values(fixture.lock.members!)[0]!.keys[0]!);
      expect(lock).toEqual(fixture.lock);
      const now = observed(source, lock);
      expect(now).toEqual(recorded.observed);
      expect(now.package).toBe(recorded.package.hash);
      expect(now.card === null).toBe(language === "0.6");
      // The package the code builds is the package the release stored, whole.
      expect(JSON.parse(JSON.stringify(buildPackage(JSON.parse(JSON.stringify(recorded.package.program)), lock)))).toEqual(JSON.parse(JSON.stringify(recorded.package)));
    });

    it(`starts, resumes and replays the ${language} run the release left waiting, and starts another of the package`, async () => {
      const keys = new TrustedKeys([fixture.public_key]);
      // The store is empty: `world` truncates it. Its own package is the one built from the text; the run is the release's.
      const w = await world(source, { lock: fixture.lock, decisions: { keys } });
      expect(w.pkg.hash).toBe(recorded.package.hash);
      await restoreRows(w.db, recorded.rows);
      await restoreBlobs(w.rt.artifacts.blobs, recorded.blobs);

      // The run is where the release left it, waiting on its question.
      const waiting = await w.rt.getRun("up-1");
      expect(waiting.state).toBe(recorded.waiting.state);
      expect(waiting.revision).toBe(recorded.waiting.revision);
      // The approval of 1.0.0 (a package with an owner has one) is stored and still holds: it is read back under the lock it was signed for.
      const approvals = await w.rt.journal.envelopeApprovals(recorded.package.hash);
      expect(approvals.map((a) => a.record.member)).toEqual(approved ? ["ana"] : []);

      // It resumes with the answer the release was given, and ends as it ended.
      const after = await w.rt.submitInput("up-1", { sender: "upgrade", messageId: "m1" }, { value: "yes", signed: recorded.answer });
      expect(after.state, JSON.stringify(after.error ?? after.attention)).toBe(recorded.outcome.state);
      expect(after.result).toEqual(recorded.outcome.result);
      expect((await w.rt.journal.events("up-1")).map((e) => e.type)).toEqual(recorded.outcome.events);

      // It replays, reaching nothing outside.
      expect((await w.rt.replayRun("up-1")).status).toBe(recorded.outcome.replay);

      // A second run of the package starts as the release's did.
      const second = await w.rt.startRun({ pkg: recorded.package, workflow: WORKFLOW, input: { note: "made-up" }, runId: "up-2", mode: "design" });
      expect(second.state).toBe(recorded.outcome.second_state);
    }, 120_000);
  }
});
