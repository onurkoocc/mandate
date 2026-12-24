// Language 0.8 at load (spec/assurance.md "What the runtime does"): a package of 0.8 is run with the rules of 0.7, a
// package of an unknown language is refused, and a package's modules are each verified under the rules of their own
// language. The scaffold adds nothing a run does, so what is shown here is what loads, starts and is refused.

import { readFileSync } from "node:fs";
import { card, check, hashProgram, LANGUAGE_07, LANGUAGE_08, loadModules, type Json, type Lock, type Modules, type Program } from "@mandate/bridge";
import { afterAll, describe, expect, it } from "vitest";
import { isPackage06OrLater, isPackage07OrLater } from "../src/package.js";
import { SimAgents } from "../src/sim.js";
import { buildPackage, RUNTIME_LANGUAGES, verifyPackage, type Package } from "../src/runtime.js";
import { Violation } from "../src/signals.js";
import { TrustedKeys } from "../src/evidence.js";
import { closeAll, world } from "./helpers.js";

afterAll(closeAll);

const read = (path: string): string => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");

/** `text` with its header written as `language` (`0.8`). */
const under = (text: string, language: string): string => text.replace(/^mandate @ 0\.\d$/m, `mandate @ ${language}`);

const MINIMAL_08 = read("fixtures/assurance/minimal.mdt");
const MINIMAL_07 = read("fixtures/attention/minimal.mdt");
/**
 * The importer of conformance/E1602, which each test reads under the header it names (`under`), and the module it
 * imports under the header of 0.7 and of 0.8.
 */
const READER = read("conformance/E1602/program.mdt");
const TYPES_07 = read("conformance/E1609a/types.mdt");
const TYPES_08 = read("conformance/E1609d/types.mdt");

function modulesOf(text: string): Modules {
  const { modules, problems } = loadModules([{ file: "types.mdt", text, kind: "mdt" }]);
  expect(problems).toEqual([]);
  return modules;
}

const lockFor = (modules: Modules): Lock => ({ modules: Object.fromEntries(Object.entries(modules).map(([name, m]) => [name, hashProgram(m as unknown as Json).program])) }) as unknown as Lock;

function checked(text: string, modules: Modules = {}): Program {
  const r = check(text, "mdt", { modules });
  expect(r.diagnostics.filter((d) => d.severity === "error").map((d) => `${d.code} ${d.message}`)).toEqual([]);
  return r.program!;
}

/** What verifyPackage threw, or undefined. */
function refusal(pkg: Package): Violation | undefined {
  try {
    verifyPackage(pkg);
    return undefined;
  } catch (e) {
    if (e instanceof Violation) return e;
    throw e;
  }
}

const greeter = (): SimAgents => new SimAgents().on("Greeter.greet", () => ({ ok: "hello", cost: { steps: 1 } }));
const reader = (): SimAgents => new SimAgents().on("Reader.read", () => ({ ok: "read", cost: { steps: 1 } }));
/** Signed decisions, as every package from 0.4 on takes them: no member decides here, so no key is trusted. */
const SIGNED = { keys: new TrustedKeys() };
const INVOICE = { i: { invoice_no: "A-1", total_cents: 100 } };

