import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, hostname, tmpdir, userInfo } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { printProgram } from "../../bridge/dist/index.js";
import { build } from "./build.mjs";
import { hostPatterns } from "./normalize.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
const target = join(root, "vectors", "run-traces");
const manifest = JSON.parse(readFileSync(new URL("./manifest.json", import.meta.url), "utf8"));
const vitest = join(root, "node_modules", "vitest", "vitest.mjs");
const option = (name) => {
  const i = process.argv.indexOf(`--${name}`);
  return i < 0 ? undefined : (process.argv[i + 1] ?? "");
};
const workers = option("workers") ?? "4";
const work = option("work") ?? mkdtempSync(join(tmpdir(), "mandate-harvest-"));
mkdirSync(work, { recursive: true });

function vitestRun(cwd, args, env = {}) {
  const json = join(work, `report-${Math.random().toString(36).slice(2)}.json`);
  spawnSync(process.execPath, [vitest, "run", ...args, "--reporter=json", `--outputFile.json=${json}`], { cwd: join(root, cwd), env: { ...process.env, ...env }, stdio: ["ignore", "ignore", "inherit"] });
  if (!existsSync(json)) throw new Error(`vitest left no report in ${cwd}`);
  const report = JSON.parse(readFileSync(json, "utf8"));
  rmSync(json);
  const files = {};
  for (const f of report.testResults) {
    const name = f.name.replaceAll("\\", "/").replace(new RegExp(`^.*/${cwd}/test/`), "");
    files[name] = f.assertionResults.map((a) => ({ test: [...a.ancestorTitles, a.title].join(" > "), status: a.status === "passed" ? "passed" : a.status === "failed" ? "failed" : "skipped" }));
    if (f.status === "failed" && !f.assertionResults.some((a) => a.status === "failed")) files[name].broken = f.message;
  }
  return files;
}

const NOTHING = ["-t", "no case has this name: only the list is wanted", "--testTimeout=1"];

function census() {
  const kept = join(work, "census.json");
  if (existsSync(kept)) return JSON.parse(readFileSync(kept, "utf8"));
  const out = { runtime: vitestRun("runtime", NOTHING), bridge: vitestRun("bridge", NOTHING) };
  writeFileSync(kept, JSON.stringify(out));
  return out;
}

function harvest(raw) {
  rmSync(raw, { recursive: true, force: true });
  const files = Object.entries(manifest.runtime).filter(([, f]) => f.take !== "none").map(([f]) => f);
  const config = ["--config", "harvest/vitest.config.mjs"];
  const run = (list, n) => vitestRun("runtime", [...config, `--maxWorkers=${n}`, ...list.map((f) => `test/${f}`)], { MANDATE_HARVEST_RAW: raw });
  const wanted = new Set(files);
  const report = Object.fromEntries(Object.entries(run(files, workers)).filter(([f]) => wanted.has(f)));
  const failed = Object.entries(report).filter(([, cases]) => cases.broken || cases.some((c) => c.status === "failed")).map(([f]) => f);
  for (const f of failed) {
    process.stderr.write(`${f} failed and is run again alone, once\n`);
    Object.assign(report, { [f]: run([f], 1)[f] });
    if (report[f].broken) throw new Error(`${f}: ${report[f].broken}`);
  }
  return report;
}

const known = census();
const raw = join(work, "raw");
const report = option("reuse") !== undefined && existsSync(join(work, "report.json")) ? JSON.parse(readFileSync(join(work, "report.json"), "utf8")) : harvest(raw);
writeFileSync(join(work, "report.json"), JSON.stringify(report));
const raws = readdirSync(raw).map((f) => JSON.parse(readFileSync(join(raw, f), "utf8")));
const user = userInfo().username;
const word = (s) => new RegExp(`(?<![A-Za-z0-9])${s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?![A-Za-z0-9])`, "i");
const hosts = [
  ...hostPatterns([[root.replace(/[\\/]$/, ""), "<repo>"], [tmpdir(), "<tmp>"], [homedir(), "<home>"]]),
  [/onurkoocc/g, "example-owner"],
  [/:\/\/user:pw@/g, "://made-up:made-up@"],
  [/other-test-secret-[0-9a-f]+/g, "made-up-other"],
  [/test-secret-[0-9a-f]+/g, "made-up"],
];
const result = build({ manifest, census: { runtime: { ...known.runtime, ...report }, bridge: known.bridge }, raws, print: printProgram, hosts, leaks: [word(user), word(hostname())] });

const out = option("out") ?? target;
const old = new Map();
const walk = (dir) => {
  if (!existsSync(dir)) return;
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) walk(p);
    else if (e.name !== "README.md") old.set(p.slice(out.length + 1).replaceAll("\\", "/"), readFileSync(p, "utf8"));
  }
};
walk(out);
const changed = [...new Set([...old.keys(), ...result.files.keys()])].filter((f) => old.get(f) !== result.files.get(f)).sort();
if (option("check") !== undefined) {
  for (const f of changed) process.stdout.write(`${old.has(f) ? (result.files.has(f) ? "differs" : "is no longer written") : "is new"}: ${f}\n`);
} else {
  rmSync(out, { recursive: true, force: true });
  for (const [f, text] of result.files) {
    mkdirSync(dirname(join(out, f)), { recursive: true });
    writeFileSync(join(out, f), text);
  }
}
for (const p of result.problems) process.stdout.write(`problem: ${p}\n`);
const bytes = [...result.files.values()].reduce((n, t) => n + t.length, 0);
process.stdout.write(`${result.cases.length} cases, ${result.cases.filter((c) => c.raw).length} traces, ${result.files.size} files, ${bytes} bytes, ${changed.length} changed\n`);
process.exitCode = result.problems.length || (option("check") !== undefined && changed.length) ? 1 : 0;
