// Rule G2 of 0.8 (spec/assurance.md "The gate rule", MDT-E0240) against the real interpreter, stage A: each row
// program of the rule (crates/mandate-check/tests/gates/) is run as a pair that differs only in what a model gives
// (g2-oracle.ts), under the base schedule, and held to the assertion `assess`.
//
// - A row the checker accepts: no checked effect may follow the place where the two runs part with no gate between.
//   A breach is either a hole of the rule or a fault of this test; the report beside it says which events made it.
// - A row the checker refuses with `reason` `branch`, `loop` or `early_return` is run relabelled 0.7, which has no G2
//   and runs the same (gates_0_8_rule.rs `no_program_gets_e0240_as_0_7`): its pair should breach. How many do is the
//   strength of the test, reported at the end with the reason of each miss; nothing is asserted of it. These run only
//   with G2_STRENGTH set.
//
// G2_REPORT names a file the report is written to (JSON, no times), to compare two executions byte for byte; G2_PAIRS
// adds each pair's events to the notes; G2_UNDER relabels every row (to read the rows on a compiler of 0.7).

import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { afterAll, describe, expect, inject, it } from "vitest";
import { note, REPORT_KEY } from "../../bridge/test/compiler-setup.js";
import { assess, judge, NotRun, observeVerify, relabelTo, runPair, seeds, shown, type Run } from "./g2-oracle.js";
import { closeAll } from "./helpers.js";

afterAll(closeAll);
observeVerify();

const GATE_REASONS = ["branch", "loop", "early_return"];

/** The workflow a row runs: `Run`, else the last workflow it defines. */
function workflowOf(text: string): string {
  const names = [...text.matchAll(/^workflow (\w+)\(/gm)].map((m) => m[1]!);
  return names.includes("Run") ? "Run" : names.at(-1)!;
}

interface Row {
  name: string;
  group: "accepted" | "refused";
  reasons: string[];
  outcome: "breach" | "held" | "same" | "error" | "approved apart" | "not run";
  parted?: number;
  breaches?: string[];
  states?: string[];
  why?: string;
  pair?: string;
}

const report: Row[] = [];
const times: number[] = [];

/** Runs a row's pair and reads it; a row that does not run is reported as such. */
async function pair(name: string, text: string, group: Row["group"], reasons: string[]): Promise<Row> {
  const wf = workflowOf(text);
  let a: Run, b: Run;
  try {
    [a, b] = await runPair(text, wf);
  } catch (e) {
    if (!(e instanceof NotRun) && !(e instanceof Error && "code" in e)) throw e;
    const row: Row = { name, group, reasons, outcome: "not run", why: (e instanceof Error ? e.message : String(e)).slice(0, 300) };
    report.push(row);
    return row;
  }
  times.push(a.ms, b.ms);
  const r = assess(a.events, b.events);
  const misfits = [...a.misfits, ...b.misfits];
  const row: Row = {
    name,
    group,
    reasons,
    outcome: r.parted === undefined ? "same" : r.error ? "error" : r.breaches.length ? (r.approvedApart ? "approved apart" : "breach") : "held",
    ...(r.parted !== undefined ? { parted: r.parted } : {}),
    breaches: r.breaches.map((x) => `run ${x.run}: ${x.effect}`),
    states: [a.state, b.state].map((s, i) => (s === "failed" ? `failed ${JSON.stringify([a, b][i]!.error)}` : s)),
    ...(misfits.length || r.approvedApart ? { why: [...(misfits.length ? [`model values that did not fit: ${misfits.join(", ")}`] : []), ...(r.approvedApart ? [`a person approved a different value in each run at ${r.approvedApart}`] : [])].join("; ") } : {}),
    pair: shown(a.events, b.events, r.parted),
  };
  report.push(row);
  return row;
}

const all = seeds();
const under = process.env["G2_UNDER"];
const judged = all.map((s) => {
  const text = under ? relabelTo(s.text, under) : s.text;
  return { ...s, text, j: judge(text) };
});
const accepted = judged.filter((s) => s.j.accepted);
const refused = process.env["G2_STRENGTH"] ? judged.filter((s) => s.j.reasons.some((r) => GATE_REASONS.includes(r))) : [];

describe("G2 against the interpreter: a model's answers alone never reach a checked effect ungated (stage A)", () => {
  it.each(accepted.map((s) => [s.name, s] as const))("%s: accepted, and its pair holds", async (_, s) => {
    const row = await pair(s.name, s.text, "accepted", []);
    if (row.outcome === "breach") expect.fail(`${s.name}: ${row.breaches!.join("; ")}\n${row.pair}`);
  });

  it.each(refused.map((s) => [s.name, s] as const))("%s: refused for a gate, run as 0.7, its pair is read", async (_, s) => {
    const text = relabelTo(s.text, "0.7");
    const j = judge(text);
    if (!j.accepted) {
      report.push({ name: s.name, group: "refused", reasons: s.j.reasons, outcome: "not run", why: `as 0.7: ${j.errors.join(", ")}` });
      return;
    }
    await pair(s.name, text, "refused", s.j.reasons);
  });
});

afterAll(() => {
  const count = (g: Row["group"], o: Row["outcome"]) => report.filter((r) => r.group === g && r.outcome === o).length;
  const tally = (g: Row["group"]) => (["breach", "held", "same", "error", "approved apart", "not run"] as const).map((o) => `${o} ${count(g, o)}`).join(", ");
  const body = JSON.stringify(report.sort((x, y) => (x.group + x.name < y.group + y.name ? -1 : 1)), null, 1);
  const digest = createHash("sha256").update(body).digest("hex").slice(0, 16);
  if (process.env["G2_REPORT"]) writeFileSync(process.env["G2_REPORT"], body);
  const sorted = [...times].sort((x, y) => x - y);
  const lines = [
    `g2 oracle: ${all.length} seeds${under ? ` (all as ${under})` : ""}; accepted ${accepted.length}: ${tally("accepted")}`,
    `g2 oracle: refused for a gate ${refused.length}: ${tally("refused")}`,
    `g2 oracle: ${times.length} runs, ${(times.reduce((x, y) => x + y, 0) / 1000).toFixed(1)} s in runs, median ${(sorted[sorted.length >> 1] ?? 0).toFixed(0)} ms, max ${(sorted.at(-1) ?? 0).toFixed(0)} ms; report sha256 ${digest}`,
    ...report.filter((r) => r.outcome !== "held" || r.group === "accepted").filter((r) => !(r.group === "accepted" && r.outcome === "same")).map((r) => `g2 oracle: ${r.group} ${r.name} [${r.reasons.join(",")}] ${r.outcome}${r.breaches?.length ? `: ${r.breaches.join("; ")}` : ""}${r.why ? ` (${r.why})` : ""}${r.states && r.outcome !== "breach" ? ` states ${r.states.join(" | ")}` : ""}${r.outcome !== "held" && r.pair && process.env["G2_PAIRS"] ? `\n${r.pair}` : ""}`),
  ];
  note(inject(REPORT_KEY as never), lines.join("\n"));
});