describe("the language versions the runtime runs, with 0.8", () => {
  it("end with 0.8, which has every gate of 0.6 and of 0.7", () => {
    expect(RUNTIME_LANGUAGES.at(-1)).toBe(LANGUAGE_08);
    expect(RUNTIME_LANGUAGES.slice(-2)).toEqual([LANGUAGE_07, LANGUAGE_08]);
    const pkg = buildPackage(checked(MINIMAL_08));
    expect(pkg.program.language).toBe(LANGUAGE_08);
    expect([isPackage06OrLater(pkg), isPackage07OrLater(pkg)]).toEqual([true, true]);
  });

  it("load a package of 0.8, and start it", async () => {
    const pkg = buildPackage(checked(MINIMAL_08));
    expect(refusal(pkg)).toBeUndefined();
    const w = await world(MINIMAL_08, { agents: greeter(), decisions: SIGNED });
    const run = await w.rt.startRun({ pkg: w.pkg, workflow: "Greet", input: { name: "made-up" }, runId: "g1" });
    expect(run.state).toBe("succeeded");
    expect(run.result).toBe("hello");
  });

  it("load a package of 0.8 that imports a module of 0.7, and start it", async () => {
    const modules = modulesOf(TYPES_07);
    const program = checked(under(READER, "0.8"), modules);
    expect(program.language).toBe(LANGUAGE_08);
    const pkg = buildPackage(program, lockFor(modules), modules);
    expect(refusal(pkg)).toBeUndefined();
    const w = await world(under(READER, "0.8"), { agents: reader(), modules, lock: lockFor(modules), decisions: SIGNED });
    const run = await w.rt.startRun({ pkg: w.pkg, workflow: "Read", input: INVOICE, runId: "r1" });
    expect(run.state).toBe("succeeded");
  });

  it("refuse a package of a version no runtime reads yet (mandate/0.9) at load", () => {
    const program = { ...checked(MINIMAL_08), language: "mandate/0.9" } as unknown as Program;
    expect(refusal(buildPackage(program))).toMatchObject({ code: "unsupported_language", message: expect.stringContaining("mandate/0.9") });
  });

  it("hold a program of 0.7 that imports a module of 0.8 to be E1609 at the check, so it is no package", () => {
    const modules = modulesOf(TYPES_08);
    const r = check(under(READER, "0.7"), "mdt", { modules });
    expect(r.diagnostics.map((d) => d.code)).toContain("MDT-E1609");
  });

  it("load a package of 0.7 that carries a module of 0.8 its main does not import: the module is verified alone, with the rules of 0.8, and the main's check does not change", () => {
    const modules = modulesOf(TYPES_08);
    const name = Object.keys(modules)[0]!;
    expect(modules[name]!.language).toBe(LANGUAGE_08);
    const main = checked(MINIMAL_07);
    expect(main.language).toBe(LANGUAGE_07);
    const lock = lockFor(modules);
    const pkg = buildPackage(main, lock, modules);
    expect(refusal(pkg)).toBeUndefined();
    // The module alone passes the compiler's checks as a module of 0.8 (what verifyPackage asks of it).
    const alone = check(JSON.stringify(modules[name]), "json", {});
    expect(alone.ok).toBe(true);
    expect(alone.program!.language).toBe(LANGUAGE_08);
    // The main's check is the check it has without the module: the same bytes.
    expect(JSON.stringify(check(MINIMAL_07, "mdt", { modules }))).toBe(JSON.stringify(check(MINIMAL_07, "mdt", {})));
    expect(pkg.program.language).toBe(LANGUAGE_07);
  });

  it("refuse at load a package of 0.7 that carries, without importing it, a module of 0.8 that fails its own check: load_verification_failed", () => {
    const modules = modulesOf(TYPES_08);
    const name = Object.keys(modules)[0]!;
    // The module names a type that does not exist, so the compiler's check of the module alone fails; the lock pins it as it is.
    const broken = { ...modules[name]!, defs: { ...modules[name]!.defs, Broken: { kind: "type", type: { ref: "NoSuchType" } } } } as unknown as Modules[string];
    const carried: Modules = { [name]: broken };
    const alone = check(JSON.stringify(broken), "json", {});
    expect(alone.ok).toBe(false);
    const main = checked(MINIMAL_07);
    expect(main.language).toBe(LANGUAGE_07);
    expect((main.uses ?? []).map((u) => u.module)).not.toContain(name);
    const refused = refusal(buildPackage(main, lockFor(carried), carried));
    expect(refused).toMatchObject({ code: "load_verification_failed", message: expect.stringContaining(`Module ${name} does not pass the compiler's checks`) });
  });

  it("read the card of a package of 0.7 with a module of 0.8 as the main's: its version, and the same card", () => {
    const text = read("fixtures/attention/owner.mdt");
    const lock = JSON.parse(read("fixtures/attention/owner.lock.json")) as Lock;
    const main = checked(text);
    const modules = modulesOf(TYPES_08);
    const alone = JSON.stringify(card(main, "Describe", { lock }));
    const withModule = JSON.stringify(card(checked(text, modules), "Describe", { lock, modules }));
    expect(withModule).toBe(alone);
    expect(alone).not.toContain(LANGUAGE_08);
  });
});
