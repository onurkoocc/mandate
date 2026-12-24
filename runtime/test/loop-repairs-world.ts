// The world of the agent loop's repairs (spec/runtime.md "Agent loops"): one program, written in the language a test
// names, whose agents have files and one command, and the scripted models that get calls, results and plans wrong.
// `RECORDED` are the sequences whose runs under an older language were recorded from the code before 0.8 counted
// repairs by kind (fixtures/loop-before-0.8.json).

import { MxcAdapter } from "../src/sandbox.js";
import { EvidenceSigner, TrustedKeys } from "../src/evidence.js";
import type { TurnRequest } from "../src/adapters.js";
import { SimChat, SimSandboxHost, toolUse, type SimTurn } from "../src/sim.js";
import { digest, isObj, type Value } from "../src/values.js";
import { world, type World } from "./helpers.js";

export const source = (version: string): string => `mandate @ ${version}

module repairs @ 0.1

use std.{fs, model, exec}

capability RepoRead = fs.read("/work/repo")
capability SrcWrite = fs.write("/work/repo/src")
capability Test     = exec(commands: ["node"], args_prefix: [["--test"]])
capability ModelStd = model.infer(tier: standard)

agent Fixer {
  caps   RepoRead, SrcWrite, Test, ModelStd
  budget { tokens: 100k, spend: 1 USD, steps: 20 }
  skill apply(task: Text) -> Inferred<Text> ! {Fs.Read, Fs.Write, Exec, Model}
}

agent Planner {
  caps   RepoRead, SrcWrite, Test, ModelStd
  budget { tokens: 100k, spend: 1 USD, steps: 20 }
  loop   plan_execute
  skill apply(task: Text) -> Inferred<Text> ! {Fs.Read, Fs.Write, Exec, Model}
}

workflow React(task: Text) -> Inferred<Text>
  caps   RepoRead, SrcWrite, Test, ModelStd
  budget { spend: 2 USD }
{
  delegate Fixer.apply(task)
}

workflow Plan(task: Text) -> Inferred<Text>
  caps   RepoRead, SrcWrite, Test, ModelStd
  budget { spend: 2 USD }
{
  delegate Planner.apply(task)
}
`;

export type Workflow = "React" | "Plan";
/** A model's turns in order; the last one is repeated. */
export type Turns = SimTurn[];

/** `blocks` as a reply the output limit cut off. */
export const cut = (...blocks: Value[]): SimTurn => ({ ok: { content: blocks, stop_reason: "max_tokens" }, cost: { tokens: 100, steps: 1, spend: { micros: 100, currency: "USD" } } });
export const text = (t: string): Value => ({ type: "text", text: t });
export const done = (result: Value = "done"): Value => toolUse("done", "finish", { result });
export const read = (path: string): Value => toolUse(`r-${path}`, "read_file", { path: `/work/repo/${path}` });
export const write = (path: string): Value => toolUse(`w-${path}`, "write_file", { path: `src/${path}`, content: "made-up" });
export const run = (input: { [k: string]: Value }): Value => toolUse(`x-${digest("request", input).slice(-8)}`, "run", input);
export const plan = (...steps: Array<[tool: string, input: { [k: string]: Value }]>): Value => toolUse("plan", "submit_plan", { steps: steps.map(([tool, input]) => ({ tool, input })) });

/** The command and its argument in one string: the call that cost the measured run its repairs. */
export const JOINED = run({ command: "node --test", args: [] });
const TEST = run({ command: "node", args: ["--test"] });
const READ: [string, { [k: string]: Value }] = ["read_file", { path: "/work/repo/a.txt" }];

