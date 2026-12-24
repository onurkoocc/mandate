import { readFileSync } from "node:fs";

export const ACTION_PATHS = [
  ["prepared", "committed"], ["committed", "confirmed"], ["committed", "rejected"], ["committed", "unknown_outcome"], ["committed", "cancelled"],
  ["prepared", "cancelled"], ["prepared", "rejected"], ["prepared", "confirmed"], ["prepared", "would_apply"], ["unknown_outcome", "confirmed"], ["unknown_outcome", "committed"], ["unknown_outcome", "cancelled"], ["unknown_outcome", "rejected"],
];

const REASONS = [
  [/^(program_|package_amended|amendment_requested)/, "cut: sub-programs and amendments"],
  [/^changeset_/, "cut: the system model"],
  [/^governance_/, "cut: classes of files with owners"],
  [/^run_cancelling$/, "the journal names it and the runtime never writes it"],
[/^sandbox_stopped/, "later: isolation"],
];

export function coverage(traces) {
  const source = readFileSync(new URL("../src/classes.ts", import.meta.url), "utf8");
  const table = /EVENT_CLASSES[^{]*\{([\s\S]*?)\n\};/.exec(source)[1];
  const types = [...table.matchAll(/^ {2}(\w+): "S/gm)].map((m) => m[1]);
  const seen = new Map(types.map((t) => [t, { all: 0, oracle: 0 }]));
  const paths = new Map(ACTION_PATHS.map((p) => [p.join(" > "), { all: 0, oracle: 0 }]));
  for (const t of traces) {
    const add = (m, k) => {
      const c = m.get(k) ?? m.set(k, { all: 0, oracle: 0 }).get(k);
      c.all++;
      if (t.use === "oracle") c.oracle++;
    };
    const events = new Set();
    const moves = new Set();
    for (const r of Object.values(t.trace.seen.runs ?? {})) {
      const at = new Map();
      for (const e of r.events) {
        events.add(e.type);
        const m = /^action_(prepared|committed|confirmed|rejected|unknown_outcome|cancelled|would_apply)$/.exec(e.type);
        if (!m || !e.operation) continue;
        if (at.has(e.operation)) moves.add(`${at.get(e.operation)} > ${m[1]}`);
        at.set(e.operation, m[1]);
      }
    }
    events.forEach((e) => add(seen, e));
    moves.forEach((e) => add(paths, e));
  }
  const missing = [...seen].filter(([, c]) => !c.all).map(([type]) => ({ type, why: REASONS.find(([p]) => p.test(type))?.[1] ?? "no harvested test reaches it" }));
  return { format: "mandate/run-trace-coverage/0.1", events: Object.fromEntries(seen), actions: Object.fromEntries(paths), missing, missing_actions: [...paths].filter(([, c]) => !c.all).map(([k]) => k) };
}
