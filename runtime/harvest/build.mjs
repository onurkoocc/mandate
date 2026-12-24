import { canonical, sha256, slug } from "./canonical.mjs";
import { coverage } from "./coverage.mjs";
import { deviations } from "./deviations.mjs";
import { normalise } from "./normalize.mjs";

const NOT_AN_ORACLE = /^(tampered|mocked|concurrent|patched:.*|driven_below_the_api|shared_setup|wall_clock|adapter_not_recorded|outside_not_recorded|unrecorded_argument|given_cut)$/;
const CUT_EVENTS = /^(program_(submitted|admitted|refused|started|ended)|amendment_requested|package_amended|changeset_.*)$/;
const LEAKS = [/[A-Z]:[\\/]+Users/i, /AppData/i, /(?<!>)\/home\/(?!(?:a|user)\b)\w/, /BEGIN [A-Z ]*PRIVATE KEY/, /\bsk-ant-/, /\bgh[pousr]_[A-Za-z0-9]{20}/, /\bgithub_pat_/, /\bAKIA[A-Z0-9]{12}/, /ed25519:[A-Za-z0-9+/=]{40}/];

const leaf = (test) => test.split(" > ").at(-1);

export function recorded(raw) {
  return [...(raw?.prelude?.items ?? []), ...(raw?.items ?? [])];
}

function cutBy(raw) {
  const worlds = [...(raw.prelude?.worlds ?? []), ...raw.worlds];
  for (const w of worlds) for (const e of w?.events ?? []) if (CUT_EVENTS.test(e.type)) return `the run writes ${e.type}, an event of a feature that is cut`;
  return undefined;
}

export function outcomes(manifest, census, raws) {
  const byCase = new Map(raws.map((r) => [`${r.file} ${r.test}`, r]));
  const out = [];
  const problems = [];
  for (const part of ["runtime", "bridge"]) {
    const files = manifest[part];
    for (const f of Object.keys(census[part])) if (!files[f]) problems.push(`${part}/test/${f} is not in the manifest`);
    for (const [f, entry] of Object.entries(files)) {
      const cases = census[part][f];
      if (!cases) {
        problems.push(`${part}/test/${f} is in the manifest and was not found`);
        continue;
      }
      if (cases.length !== entry.cases) problems.push(`${part}/test/${f} has ${cases.length} cases, and the manifest says ${entry.cases}`);
      for (const c of cases) {
        const item = { part, file: f, test: c.test, class: entry.class, phase: entry.phase };
        const rule = part === "runtime" && entry.take !== "none" ? manifest.rules.find((r) => r.file === f && new RegExp(r.match).test(c.test)) : undefined;
        if (rule?.class) item.class = rule.class;
        if (rule?.phase) item.phase = rule.phase;
        if (entry.take === "none" || (rule && rule.take !== "run" && !["kept", "later"].includes(item.class))) {
          out.push({ ...item, excluded: rule?.why ?? entry.why, reason: item.class });
          continue;
        }
        const raw = byCase.get(`${f} ${c.test}`);
        if (c.status === "skipped") {
          out.push({ ...item, reason: "skipped", excluded: `the test skips itself on ${manifest.platform}` });
          continue;
        }
        if (!raw) {
          problems.push(`${part}/test/${f}: "${c.test}" ran and left no recording`);
          continue;
        }
        if (raw.failed) problems.push(`${part}/test/${f}: "${c.test}" failed`);
        if (!raw.items.some((i) => i.e === "step")) {
          out.push({ ...item, reason: "nothing_recorded", excluded: "it calls neither the runtime nor a function the harvest records" });
          continue;
        }
        if (entry.max_runs && raw.items.filter((i) => i.e === "step" && i.do === "startRun").length > entry.max_runs) {
          out.push({ ...item, reason: "search", excluded: `it runs one program under every answer and order, more than ${entry.max_runs} runs; the smaller searches of the same rule are kept` });
          continue;
        }
        const cut = cutBy(raw);
        if (cut) {
          out.push({ ...item, class: "cut", reason: "cut", excluded: cut });
          continue;
        }
        const unstable = manifest.unstable.find((u) => u.file === f && u.test === c.test);
        if (unstable && !unstable.wordless) {
          out.push({ ...item, reason: "unstable", excluded: unstable.why });
          continue;
        }
        if (entry.loop !== "kept" && item.class === "kept" && recorded(raw).some((i) => i.e === "call" && i.adapter === "chat")) Object.assign(item, { class: "later", phase: "later" });
        out.push({ ...item, raw, ...(unstable ? { wordless: true } : {}) });
      }
    }
  }
  return { cases: out, problems };
}

