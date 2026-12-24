import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { Refusal, compareUtf16 } from "./canonical/reference.mjs";
import { checkSharedDefs } from "./canonical/schema.mjs";

const here = new URL("./", import.meta.url);
const check = process.argv.includes("--check");
const problems = [];
const schemas = [];
let total = 0;

for (const name of ["canonical", "ir", "lock"]) {
  const cases = new URL(`${name}/cases.mjs`, here);
  if (!existsSync(cases)) continue;
  const { page, groups, schemas: own } = await import(cases);
  schemas.push(...own);
  const covered = new Set();
  for (const g of groups) {
    const names = new Set();
    const out = [];
    for (const x of g.cases) {
      const say = (what) => problems.push(`${g.file}: ${x.name}: ${what}`);
      if (names.has(x.name)) say("the name is used twice");
      names.add(x.name);
      for (const r of x.rules) covered.add(r);
      const { expect, ...input } = x;
      let result = {};
      let reason = null;
      try {
        result = g.run(x);
      } catch (e) {
        if (!(e instanceof Refusal)) throw new Error(`${g.file}: ${x.name}: ${e.stack}`);
        reason = e.reason;
        if (x.refused === undefined) say(`refused as ${e.message}`);
      }
      if (x.refused !== undefined && reason !== x.refused) say(`expected ${x.refused}, got ${reason ?? "no refusal"}`);
      for (const [k, v] of Object.entries(expect ?? {})) if (result[k] !== v) say(`${k} is ${result[k]}`);
      const more = g.also?.(x, reason);
      if (more) say(more);
      out.push({ ...input, ...result });
    }
    total += out.length;
    const head = JSON.stringify({ format: "mandate/vectors/1.0", page: `spec/v1/${page}`, about: g.about }, null, 1).slice(0, -2);
    const text = `${head},\n "cases": [\n${out.map((x) => `  ${JSON.stringify(x)}`).join(",\n")}\n ]\n}\n`;
    const target = new URL(g.file, here);
    if (!check) writeFileSync(target, text);
    else if (!existsSync(target) || readFileSync(target, "utf8") !== text) problems.push(`${g.file} is not what this script writes`);
  }
  const rules = new Map();
  for (const m of readFileSync(new URL(`../../spec/v1/${page}`, here), "utf8").matchAll(/\*\*([A-Z]+-[0-9]+)\*\* \((vector|case)\)/g)) {
    if (rules.has(m[1])) problems.push(`${page}: ${m[1]} is numbered twice`);
    rules.set(m[1], m[2]);
  }
  for (const [r, proof] of rules) if (proof === "vector" && !covered.has(r)) problems.push(`${page}: ${r} has no vector`);
  for (const r of covered) if (rules.get(r) !== "vector") problems.push(`${page}: a vector names ${r}, which is no vector rule`);
}
checkSharedDefs(schemas.sort(compareUtf16));

for (const p of problems) console.error(p);
console.log(`${total} vectors, ${problems.length} problems`);
process.exitCode = problems.length ? 1 : 0;
