// Records the fixture of the upgrade check (test/upgrade-0_8.test.ts) from the code it runs on, which for the fixture
// that is committed was the release 1.0.0 (commit 3c4a87d). It does nothing unless MANDATE_RECORD_UPGRADE is set, and
// the variable is the commit the code under it is at, which the fixture then names (`recorded_at`); without a commit
// (seven to forty hexadecimal digits) it refuses to record. It prints the fixture between two marker lines, so that
// whoever records it takes it from the output:
//
//   git clone <repository> r && cd r && git checkout <commit>
//   # copy test/upgrade-fixture.ts and this file into runtime/test/, then, with the compiler built (npm run build:wasm):
//   MANDATE_RECORD_UPGRADE=$(git rev-parse --short=7 HEAD) npx vitest run test/upgrade-record.test.ts   (in runtime/)
//
// It uses nothing that 0.8 adds, and it runs on the release it records: the interface it needs is 1.0.0's. The keys are
// made for the recording and never stored; what is stored is the signed decisions, which the code under test checks
// against the public key it is given (the member's key in the lock is that key's id).

import { afterAll, describe, expect, it } from "vitest";
import { payloadOf, shownPackage, signDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { closeAll, world } from "./helpers.js";
import { dumpBlobs, dumpRows, lockOf, observed, SOURCE_06, SOURCE_07, WORKFLOW } from "./upgrade-fixture.js";

afterAll(closeAll);

const commit = process.env["MANDATE_RECORD_UPGRADE"];

describe("the recording of the upgrade fixture", () => {
  it.skipIf(commit === undefined)("prints the fixture of a 0.7 and a 0.6 package, each locked, with a run waiting on a question", async () => {
    if (!/^[0-9a-f]{7,40}$/.test(commit ?? "")) throw new Error("MANDATE_RECORD_UPGRADE must be the commit the code is at (seven to forty hexadecimal digits): the fixture names it");
    const ana = EvidenceSigner.generate();
    const lock = lockOf(ana.keyId);
    const keys = new TrustedKeys([ana.publicKey]);

    // One package of `source` under the lock, a design run of it started and left waiting on its question, then what the
    // release does with the answer. A package of 0.7 has an owner, so its card is approved by the accountant first.
    const record = async (source: string, approve: boolean) => {
      const w = await world(source, { lock, decisions: { keys } });
      const at = (): Date => new Date(w.adapters.clock.now());
      const approval = approve ? signDecision(ana, shownPackage(w.pkg.hash, "accountant"), { kind: "envelope", member: "ana", at: at() }) : null;
      const approved = approval ? await w.rt.approveEnvelope(w.pkg, approval) : null;
      const run = await w.rt.startRun({ pkg: w.pkg, workflow: WORKFLOW, input: { note: "made-up" }, runId: "up-1", mode: "design" });
      expect(run.state).toBe("waiting");
      const rows = await dumpRows(w.db);
      const blobs = await dumpBlobs(w.rt.artifacts.blobs, rows);
      // The answer, signed on the wait as it stands in the rows.
      const answer = signDecision(ana, await w.rt.shown("up-1", "wait"), { kind: "answer", member: "ana", payload: payloadOf.answer("yes"), at: at() });
      const waiting = await w.rt.getRun("up-1");
      const after = await w.rt.submitInput("up-1", { sender: "upgrade", messageId: "m1" }, { value: "yes", signed: answer });
      const events = (await w.rt.journal.events("up-1")).map((e) => e.type);
      const replay = await w.rt.replayRun("up-1");
      const second = await w.rt.startRun({ pkg: w.pkg, workflow: WORKFLOW, input: { note: "made-up" }, runId: "up-2", mode: "design" });
      return {
        package: w.pkg,
        observed: observed(source, lock),
        approval,
        approved,
        rows,
        blobs,
        waiting: { state: waiting.state, revision: waiting.revision },
        answer,
        outcome: { state: after.state, result: after.result, events, replay: replay.status, second_state: second.state },
      };
    };

    const fixture = {
      format: "mandate/upgrade-fixture/0.2",
      recorded_at: commit,
      public_key: ana.publicKeyPem(),
      lock,
      "0.7": await record(SOURCE_07, true),
      "0.6": await record(SOURCE_06, false),
    };
    process.stdout.write(`\nMANDATE_UPGRADE_FIXTURE_BEGIN\n${JSON.stringify(fixture, null, 2)}\nMANDATE_UPGRADE_FIXTURE_END\n`);
  }, 120_000);
});
