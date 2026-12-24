// How the agent loop of a run whose main program is of 0.8 lets a model repair what it got wrong (spec/runtime.md
// "Repairs"): each kind of mistake has chances of its own, a reply cut off at the output limit is judged as that
// before anything in it, a turn that observes something new gives every chance back, and a command written with its
// arguments in one string is a malformed call. What a run of an earlier language does is in loop-before-0.8.test.ts.

import { check, hashProgram, loadModules, type Json, type Lock, type Modules, type Program } from "@mandate/bridge";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { TurnRequest } from "../src/adapters.js";
import { shownPackage, signDecision } from "../src/decisions.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import { baseOf, type WorkerChecker } from "../src/plan.js";
import { toolUse, type SimTurn } from "../src/sim.js";
import type { Value } from "../src/values.js";
import { closeAll, planChecker, world } from "./helpers.js";
import { cut, DELEGATE, done, eventsOf, JOINED, observed, plan, read, RECORDED, repairs, run, text, turnOf, withLoop, write, type Repairs, type Turns, type Workflow } from "./loop-repairs-world.js";

let checker: WorkerChecker;
beforeAll(async () => {
  checker = await planChecker();
});
afterAll(async () => {
  await checker.close();
  await closeAll();
});

const edit = (n: number): Value => toolUse(`e${n}`, "edit_file", { n });
/** A call outside the grant, and one outside the tool's schema: another call for each `n`, so `Stuck` does not see them as one. */
const denied = (n: number): Value => run({ command: "node", args: ["-e", String(n)] });
const badArgs = (n: number): Value => run({ command: "node", args: [n] });
const READ: [string, { [k: string]: Value }] = ["read_file", { path: "/work/repo/a.txt" }];

async function ran(workflow: Workflow, turns: Turns, version = "0.8"): Promise<Repairs & { state: string; result: Value; failed: { [k: string]: Value } | undefined; asked: number }> {
  const w = await repairs(version, turns);
  const row = await w.rt.startRun({ pkg: w.pkg, workflow, input: { task: "made-up" }, runId: "r" });
  const error = row.error as { $tag: string; $args: Array<{ [k: string]: Value }> } | null;
  if (error) expect(error.$tag, JSON.stringify(error)).toBe("SkillFailed");
  return { ...w, state: row.state, result: row.result ?? null, failed: error?.$args[0], asked: w.chat.calls.length };
}

/** What the model was told at the end of the request of turn `n`, from 0. */
const told = (w: Repairs, n: number): string => JSON.stringify(w.chat.calls[n]!.messages.at(-1));
const argvs = (w: Repairs): string[][] => w.host.executions.map((x) => x.req.argv);

