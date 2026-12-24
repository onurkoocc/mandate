import assert from "node:assert/strict";
import { test } from "node:test";
import { canonical, slug } from "./canonical.mjs";
import { inLanes, laneOf, normalise } from "./normalize.mjs";

const HEX = (c) => `sha256:${c.repeat(64)}`;
const T0 = 1_800_000_000_000;

function recording({ run = "r1", op = HEX("a"), at = T0, reversed = false } = {}) {
  const pkg = { hash: HEX("b"), program: { language: "mandate/0.8", module: "m", defs: {} }, lock: {} };
  const row = { run_id: run, tenant: "default", package_hash: pkg.hash, workflow: "W", input: {}, state: "succeeded", revision: 3, fence: 2, waiting: null, attention: null, result: null, error: null, summary: null, cancel_requested: false, created_at: at };
  const lanes = ["a", "b"].map((x) => ({ type: "command_dispatched", data: { command: `/defs/W/body/0/branches/${x}`, kind: "effect" } }));
  const events = [{ type: "run_accepted", data: { workflow: "W" } }, ...(reversed ? lanes.reverse() : lanes), { type: "action_prepared", data: { operation: op, effect: "erp.post" } }].map((e, i) => ({ ...e, run_id: run, seq: i + 1, at, hash: HEX("c") }));
  return {
    file: "x.test.ts",
    test: "a > b",
    written: 1_700_000_000_000,
    flags: [],
    items: [
      { e: "step", id: 1, do: "startRun", world: 0, clock: { sim: true, t: at }, args: [{ pkg, workflow: "W", input: { n: 1 }, runId: run }] },
      { e: "call", id: 1, step: 1, adapter: "tool", do: "execute", request: { on: "erp.post", op, params: [1], authorization: HEX("d"), by: "policy" } },
      { e: "answer", id: 1, value: { confirmed: { operation: op, at } }, applied: true },
      { e: "end", id: 1, clock: { sim: true, t: at }, value: row },
      { e: "step", id: 2, do: "resume", world: 0, clock: { sim: true, t: at + 60_000 }, args: [run] },
      { e: "end", id: 2, clock: { sim: true, t: at + 60_000 }, error: { refused: "run_ended", message: `run ${run} at C:\\made-up\\place\\x` } },
    ],
    worlds: [{ runs: [row], events, budgets: [], reservations: [], actions: [{ operation_key: op, run_id: run, command_id: "/defs/W/body/0/branches/a", effect: "erp.post", action_digest: HEX("e"), params: [1], retry_class: "idempotent", state: "confirmed", receipt: null, detail: null }], outbox: [], authorizations: [], operations: [], evidence: [], decisions: [], artifacts: [], halts: [], packages: [] }],
  };
}

const options = { print: () => "mandate @ 0.8\n", hosts: [[/C:\\made-up\\place/g, "<repo>"]], id: "x/b", commit: "0" };
const run = (o) => canonical(normalise(recording(o), options).trace);

test("the same behaviour gives the same bytes whatever the ids, the digests, the clock and the order of branches", () => {
  const plain = run();
  assert.equal(run({ op: HEX("9") }), plain);
  assert.equal(run({ at: T0 + 5_000_000 }), plain);
  assert.equal(run({ reversed: true }), plain);
});

test("one value has one name everywhere, and a host path none", () => {
  const { trace } = normalise(recording(), options);
  assert.equal(trace.seen.world.calls[0].op, "op1");
  assert.equal(trace.seen.actions[0].op, "op1");
  assert.equal(trace.given.steps[0].run, "run1");
  assert.deepEqual(trace.given.steps.map((s) => s.do), ["start", "advance", "resume"]);
  assert.equal(trace.given.steps[1].ms, 60_000);
  assert.equal(trace.seen.steps[2].refused, "run_ended");
  assert.equal(trace.seen.steps[2].raw.message, "run r1 at <repo>/x");
  assert.equal(trace.seen.runs.run1.order, "partial");
});

const KEY = (c) => HEX(c);

