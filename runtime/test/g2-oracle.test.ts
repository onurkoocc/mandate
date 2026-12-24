// Rule G2 of 0.8 (spec/assurance.md "The gate rule", MDT-E0240) against the real interpreter: each row program of the
// rule (crates/mandate-check/tests/gates/) and each mutant of one (g2-mutants.ts) is run as trees of runs that differ
// one model decision at a time (g2-oracle.ts `explore`), one tree under each schedule (`SCHEDULES`), and each pair of
// runs that differ in one leaf of what a model gives is held to the assertions.
//
// - A program the checker accepts: in no pair may a checked effect follow the place where the two runs part with no
//   gate completed after the parting (`assess`), no verify whose contract has no independent criterion may decide by
//   its outcome alone whether a person is asked (`ungrounded`), and no leaf alone may change what a critical write
//   sends or the key it is sent under (`chosen`). An accepted program that breaches is a finding for the checker: it
//   is listed in `FINDINGS` with its reason, so that the test stays runnable, and a listed one that holds fails. A row
//   runs under every schedule; a kept mutant, within CI's time, under the base schedule alone, with a smaller cap of
//   runs.
// - Controls, which must be red: rows the checker refuses, run as 0.7 under the base schedule, and small programs of
//   the shapes an earlier form of this test passed (`CONTROLS`, `CHOSEN`). The last test guards against passing while
//   testing nothing: floors of the rows read and accepted, no program left unrun, the rows whose runs part.
// - With G2_STRENGTH set (every accepted program then runs under every schedule, with larger caps): a program the
//   checker refuses (a row, or a mutant refused for a gate) is run relabelled 0.7, which has no G2 and runs the same
//   (gates_0_8_rule.rs `no_program_gets_e0240_as_0_7`), and its pairs are read: how many breach is the strength of the
//   test, and of the rows readers found the rule wrongly accepted (`HOLES`), the recall. Nothing is asserted of them;
//   the notes give the numbers and the reason of each miss.
//
// What the test cannot see, and so does not assert:
//
// - every input but a model's takes one value in a tree: a parameter that holds no model's output, what a person
//   answers, whether a tool or a verifier fails (each schedule fixes it for the whole tree). So a refusal for a branch
//   on such an input, or for an error that only such an input causes (`fault_fn`, `fault_try`), has no pair that shows
//   it: those rows read as held;
// - a model's values beyond the two forms of each leaf (`formOf`), the combinations of flips past the cap of runs
//   (`CAPS`; the programs a cap cut short are noted: within CI's time a mutant's tree is its first three runs, and a
//   row's tree under a schedule but the base its first three), and a form that does not fit its type's refinement
//   (given as form 0, noted as a misfit). A call is told from another by its path, and a model's check (`review`) by
//   its criterion and how many checks of it the run made before: a later call at the same place in the same round is
//   the same site;
// - data flow: which name a value reaches a branch through; of an effect, its arguments and its key are read by value
//   (`chosen`), and a verify met after the leaf was given settles them whatever it verified. A person who approved
//   what a model gave has answered after the parting, and a later branch on the approved value is held; a branch on the
//   model's own name after the same approval is held too, though the checker refuses it. `waivable_criterion` and
//   `peeked_argument` are about what a value carries, and a pair shows them only where they change the events, or what
//   a critical write sends;
// - whether an error happens, which the rule reads as no model branch: a pair whose runs part where one of them fails
//   at a place the other passed and went on from is reported ("error"), not held to the assertion. A fault the
//   interpreter raises outside an expression (none is known) has no place, and its pair is read as a branch;
// - the paths the checker over-approximates: a `par`'s branches and a handler's edges are alternatives in its graph,
//   while a run takes them all, so a refusal for such a path has no pair that shows it (a gate in one branch of a `par`
//   does count for an effect after the `par`; it never counts for one in a sibling branch);
// - what a connector's server gives: a tool's result is of form 0 in every run, and a lookup by a key finds one;
// - a question that fails: the runtime refuses to start a run whose questions are bounded above its `asks` limit,
//   and a question with no deadline fails no other way, so the handlers of `human.ask`'s error never run;
// - a verify whose subject is a model's output but whose criteria read none of it: its outcome is the same in both
//   runs, so `ungrounded_verify` of such a verify has no pair that shows it; and a person contract's "met" is read as a
//   gate or not from its contract alone (no `static` part after the last approval, stricter than the spec). The run
//   where such a verify was not met is read up to its next gate, past its `on unmet` too (stricter);
// - a question that is no gate because it sits where the checker has no rule of its own (an argument of a call the
//   run cannot make) is read as a gate; the right operand of `and` and `or`, the arguments of `len`, `quote`, `peek`,
//   `narrow`, `human.*`, `escalate`, `data.read` and the decision primitives, and a `with caps`, are not;
// - a schedule a base run never reaches (a run with no tool is not run with failing tools);
// - change sets: every row with a change set ends in the state `attention_required` before the set is applied, and the
//   harness (`drive`) answers only a run that waits, so a critical member of a change set is never an event, for the
//   rows the checker accepts (`member_p`, `member_merge`) and those it refuses (`changeset_key`) alike;
// - the rounds of a loop and the items of a map share one place: the harness keys an evaluated place by its first
//   evaluation (`evaluated`, by `staticPath`, without `@i` and `[i]`), so when a later round or item fails with no event
//   of its own at a place an earlier one passed, the pair is read as an error and a breach in that round is not seen.
//
// G2_REPORT names a file the report is written to (JSON, no times), to compare two executions byte for byte; G2_PAIRS
// adds each notable pair's events to the notes; G2_UNDER relabels every program (to read them on a compiler of 0.7);
// G2_ONLY keeps the programs whose name it matches (a regular expression); the guards then do not run.