describe("the chances to repair, in a run of 0.8", () => {
  it("let the sequence of clock-steps-1 end well: two commands in one string, a reply cut off, and the work", async () => {
    const { turns } = RECORDED["clock-steps-1"]!;
    const w = await ran("React", turns);
    expect(w.failed).toBeUndefined();
    expect(w.result).toBe("done");
    expect(w.asked).toBe(7);
    expect(w.host.files.get("/work/repo/src/a.js")).toBe("made-up");
    // The same sequence in a program of 0.7 fails as it did.
    const old = await ran("React", turns, "0.7");
    expect(old.failed).toMatchObject({ kind: "SchemaMismatch", detail: "the model's reply was cut off at the output limit", partial: { written: [] } });
    expect(old.asked).toBe(4);
  });

  it("are counted for each kind alone: two of each are repaired with no progress between them, and the third of one stops the loop with its name", async () => {
    const two: Turns = [[edit(1)], [badArgs(1)], [done(1)], cut(read("a.txt")), [edit(2)], [badArgs(2)], [done(2)], cut()];
    // Nothing observed something new: `stall` would stop the loop at its fifth such turn. A turn cut off is not one, so
    // the two of a kind fit with one kind at a time.
    const pairs: Turns[] = [
      [[edit(1)], [done(1)], [edit(2)], [done(2)], [done()]],
      [[badArgs(1)], cut(), [badArgs(2)], cut(done()), [done()]],
      [[done(1)], cut(read("a.txt")), [done(2)], cut(), [done()]],
    ];
    for (const turns of pairs) expect(await ran("React", turns)).toMatchObject({ result: "done", asked: 5 });
    expect((await ran("React", two)).failed).toMatchObject({ kind: "Stuck", detail: "5 turns in a row observed nothing new" });

    for (const [kind, turns] of [
      ["InvalidTool", [[edit(1)], [edit(2)], [edit(3)], [done()]]],
      ["InvalidArguments", [[badArgs(1)], [badArgs(2)], [badArgs(3)], [done()]]],
      ["SchemaMismatch", [[done(1)], [done(2)], [done(3)], [done()]]],
      ["SchemaMismatch", [cut(), cut(text("I will")), cut(done()), [done()]]],
    ] as Array<[string, Turns]>) {
      const w = await ran("React", turns);
      expect(w.failed).toMatchObject({ kind });
      expect(w.asked).toBe(3);
    }
  });

  it("are given back by a turn that observed something new", async () => {
    // Three mistakes of three kinds, and then of one kind, with a turn that reads another file before each.
    const kinds = await ran("React", [[edit(1)], [read("a.txt")], [badArgs(1)], [read("b.txt")], [done(1)], [read("c.txt")], cut(), [done()]]);
    expect(kinds.result).toBe("done");
    const one = await ran("React", [[badArgs(1)], [badArgs(2)], [read("a.txt")], [badArgs(3)], [badArgs(4)], [read("b.txt")], [badArgs(5)], [done()]]);
    expect(one.result).toBe("done");
    // The summary of the loop still says how many there were in all.
    expect((await eventsOf(one, "r", "command_completed")).find((e) => e["command"] === DELEGATE.React)!["meta"]).toMatchObject({ repairs: 5 });
  });

  it("are not given back by a turn that observed nothing new, a call that worked included", async () => {
    // The second read of a file whose content is what it was observes nothing new.
    const w = await ran("React", [[read("a.txt")], [badArgs(1)], [badArgs(2)], [read("a.txt")], [badArgs(3)], [done()]]);
    expect(w.failed).toMatchObject({ kind: "InvalidArguments" });
    expect(w.asked).toBe(5);
  });

  it("are used by a refusal before the turn it is in gives them back: a turn can stop the loop though it observed something new, and leaves none used if it does not stop it", async () => {
    // Turn 1 observes something new and uses one: all are whole after it, so two more are repaired and a third is not.
    const back = await ran("React", [[read("a.txt"), badArgs(1)], [badArgs(2)], [badArgs(3)], [done()]]);
    expect(back.result).toBe("done");
    const third = await ran("React", [[badArgs(1), read("a.txt")], [badArgs(2)], [badArgs(3)], [badArgs(4)], [done()]]);
    expect(third.failed).toMatchObject({ kind: "InvalidArguments" });
    expect(third.asked).toBe(4);
    // The third refusal without progress before it stops the loop where it stands: the read after it does not run.
    const stopped = await ran("React", [[badArgs(1)], [badArgs(2)], [badArgs(3), read("a.txt")], [done()]]);
    expect(stopped.failed).toMatchObject({ kind: "InvalidArguments" });
    expect(stopped.host.executions).toEqual([]);
    // So does one after it: what the turn observed gives the chances back when the turn is over, not before.
    const after = await ran("React", [[badArgs(1)], [badArgs(2)], [read("a.txt"), badArgs(3)], [done()]]);
    expect(after.failed).toMatchObject({ kind: "InvalidArguments" });
    expect(after.host.executions).toHaveLength(1);
  });

  it("do not keep a loop that progresses from its steps limit", async () => {
    const files = Array.from({ length: 30 }, (_, i): SimTurn => [badArgs(i), write(`f${i}.js`)]);
    const w = await ran("React", files);
    expect(w.failed).toMatchObject({ kind: "StepLimit" });
    expect(w.asked).toBe(20);
  });
});

