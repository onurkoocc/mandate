// Rule G2 of 0.8 (spec/assurance.md "The gate rule", MDT-E0240) against the real interpreter: each row program of the
// rule (crates/mandate-check/tests/gates/) and each mutant of one (g2-mutants.ts) is run as pairs that differ only in
// what a model gives, one pair under each schedule (g2-oracle.ts `SCHEDULES`), and held to the assertions.
//
// - A program the checker accepts: in no pair may a checked effect follow the place where the two runs part with no
//   gate between (`assess`), and no verify whose contract has no independent criterion may decide by its outcome
//   alone whether a person is asked (`ungrounded`). An accepted program that breaches is a finding for the checker:
//   it is listed in `FINDINGS` with its reason, so that the test stays runnable, and a listed one that holds fails.
//   A row runs under every schedule; a kept mutant, within CI's time, under the base schedule alone.
// - With G2_STRENGTH set (every accepted program then runs under every schedule): a program the checker refuses (a row, or a mutant refused for a gate) is run relabelled 0.7,
//   which has no G2 and runs the same (gates_0_8_rule.rs `no_program_gets_e0240_as_0_7`), and its pairs are read:
//   how many breach is the strength of the test, and of the rows readers found the rule wrongly accepted (`HOLES`),
//   the recall. Nothing is asserted of them; the notes give the numbers and the reason of each miss.
//
// What the test cannot see, and so does not assert:
//
// - data flow: which name a value reaches an effect through. After a person approved a model's value, the two runs
//   differ in what the person approved too ("approved apart"), and the test cannot tell a branch on the approved name
//   from one on the model's; `waivable_criterion` and `peeked_argument` are about what a value carries, and a pair
//   shows it only where it changes the events;
// - whether an error happens, which the rule reads as no model branch: a pair whose runs part where one of them fails
//   is reported ("error"), not held to the assertion;
// - the paths the checker over-approximates: a `par`'s branches and a handler's edges are alternatives in its graph,
//   while a run takes them all, so a refusal for such a path has no pair that shows it;
// - a program that declares a connector, for which the test configures no server;
// - a question that fails: the runtime refuses to start a run whose questions are bounded above its `asks` limit,
//   and a question with no deadline fails no other way, so the handlers of `human.ask`'s error never run;
// - a verify whose subject is a model's output but whose criteria read none of it: its outcome is the same in both
//   runs, so `ungrounded_verify` of such a verify has no pair that shows it;
// - a schedule a base run never reaches (a run with no tool is not run with failing tools), and the model's values
//   beyond the two variants (`modelValue`).
//
// G2_REPORT names a file the report is written to (JSON, no times), to compare two executions byte for byte; G2_PAIRS
// adds each pair's events to the notes; G2_UNDER relabels every program (to read them on a compiler of 0.7); G2_ONLY
// keeps the programs whose name it matches (a regular expression).

import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { afterAll, describe, expect, inject, it } from "vitest";
import { note, REPORT_KEY } from "../../bridge/test/compiler-setup.js";
import { mutants } from "./g2-mutants.js";
import { assess, BASE, judge, NotRun, observeVerify, prelude, relabelTo, runPairs, SCHEDULES, seeds, shown, type Run } from "./g2-oracle.js";
import { closeAll } from "./helpers.js";

afterAll(closeAll);
observeVerify();

const GATE_REASONS = ["branch", "loop", "early_return"];

/**
 * The rows readers found the rule wrongly accepted: those added to gates/ after the commit that first added
 * gates_0_8_rule.rs (776f44f2) and refused today (`git log --diff-filter=A --name-only 776f44f2..e9b26eec --
 * crates/mandate-check/tests/gates/`).
 */
