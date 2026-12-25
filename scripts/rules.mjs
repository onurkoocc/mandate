// The rules of spec/v1/ and what is there to prove each.
//
//   node scripts/rules.mjs            compare spec/v1/proofs.md and check it
//   node scripts/rules.mjs --write    write it again
//
// A rule needs a vector or a case that names it, and each reason that the rule
// refuses with has to be the answer that one of them expects. For a rule without
// a reason this shows only that something names it: that a test fails when a rule
// is broken is shown by scripts/faults.mjs, for the faults in its list.

import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const read = (f) => readFileSync(root + f, "utf8").replace(/\r/g, "");
const json = (f) => JSON.parse(read(f));
const PAGES = ["canonical", "ir", "lock", "decision", "journal"];
const known = json("conformance/run/rules.json");
const problems = [];

const rules = new Map();
for (const page of PAGES) {
  const blocks = [[]];
  let fenced = false;
  for (const line of read(`spec/v1/${page}.md`).split("\n")) {
    if (line.startsWith("```")) fenced = !fenced;
    if (fenced) continue;
    if (/^(- |\| |#)/.test(line) || (line === "" && !blocks.at(-1).rule)) blocks.push([]);
    const starts = /^(?:- |\| )\*\*([A-Z]+-\d+)\*\*(?: \((\w+)\))?/.exec(line);
    if (starts) blocks.at(-1).rule = { id: starts[1], mark: starts[2], row: line.startsWith("|") };
    else if (/^\S/.test(line)) blocks.push([]);
    blocks.at(-1).push(line);
  }
  for (const block of blocks) {
    const text = block.join(" ");
    if (!block.rule) {
      if (/\bMUST\b/.test(text) && !text.includes("| MUST hold |")) problems.push(`${page}.md: a MUST outside a numbered rule: ${text.slice(0, 80)}`);
      continue;
    }
    const { id, mark, row } = block.rule;
    if (mark === undefined) continue;
    const said = row ? [text.split("|").at(-2)] : [...text.matchAll(/(?:efused|otherwise|, or) as ((?:`[a-z_0-9]+`(?:, | or |, or |, and )?)+)/g)].map((m) => m[1]);
    const reasons = said.flatMap((part) => [...part.matchAll(/`([a-z][a-z_0-9]*)`/g)].map((m) => m[1]));
    rules.set(id, { page, mark, reasons: new Set(reasons), proofs: [], shown: new Set() });
  }
}

function prove(id, where, name, shows) {
  const rule = rules.get(id);
  if (!rule) return problems.push(`${where}: ${name} names ${id}, which is no rule`);
  rule.proofs.push({ where, name });
  for (const reason of shows) rule.shown.add(reason);
  return undefined;
}

for (const folder of ["canonical", "ir", "lock"]) {
  for (const f of readdirSync(`${root}vectors/v1/${folder}`).filter((n) => n.endsWith(".json"))) {
    const where = `vectors/v1/${folder}/${f}`;
    for (const c of json(where).cases) for (const id of c.rules) prove(id, where, c.name, [c.refused]);
  }
}
for (const where of ["vectors/v1/journal/index.json", "vectors/v1/decision/cases.json", "vectors/v1/decision/bindings.json"]) {
  for (const c of json(where).cases) for (const id of c.rules) prove(id, where, (c.name ?? c.file).replace(".ndjson", ""), [c.expect.reason]);
}
for (const v of json("vectors/v1/journal/keyed.json").values) for (const id of v.rules) prove(id, "vectors/v1/journal/keyed.json", v.statement.format, []);

const texts = (v) => (typeof v === "string" ? [v] : v !== null && typeof v === "object" ? Object.values(v).flatMap(texts) : []);
for (const id of readdirSync(`${root}conformance/run`).filter((n) => existsSync(`${root}conformance/run/${n}/case.json`))) {
  const c = json(`conformance/run/${id}/case.json`);
  for (const rule of c.rules ?? []) prove(rule, `conformance/run/${id}`, id, texts([c.expect, c.steps, c.interrupt]));
}
for (const [id, { file, test, shows }] of Object.entries(known.tests).flatMap(([id, tests]) => [tests].flat().map((one) => [id, one]))) {
  if (!read(file).includes(`fn ${test}(`)) problems.push(`${file} has no test ${test}`);
  prove(id, file, test, shows ?? []);
}

for (const [id, rule] of rules) {
  const proofs = rule.proofs.filter((p) => p.where.startsWith("vectors/") === (rule.mark === "vector"));
  if (proofs.length === 0 && !Object.hasOwn(known.tests, id)) problems.push(`${id} (${rule.mark}) has nothing that proves it`);
  for (const reason of rule.reasons) if (!rule.shown.has(reason)) problems.push(`${id} refuses as ${reason}, and nothing that names it expects that`);
}

const lines = ["# What proves each rule", "", "Written by `node scripts/rules.mjs --write`; do not edit. Each rule of these", "pages stands with the vectors, cases and tests that name it, and each reason with", "one that expects it. `scripts/faults.mjs` breaks rules one by one and shows, for", "the faults in its list, that a test fails.", ""];
for (const page of PAGES) {
  lines.push(`## ${page}.md`, "", "| Rule | Mark | Refused as | Named by |", "|---|---|---|---|");
  for (const [id, rule] of rules) {
    if (rule.page !== page) continue;
    const by = new Map();
    for (const { where, name } of rule.proofs) by.set(where, [...(by.get(where) ?? []), name]);
    const cell = [...by].map(([where, names]) => (where.startsWith("conformance/run/") ? `case ${names[0]}` : `\`${where.replace("vectors/v1/", "")}\`: ${[...new Set(names)].join(", ")}`));
    lines.push(`| ${id} | ${rule.mark} | ${[...rule.reasons].map((r) => `\`${r}\``).join(", ")} | ${cell.join("; ").replace(/\|/g, "\\|")} |`);
  }
  lines.push("");
}
const table = `${lines.join("\n").trimEnd()}\n`;
if (process.argv.includes("--write")) writeFileSync(`${root}spec/v1/proofs.md`, table);
else if (!existsSync(`${root}spec/v1/proofs.md`) || read("spec/v1/proofs.md") !== table) problems.push("spec/v1/proofs.md is not what this script writes: run node scripts/rules.mjs --write");

for (const p of problems) console.error(p);
console.log(`${rules.size} rules, ${[...rules.values()].reduce((n, r) => n + r.proofs.length, 0)} proofs, ${problems.length} problems`);
if (problems.length) process.exitCode = 1;