describe("a reply cut off at the output limit, in a run of 0.8", () => {
  it("runs none of its calls, finish included, and is answered with the limit", async () => {
    const w = await ran("React", [cut(write("a.js"), done("half")), [done()]]);
    expect(w.result).toBe("done");
    expect(w.host.executions).toEqual([]);
    expect(told(w, 1).match(/this call did not run\. Make smaller steps\./g)).toHaveLength(2);
  });

  it("is a reply cut off when it holds no call, and when it holds nothing, which leaves no empty message in the conversation", async () => {
    const w = await ran("React", [cut(text("I will")), cut(), [done()]]);
    expect(w.result).toBe("done");
    for (const n of [1, 2]) {
      expect(told(w, n)).toContain("cut off at the output limit");
      expect(told(w, n)).not.toContain("Call finish");
    }
    const messages = w.chat.calls[2]!.messages as Array<{ role: string; content: Value[] }>;
    expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "user", "user"]);
    expect(messages.every((m) => m.content.length > 0)).toBe(true);
    expect((await ran("React", [cut()])).failed).toMatchObject({ kind: "SchemaMismatch", detail: "the model's reply was cut off at the output limit" });
  });

  it("runs no plan and takes no finish under plan_execute, and is counted there as in react", async () => {
    const w = await ran("Plan", [cut(plan(READ)), cut(), [plan(READ)], cut(done("half")), cut(), [done()]]);
    expect(w.result).toBe("done");
    expect(argvs(w)).toEqual([["cat", "--", "/work/repo/a.txt"]]);
    for (const n of [1, 2, 4, 5]) expect(told(w, n)).toContain("cut off at the output limit");
    // The plan observed something new, so the two before it are not counted with the two after it. A third stops the loop.
    for (const turns of [
      [cut(plan(READ)), cut(), cut(text("I will")), [plan(READ)], [done()]],
      [[plan(READ)], cut(done("half")), cut(), cut(done()), [done()]],
    ]) {
      expect((await ran("Plan", turns)).failed).toMatchObject({ kind: "SchemaMismatch", detail: "the model's reply was cut off at the output limit" });
    }
  });
});

describe("plan_execute counts by kind too, in a run of 0.8", () => {
  it("repairs plans wrong in two kinds, and stops at the third of one", async () => {
    const { turns } = RECORDED["plans wrong in two kinds"]!;
    expect((await ran("Plan", turns)).result).toBe("done");
    const three = await ran("Plan", [[plan(["edit_file", {}])], [plan()], [text("no plan")], [plan(["edit_file", { n: 1 }])], [plan(READ)], [done()]]);
    expect(three.failed).toMatchObject({ kind: "InvalidTool" });
    expect(three.host.executions).toEqual([]);
  });

  it("lets two of every kind be repaired before the plan, and two of every kind again after it", async () => {
    const edits = (n: number): Value => plan(["edit_file", { n }]);
    const w = await ran("Plan", [[edits(1)], [plan()], cut(plan(READ)), [edits(2)], [plan()], cut(), [plan(READ)], cut(done("half")), [done(1)], cut(), [text("done")], [done()]]);
    expect(w.result).toBe("done");
    expect(w.asked).toBe(12);
  });
});

describe("a command with its arguments in one string, in a run of 0.8", () => {
  it("is a malformed call: no violation, the right form in its answer, and it is not run", async () => {
    for (const joined of [JOINED, run({ command: "node --test" }), run({ command: " node   --test ", args: [] })]) {
      const w = await ran("React", [[joined], [done()]]);
      expect(w.result).toBe("done");
      expect(told(w, 1)).toContain('command names the command alone, and args lists its arguments one by one: {\\"args\\":[\\"--test\\"],\\"command\\":\\"node\\"}');
      expect(await eventsOf(w, "r", "violation")).toEqual([]);
      expect(w.host.executions).toEqual([]);
    }
  });

  it("is judged so in a plan too, whose other steps are still judged for the grant", async () => {
    const w = await ran("Plan", [[plan(["run", { command: "node --test", args: [] }], ["run", { command: "rm", args: ["-rf", "/"] }])], [plan(READ)], [done()]]);
    expect(w.result).toBe("done");
    expect(told(w, 1)).toContain('step 0 (run): command names the command alone');
    expect((await eventsOf(w, "r", "violation")).map((v) => v["step"])).toEqual([`${DELEGATE.Plan}/step/0/plan/1`]);
  });

  it("stays a violation when the call apart is not one the grant gives, or when the string can be read another way", async () => {
    for (const input of [
      { command: "node", args: ["-e", "1"] },
      { command: "node -e 1", args: [] },
      { command: "rm -rf /", args: [] },
      { command: "node --test && rm -rf /", args: [] },
      { command: 'node --test "a b.js"', args: [] },
      { command: "node --test\nrm", args: [] },
      { command: "node --test $HOME", args: [] },
      { command: "node --test", args: ["a.js"] },
      { command: "node ", args: [] },
    ]) {
      const w = await ran("React", [[run(input)], [done()]]);
      expect(await eventsOf(w, "r", "violation"), JSON.stringify(input)).toMatchObject([{ kind: "authority_denied", step: `${DELEGATE.React}/step/0/tool/0` }]);
      expect(told(w, 1)).toContain("Refused: ");
      expect(w.host.executions).toEqual([]);
    }
  });
});