const HOLES = [
  "deleg_degrade_peek", "map_outcome", "map_outcome_peek", "approve_arg_ask", "approve_arg_ask_accept", "prompt_quote_ask", "param_return_contract",
  "par_empty", "peek_par_handled", "peek_skill_handled", "peek_unmet_value", "criteria_approve_first", "criteria_approve_review", "deleg_degrade",
  "deleg_degrade_value", "reuse_and", "reuse_arms", "reuse_if", "reuse_if_other", "reuse_nested", "reuse_or", "reuse_traced", "over_never_unmet",
  "over_return_unread", "ensures_peek", "ensures_result_param", "peek_return_error", "peek_return_unmet", "budget_verify_part", "verifier_verify",
  "param_handler", "param_map", "param_map_unmet", "param_return", "param_return_unmet", "param_or", "unread_peek", "unread_waivable", "caps_fn",
  "caps_fn_base", "caps_switch", "caps_var_base", "narrow_chain", "narrow_fn_base", "tool_narrow", "unread_verify", "narrow_delegate", "narrow_map",
  "narrow_map_fn", "narrow_ret", "bare_approve", "changeset_key", "criteria_order", "fn_named_len", "invariant_ask", "loop_decision", "peek_return",
  "prompt_quote", "record_order", "supervise_argument", "unread_argument", "union_payload", "budget_none", "budget_after", "if_note", "rejected_note",
  "unmet_batch", "unmet_pay", "unmet_tool", "map_next_item", "loop_value", "review_len", "note_no_gate", "unmet_note", "budget_verify", "fault_fn",
  "fault_try",
];

/** Accepted programs that breach: findings for the checker's writer, by name, with what breaches. None today. */
const FINDINGS: Record<string, string> = {};

