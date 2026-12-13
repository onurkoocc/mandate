// Records the upgrade fixture of connector runs (upgrade-connectors.ts) from the code it runs on, which for the fixture
// that is committed (test/fixtures/upgrade-1.0.0-connectors.json) was the release 1.0.0, commit 3c4a87d. It does
// nothing unless MANDATE_RECORD_UPGRADE_CONNECTORS is set to the commit the code under it is at (seven to forty
// hexadecimal digits), which the fixture names; it prints the fixture between two marker lines:
//
//   git clone <repository> r && cd r && git checkout <commit>
//   # copy test/upgrade-fixture.ts, test/operations-world.ts, test/upgrade-connectors.ts and this file into
//   # runtime/test/, then, with the compiler built (npm run build && npm run build:wasm), in runtime/:
//   MANDATE_RECORD_UPGRADE_CONNECTORS=$(git rev-parse --short=7 HEAD) npx vitest run test/upgrade-connectors-record.test.ts
//
// Alice's key is made for the recording and never stored: the fixture holds her public key and the decisions she
// signed, which the code under test checks against it.

import { afterAll, describe, it } from "vitest";
import { EvidenceSigner } from "../src/evidence.js";
import { closeAll } from "./helpers.js";
import { ordersLock, ordersSource, servers } from "./operations-world.js";
import { CASES, FORMAT, recordCase, type RecordedCase } from "./upgrade-connectors.js";

afterAll(closeAll);

const commit = process.env["MANDATE_RECORD_UPGRADE_CONNECTORS"];

describe("the recording of the upgrade fixture of connector runs", () => {
  it.skipIf(commit === undefined)("prints the fixture: each case's rows, and what the code did for each stimulus", async () => {
    if (!/^[0-9a-f]{7,40}$/.test(commit ?? "")) throw new Error("MANDATE_RECORD_UPGRADE_CONNECTORS must be the commit the code is at (seven to forty hexadecimal digits): the fixture names it");
    const alice = EvidenceSigner.generate();
    const cases: Record<string, RecordedCase> = {};
    for (const c of CASES) cases[c.name] = await recordCase(c, alice);
    const fixture = {
      format: FORMAT,
      recorded_at: commit,
      store: process.env["MANDATE_TEST_DATABASE_URL"] ? "postgresql" : "pglite",
      public_key: alice.publicKeyPem(),
      key_id: alice.keyId,
      source: ordersSource("0.7"),
      lock: await ordersLock(servers(), alice.keyId),
      cases,
    };
    process.stdout.write(`\nMANDATE_UPGRADE_CONNECTORS_BEGIN\n${JSON.stringify(fixture, null, 2)}\nMANDATE_UPGRADE_CONNECTORS_END\n`);
  }, 600_000);
});
