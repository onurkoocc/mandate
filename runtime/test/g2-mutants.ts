// Mutants of the row programs of rule G2 (g2-oracle.test.ts): small changes of a row's own text, each of a shape the
// rule reads (spec/assurance.md "The gate rule"). A mutant is kept by the test only when the checker accepts it as
// 0.8 (then its pairs must hold under every schedule) or refuses it for a gate (then its 0.7 twin counts toward the
// strength); one the checker refuses for anything else is dropped.
//
// Each mutator changes the first place of its shape in the row (the prelude is never changed):
//
// - `swap_arms`: the expressions of the first two one-line arms of a `switch` change places;
// - `wrap_len`, `wrap_peek`: the first `human.ask(…)` becomes an argument of `len` (`len("x", …)`) or of `peek`
//   (`peek(d, …)`, where the row binds `d` to a model's output);
// - `wrap_quote`: the first `human.ask(…)` that stands alone as a statement moves into `quote(…)` in a prompt;
// - `effect_fn`, `effect_par`, `effect_loop`: the first `effect pay(…)` statement moves into a function, into a
//   branch of a `par` (through that function), or into the body of a loop of two rounds.

import type { Seed } from "./g2-oracle.js";

export interface Mutant {
  /** `<row>~<mutator>`. */
  name: string;
  seed: string;
  mutator: string;
  text: string;
}

type Mutator = (lines: string[]) => string[] | undefined;

const PAY_FN = ["fn g2_pay() -> Bool ! {Tool} {", '  effect pay(1) idempotent_by "k"', "  true", "}", ""];

/** The index of the first line of the row's text (after the prelude and its blank line). */
function rowStart(lines: string[], preludeLines: number): number {
  return preludeLines + 1;
}

/** The first `human.ask(…)` call in a line, with its end (its parentheses balanced). */
function askIn(line: string): { from: number; to: number } | undefined {
  const from = line.indexOf("human.ask(");
  if (from < 0) return undefined;
  let depth = 0;
  for (let i = from + "human.ask".length; i < line.length; i++) {
    if (line[i] === "(") depth++;
    else if (line[i] === ")" && --depth === 0) return { from, to: i + 1 };
  }
  return undefined;
}

/** Puts `fn` lines before the row's first workflow. */
function withFn(lines: string[], start: number, fn: string[]): string[] {
  const w = lines.findIndex((l, i) => i >= start && l.startsWith("workflow "));
  return w < 0 ? lines : [...lines.slice(0, w), ...fn, ...lines.slice(w)];
}

const MUTATORS: Record<string, (start: number) => Mutator> = {
  swap_arms: (start) => (lines) => {
    const arm = /^(\s+)(\S.*?)\s*=>\s*(.+?)\s*$/;
    for (let i = start; i < lines.length - 1; i++) {
      if (!/\bswitch\b.*\{\s*$/.test(lines[i]!)) continue;
      const a = arm.exec(lines[i + 1]!);
      const b = arm.exec(lines[i + 2] ?? "");
      if (!a || !b || a[1] !== b[1] || a[3]!.endsWith("{") || b[3]!.endsWith("{") || a[3] === b[3]) continue;
      const out = [...lines];
      out[i + 1] = `${a[1]}${a[2]} => ${b[3]}`;
      out[i + 2] = `${b[1]}${b[2]} => ${a[3]}`;
      return out;
    }
    return undefined;
  },
  wrap_len: (start) => (lines) => {
    for (let i = start; i < lines.length; i++) {
      const at = askIn(lines[i]!);
      if (!at) continue;
      const l = lines[i]!;
      const out = [...lines];
      out[i] = `${l.slice(0, at.from)}len("x", ${l.slice(at.from, at.to)})${l.slice(at.to)}`;
      return out;
    }
    return undefined;
  },
  wrap_peek: (start) => (lines) => {
    if (!lines.some((l, i) => i >= start && /^\s+let d = infer /.test(l))) return undefined;
    const body = lines.findIndex((l, i) => i >= start && /^\s+let d = infer /.test(l));
    for (let i = body + 1; i < lines.length; i++) {
      const at = askIn(lines[i]!);
      if (!at) continue;
      const l = lines[i]!;
      const out = [...lines];
      out[i] = `${l.slice(0, at.from)}peek(d, ${l.slice(at.from, at.to)})${l.slice(at.to)}`;
      return out;
    }
    return undefined;
  },
  wrap_quote: (start) => (lines) => {
    for (let i = start; i < lines.length; i++) {
      const at = askIn(lines[i]!);
      const l = lines[i]!;
      if (!at || l.slice(0, at.from).trim() !== "" || l.slice(at.to).trim() !== "") continue;
      const ind = l.slice(0, at.from);
      const out = [...lines];
      out.splice(i, 1, `${ind}let g2y = infer Bool from prompt"""`, `${ind}  Go on?`, `${ind}  {quote(${l.slice(at.from, at.to)})}`, `${ind}"""`);
      return out;
    }
    return undefined;
  },
  effect_fn: (start) => (lines) => {
    const i = lines.findIndex((l, k) => k >= start && /^\s+effect pay\(1\) idempotent_by "k"\s*$/.test(l));
    if (i < 0) return undefined;
    const ind = /^\s*/.exec(lines[i]!)![0];
    const out = [...lines];
    out[i] = `${ind}let g2p = g2_pay()`;
    return withFn(out, start, PAY_FN);
  },
  effect_par: (start) => (lines) => {
    const i = lines.findIndex((l, k) => k >= start && /^\s+effect pay\(1\) idempotent_by "k"\s*$/.test(l));
    if (i < 0) return undefined;
    const ind = /^\s*/.exec(lines[i]!)![0];
    const out = [...lines];
    out.splice(i, 1, `${ind}par {`, `${ind}  g2a = g2_pay()`, `${ind}  g2b = true`, `${ind}}`);
    return withFn(out, start, PAY_FN);
  },
  effect_loop: (start) => (lines) => {
    const i = lines.findIndex((l, k) => k >= start && /^\s+effect pay\(1\) idempotent_by "k"\s*$/.test(l));
    if (i < 0) return undefined;
    const ind = /^\s*/.exec(lines[i]!)![0];
    const out = [...lines];
    out.splice(i, 1, `${ind}loop max_iter 2 {`, `${ind}  effect pay(1) idempotent_by "k"`, `${ind}}`);
    return out;
  },
};

export const MUTATOR_NAMES = Object.keys(MUTATORS);

/** The mutants of the rows: each mutator once on each row it applies to, a text no other row or mutant has. */
export function mutants(rows: Seed[], prelude: string): Mutant[] {
  const preludeLines = prelude.split(/\r?\n/).length - 1;
  const seen = new Set(rows.map((r) => r.text.replace(/\r\n/g, "\n")));
  const out: Mutant[] = [];
  for (const r of rows) {
    const lines = r.text.split(/\r?\n/);
    const start = rowStart(lines, preludeLines);
    for (const [m, make] of Object.entries(MUTATORS)) {
      const changed = make(start)(lines);
      if (!changed) continue;
      const text = changed.join("\n");
      if (seen.has(text)) continue;
      seen.add(text);
      out.push({ name: `${r.name}~${m}`, seed: r.name, mutator: m, text });
    }
  }
  return out;
}
