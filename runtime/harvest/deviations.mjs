const TERMINAL = ["succeeded", "failed", "cancelled"];

const events = (t) => Object.values(t.seen.runs ?? {}).flatMap((r) => r.events);
const has = (t, type) => events(t).some((e) => (type instanceof RegExp ? type.test(e.type) : e.type === type));
const did = (t, ...names) => t.given.steps.some((s) => names.includes(s.do));
const text = (v) => JSON.stringify(v ?? null);
const script = (t) => t.given.world?.script ?? [];
const runsOf = (t) => Object.values(t.seen.runs ?? {});
const protocolCodes = /-32(700|600|601|602)\b/;

const DEFECTS = [
  { defect: 1, field: "seen.runs.*.events", ts: "a comparison of two amounts of money is never true", core: "amounts of one currency compare exactly", basis: "program", when: (t, p) => /[<>]=?\s*[\d._]+[kM]?\s+[A-Z]{3}\b|\bin\s+[\d._]+[kM]?\s+[A-Z]{3}\s*\.\./.test(p.replace(/^\s*(budget|spend)\b.*$/gm, "")) },
  { defect: 2, field: "seen.steps.*", ts: "a refinement that is not one bound on a number is not enforced", core: "every refinement is evaluated at every boundary", basis: "program", when: (t, p) => /where [^\n,}]*(\band\b|\bor\b|len\(|matches|[A-Z]{3}\b)/.test(p) },
  { defect: 3, field: "seen.runs.*.events", ts: "a condition that is a Verified<Bool> always counts as true", core: "a condition is a Bool, opened by the compiler", basis: "program", when: (t, p) => { const names = [...p.matchAll(/let (\w+)\s*=\s*verify\b/g)].map((m) => m[1]); return names.some((n) => new RegExp(`\\b(if|until)\\s+(not\\s+)?${n}\\s*(\\{|\\n|max)`).test(p)); } },
  { defect: 5, field: "seen.actions.*.params", ts: "a named argument of a contract, a question or an effect is dropped", core: "one binder: named arguments reach their parameter", basis: "program", when: (t, p) => /against \w+\([^)\n]*\b\w+:/.test(p) || /human\.ask\(\s*\w+:/.test(p) || /effect [\w.]+\([^)\n]*\b[a-z_]+:/.test(p.replace(/^effect .*$/gm, "")) },
  { defect: 6, field: "seen.operations", ts: "an empty value is a business key like another, or silently none", core: "a write with an empty key is refused by name", basis: "trace", when: (t) => /^operations-nullkey\//.test(t.id) },
  { defect: 8, field: "given.programs", ts: "a program's own definition of a standard effect takes its name", core: "standard effect names are reserved and the program is refused", basis: "program", when: (t, p) => /^(pub )?effect (git|deploy|migrate|money)\b/m.test(p) },
  { defect: 9, field: "seen.runs.*.result", ts: "division gives a fraction to an Int, and a receipt is read without its type", core: "checked arithmetic; a receipt is admitted by its type", basis: "program", when: (t, p) => /(?<![/:"])\b[\w.)]+ \/ [\w.(]+/.test(p.replace(/^\s*\/\/.*$|"[^"\n]*"/gm, "")) },
  { defect: 10, field: "seen.actions.*.state", ts: "a reconciliation that finds nothing sends again whatever the action's state was", core: "only an unknown outcome is reconciled", basis: "trace", when: (t) => (events(t).some((e) => e.type === "action_prepared") && resent(t)) || /^late, after a reconciliation .*0\.7 writes it/.test(t.source.test.split(" > ").at(-1)) },
  { defect: 11, field: "seen.steps.*", ts: "a refusal or a cancel after an attempt with no answer closes the action", core: "an unknown attempt stays unknown until a reconciliation finds it", basis: "trace", when: (t) => lostThenClosed(t) || /^github\/(reconciles-a-lost|resolves-an-action|sends-again)/.test(t.id) },
  { defect: 12, field: "seen.steps.*", ts: "a protocol error -32700, -32600, -32601 or -32602 that comes back counts as not done", core: "every error after the request was sent is an unknown outcome", basis: "trace", when: (t) => script(t).some((c) => c.adapter === "mcp" && protocolCodes.test(text(c.returns))) },
  { defect: 13, field: "seen.runs.*.events", ts: "the policy's own permission lapses after fifteen minutes and the action stops as authorization_expired", core: "the policy decides again at each dispatch; only a person's approval lapses", basis: "trace", when: (t) => /authorization_expired/.test(text(t.seen)) || /^effects\/refuses-an-expired-authorization/.test(t.id) },
  { defect: 14, field: "seen.world.calls", ts: "an action taken up again after a crash is sent without asking the halt, the cancel or the lease again", core: "every dispatch asks the lease, the halt and the cancel in one step", basis: "trace", when: (t) => (did(t, "halt", "cancel") && script(t).some((c) => c.adapter === "tool" && c.do === "reconcile")) },
  { defect: 15, field: "seen.steps.*.result.state", ts: "a run left accepted or running is not taken up by a tick", core: "a run without a live owner is found and resumed", basis: "trace", when: (t) => t.given.steps.some((s, i) => /^tick/.test(s.do) && /"state":"(running|accepted)"/.test(text(t.seen.steps[i]))) },
  { defect: 16, field: "seen.runs.*.events", ts: "one counter of two repairs for every kind of error of an agent loop", core: "a counter for each kind of error; there is no agent loop in phase 1", basis: "trace", when: (t) => /^loop\//.test(t.id) && /repair/.test(t.source.test) },
  { defect: 17, field: "seen.runs.*.events", ts: "a result with U+0000 or a lone surrogate is refused by the store, or never recorded", core: "a result is recorded, or its refusal is", basis: "trace", when: (t) => /\\u0000|\\ud[89a-f][0-9a-f]{2}(?!\\ud[c-f])/i.test(asciiText(t.given)) },
  { defect: 18, field: "seen.runs.*.events", ts: "a run that has ended still takes a decision, and a halt does not cut the branches at work", core: "the end of a run closes its waits and stops its branches", basis: "trace", when: (t) => decidedAfterEnd(t) || (did(t, "halt") && runsOf(t).some((r) => r.order === "partial")) },
  { defect: 19, field: "seen.runs.*.events", ts: "a person who decides on an action is shown its digest", core: "the request holds what is signed, and what the role may not see is not signed", basis: "trace", when: (t) => events(t).some((e) => e.type === "wait_opened" && e.kind === "decision" && e.request && !("params" in e.request) && ("digest" in e.request || "action_digest" in e.request || "subject_digest" in e.request)) },
  { defect: 20, field: "seen.runs.*.events", ts: "the questions of a spent budget are outside the stated bound", core: "one function counts for the card and for the run", basis: "trace", when: (t) => events(t).some((e) => e.type === "wait_opened" && e.site?.only === "budget_exceeded") },
  { defect: 21, field: "given.steps.*.args", ts: "a decision is signed with a key in a plain file and does not say so", core: "the envelope states the algorithm and how the key is protected", basis: "trace", when: (t) => /"signature":|mandate\/decision\/0\.1/.test(text(t.given.steps)) || /mandate\/decision\//.test(text(t.seen.decisions)) || (t.seen.decisions ?? []).length > 0 },
  { defect: 22, field: "seen.steps.*", ts: "the export holds no decision, evidence or payload", core: "each is an event of the chain, by a salted commitment", basis: "trace", when: (t) => did(t, "export_journal", "verify_journal", "journal_chain.export_journal", "journal_chain.verify_export") || t.given.steps.some((s) => s.do === "cli" && s.argv?.[0] === "journal") },
  { defect: 23, field: "seen.runs.*.result", ts: "money and decimals are JSON numbers and text: minus, times and plus of a Dec are wrong", core: "exact Dec and Money", basis: "program", when: (t, p) => /\bDec\b/.test(p) || /\b[\d._]+\s+[A-Z]{3}\s*[-*]\s|[-*]\s*[\d._]+\s+[A-Z]{3}\b/.test(p.replace(/^\s*budget\b.*$/gm, "")) },
  { defect: 24, field: "seen.runs.*.events", ts: "a switch over an Option from outside finds no case", core: "one form of an Option inside the runtime", basis: "program", when: (t, p) => /\b(Some|None)\b[^\n]*=>|case (Some|None)/.test(p) },
  { defect: 25, field: "seen.actions.*.state", ts: "a request that never left counts as an unknown outcome", core: "not sent, proved by the host, and safe to send again", basis: "trace", when: (t) => script(t).some((c) => c.adapter === "mcp" && c.fails?.threw === "TypeError" && c.fails.raw?.message === "fetch failed") || /egress_denied/.test(text(script(t))) },
];

const FORMATS = [
  { id: "format-language", field: "given.programs", ts: "a program of language 0.1 to 0.8", core: "a twin written in language 1.0; an older header is refused as E0103", when: (t) => (t.given.programs ?? []).length > 0 },
  { id: "format-older-rules", field: "seen", ts: "a language before 0.8, with its looser rules", core: "the rules of 0.8", when: (t) => (t.given.programs ?? []).some((p) => p.language < "mandate/0.8") },
  { id: "format-lock", field: "given.programs.*.lock", ts: "one lock file inside the package digest", core: "a portable part inside the digest, and a local binding with a digest of its own", when: (t) => (t.given.programs ?? []).some((p) => p.lock) },
  { id: "format-journal", field: "seen.runs.*.events", ts: "the event types and data of the 0.1 journal", core: "journal v1: payloads by commitment, evidence and decisions as events", when: (t) => runsOf(t).some((r) => r.events.length > 0) },
  { id: "format-decision", field: "seen.decisions", ts: "decision/0.1, signed over the package and the subject", core: "the 1.0 envelope: the text shown, the language and the binding's digest too", when: (t) => (t.seen.decisions ?? []).length > 0 },
  { id: "format-money", field: "seen", ts: "money is { micros, currency }, a JSON number", core: "decimal text and a currency", when: (t) => /"micros":/.test(text([t.given, t.seen])) },
  { id: "format-transport", field: "given.world.script", ts: "tool servers over HTTP", core: "tool servers over stdio", when: (t) => script(t).some((c) => c.adapter === "mcp") },
  { id: "format-model-call", field: "given.world.script", ts: "an agent's skill does the work, or an agent loop with tools", core: "a typed infer without tools", when: (t) => script(t).some((c) => ["agent", "chat"].includes(c.adapter)) },
];

const CUTS = [
  ["envelope", /^\s*envelope \{/m], ["extern", /^(pub )?extern\b/m], ["remote-agent", /^\s*remote\b|agent \w+ = remote/m], ["system-model", /^(component|interface|environment)\b/m], ["test-methods", /\btest\.(run|\w+)\(/],
  ["compensate", /\bcompensate\b/], ["exec", /\bfs\.exec|\bexec\(/], ["spend-effect", /\bmoney\.spend\b/], ["deploy-and-migrate", /\beffect (deploy|migrate)\b|\benv\.deploy\(/], ["plan", /\bplan [A-Za-z_]+\b.*\{/], ["degrade", /\bdegrade\(/], ["agent", /^(pub )?agent\b/m],
].map(([name, pattern]) => ({ id: `cut-${name}`, field: "given.programs", ts: `the program uses ${name.replaceAll("-", " ")}`, core: "not in language 1.0; the twin does without it", when: (t, p) => pattern.test(p) }));

function asciiText(v) {
  return JSON.stringify(v ?? null).replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
}

function resent(t) {
  return t.given.steps.some((s, i) => {
    if (s.do !== "reconcile") return false;
    return (t.seen.actions ?? []).some((a) => a.op === s.args?.[0]) && /"state"/.test(text(t.seen.steps[i])) && t.seen.world?.calls.some((c) => c.step === i + 1 && c.do === "execute");
  });
}

function lostThenClosed(t) {
  const lost = new Set();
  const calls = t.seen.world?.calls ?? [];
  return script(t).some((c, i) => {
    if (c.adapter !== "tool" || c.do !== "execute" && c.do !== "cancel") return false;
    const op = calls[i]?.op;
    if (c.returns?.unknown !== undefined) lost.add(op);
    return lost.has(op) && (c.returns?.rejected !== undefined || c.returns?.cancelled !== undefined);
  });
}

function decidedAfterEnd(t) {
  return Object.values(t.seen.runs ?? {}).some((r) => {
    const end = r.events.findIndex((e) => TERMINAL.some((s) => e.type === `run_${s}`));
    return end >= 0 && r.events.slice(end + 1).some((e) => ["decision_received", "input_received", "review_decided"].includes(e.type));
  });
}

export function deviations(traces, sourceText) {
  const byTrace = new Map();
  const rows = [];
  const kinds = [
    ...DEFECTS.map((d) => ({ id: `defect-${d.defect}`, reason: `defect-${d.defect}`, ...d })),
    ...FORMATS.map((d) => ({ ...d, reason: "format", basis: "trace" })),
    ...CUTS.map((d) => ({ ...d, reason: "cut", basis: "program" })),
  ];
  const programs = new Map(traces.map((t) => [t.id, (t.trace.given.programs ?? []).map((p) => sourceText(p.source) ?? "").join("\n")]));
  for (const { when, defect: _d, ...row } of kinds) {
    const hit = traces.filter((t) => when({ ...t.trace, id: t.id }, programs.get(t.id))).map((t) => t.id);
    for (const id of hit) (byTrace.get(id) ?? byTrace.set(id, []).get(id)).push(row.id);
    if (hit.length || row.reason !== "cut") rows.push({ ...row, count: hit.length, ...(row.reason.startsWith("defect") ? { traces: hit } : {}) });
  }
  const known = new Set(rows.filter((r) => r.count).map((r) => r.reason));
  const without = Array.from({ length: 25 }, (_, i) => `defect-${i + 1}`).filter((d) => !known.has(d));
  return {
    byTrace,
    page: { format: "mandate/run-trace-deviations/0.1", basis: { trace: "the trace shows the old behaviour or format, or reaches the place where it applies", program: "the program uses the construct; whether the outcome differs is known when its twin runs" }, defects_without_a_trace: without, no_trace_means: "no harvested test reaches the defect: its proof is a new case under conformance/run", traces_of: "index.json names, for each trace, every row below that applies to it", unassigned_means: "no program, or no rule above applies: the trace is expected to hold as it is", unassigned: traces.filter((t) => !byTrace.has(t.id)).map((t) => t.id), deviations: rows },
  };
}