export function build({ manifest, census, raws, print, hosts, leaks = [] }) {
  const { cases, problems } = outcomes(manifest, census, raws);
  const files = new Map();
  const traces = [];
  const sources = new Map();
  const taken = cases.filter((c) => c.raw);
  const names = new Map();
  for (const c of taken) {
    const k = `${c.file} ${slug(leaf(c.test))}`;
    names.set(k, (names.get(k) ?? 0) + 1);
  }
  for (const c of taken) {
    const dir = c.file.replace(/\.test\.ts$/, "");
    const s = slug(leaf(c.test));
    const id = `${dir}/${names.get(`${c.file} ${s}`) > 1 ? `${s.slice(0, 51)}-${sha256(c.test).slice(0, 8)}` : s}`;
    const { trace, sources: used } = normalise(c.raw, { print, hosts, id, phase: c.phase, commit: manifest.commit, wordless: c.wordless });
    for (const [name, text] of used) sources.set(name, text);
    const text = `${canonical(trace)}\n`;
    if (files.has(`${id}.json`)) problems.push(`two traces are named ${id}`);
    files.set(`${id}.json`, text);
    const kept = trace.flags.filter((f) => NOT_AN_ORACLE.test(f));
    traces.push({ id, file: c.file, test: c.test, class: c.class, phase: c.phase, use: kept.length ? "evidence" : "oracle", ...(trace.flags.length ? { flags: trace.flags } : {}), ...(trace.sites && Object.values(trace.seen.runs ?? {}).some((r) => r.order === "partial") ? { order: "partial" } : {}), sha256: sha256(text), trace });
  }
  for (const [name, text] of sources) files.set(`sources/${name}`, text);
  traces.sort((a, b) => (a.id < b.id ? -1 : 1));

  const excluded = {};
  for (const c of cases.filter((x) => !x.raw)) {
    const group = ((excluded[`${c.part}/test/${c.file}`] ??= {})[c.reason] ??= []);
    let g = group.find((x) => x.why === c.excluded);
    if (!g) group.push((g = { why: c.excluded, cases: [] }));
    g.cases.push(c.test);
  }
  const count = (list, by) => Object.fromEntries([...list.reduce((m, x) => m.set(String(by(x)), (m.get(String(by(x))) ?? 0) + 1), new Map())].sort(([a], [b]) => (a < b ? -1 : 1)));
  const page = (v) => `${ascii(JSON.stringify(v, null, 1))}\n`;
  const found = deviations(traces, (name) => sources.get(name));
  files.set("index.json", page({
    format: "mandate/run-trace-index/0.1",
    commit: manifest.commit,
    counts: { files: Object.keys(manifest.runtime).length + Object.keys(manifest.bridge).length, cases: cases.length, traces: traces.length, excluded: cases.length - traces.length, by_phase: count(traces, (t) => t.phase ?? "none"), by_use: count(traces, (t) => t.use), excluded_by: count(cases.filter((c) => !c.raw), (c) => c.reason) },
    traces: traces.map(({ trace: _t, ...t }) => ({ ...t, deviations: found.byTrace.get(t.id) ?? [] })),
  }));
  files.set("EXCLUDED.json", page({ format: "mandate/run-trace-excluded/0.1", files: excluded }));
  files.set("deviations.json", page(found.page));
  files.set("coverage.json", page(coverage(traces)));
  for (const [name, text] of files) for (const p of [...LEAKS, ...leaks]) if (p.test(text)) problems.push(`${name} holds ${p}: ${p.exec(text)[0]}`);
  return { files, problems, cases };
}

function ascii(text) {
  return text.replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
}