function configured(settings = {}) {
  const raw = recording();
  raw.items[0].args[0].pkg.lock = { members: { ana: { keys: [KEY("7")] } } };
  const base = { decisions: { mode: "signed", keys: [KEY("8"), KEY("7")] }, evidence: { signer: KEY("6") }, durable_timers: true, scheduler: false, artifacts: "store1", host_probe: "system", tools: {} };
  raw.runtimes = [{ id: 1, of: 1, settings: { ...base, rate_limits: { model: { capacity: 1, perSecond: 1 } } } }, { id: 2, of: 2, settings: { ...base, ...settings } }];
  raw.items[0].runtime = 1;
  raw.items[4].runtime = 2;
  return raw;
}

test("a step names its runtime, and given holds how each runtime was set up and whose its keys are", () => {
  const { given } = normalise(configured(), options).trace;
  assert.deepEqual(given.steps.map((s) => s.runtime), ["rt1", undefined, "rt2"]);
  assert.deepEqual(given.runtimes[0].rate_limits, { model: { capacity: 1, perSecond: 1 } });
  assert.equal(given.runtimes[1].rate_limits, undefined);
  assert.equal(canonical(given.runtimes[0].decisions), '{"keys":[{"key":"key1","member":"ana"},{"key":"key2"}],"mode":"signed"}');
  const other = normalise(configured({ decisions: { mode: "unsigned", keys: [] } }), options).trace;
  assert.equal(other.given.runtimes[1].decisions.mode, "unsigned");
});

test("whether a signature holds is kept, and its bytes are not", () => {
  const seen = (signature) => {
    const raw = recording();
    raw.items[3].value = { decisions: [{ by: "ana", signature }] };
    return normalise(raw, options).trace.seen.steps[0].result.decisions[0].signature;
  };
  assert.deepEqual(["valid", "invalid", "unsigned", `ed25519:${"A".repeat(86)}==`].map(seen), ["valid", "invalid", "unsigned", "<signature>"]);
});

test("two servers have two names, also when one address stands for both", () => {
  const raw = recording();
  const call = (id, url) => [{ e: "call", id, step: 1, adapter: "mcp", do: "tools/call", request: { url, body: { name: "post" } } }, { e: "answer", id, value: { status: 200 } }];
  raw.items.splice(3, 0, ...call(2, "http://127.0.0.1:50001/mcp"), ...call(3, "http://127.0.0.1:50002/mcp"));
  const { trace } = normalise(raw, options);
  assert.deepEqual(trace.seen.world.calls.map((c) => c.server), [undefined, "srv1", "srv2"]);
  assert.equal(canonical(trace.servers), '{"srv1":"http://127.0.0.1:<port>/mcp","srv2":"http://127.0.0.1:<port>/mcp"}');
});

test("two packages under one digest are two programs", () => {
  const raw = recording();
  const pkg = raw.items[0].args[0].pkg;
  raw.items.push({ e: "step", id: 3, do: "verifyPackage", args: [{ ...pkg, program: { ...pkg.program, module: "other" } }] }, { e: "end", id: 3, error: { refused: "package_changed", message: "" } });
  const { given } = normalise(raw, options).trace;
  assert.deepEqual(given.programs.map((p) => p.as), ["P1", "P1#2"]);
  assert.deepEqual(given.steps.at(-1).args, ["P1#2"]);
});

test("branches and items are lanes, loops are not", () => {
  assert.equal(laneOf("/defs/W/body/0/body@3/1"), undefined);
  assert.deepEqual(laneOf("/defs/W/body/0[2]/body/branches/x/1").marks, ["[2]", "x"]);
  const items = ["/m[1]/a", "/m[0]/a", "/m[1]/b", "/m[0]/b", "/n"];
  assert.deepEqual(inLanes(items, (x) => x), { items: ["/m[0]/a", "/m[0]/b", "/m[1]/a", "/m[1]/b", "/n"], partial: true });
});

test("canonical text is ASCII with sorted members, and a name is short", () => {
  assert.equal(canonical({ b: 1, a: "\u00e9\u0000", c: undefined }), '{"a":"\\u00e9\\u0000","b":1}');
  assert.ok(slug("x ".repeat(80)).length <= 60);
});