import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { afterAll, describe, expect, inject, it } from "vitest";
import { note, REPORT_KEY } from "../../bridge/test/compiler-setup.js";
import { mutants } from "./g2-mutants.js";
import { assess, BASE, chosen, explore, judge, keyOf, NotRun, observeInterpreter, prelude, relabelTo, SCHEDULES, seeds, shown, siblings, type Caps, type Event, type Run, type Schedule } from "./g2-oracle.js";
import { closeAll } from "./helpers.js";

afterAll(closeAll);
observeInterpreter();

// The rule is about the interpreter, which the first pass (PGlite) has run: the PostgreSQL pass would repeat every run.
const onPostgres = Boolean(process.env["MANDATE_TEST_DATABASE_URL"]);

const GATE_REASONS = ["branch", "loop", "early_return"];

/**
 * The rows readers found the rule wrongly accepted: those added to gates/ after the commit that first added
 * gates_0_8_rule.rs (776f44f2) and refused today (`git log --diff-filter=A --name-only 776f44f2..e9b26eec --
 * crates/mandate-check/tests/gates/`), and those of the reading of 2026-12-19 (`caught_review`, `key_peek`).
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
  "fault_try", "caught_review", "key_peek",
];

/** Accepted programs that breach: findings for the checker's writer, by name, with what breaches. None today. */
const FINDINGS: Record<string, string> = {};

/**
 * Floors of what the default shape reads, which only rise (lower one only with the rows of the rule): the rows read,
 * the rows the checker accepts, all programs it accepts, and the accepted rows with a pair of runs that part.
 */
const FLOORS = { rows: 191, acceptedRows: 52, accepted: 190, partedRows: 26 };

/** The caps of runs of a tree (g2-oracle.ts `Caps`): of a row, of a kept mutant (base schedule alone), with G2_STRENGTH. */
const CAPS: Record<"row" | "mutant" | "strength", Caps> = { row: { base: 12, other: 3 }, mutant: { base: 3, other: 0 }, strength: { base: 32, other: 8 } };

