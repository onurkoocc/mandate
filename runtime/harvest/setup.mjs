import { afterEach, beforeAll, beforeEach, vi } from "vitest";
import { CLASS_STEPS } from "./entries.mjs";
import { beginTest, endTest, patchClass, patchDatabases, patchRuntime, patchVi } from "./recorder.mjs";

const dir = process.env.MANDATE_HARVEST_RAW;
if (!dir) throw new Error("The harvest needs MANDATE_HARVEST_RAW: run it through runtime/harvest/run.mjs.");

patchDatabases();
patchVi(vi);

const MODULES = {
  "mcp-client": () => import("../src/mcp-client.js"),
  connectors: () => import("../src/connectors.js"),
  artifacts: () => import("../src/artifacts.js"),
  github: () => import("../src/github.js"),
  "egress/client": () => import("../src/egress/client.js"),
};

beforeAll(async () => {
  const [{ Runtime }, { Journal }, { Faults }, { SimClock }, { systemProbe }, { CHECK_MS }, { attentionFacts }] = await Promise.all([
    import("../src/runtime.js"),
    import("../src/journal.js"),
    import("../src/faults.js"),
    import("../src/sim.js"),
    import("../src/fitness.js"),
    import("../src/plan.js"),
    import("@mandate/bridge"),
  ]);
  patchRuntime({ Runtime, Journal, Faults, SimClock, systemProbe, CHECK_MS, attentionFacts });
  for (const c of CLASS_STEPS) patchClass(c.module, (await MODULES[c.module]())[c.name], c.methods);
});

const titles = (t) => (t?.suite ? [...titles(t.suite), t.name] : t?.name && t.type !== "suite" ? [t.name] : t?.name ? [t.name] : []);

beforeEach(() => beginTest());

afterEach(async ({ task }) => {
  const file = task.file.filepath.replaceAll("\\", "/").replace(/^.*\/runtime\/test\//, "");
  await endTest({ file, test: titles(task).join(" > "), failed: task.result?.state === "fail" }, dir);
});
