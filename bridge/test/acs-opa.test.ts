// The ACS target (spec/executors.md, "ACS target"; case X05): the Rego the Rust compiler generates for an agent
// (`acsTarget` of the bridge, door-backed), evaluated by a real OPA when MANDATE_OPA names one: a path to the `opa`
// binary, or `docker` for the openpolicyagent/opa:1.4.2 image. CI runs this file with MANDATE_OPA set and fails the
// step if it was skipped (scripts/assert-ran.mjs). Without MANDATE_OPA it is skipped; the structure of the target is
// held by the stored outputs the Rust compiler is held to (vectors/README.md).
//
// Until the TypeScript reference compiler was retired (tag `ts-reference-final`), this was the gated part of its
// test/acs.test.ts, evaluating the reference's Rego.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { acsTarget, check, type Lock } from "../src/index.js";
import { modulePath } from "../src/wasm/module.js";

const fixbug = readFileSync(new URL("../../fixtures/fixbug/fixbug.mdt", import.meta.url), "utf8");
const lock = JSON.parse(readFileSync(new URL("../../fixtures/fixbug/mandate.lock.json", import.meta.url), "utf8")) as Lock;

function target(src = fixbug, l: Lock | undefined = lock) {
  const r = check(src, "mdt", l ? { lock: l } : {});
  expect(r.diagnostics.filter((d) => d.severity === "error")).toEqual([]);
  return acsTarget(r.program!, {}, l);
}

const OPA = process.env["MANDATE_OPA"];

describe.skipIf(!OPA || !existsSync(modulePath()))("the generated Rego on a real OPA (X05)", () => {
  it("allows calls inside the grant and denies everything else, failing closed", () => {
    const t = target();
    const dir = mkdtempSync(join(tmpdir(), "mandate-acs-"));
    try {
      mkdirSync(join(dir, "Implementer"));
      writeFileSync(join(dir, "Implementer", "policy.rego"), t.agents["Implementer"]!.rego);
      const budgets = { token_count: 10, cost_usd: 0.5, elapsed_seconds: 3, tool_call_count: 1 };
      const pi = (point: string, value: unknown, extra: Record<string, unknown>, version = t.binding, b: Record<string, number> = budgets) => ({
        intervention_point: point,
        policy_target: { kind: null, path: "", value },
        snapshot: { envelope: { agent: { id: "Implementer", version }, budgets: b }, ...extra },
        annotations: {},
        tool: null,
      });
      const tool = (name: string, args: Record<string, unknown>, version?: string, b?: Record<string, number>) => pi("pre_tool_call", args, { tool_call: { name, args } }, version, b);
      const cases: Record<string, [unknown, string]> = {
        binding_mismatch: [tool("finish", {}, "1.0"), "mandate_binding_mismatch"],
        counter_missing: [tool("finish", {}, undefined, { token_count: 1 }), "mandate_budget_counter_missing"],
        exhausted: [tool("finish", {}, undefined, { ...budgets, cost_usd: 17.6 }), "mandate_budget_exhausted"],
        write_ok: [tool("write_file", { path: "src/a.ts", content: "x" }), "allow"],
        write_outside: [tool("write_file", { path: "test/x.ts", content: "x" }), "mandate_outside_grant"],
        traversal: [tool("write_file", { path: "src/../../etc/passwd", content: "x" }), "mandate_outside_grant"],
        prefix_trick: [tool("write_file", { path: "/work/repo/srcevil/x", content: "x" }), "mandate_outside_grant"],
        read_outside: [tool("read_file", { path: "/etc/passwd" }), "mandate_outside_grant"],
        run_ok: [tool("run", { command: "mvn", args: ["-q", "test", "-Dx"] }), "allow"],
        run_bad_prefix: [tool("run", { command: "mvn", args: ["deploy"] }), "mandate_outside_grant"],
        effect_tool: [tool("create_pull_request", { repo: "x" }), "mandate_outside_grant"],
        missing_path: [tool("read_file", {}), "mandate_outside_grant"],
        model_ok: [pi("pre_model_call", {}, { model: { name: "claude-opus-5-5" } }), "allow"],
        model_other: [pi("pre_model_call", {}, { model: { name: "other" } }), "mandate_model_not_locked"],
        input_ok: [pi("input", {}, { input: { body: "x", ifc: { source_labels: ["internal", "public"] } } }), "allow"],
        input_confidential: [pi("input", {}, { input: { body: "x", ifc: { source_labels: ["confidential"] } } }), "mandate_data_class"],
        input_empty: [pi("input", {}, { input: { body: "x", ifc: { source_labels: [] } } }), "mandate_labels_missing"],
        input_no_labels: [pi("input", {}, { input: { body: "x" } }), "mandate_labels_missing"],
      };
      for (const [name, [input, expected]] of Object.entries(cases)) {
        writeFileSync(join(dir, `${name}.json`), JSON.stringify(input));
        const args = ["eval", "-f", "raw", "-d", "Implementer", "-i", `${name}.json`, "data.mandate.implementer.verdict"];
        const out =
          OPA === "docker"
            ? execFileSync("docker", ["run", "--rm", "-v", `${dir}:/w`, "-w", "/w", "openpolicyagent/opa:1.4.2", ...args], { encoding: "utf8", env: { ...process.env, MSYS_NO_PATHCONV: "1" } })
            : execFileSync(OPA!, args, { cwd: dir, encoding: "utf8" });
        const verdict = JSON.parse(out) as { decision: string; reason?: string };
        expect({ name, got: verdict.decision === "allow" ? "allow" : verdict.reason }).toEqual({ name, got: expected });
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }, 300_000);
});