export const RECORDED: Record<string, { workflow: Workflow; turns: Turns }> = {
  "ends well": { workflow: "React", turns: [[read("a.txt")], [write("a.js"), TEST], [done()]] },
  "clock-steps-1": { workflow: "React", turns: [[read("a.txt")], [JOINED], [JOINED], cut(write("a.js")), [write("a.js")], [TEST], [done()]] },
  "one of each kind": { workflow: "React", turns: [[toolUse("t", "edit_file", {})], [run({ command: "node" })], [done(1)], [done()]] },
  "a turn that observes something new between them": { workflow: "React", turns: [[JOINED], [read("a.txt")], [done(1)], [read("b.txt")], [toolUse("t", "edit_file", {})], [done()]] },
  "the same kind three times": { workflow: "React", turns: [[done(1)], [done(2)], [done(3)], [done()]] },
  "arguments outside the grant": { workflow: "React", turns: [[run({ command: "node", args: ["-e", "1"] })], [run({ command: "node -e 1", args: [] })], [done()]] },
  "one string without args": { workflow: "React", turns: [[run({ command: "node --test" })], [done()]] },
  "a call cut off": { workflow: "React", turns: [cut(text("I will"), write("a.js")), [done()]] },
  "finish cut off": { workflow: "React", turns: [cut(done("half")), [done()]] },
  "text cut off": { workflow: "React", turns: [cut(text("I will")), [done()]] },
  "an empty reply cut off": { workflow: "React", turns: [cut(), [done()]] },
  "a plan ends well": { workflow: "Plan", turns: [[plan(READ, ["run", { command: "node", args: ["--test"] }])], [done()]] },
  "a plan cut off": { workflow: "Plan", turns: [cut(plan(READ)), [plan(READ)], [done()]] },
  "the finish of a plan cut off": { workflow: "Plan", turns: [[plan(READ)], cut(done("half")), [done()]] },
  "empty replies cut off around a plan": { workflow: "Plan", turns: [cut(), [plan(READ)], cut(), [done()]] },
  "a plan with a command in one string": { workflow: "Plan", turns: [[plan(["run", { command: "node --test", args: [] }])], [plan(READ)], [done()]] },
  "plans wrong in two kinds": { workflow: "Plan", turns: [[plan(["edit_file", {}])], [plan()], [plan(["edit_file", {}])], [plan(READ)], [done()]] },
};

export interface Repairs extends World {
  chat: SimChat;
  host: SimSandboxHost;
}

/** The turn of a request, from 0: read off its step, so a turn asked again after a crash gets the same answer. */
export const turnOf = (req: TurnRequest): number => Number(/\/step\/(\d+)$/.exec(req.commandId)![1]);

/** The adapters of a loop whose model answers with `script`. */
export function withLoop(w: World, script: (req: TurnRequest) => SimTurn | Promise<SimTurn>): { chat: SimChat; host: SimSandboxHost } {
  const host = new SimSandboxHost();
  for (const f of ["a.txt", "b.txt", "c.txt", "d.txt"]) host.files.set(`/work/repo/${f}`, `made-up ${f}`);
  host.programs["node"] = () => ({ stdout: "pass 1\n", stderr: "", exitCode: 0, timedOut: false });
  const chat = new SimChat(script);
  w.adapters.loop = { chat, sandbox: new MxcAdapter({ host, schemaVersion: "0.8.0", modelEndpoints: {}, modelsInControlPlane: true }) };
  return { chat, host };
}

export async function repairs(version: string, turns: Turns): Promise<Repairs> {
  const w = await world(source(version), version >= "0.4" ? { decisions: { keys: new TrustedKeys([EvidenceSigner.generate().publicKey]) } } : {});
  return { ...w, ...withLoop(w, (req) => turns[Math.min(turnOf(req), turns.length - 1)]!) };
}

export const DELEGATE: Record<Workflow, string> = { React: "/defs/React/body/0/value", Plan: "/defs/Plan/body/0/value" };

/** Everything a run asked and wrote: how it ended, each command's request digest, each event, and the conversation. */
export async function observed(w: Repairs, runId: string): Promise<Value> {
  const row = await w.rt.getRun(runId);
  const commands = await w.db.query<{ command_id: string; kind: string; state: string; request_digest: string }>("select command_id, kind, state, request_digest from commands where run_id = $1", [runId]);
  // Sorted here: PostgreSQL's order of text depends on the database's collation, and the recording is one order.
  commands.sort((a, b) => (a.command_id < b.command_id ? -1 : 1));
  const events = await w.rt.journal.events(runId);
  return {
    state: row.state,
    result: row.result ?? null,
    error: row.error ?? null,
    commands: commands.map((c) => `${c.command_id} ${c.kind} ${c.state} ${c.request_digest}`),
    // The digest of each event's data, and a violation's in full.
    events: events.map((e) => (e.type === "violation" ? { violation: e.data } : `${e.type} ${digest("request", e.data)}`)),
    requests: w.chat.calls.map((c) => digest("request", { tier: c.tier, system: c.system, tools: c.tools as unknown as Value, messages: c.messages })),
    conversation: w.chat.calls.at(-1)?.messages.slice(1) ?? [],
  };
}

/** The events of one type. */
export async function eventsOf(w: World, runId: string, type: string): Promise<Array<{ [k: string]: Value }>> {
  return (await w.rt.journal.events(runId)).filter((e) => e.type === type && isObj(e.data)).map((e) => e.data as { [k: string]: Value });
}