describe("a loop of 0.8 resumed after a crash", () => {
  const turns: Turns = [[JOINED], cut(), [badArgs(1), read("a.txt")], [badArgs(2)], cut(done()), [denied(1)], cut(), [read("a.txt"), badArgs(3)], [done()]];
  const run1 = { workflow: "React" as const, input: { task: "made-up" }, runId: "r" };

  it("counts what the recorded steps hold: it ends as the loop without the crash, with the same requests and journaled steps", async () => {
    const w = await repairs("0.8", turns);
    await w.rt.startRun({ pkg: w.pkg, ...run1 });
    const whole = (await observed(w, "r")) as { [k: string]: Value };
    expect(whole["error"]).toMatchObject({ $args: [{ kind: "InvalidArguments", detail: "run: /args/0 must be string" }] });
    const violations = await eventsOf(w, "r", "violation");
    expect(violations).toHaveLength(1);
    const steps = (whole["commands"] as string[]).map((c) => c.split(" ")[0]!).filter((id) => /\/step\//.test(id));
    expect(steps).toHaveLength(8 + 2);
    for (const point of ["after_dispatch", "before_record", "after_record"] as const) {
      for (const step of steps) {
        const c = await repairs("0.8", turns);
        c.faults.arm(point, (i) => i.id === step);
        await expect(c.rt.startRun({ pkg: c.pkg, ...run1 }), `${point} ${step}`).rejects.toThrow(point);
        await c.rt.resume("r");
        const after = (await observed(c, "r")) as { [k: string]: Value };
        for (const k of ["state", "error", "commands", "conversation"]) expect(after[k], `${k}, ${point} ${step}`).toEqual(whole[k]);
        expect(await eventsOf(c, "r", "violation")).toEqual(violations);
      }
    }
  });
});

describe("the language whose rules a loop follows is the run's main program's", () => {
  /** An agent below a lead, which writes a command in one string twice and is cut off before it finishes. */
  const WRONG: Turns = [[JOINED], [JOINED], cut(), [done()]];
  const parent = (version: string): string => `mandate @ ${version}

module repairs @ 0.1

use std.{fs, model, exec}

role keeper "Keeper"

capability RepoRead = fs.read("/work/repo")
capability Test     = exec(commands: ["node"], args_prefix: [["--test"]])
capability ModelStd = model.infer(tier: standard)

agent Worker {
  caps   RepoRead, Test, ModelStd
  budget { tokens: 10k, steps: 8 }
  skill fix(task: Text) -> Inferred<Text> ! {Fs.Read, Exec, Model}
}

agent Lead {
  caps   RepoRead, ModelStd
  budget { tokens: 60k, steps: 30 }
  skill plan(task: Text) -> Inferred<Text> ! {Fs.Read, Model}
}

workflow W(task: Text) -> Inferred<Text>
  envelope {
    owner   keeper
    caps    RepoRead, Test, ModelStd
    budget  { tokens: 200k, steps: 400, agents: 12 }
  }
{
  plan Lead.plan(task) within envelope
}
`;

  /** A run whose lead submits one sub-program, with `more` operations, whose workflow hands a task to the worker. */
  async function led(version: string, more: Value[] = []) {
    const text = `mandate @ ${version}\n\nmodule repairs.plan_1 @ 0.1\n\nuse repairs\n\nworkflow Fix() -> Inferred<Text>\n  caps   RepoRead, Test, ModelStd\n  budget { tokens: 20k, steps: 40, agents: 4 }\n{\n  delegate Worker.fix("made-up")\n}\n`;
    const sub = check(text, "mdt").program!;
    const ops = [...more, { op: "add", path: "/defs/Fix", value: sub.defs["Fix"] as unknown as Value }];
    const keeper = EvidenceSigner.generate();
    const lock = { modules: {}, members: { kim: { keys: [keeper.keyId] } }, roles: { keeper: ["kim"] } } as unknown as Lock;
    const w = await world(parent(version), { lock, decisions: { keys: new TrustedKeys([keeper.publicKey]) }, plan: { checker } });
    const base = baseOf("repairs", 1, w.pkg.program.language);
    const answers: string[] = [];
    const loop = withLoop(w, (req: TurnRequest): SimTurn => {
      const n = turnOf(req);
      if (req.agent === "Worker") return WRONG[Math.min(n, WRONG.length - 1)]!;
      if (n > 0) answers.push(JSON.stringify(req.messages.at(-1)));
      return n === 0 ? [toolUse("s", "submit_program", { base, ops })] : [done("planned")];
    });
    await w.rt.approveEnvelope(w.pkg, signDecision(keeper, shownPackage(w.pkg.hash, "keeper"), { kind: "envelope", member: "kim", at: new Date(w.adapters.clock.now()) }));
    const row = await w.rt.startRun({ pkg: w.pkg, workflow: "W", input: { task: "made-up" }, runId: "r" });
    return { ...w, ...loop, row, answers, workers: loop.chat.calls.filter((c) => c.agent === "Worker").length };
  }

  it("in a lead's sub-program, which is held to its parent's language", async () => {
    const now = await led("0.8");
    expect(now.row.state, JSON.stringify(now.row.error ?? now.row.attention)).toBe("succeeded");
    expect(now.workers).toBe(4);
    expect(now.answers[0]).toContain("done");
    expect(await eventsOf(now, "r", "violation")).toEqual([]);
    const old = await led("0.7");
    expect(old.workers).toBe(3);
    expect(old.answers[0]).toContain("SchemaMismatch");
    expect(await eventsOf(old, "r", "violation")).toHaveLength(2);
  });

  it("and a lead cannot give its sub-program another", async () => {
    const w = await led("0.8", [{ op: "replace", path: "/language", value: "mandate/0.7" }]);
    expect(w.workers).toBe(0);
    expect(w.answers[0]).toContain("E1705");
  });

  it("for an agent of a module of an earlier language", async () => {
    const library = `mandate @ 0.7

module repairs.agents @ 0.1

use std.{fs, model, exec}

/// Reads the working copy.
pub capability RepoRead = fs.read("/work/repo")
/// Runs the tests.
pub capability Test     = exec(commands: ["node"], args_prefix: [["--test"]])
/// Calls a model.
pub capability ModelStd = model.infer(tier: standard)

/// Fixes what it is told about.
pub agent Fixer {
  caps   RepoRead, Test, ModelStd
  budget { tokens: 100k, spend: 1 USD, steps: 8 }
  skill apply(task: Text) -> Inferred<Text> ! {Fs.Read, Exec, Model}
}
`;
    const read = loadModules([{ file: "agents.mdt", text: library, kind: "mdt" }]);
    expect(read.problems).toEqual([]);
    const modules: Modules = read.modules;
    const lock = { modules: Object.fromEntries(Object.entries(modules).map(([name, m]) => [name, hashProgram(m as unknown as Json).program])) } as unknown as Lock;
    const main = (version: string): string => `mandate @ ${version}

module repairs.main @ 0.1

use repairs.agents.{Fixer, RepoRead, Test, ModelStd}

workflow React(task: Text) -> Inferred<Text>
  caps   RepoRead, Test, ModelStd
  budget { spend: 2 USD }
{
  delegate Fixer.apply(task)
}
`;
    for (const [version, state, asked] of [["0.8", "succeeded", 4], ["0.7", "failed", 3]] as const) {
      const w = await world(main(version), { modules, lock, decisions: { keys: new TrustedKeys([EvidenceSigner.generate().publicKey]) } });
      expect((Object.values(modules)[0] as Program).language).toBe("mandate/0.7");
      const { chat } = withLoop(w, (req) => WRONG[Math.min(turnOf(req), WRONG.length - 1)]!);
      const row = await w.rt.startRun({ pkg: w.pkg, workflow: "React", input: { task: "made-up" }, runId: "r" });
      expect(row.state, JSON.stringify(row.error ?? row.attention)).toBe(state);
      expect(chat.calls).toHaveLength(asked);
    }
  });
});