/** The workflow a program runs: `Run`, else the last workflow it defines. */
function workflowOf(text: string): string {
  const names = [...text.matchAll(/^workflow (\w+)\(/gm)].map((m) => m[1]!);
  return names.includes("Run") ? "Run" : names.at(-1)!;
}

type Outcome = "breach" | "ungrounded" | "held" | "same" | "error" | "approved apart" | "not run";
/** The order an outcome of one pair weighs in a program's outcome over its schedules: the first one found wins. */
const WEIGHT: Outcome[] = ["breach", "ungrounded", "approved apart", "error", "held", "same", "not run"];

interface PairRow {
  schedule: string;
  outcome: Outcome;
  breaches?: string[];
  ungrounded?: string;
  states: string[];
  why?: string;
  pair?: string;
}

interface Row {
  name: string;
  group: "accepted" | "refused";
  /** The `reason`s of the program's E0240, as the checker of 0.8 gives them. */
  reasons: string[];
  outcome: Outcome;
  /** The outcome under the base schedule alone. */
  base: Outcome;
  pairs: PairRow[];
  why?: string;
}

const report: Row[] = [];
const times: number[] = [];

function outcomeOf(a: Run, b: Run): Omit<PairRow, "schedule"> {
  const r = assess(a.events, b.events);
  const misfits = [...a.misfits, ...b.misfits];
  const outcome: Outcome =
    r.parted === undefined ? "same" : r.error ? "error" : r.breaches.length ? (r.approvedApart ? "approved apart" : "breach") : r.ungrounded ? "ungrounded" : "held";
  const why = [...(misfits.length ? [`model values that did not fit: ${misfits.join(", ")}`] : []), ...(r.approvedApart ? [`a person approved a different value in each run at ${r.approvedApart}`] : [])];
  return {
    outcome,
    ...(r.breaches.length ? { breaches: r.breaches.map((x) => `run ${x.run}: ${x.effect}`) } : {}),
    ...(r.ungrounded ? { ungrounded: r.ungrounded } : {}),
    states: [a, b].map((x) => (x.state === "failed" ? `failed ${JSON.stringify(x.error)}` : x.state)),
    ...(why.length ? { why: why.join("; ") } : {}),
    ...(outcome !== "same" ? { pair: shown(a.events, b.events, r.parted) } : {}),
  };
}

/** Runs a program's pairs under every schedule and reads them; a program that does not run is reported as such. */
async function pairs(name: string, text: string, group: Row["group"], reasons: string[], schedules = SCHEDULES): Promise<Row> {
  let got;
  try {
    got = await runPairs(text, workflowOf(text), schedules);
  } catch (e) {
    if (!(e instanceof NotRun) && !(e instanceof Error && "code" in e)) throw e;
    const row: Row = { name, group, reasons, outcome: "not run", base: "not run", pairs: [], why: (e instanceof Error ? e.message : String(e)).slice(0, 300) };
    report.push(row);
    return row;
  }
  const rows: PairRow[] = got.pairs.map((p) => {
    times.push(p.runs[0].ms, p.runs[1].ms);
    return { schedule: p.schedule, ...outcomeOf(p.runs[0], p.runs[1]) };
  });
  const pick = (l: PairRow[]): Outcome => WEIGHT.find((o) => l.some((x) => x.outcome === o)) ?? "not run";
  const row: Row = { name, group, reasons, outcome: pick(rows), base: pick(rows.slice(0, 1)), pairs: rows };
  report.push(row);
  return row;
}

const only = process.env["G2_ONLY"] ? new RegExp(process.env["G2_ONLY"]) : undefined;
const under = process.env["G2_UNDER"];
const rows = seeds();
const programs = [...rows.map((s) => ({ ...s, mutator: undefined as string | undefined })), ...mutants(rows, prelude())]
  .filter((s) => !only || only.test(s.name))
  .map((s) => {
    const text = under ? relabelTo(s.text, under) : s.text;
    return { ...s, text, j: judge(text) };
  });
const isMutant = (s: { mutator?: string }) => s.mutator !== undefined;
const accepted = programs.filter((s) => s.j.accepted);
const strength = Boolean(process.env["G2_STRENGTH"]);
// Rows the checker refuses for any E0240; mutants only for a gate (one refused for anything else is dropped).
const refused = strength ? programs.filter((s) => !s.j.accepted && s.j.reasons.length > 0 && (!isMutant(s) || s.j.reasons.some((r) => GATE_REASONS.includes(r)))) : [];

describe("G2 against the interpreter: a model's answers alone never reach a checked effect ungated", () => {
  it.each(accepted.map((s) => [s.name, s] as const))("%s: accepted, and its pairs hold under every schedule", async (_, s) => {
    // Within CI's time a kept mutant runs under the base schedule alone; with G2_STRENGTH under every schedule.
    const row = await pairs(s.name, s.text, "accepted", [], isMutant(s) && !strength ? [BASE] : SCHEDULES);
    const bad = row.pairs.filter((p) => p.outcome === "breach" || p.outcome === "ungrounded");
    const found = bad.map((p) => `${p.schedule}: ${p.outcome} ${p.breaches?.join("; ") ?? p.ungrounded ?? ""}\n${p.pair}`).join("\n");
    if (FINDINGS[s.name] !== undefined) expect(bad.length, `${s.name} is listed as a finding (${FINDINGS[s.name]}) but holds`).toBeGreaterThan(0);
    else if (bad.length) expect.fail(`${s.name}:\n${found}`);
  });

  it.each(refused.map((s) => [s.name, s] as const))("%s: refused, run as 0.7, its pairs are read", async (_, s) => {
    const text = relabelTo(s.text, "0.7");
    const j = judge(text);
    if (!j.accepted) {
      report.push({ name: s.name, group: "refused", reasons: s.j.reasons, outcome: "not run", base: "not run", pairs: [], why: `as 0.7: ${j.errors.join(", ")}` });
      return;
    }
    await pairs(s.name, text, "refused", s.j.reasons);
  });
});

/** Whether a refused program's pairs show what its reasons say: a breach for a gate, the verify for `ungrounded_verify`. */
const fires = (r: Row, o: Outcome): boolean => (r.reasons.some((x) => GATE_REASONS.includes(x)) && o === "breach") || (r.reasons.includes("ungrounded_verify") && (o === "ungrounded" || r.pairs.some((p) => p.ungrounded)));

/** One line on why a refused program's pairs show nothing: each schedule's outcome, and the base runs' ends. */
const missed = (r: Row): string => (r.pairs.length ? `${r.pairs.map((p) => `${p.schedule} ${p.outcome}`).join(", ")}; base ends ${r.pairs[0]!.states.join(" | ")}` : (r.why ?? ""));

afterAll(() => {
  const by = (l: Row[], o: Outcome) => l.filter((r) => r.outcome === o).length;
  const tally = (l: Row[]) => WEIGHT.map((o) => `${o} ${by(l, o)}`).join(", ");
  const sorted = [...report].sort((x, y) => (x.group + x.name < y.group + y.name ? -1 : 1));
  const body = JSON.stringify(sorted, null, 1);
  const digest = createHash("sha256").update(body).digest("hex").slice(0, 16);
  if (process.env["G2_REPORT"]) writeFileSync(process.env["G2_REPORT"], body);
  const t = [...times].sort((x, y) => x - y);
  const acc = sorted.filter((r) => r.group === "accepted");
  const ref = sorted.filter((r) => r.group === "refused");
  const accRows = acc.filter((r) => !r.name.includes("~"));
  const sameAtBase = accRows.filter((r) => r.base === "same");
  const lines = [
    `g2 oracle: ${programs.filter((s) => !isMutant(s)).length} rows, ${programs.filter(isMutant).length} mutants${under ? ` (all as ${under})` : ""}; accepted ${acc.length} (${accRows.length} rows): ${tally(acc)}`,
    `g2 oracle: schedules: of ${sameAtBase.length} accepted rows whose base pair does not differ, ${sameAtBase.filter((r) => r.outcome !== "same").length} differ under another schedule`,
    `g2 oracle: ${times.length} runs, ${(times.reduce((x, y) => x + y, 0) / 1000).toFixed(1)} s in runs, median ${(t[t.length >> 1] ?? 0).toFixed(0)} ms, max ${(t.at(-1) ?? 0).toFixed(0)} ms; report sha256 ${digest}`,
    ...acc.filter((r) => r.outcome !== "held" && r.outcome !== "same").map((r) => `g2 oracle: accepted ${r.name} ${r.outcome} under ${r.pairs.filter((p) => p.outcome === r.outcome).map((p) => p.schedule).join(",")}${r.why ? ` (${r.why})` : ""}`),
  ];
  if (strength) {
    const gate = ref.filter((r) => r.reasons.some((x) => GATE_REASONS.includes(x)));
    const heldAtBase = gate.filter((r) => r.base === "held");
    lines.push(
      `g2 oracle: refused for a gate ${gate.length} (${gate.filter((r) => !r.name.includes("~")).length} rows): fire at base ${gate.filter((r) => fires(r, r.base)).length}, under any schedule ${gate.filter((r) => fires(r, r.outcome)).length}; of ${heldAtBase.length} held at base, ${heldAtBase.filter((r) => fires(r, r.outcome)).length} breach under another schedule`,
    );
    const mut = programs.filter(isMutant);
    const kept = (m: string) => mut.filter((s) => s.mutator === m);
    for (const m of [...new Set(mut.map((s) => s.mutator!))]) {
      const all = kept(m);
      const a = acc.filter((r) => r.name.endsWith(`~${m}`));
      const g = gate.filter((r) => r.name.endsWith(`~${m}`));
      lines.push(`g2 oracle: mutator ${m}: made ${all.length}, accepted ${a.length} (breach ${a.filter((r) => r.outcome === "breach").length}), refused for a gate ${g.length} (fire ${g.filter((r) => fires(r, r.outcome)).length}), dropped ${all.length - a.length - all.filter((s) => !s.j.accepted && s.j.reasons.some((x) => GATE_REASONS.includes(x))).length}`);
    }
    // The recall on the rows readers found: by reason, at base and under any schedule.
    const holes = ref.filter((r) => HOLES.includes(r.name));
    const reasonOf = (r: Row) => (r.reasons.some((x) => GATE_REASONS.includes(x)) ? r.reasons.find((x) => GATE_REASONS.includes(x))! : r.reasons.includes("ungrounded_verify") ? "ungrounded_verify" : (r.reasons[0] ?? "?"));
    for (const reason of [...new Set(holes.map(reasonOf))].sort()) {
      const l = holes.filter((r) => reasonOf(r) === reason);
      lines.push(`g2 oracle: recall ${reason}: ${l.length} holes, fire at base ${l.filter((r) => fires(r, r.base)).length}, under any schedule ${l.filter((r) => fires(r, r.outcome)).length}`);
    }
    lines.push(`g2 oracle: recall: ${HOLES.length} holes listed, ${holes.length} read (the rest are not refused by this checker or not found)`);
    for (const r of holes.filter((x) => !fires(x, x.outcome))) lines.push(`g2 oracle: hole missed ${r.name} [${r.reasons.join(",")}]: ${missed(r)}`);
    for (const r of gate.filter((x) => !x.name.includes("~") && !HOLES.includes(x.name) && !fires(x, x.outcome))) lines.push(`g2 oracle: row missed ${r.name} [${r.reasons.join(",")}]: ${missed(r)}`);
  }
  if (process.env["G2_PAIRS"]) for (const r of sorted) for (const p of r.pairs) if (p.pair) lines.push(`g2 oracle: ${r.group} ${r.name} ${p.schedule} ${p.outcome}\n${p.pair}`);
  note(inject(REPORT_KEY as never), lines.join("\n"));
});