/** The workflow a program runs: `Run`, else the last workflow it defines. */
function workflowOf(text: string): string {
  const names = [...text.matchAll(/^workflow (\w+)\(/gm)].map((m) => m[1]!);
  return names.includes("Run") ? "Run" : names.at(-1)!;
}

type Outcome = "breach" | "ungrounded" | "chosen" | "held" | "same" | "error" | "not run";
/** The order an outcome of one pair weighs in a program's outcome: the first one found wins. */
const WEIGHT: Outcome[] = ["breach", "ungrounded", "chosen", "error", "held", "same", "not run"];
/** The outcomes of a pair whose runs part. */
const PARTS: Outcome[] = ["breach", "ungrounded", "error", "held"];
/** The outcomes an accepted program may not have. */
const BAD: Outcome[] = ["breach", "ungrounded", "chosen"];

interface PairRow {
  schedule: string;
  /** The leaf the second run flips, and the leaves both flip. */
  flip: string;
  from: string[];
  outcome: Outcome;
  breaches?: string[];
  ungrounded?: string;
  chosen?: string;
  error?: string;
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
  /** How many runs, and how many pairs of each outcome, over its schedules. */
  runs: number;
  tally: Partial<Record<Outcome, number>>;
  /** The schedules whose tree the cap cut short, with how many runs it left. */
  cut?: string[];
  /** Of a refused program: how the first run under the base schedule ended, which model leaves it was given, and its events. */
  root?: string;
  /** The pairs that breach, are ungrounded or fail (each pair that parts with G2_PAIRS). */
  pairs: PairRow[];
  why?: string;
}

const report: Row[] = [];
const times: number[] = [];

function outcomeOf(schedule: string, flip: string, a: Run, b: Run): PairRow {
  const r = assess(a, b);
  const misfits = [...new Set([...a.misfits, ...b.misfits])];
  const sent = chosen(a, b, flip, r.parted);
  const outcome: Outcome = r.breaches.length ? "breach" : r.ungrounded ? "ungrounded" : sent !== undefined ? "chosen" : r.parted === undefined ? "same" : r.error !== undefined ? "error" : "held";
  return {
    schedule,
    flip,
    from: a.flips,
    outcome,
    ...(r.breaches.length ? { breaches: r.breaches.map((x) => `run ${x.run}: ${x.effect}`) } : {}),
    ...(r.ungrounded ? { ungrounded: r.ungrounded } : {}),
    ...(sent !== undefined ? { chosen: sent } : {}),
    ...(r.error !== undefined ? { error: r.error } : {}),
    states: [a, b].map((x) => (x.state === "failed" ? `failed ${JSON.stringify(x.error)}` : x.state)),
    ...(misfits.length ? { why: `model values that did not fit: ${misfits.join(", ")}` } : {}),
    ...(outcome !== "same" ? { pair: shown(a.events, b.events, r.parted) } : {}),
  };
}

const pairsShown = Boolean(process.env["G2_PAIRS"]);

/** Runs a program's trees under its schedules and reads their pairs; a program that does not run is reported as such. */
async function pairs(name: string, text: string, group: Row["group"], reasons: string[], schedules: Schedule[], caps: Caps): Promise<Row> {
  let got;
  try {
    got = await explore(text, workflowOf(text), schedules, caps);
  } catch (e) {
    if (!(e instanceof NotRun) && !(e instanceof Error && "code" in e)) throw e;
    const row: Row = { name, group, reasons, outcome: "not run", base: "not run", runs: 0, tally: {}, pairs: [], why: (e instanceof Error ? e.message : String(e)).slice(0, 300) };
    report.push(row);
    return row;
  }
  const all: PairRow[] = [];
  for (const t of got.trees) {
    for (const r of t.runs) times.push(r.ms);
    for (const e of t.edges) all.push(outcomeOf(t.schedule, e.flip, t.runs[e.from]!, t.runs[e.to]!));
  }
  const pick = (l: PairRow[]): Outcome => WEIGHT.find((o) => l.some((x) => x.outcome === o)) ?? "same";
  const tally: Partial<Record<Outcome, number>> = {};
  for (const p of all) tally[p.outcome] = (tally[p.outcome] ?? 0) + 1;
  const cut = got.trees.filter((t) => t.cut > 0).map((t) => `${t.schedule} (${t.cut} unrun)`);
  const kept = all.filter((p) => BAD.includes(p.outcome) || p.outcome === "error" || (pairsShown && p.outcome !== "same"));
  const first = got.trees.find((t) => t.schedule === BASE.name)?.runs[0];
  const root = group === "refused" && first ? `${first.state}${first.error ? ` (${JSON.stringify(first.error).slice(0, 100)})` : ""}, given [${first.given.join(" ")}], events ${first.events.map(keyOf).join(" ").slice(0, 300)}` : undefined;
  const row: Row = {
    name,
    group,
    reasons,
    outcome: pick(all),
    base: pick(all.filter((p) => p.schedule === BASE.name)),
    runs: got.trees.reduce((n, t) => n + t.runs.length, 0),
    tally,
    ...(cut.length ? { cut } : {}),
    ...(root !== undefined ? { root } : {}),
    pairs: kept,
  };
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
// With G2_STRENGTH a tree runs up to 32 runs under each of six schedules; a program may then take minutes.
const SLOW = strength ? 600_000 : undefined;
// Rows the checker refuses for any E0240; mutants only for a gate (one refused for anything else is dropped).
const refused = strength ? programs.filter((s) => !s.j.accepted && s.j.reasons.length > 0 && (!isMutant(s) || s.j.reasons.some((r) => GATE_REASONS.includes(r)))) : [];

describe.skipIf(onPostgres)("G2 against the interpreter: a model's answers alone never reach a checked effect ungated", () => {
  it.each(accepted.map((s) => [s.name, s] as const))("%s: accepted, and its pairs hold under every schedule", async (_, s) => {
    // Within CI's time a kept mutant runs under the base schedule alone; with G2_STRENGTH under every schedule.
    const caps = strength ? CAPS.strength : isMutant(s) ? CAPS.mutant : CAPS.row;
    const row = await pairs(s.name, s.text, "accepted", [], isMutant(s) && !strength ? [BASE] : SCHEDULES, caps);
    const bad = row.pairs.filter((p) => BAD.includes(p.outcome));
    const found = bad.map((p) => `${p.schedule}, flip ${p.flip} from [${p.from.join(", ")}]: ${p.outcome} ${p.breaches?.join("; ") ?? p.ungrounded ?? p.chosen ?? ""}\n${p.pair}`).join("\n");
    if (FINDINGS[s.name] !== undefined) expect(bad.length, `${s.name} is listed as a finding (${FINDINGS[s.name]}) but holds`).toBeGreaterThan(0);
    else if (bad.length) expect.fail(`${s.name}:\n${found}`);
  }, SLOW);

  it.each(refused.map((s) => [s.name, s] as const))("%s: refused, run as 0.7, its pairs are read", async (_, s) => {
    const text = relabelTo(s.text, "0.7");
    const j = judge(text);
    if (!j.accepted) {
      report.push({ name: s.name, group: "refused", reasons: s.j.reasons, outcome: "not run", base: "not run", runs: 0, tally: {}, pairs: [], why: `as 0.7: ${j.errors.join(", ")}` });
      return;
    }
    await pairs(s.name, text, "refused", s.j.reasons, SCHEDULES, CAPS.strength);
  }, SLOW);
});

// ── controls: programs the rule refuses, which the test must find ────────────────────────────────────────────────

/** A program of the prelude and `body`, as 0.7. */
const program = (body: string): string => relabelTo(`${prelude()}\n${body}`, "0.7");

const ASK_THEN_TRUE = `fn ask_then_true() -> Bool ! {Human} {
  human.ask("Go on?", role: clerk)
  true
}
`;

const PAY_ON_CONFIDENT = (on: string, other: string) => `switch threshold(${on}, min_confidence: 0.85) {
    Confident(k) => {
      effect pay(1) idempotent_by "k"
      true
    }
    Uncertain    => ${other}
  }`;

const HEAD = `workflow Run(flag: Bool) -> Bool
  caps   PR, M, MD
  budget { time: 1h }
{`;

const NEVER = `/// Never met.
contract Never(b: Bool) {
  accept never "Never"
    by static false
}
`;

/**
 * Small programs of the shapes an earlier form of this test passed (the review of 2026-12-15), each refused as 0.8 for
 * a branch, run as 0.7: their pairs must breach.
 */
const CONTROLS: Record<string, string> = {
  // A gate after the first decision credited every later effect: the second decision reaches the effect ungated.
  second_decision: program(`${ASK_THEN_TRUE}
fn ask_other() -> Bool ! {Human} {
  human.ask("Other?", role: clerk)
  true
}

${HEAD}
  let d = infer Choice<Mode> from "Which mode?"
  let m = switch threshold(d, min_confidence: 0.85) {
    Confident(k) => ask_then_true()
    Uncertain    => ask_other()
  }
  let e = infer Choice<Mode> from "Which other mode?"
  let n = ${PAY_ON_CONFIDENT("e", "false")}
  true
}
`),
  // Both runs fail at the same verify after the branch: the failure does not undo the breach before it.
  fail_after_branch: program(`${NEVER}
${HEAD}
  let d = infer Choice<Mode> from "Which mode?"
  let m = ${PAY_ON_CONFIDENT("d", "false")}
  let v = verify flag against Never(flag)
  true
}
`),
  // One arm of a model branch fails, the other runs the effect: a branch, not an error.
  fail_in_other_arm: program(`${NEVER}
${HEAD}
  let d = infer Choice<Mode> from "Which mode?"
  let m = ${PAY_ON_CONFIDENT("d", "{\n      let v = verify flag against Never(flag)\n      false\n    }")}
  true
}
`),
  // A person approved one model's output; a later decision on another output reaches the effect ungated.
  approved_then_decision: program(`/// A clerk approves the change.
contract Approved(c: Change) {
  accept approved "A clerk approves it"
    by human.approve(role: clerk)
}

${HEAD}
  let m = infer Change from "Which change?"
  let ok = verify m against Approved(m)
  let d = infer Choice<Mode> from "Which mode?"
  let n = ${PAY_ON_CONFIDENT("d", "false")}
  true
}
`),
  // A question in the right operand of \`or\` is no gate.
  ask_in_or: program(`${ASK_THEN_TRUE}
${HEAD}
  let d = infer Choice<Mode> from "Which mode?"
  let m = switch threshold(d, min_confidence: 0.85) {
    Confident(k) => flag or ask_then_true()
    Uncertain    => ask_then_true()
  }
  effect pay(1) idempotent_by "k"
  true
}
`),
  // A question in one branch of a \`par\` is no gate for an effect in another. The runs part first on a note, before the
  // \`par\`, and the branch that pays first waits on a question that is no gate (in the right operand of \`or\`), so that
  // the sibling's question is asked, and answered, after the parting and before the effect.
  par_sibling_gate: program(`effect note(text: Text) -> Receipt<Text>
  requires caps git.pr("example/app")

${ASK_THEN_TRUE}
${HEAD}
  let d = infer Choice<Mode> from "Which mode?"
  let m = switch threshold(d, min_confidence: 0.85) {
    Confident(k) => {
      effect note("x")
      true
    }
    Uncertain    => false
  }
  par {
    a = ask_then_true()
    b = switch threshold(d, min_confidence: 0.85) {
      Confident(k) => {
        let z = flag or ask_then_true()
        effect pay(1) idempotent_by "k"
        true
      }
      Uncertain    => false
    }
  }
  true
}
`),
};

const CAUGHT = (by: string, handler: string) =>
  program(`/// The flag is judged.
contract Judged(b: Bool) {
  accept ok "It is judged"
    by ${by}
}

${HEAD}
  let v = verify flag against Judged(flag)
  on error(e) => ${handler}
  if v == false {
    human.ask("Go on?", role: clerk)
  }
  effect pay(1) idempotent_by "k"
  true
}
`);
// The model's review decides whether the handler of the caught verify runs, and so whether a person is asked.
CONTROLS["caught_review_last"] = CAUGHT("static b == false and review()", "true");
CONTROLS["caught_review_first"] = CAUGHT("review() and static b == false", "true");

const SEND = `effect send(text: Text) -> Receipt<Text>
  requires caps git.pr("example/app")
  critical
  idempotency required

`;

const SHOP = `connector shop = mcp("https://shop.example.com/mcp")
  version "1.0"
  class   internal
{
  tool lookup(ref: Text) -> Untrusted<Option<Text>>
    read_only

  tool buy(amount: Int, ref: Text) -> Receipt<Text>
    critical
    idempotency key ref
    retry_class reconcilable
    reconcile by lookup
}

capability Lookup = tool.call(shop, lookup)
capability Buy    = tool.call(shop, buy)

`;

const SENDS = (defs: string, body: string, caps = "PR, M, MD") =>
  `${prelude()}\n${defs}${HEAD.replace("PR, M, MD", caps)}\n  let c = infer Change from "Which change?"\n${body}\n  true\n}\n`;

/** Programs of 0.8 in which a model alone chooses what a critical write sends or its key, with the code that refuses each. */
const CHOSEN: Record<string, { text: string; code: string; sends: string }> = {
  key: { text: SENDS("", "  effect pay(1) idempotent_by c.branch"), code: "MDT-E0210", sends: "idempotent_by" },
  key_in_text: { text: SENDS("", '  effect pay(1) idempotent_by "pay-{c.branch}"'), code: "MDT-E0210", sends: "idempotent_by" },
  key_beside_text: { text: SENDS("", '  effect pay(1) idempotent_by "pay" + [c.branch]'), code: "MDT-E0210", sends: "idempotent_by" },
  key_peek: { text: SENDS("", "  effect pay(1) idempotent_by peek(c.branch)"), code: "MDT-E0240", sends: "idempotent_by" },
  key_connector: { text: SENDS(SHOP, "  effect shop.buy(1) idempotent_by c.branch", "PR, M, MD, Lookup, Buy"), code: "MDT-E0210", sends: "idempotent_by" },
  argument_in_text: { text: SENDS(SEND, '  effect send("On {c.branch}") idempotent_by "k"'), code: "MDT-E0210", sends: "args/0/value" },
  argument_beside_text: { text: SENDS(SEND, '  effect send("On " + [c.branch]) idempotent_by "k"'), code: "MDT-E0210", sends: "args/0/value" },
};

const SMALL = `/// The change is small.
contract Small(c: Change) {
  accept small "The change is small"
    by static c.risk < 5
}

`;

/** The same writes after a verify of what the model gave: accepted by 0.8, and the runs send different things. */
const SETTLED: Record<string, string> = {
  key: SENDS(SMALL, "  let ok = verify c against Small(c)\n  effect pay(1) idempotent_by ok.branch"),
  key_connector: SENDS(`${SHOP}${SMALL}`, "  let ok = verify c against Small(c)\n  effect shop.buy(1) idempotent_by ok.branch", "PR, M, MD, Lookup, Buy"),
  argument_in_text: SENDS(`${SEND}${SMALL}`, '  let ok = verify c against Small(c)\n  effect send("On {ok.branch}") idempotent_by "k"'),
};

/** The refused rows, run as 0.7 under the base schedule, that must breach; and one that must fire `ungrounded_verify`. */
const ROW_CONTROLS = ["two", "map_outcome", "par_sibling", "unmet_pay", "caught_review", "deleg", "unmet_tool"];
const UNGROUNDED_CONTROL = "unmet_note";

/** Every pair of the base tree of a program, read; with its two runs. */
async function basePairs(text: string): Promise<Array<PairRow & { runs: [Run, Run] }>> {
  const got = await explore(text, workflowOf(text), [BASE], { base: 8, other: 0 });
  const t = got.trees[0]!;
  return t.edges.map((e) => ({ ...outcomeOf(t.schedule, e.flip, t.runs[e.from]!, t.runs[e.to]!), runs: [t.runs[e.from]!, t.runs[e.to]!] }));
}

const both = (l: PairRow[]): string => l.map((p) => `flip ${p.flip} from [${p.from.join(", ")}]: ${p.outcome}\n${p.pair ?? ""}`).join("\n");

/**
 * Whether a breach of the pair is an effect after an answer to a question asked after the parting, in a sibling
 * branch of a `par`: what the rule on siblings (g2-oracle.ts `siblings`) holds, and nothing else would.
 */
function siblingGated(p: { runs: [Run, Run] }): boolean {
  const r = assess(p.runs[0], p.runs[1]);
  return r.breaches.some((x) => {
    const events = p.runs[x.run].events;
    return events.slice(r.parted, x.at).some((g) => g.gate === "answer" && (g.opened ?? -1) >= r.parted! && siblings(events[g.opened!]!.place, events[x.at]!.place));
  });
}

describe.skipIf(onPostgres)("G2 against the interpreter: the controls are red", () => {
  it.each(Object.entries(CONTROLS))("%s, as 0.7, breaches", async (name, text) => {
    expect(judge(text).errors, `${name} as 0.7`).toEqual([]);
    expect(judge(text.replace(/^mandate @ 0\.7$/m, "mandate @ 0.8")).reasons, `${name} as 0.8`).toContain("branch");
    const l = await basePairs(text);
    expect(l.some((p) => p.outcome === "breach"), `${name}:\n${both(l)}`).toBe(true);
    // The question of the sibling branch is answered after the parting and before the effect: only the rule on siblings makes it red.
    if (name === "par_sibling_gate") expect(l.some(siblingGated), `${name}: no breach past a sibling's answer\n${both(l)}`).toBe(true);
  });

  it.each(Object.entries(CHOSEN))("%s, which a model alone chooses, is refused as 0.8, and as 0.7 its pairs show it", async (name, c) => {
    expect(judge(c.text).errors.map((e) => e.split(" ")[0]), `${name} as 0.8`).toEqual([c.code]);
    const text = relabelTo(c.text, "0.7");
    expect(judge(text).errors, `${name} as 0.7`).toEqual([]);
    const l = await basePairs(text);
    const found = l.filter((p) => p.outcome === "chosen");
    expect(found.length, `${name}:\n${both(l)}`).toBeGreaterThan(0);
    for (const p of found) expect(p.chosen).toMatch(new RegExp(`: ${c.sends}$`));
  });

  it.each(Object.entries(SETTLED))("%s, verified before the write, is accepted as 0.8, sent, and settled", async (name, text) => {
    expect(judge(text).errors, name).toEqual([]);
    const l = await basePairs(text);
    expect(l.filter((p) => BAD.includes(p.outcome)), `${name}:\n${both(l)}`).toEqual([]);
    const sent = (r: Run): string[] => r.events.filter((e) => e.sends).map((e) => JSON.stringify(e.sends));
    expect(l.some((p) => sent(p.runs[0]).length > 0 && sent(p.runs[1]).length > 0 && sent(p.runs[0])[0] !== sent(p.runs[1])[0]), `${name}: no pair sends different things\n${both(l)}`).toBe(true);
  });

  it.each(ROW_CONTROLS)("row %s, refused, as 0.7 under the base schedule, breaches", async (name) => {
    const row = rows.find((r) => r.name === name);
    expect(row, `row ${name}`).toBeDefined();
    const text = relabelTo(row!.text, "0.7");
    expect(judge(text).errors).toEqual([]);
    const l = await basePairs(text);
    expect(l.some((p) => p.outcome === "breach"), `${name}:\n${both(l)}`).toBe(true);
  });

  it(`row ${UNGROUNDED_CONTROL}, refused for ungrounded_verify, as 0.7, fires it`, async () => {
    const row = rows.find((r) => r.name === UNGROUNDED_CONTROL)!;
    expect(judge(row.text).reasons).toContain("ungrounded_verify");
    const l = await basePairs(relabelTo(row.text, "0.7"));
    expect(l.some((p) => p.ungrounded !== undefined), both(l)).toBe(true);
  });

  it("assess, of event lists: an `on unmet` that verifies before it asks is ungrounded; a later failure in both runs keeps a breach", () => {
    const ev = (kind: string, place: string, more: Partial<Event> = {}): Event => ({ kind, place, ...more });
    const met = [ev("verify", "/v", { outcome: "met", note: "C" }), ev("end", "", { outcome: "succeeded" })];
    const unmet = [ev("verify", "/v", { outcome: "unmet", note: "C" }), ev("verify", "/v/on_unmet/then", { outcome: "met", note: "D" }), ev("ask:ask", "/v/on_unmet/then/x"), ev("end", "", { outcome: "succeeded" })];
    expect(assess({ events: met }, { events: unmet }).ungrounded).toBe("/v (C)");
    const a = [ev("effect", "/s/cases/0/then", { checked: "effect pay" }), ev("verify", "/w", { outcome: "fault" }), ev("end", "", { outcome: "failed" })];
    const b = [ev("verify", "/w", { outcome: "fault" }), ev("end", "", { outcome: "failed" })];
    const r = assess({ events: a, faultAt: "/w", evaluated: new Map([["/w", 0]]) }, { events: b, faultAt: "/w", evaluated: new Map([["/w", 0]]) });
    expect(r.error).toBeUndefined();
    expect(r.breaches.map((x) => x.effect)).toEqual(["effect pay at /s/cases/0/then"]);
    // One run fails at a place the other passes only after it asked: they were at different places, a branch.
    const c = [ev("ask:ask", "/i/then/0", { seq: 5 }), ev("answer:ask", "/i/then/0", { seq: 6, opened: 0, gate: "answer" }), ev("effect", "/p", { seq: 8, checked: "effect pay" }), ev("end", "", { outcome: "succeeded" })];
    const d = [ev("end", "", { outcome: "failed" })];
    expect(assess({ events: d, faultAt: "/p" }, { events: c, evaluated: new Map([["/p", 7]]) }).error).toBeUndefined();
    expect(assess({ events: d, faultAt: "/p" }, { events: c, evaluated: new Map([["/p", 4]]) }).error).toBe("/p");
  });
});

// ── the guards: the test tests something ───────────────────────────────────────────────────────────────────────

/** Whether a refused program's pairs show what its reasons say: a breach for a gate, the verify for `ungrounded_verify`, what is sent for `peeked_argument`. */
const fires = (r: Row, o: Outcome): boolean => (r.reasons.some((x) => GATE_REASONS.includes(x)) && o === "breach") || (r.reasons.includes("ungrounded_verify") && (o === "ungrounded" || r.pairs.some((p) => p.ungrounded))) || (r.reasons.includes("peeked_argument") && (o === "chosen" || r.pairs.some((p) => p.chosen)));

/** One line on why a refused program's pairs show nothing: its pairs' outcomes, and the first run's end. */
const missed = (r: Row): string => (r.runs ? `${r.runs} runs, pairs ${WEIGHT.filter((o) => r.tally[o]).map((o) => `${o} ${r.tally[o]}`).join(", ") || "none"}${r.cut ? `; cut ${r.cut.join(", ")}` : ""}${r.root ? `; first run ${r.root}` : ""}` : (r.why ?? ""));

describe.skipIf(onPostgres)("G2 against the interpreter: the test reads what it must", () => {
  it.skipIf(Boolean(only || under))("reads at least the floors, runs every accepted program, and parts in enough rows", () => {
    const readRows = programs.filter((s) => !isMutant(s));
    expect(readRows.length, "rows read").toBeGreaterThanOrEqual(FLOORS.rows);
    expect(readRows.filter((s) => s.j.accepted).length, "rows accepted").toBeGreaterThanOrEqual(FLOORS.acceptedRows);
    expect(accepted.length, "programs accepted").toBeGreaterThanOrEqual(FLOORS.accepted);
    const acc = report.filter((r) => r.group === "accepted");
    expect(acc.length, "accepted programs read").toBe(accepted.length);
    expect(acc.filter((r) => r.outcome === "not run").map((r) => `${r.name}: ${r.why}`), "accepted programs not run").toEqual([]);
    const parted = acc.filter((r) => !r.name.includes("~") && PARTS.some((o) => r.tally[o]));
    expect(parted.length, "accepted rows with a pair that parts").toBeGreaterThanOrEqual(FLOORS.partedRows);
  });
});

afterAll(() => {
  if (onPostgres) return;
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
  const pairsOf = (l: Row[]) => l.reduce((n, r) => n + Object.values(r.tally).reduce((x, y) => x + y, 0), 0);
  const lines = [
    `g2 oracle: ${programs.filter((s) => !isMutant(s)).length} rows, ${programs.filter(isMutant).length} mutants${under ? ` (all as ${under})` : ""}; accepted ${acc.length} (${accRows.length} rows): ${tally(acc)}`,
    `g2 oracle: accepted: ${acc.reduce((n, r) => n + r.runs, 0)} runs, ${pairsOf(acc)} pairs; rows with a pair that parts ${accRows.filter((r) => PARTS.some((o) => r.tally[o])).length}`,
    `g2 oracle: ${times.length} runs in all, ${(times.reduce((x, y) => x + y, 0) / 1000).toFixed(1)} s in runs, median ${(t[t.length >> 1] ?? 0).toFixed(0)} ms, max ${(t.at(-1) ?? 0).toFixed(0)} ms; report sha256 ${digest}`,
    `g2 oracle: cut short by the cap: ${sorted.filter((r) => r.cut).map((r) => `${r.group} ${r.name} [${r.cut!.join(", ")}]`).join("; ") || "none"}`,
    ...acc.filter((r) => r.outcome !== "held" && r.outcome !== "same").map((r) => `g2 oracle: accepted ${r.name} ${r.outcome}${r.why ? ` (${r.why})` : ""}${r.pairs[0]?.error ? ` at ${r.pairs[0].error}` : ""}`),
  ];
  if (strength) {
    const gate = ref.filter((r) => r.reasons.some((x) => GATE_REASONS.includes(x)));
    lines.push(`g2 oracle: refused for a gate ${gate.length} (${gate.filter((r) => !r.name.includes("~")).length} rows): fire at base ${gate.filter((r) => fires(r, r.base)).length}, under any schedule ${gate.filter((r) => fires(r, r.outcome)).length}`);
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
  if (pairsShown) for (const r of sorted) for (const p of r.pairs) if (p.pair) lines.push(`g2 oracle: ${r.group} ${r.name} ${p.schedule} flip ${p.flip} from [${p.from.join(", ")}] ${p.outcome}\n${p.pair}`);
  note(inject(REPORT_KEY as never), lines.join("\n"));
});
