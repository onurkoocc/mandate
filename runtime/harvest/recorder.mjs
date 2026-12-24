import { AsyncLocalStorage } from "node:async_hooks";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { PGlite } from "@electric-sql/pglite";
import pg from "pg";

const LONG = 16_384;
const MANY = 2000;
const SNAPSHOT_TABLES = ["runs", "events", "commands", "budgets", "reservations", "actions", "outbox", "authorizations", "operations", "evidence", "decisions", "changesets", "artifacts", "halts", "packages"];
const WRITES = /^\s*(insert|update|delete)\b/i;
const REAL_NOW = Date.now.bind(Date);

const context = new AsyncLocalStorage();
const databases = new Map();
const wrappedAdapters = new WeakSet();
const wrappedMethods = new WeakSet();

let prelude = newLog();
let current = prelude;

function newLog() {
  return { items: [], worlds: [], flags: new Set(), arrivals: new Map(), steps: 0, calls: 0, open: 0 };
}

export function plain(v, depth = 0, seen = new Set()) {
  if (v === null || typeof v === "boolean") return v;
  if (typeof v === "string") return v.length > LONG ? { $long: v.length, $sha256: createHash("sha256").update(v).digest("hex") } : v;
  if (typeof v === "number") return Number.isFinite(v) ? (Object.is(v, -0) ? { $number: "-0" } : v) : { $number: String(v) };
  if (typeof v === "bigint") return Number(v);
  if (v === undefined) return { $undefined: true };
  if (typeof v === "function" || typeof v === "symbol") return { $function: true };
  if (depth > 60) return { $deep: true };
  if (seen.has(v)) return { $cycle: true };
  if (v instanceof Uint8Array) return { $bytes: Buffer.from(v).toString("base64").slice(0, LONG), $size: v.length };
  if (v instanceof Date) return v.toISOString();
  if (v instanceof RegExp) return { $regexp: String(v) };
  if (v instanceof Error) return failure(v);
  if (v instanceof Promise || v instanceof AbortSignal) return { $function: true };
  const inside = new Set(seen).add(v);
  if (Array.isArray(v)) return v.length > MANY ? { $long: v.length } : v.map((x) => plain(x, depth + 1, inside));
  if (v instanceof Map) return { $map: [...v].map(([k, x]) => [plain(k, depth + 1, inside), plain(x, depth + 1, inside)]) };
  if (v instanceof Set) return { $set: [...v].map((x) => plain(x, depth + 1, inside)) };
  const proto = Object.getPrototypeOf(v);
  if (proto !== Object.prototype && proto !== null) return { $class: proto.constructor?.name ?? "object" };
  return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, plain(x, depth + 1, inside)]));
}

export function failure(e) {
  if (!(e instanceof Error)) return { threw: "value", value: plain(e) };
  const name = e.constructor?.name ?? "Error";
  if (name === "Violation") return { refused: e.code, message: e.message };
  if (name === "Crash") return { crashed: e.point };
  if (name === "Fault") return { fault: e.tag, args: plain(e.args) };
  return { threw: name, message: e.message, ...(typeof e.code === "string" ? { code: e.code } : {}), ...(typeof e.kind === "string" ? { kind: e.kind } : {}), ...(typeof e.definite === "boolean" ? { definite: e.definite } : {}) };
}

function sourceFrames() {
  const kept = Error.stackTraceLimit;
  Error.stackTraceLimit = 40;
  const stack = String(new Error().stack).replaceAll("\\", "/").split("\n").slice(1);
  Error.stackTraceLimit = kept;
  return stack.filter((l) => /\/runtime\/(src|test)\//.test(l) && !/\/src\/db\.ts/.test(l));
}

function stateOf(key, read, persistent) {
  let s = databases.get(key);
  if (!s) {
    s = { key, read, persistent, touched: false, world: undefined };
    databases.set(key, s);
  }
  s.read = read;
  return s;
}

function openWorld(s) {
  if (s.world && s.world.log === current) return s.world;
  s.world = { log: current, index: current.worlds.length, tables: undefined };
  current.worlds.push(s.world);
  return s.world;
}

async function snapshot(s) {
  if (!s.touched || !s.world) return;
  const tables = {};
  for (const t of SNAPSHOT_TABLES) {
    try {
      tables[t] = (await s.read(`select * from ${t}`)).map((r) => plain(r));
    } catch {
      tables[t] = undefined;
    }
  }
  if (tables.runs !== undefined) s.world.tables = tables;
}

async function onQuery(s, sql, run) {
  const store = context.getStore();
  if (store?.kind === "probe") {
    store.found = s;
    return { rows: [] };
  }
  if (store?.kind === "harvest") return run();
  if (/^\s*truncate\b/i.test(sql)) {
    await context.run({ kind: "harvest" }, () => snapshot(s));
    s.world = undefined;
    s.touched = false;
    return run();
  }
  if (WRITES.test(sql)) {
    s.touched = true;
    openWorld(s);
    if (!store || store.kind === "adapter") {
      const frame = sourceFrames()[0];
      if (frame === undefined || frame.includes("/runtime/test/")) current.flags.add("tampered");
      else current.flags.add("driven_below_the_api");
    } else if (store.kind === "journal") current.flags.add("driven_below_the_api");
  }
  return run();
}

function textOf(q) {
  return typeof q === "string" ? q : String(q?.text ?? "");
}

export function patchDatabases() {
  const { query, transaction, close } = PGlite.prototype;
  const persistentKey = (lite) => (typeof lite.dataDir === "string" && lite.dataDir && !lite.dataDir.startsWith("memory:") ? lite.dataDir : lite);
  const readerOf = (lite) => async (sql) => (await query.call(lite, sql)).rows;
  PGlite.prototype.query = function (sql, ...rest) {
    const s = stateOf(persistentKey(this), readerOf(this), persistentKey(this) !== this);
    return onQuery(s, sql, () => query.call(this, sql, ...rest));
  };
  PGlite.prototype.transaction = function (fn, ...rest) {
    const s = stateOf(persistentKey(this), readerOf(this), persistentKey(this) !== this);
    return transaction.call(
      this,
      (t) => {
        const inner = t.query.bind(t);
        t.query = (sql, ...more) => onQuery(s, sql, () => inner(sql, ...more));
        return fn(t);
      },
      ...rest,
    );
  };
  PGlite.prototype.close = async function (...args) {
    const s = databases.get(persistentKey(this));
    if (s && !this.closed) {
      await context.run({ kind: "harvest" }, () => snapshot(s));
      if (!s.persistent) databases.delete(s.key);
    }
    return close.apply(this, args);
  };

  const Pool = pg.Pool;
  const poolQuery = Pool.prototype.query;
  const poolConnect = Pool.prototype.connect;
  const poolEnd = Pool.prototype.end;
  const poolReader = (pool) => async (sql) => (await poolQuery.call(pool, sql)).rows;
  Pool.prototype.query = function (q, ...rest) {
    const s = stateOf(this, poolReader(this), false);
    return onQuery(s, textOf(q), () => context.run({ kind: "harvest" }, () => poolQuery.call(this, q, ...rest)));
  };
  Pool.prototype.connect = function (...args) {
    if (typeof args[0] === "function") return poolConnect.apply(this, args);
    const s = stateOf(this, poolReader(this), false);
    return poolConnect.call(this).then((client) => {
      if (!Object.hasOwn(client, "harvested")) {
        const inner = client.query;
        Object.defineProperty(client, "harvested", { value: true });
        client.query = function (q, ...rest) {
          if (typeof rest.at(-1) === "function") return inner.call(this, q, ...rest);
          return onQuery(s, textOf(q), () => inner.call(this, q, ...rest));
        };
      }
      return client;
    });
  };
  Pool.prototype.end = async function (...args) {
    const s = databases.get(this);
    if (s && !this.ended) {
      await context.run({ kind: "harvest" }, () => snapshot(s));
      databases.delete(this);
    }
    return poolEnd.apply(this, args);
  };
}

function worldFor(db) {
  if (!db || typeof db.query !== "function") return undefined;
  const probe = { kind: "probe", found: undefined };
  try {
    context.run(probe, () => void Promise.resolve(db.query("select 1")).catch(() => undefined));
  } catch {
    return undefined;
  }
  return probe.found;
}

function clockOf(rt) {
  try {
    const clock = rt?.adapters?.clock;
    return clock && clock.constructor?.name === "SimClock" ? { sim: true, t: clock.t } : clock ? { sim: false } : undefined;
  } catch {
    return undefined;
  }
}

function log(item) {
  current.items.push(item);
  return item;
}

function runtimeIn(args) {
  for (const a of args) if (a && typeof a === "object" && a.journal && a.adapters && a.db) return a;
  return undefined;
}

function dbIn(args) {
  for (const a of args) if (a && typeof a === "object" && typeof a.query === "function" && typeof a.tx === "function") return a;
  return undefined;
}

function patchedByTest(rt) {
  for (const target of [rt, rt.journal]) {
    for (const k of Object.keys(target)) {
      const own = Object.getPrototypeOf(target)[k];
      if (typeof target[k] === "function" && typeof own === "function") current.flags.add(`patched:${k}`);
    }
  }
}

export async function step(name, target, args, call) {
  const store = context.getStore();
  const rt = target ?? runtimeIn(args);
  if (rt?.adapters) wrapAdapters(rt.adapters);
  if (store && store.kind !== "adapter") return call();
  const mine = current;
  const s = worldFor(rt?.db ?? dbIn(args));
  if (s) openWorld(s);
  if (rt?.journal) patchedByTest(rt);
  const id = ++mine.steps;
  if (mine.open > 0 && store === undefined) mine.flags.add("concurrent");
  mine.open++;
  mine.items.push({ e: "step", id, do: name, world: s?.world?.index, during: store?.step, clock: clockOf(rt), args: args.map((a) => plain(a)) });
  try {
    const value = await context.run({ kind: "step", step: id, log: mine, rt }, call);
    mine.items.push({ e: "end", id, clock: clockOf(rt), value: plain(value) });
    return value;
  } catch (e) {
    mine.items.push({ e: "end", id, clock: clockOf(rt), error: failure(e) });
    throw e;
  } finally {
    mine.open--;
  }
}

export function syncStep(name, args, call) {
  const store = context.getStore();
  if (store && store.kind !== "adapter") return call();
  const mine = current;
  const id = ++mine.steps;
  const at = mine.items.push({ e: "step", id, do: name, pure: true, during: store?.step, args: args.map((a) => plain(a)) }) - 1;
  if (name === "control.readConfig") mine.items[at].file = fileText(args[0]);
  let value;
  try {
    value = context.run({ kind: "step", step: id, log: mine }, call);
  } catch (e) {
    mine.items.push({ e: "end", id, error: failure(e) });
    throw e;
  }
  if (value && typeof value.then === "function") {
    mine.items[at].pure = undefined;
    const rt = runtimeIn(args);
    const s = worldFor(rt?.db ?? dbIn(args));
    if (s) mine.items[at].world = openWorld(s).index;
    return value.then(
      (v) => {
        mine.items.push({ e: "end", id, value: plain(v) });
        return v;
      },
      (e) => {
        mine.items.push({ e: "end", id, error: failure(e) });
        throw e;
      },
    );
  }
  mine.items.push({ e: "end", id, value: plain(value) });
  return value;
}

function fileText(path) {
  try {
    return plain(readFileSync(path, "utf8"));
  } catch {
    return undefined;
  }
}

export function patchClass(module, type, methods) {
  if (type.prototype.harvested) return;
  Object.defineProperty(type.prototype, "harvested", { value: true });
  for (const name of methods) {
    const inner = type.prototype[name];
    type.prototype[name] = function (...args) {
      const store = context.getStore();
      if (store && store.kind !== "adapter") return inner.apply(this, args);
      if (module === "mcp-client" && this.o && !wrappedMethods.has(this.o.fetch)) wrapMethod(this.o, "fetch", wrapFetch);
      return syncStep(`${module}.${type.name}.${name}`, args, () => inner.apply(this, args));
    };
  }
}

export function wrapFunction(name, fn) {
  if (typeof fn !== "function" || /^class\b/.test(Function.prototype.toString.call(fn))) return fn;
  return function (...args) {
    return syncStep(name, args, () => fn.apply(this, args));
  };
}

function wrapMethod(target, name, make) {
  const inner = target?.[name];
  if (typeof inner !== "function" || wrappedMethods.has(inner)) return;
  const outer = make(inner);
  wrappedMethods.add(outer);
  try {
    Object.defineProperty(target, name, { value: outer, writable: true, configurable: true, enumerable: Object.prototype.propertyIsEnumerable.call(target, name) });
  } catch {
    current.flags.add("adapter_not_recorded");
  }
}

function recordCall(adapter, name, describe, applied) {
  return (inner) =>
    function (...args) {
      const store = context.getStore();
      const mine = store?.log ?? current;
      const id = ++mine.calls;
      const before = applied?.();
      mine.items.push({ e: "call", id, step: store?.step, adapter, do: name, request: plain(describe(args)) });
      const finish = (r) => mine.items.push({ e: "answer", id, ...r, ...(before !== undefined ? { applied: applied() > before } : {}) });
      const inside = { kind: "adapter", step: store?.step, log: mine };
      let out;
      try {
        out = context.run(inside, () => inner.apply(this, args));
      } catch (e) {
        finish({ error: failure(e) });
        throw e;
      }
      if (!out || typeof out.then !== "function") {
        finish({ value: plain(out) });
        return out;
      }
      return out.then(
        (v) => {
          finish({ value: plain(v) });
          return v;
        },
        (e) => {
          finish({ error: failure(e) });
          throw e;
        },
      );
    };
}

function observeBody(res, into) {
  const reader = res.body.getReader();
  const kept = [];
  let size = 0;
  const finish = (whole) => {
    const text = new TextDecoder().decode(Buffer.concat(kept));
    if (!whole || size > LONG) {
      into.body_cut = true;
      return;
    }
    try {
      const parsed = JSON.parse(text);
      into.body = plain("result" in (parsed ?? {}) ? parsed.result : "error" in (parsed ?? {}) ? { error: parsed.error } : parsed);
    } catch {
      into.text = plain(text);
    }
  };
  const stream = new ReadableStream(
    {
      async pull(c) {
        const { done, value } = await reader.read();
        if (done) {
          finish(true);
          c.close();
          return;
        }
        size += value.length;
        if (size <= LONG) kept.push(Buffer.from(value));
        c.enqueue(value);
      },
      cancel(why) {
        finish(false);
        return reader.cancel(why);
      },
    },
    { highWaterMark: 0 },
  );
  Object.defineProperty(res, "body", { value: stream });
}

function wrapFetch(inner) {
  return function (url, init) {
    const store = context.getStore();
    if (store?.fetching) return inner.call(this, url, init);
    const mine = store?.log ?? current;
    const id = ++mine.calls;
    let body = typeof init?.body === "string" ? init.body : init?.body instanceof Uint8Array ? new TextDecoder().decode(init.body) : undefined;
    try {
      body = JSON.parse(body);
    } catch {
      body = body ?? null;
    }
    mine.items.push({ e: "call", id, step: store?.step, adapter: "mcp", do: body?.method ?? init?.method ?? "GET", request: plain({ url: String(url), body: body?.params ?? body }) });
    const out = context.run({ kind: "adapter", step: store?.step, log: mine, fetching: true }, () => inner.call(this, url, init));
    return Promise.resolve(out).then(
      async (res) => {
        const answer = { e: "answer", id, value: { status: res?.status } };
        if (res instanceof Response && res.body) observeBody(res, answer.value);
        mine.items.push(answer);
        return res;
      },
      (e) => {
        mine.items.push({ e: "answer", id, error: failure(e) });
        throw e;
      },
    );
  };
}

function wrapAdapters(a) {
  if (!a || typeof a !== "object") return;
  if (!wrappedAdapters.has(a)) wrappedAdapters.add(a);
  wrapMethod(a.agents, "run", recordCall("agent", "run", ([r]) => ({ on: `${r.agent}.${r.skill}`, ...r })));
  wrapMethod(a.model, "infer", recordCall("model", "infer", ([r]) => r));
  wrapMethod(a.verifier, "check", recordCall("verifier", "check", ([r]) => ({ on: `${r.contract}.${r.criterion}`, ...r })));
  wrapMethod(a.reads, "call", recordCall("read", "call", ([on, args, named]) => ({ on, args, ...(named ? { named } : {}) })));
  for (const side of ["broker", "samples"]) wrapMethod(a[side], "query", recordCall(side, "query", ([r]) => ({ on: r.read, ...r })));
  wrapMethod(a.workspace, "prepare", recordCall("workspace", "prepare", ([c]) => ({ components: c })));
  wrapMethod(a.loop?.chat, "turn", recordCall("chat", "turn", ([r]) => ({ on: r.agent ?? r.tier, turns: r.messages?.length, last: r.messages?.at?.(-1), tools: r.tools?.map?.((t) => t.name) })));
  if (a.connectors) wrapMethod(a.connectors, "fetch", (inner) => function (...args) {
    return wrapFetch(inner.apply(this, args));
  });
  for (const [on, tool] of Object.entries(a.tools ?? {})) {
    const applied = tool?.applied instanceof Map ? () => tool.applied.size : undefined;
    const contract = () => {
      try {
        return tool.describe().retryClass;
      } catch {
        return undefined;
      }
    };
    wrapMethod(tool, "prepare", recordCall("tool", "prepare", ([params]) => ({ on, retry_class: contract(), params })));
    wrapMethod(tool, "execute", recordCall("tool", "execute", ([action, auth, op, sent]) => ({ on, op, params: action.params, authorization: auth.authorizationId, by: auth.decidedBy, ...(action.artifacts ? { files: action.artifacts.map((f) => f.path) } : {}), ...(sent ? { sent } : {}) }), applied));
    wrapMethod(tool, "reconcile", recordCall("tool", "reconcile", ([op]) => ({ on, op })));
    wrapMethod(tool, "cancel", recordCall("tool", "cancel", ([op]) => ({ on, op })));
  }
}

export function patchRuntime({ Runtime, Journal, Faults, SimClock }) {
  if (Runtime.prototype.harvested) return;
  Object.defineProperty(Runtime.prototype, "harvested", { value: true });
  const quiet = new Set(["constructor", "getRun", "packageOf", "storedPackage", "runProgram", "storedExpansion", "storedFacts"]);
  for (const name of Object.getOwnPropertyNames(Runtime.prototype)) {
    const inner = Runtime.prototype[name];
    if (quiet.has(name) || typeof inner !== "function" || name === "harvested") continue;
    if (inner.constructor.name !== "AsyncFunction" && !["watchRun", "listWaits", "budgetReport", "evidence", "exportJournal", "settleCharge", "purgePayloads"].includes(name)) continue;
    Runtime.prototype[name] = async function (...args) {
      return step(name, this, args, () => inner.apply(this, args));
    };
  }
  for (const name of Object.getOwnPropertyNames(Journal.prototype)) {
    const inner = Journal.prototype[name];
    if (name === "constructor" || typeof inner !== "function" || inner.constructor.name !== "AsyncFunction") continue;
    Journal.prototype[name] = async function (...args) {
      const store = context.getStore();
      if (store && store.kind !== "adapter") return inner.apply(this, args);
      return context.run({ kind: "journal", step: store?.step, log: current }, () => inner.apply(this, args));
    };
  }
  const { arm, barrier, check } = Faults.prototype;
  Faults.prototype.arm = function (point, ...rest) {
    log({ e: "arm", point });
    return arm.call(this, point, ...rest);
  };
  Faults.prototype.barrier = function (point, ...rest) {
    current.flags.add("concurrent");
    log({ e: "barrier", point });
    return barrier.call(this, point, ...rest);
  };
  Faults.prototype.check = function (point, info) {
    const store = context.getStore();
    const mine = store?.log ?? current;
    const key = `${point} ${info.id}`;
    const nth = (mine.arrivals.get(key) ?? 0) + 1;
    mine.arrivals.set(key, nth);
    try {
      return check.call(this, point, info);
    } catch (e) {
      mine.items.push({ e: "crash", step: store?.step, point, command: info.id, kind: info.kind, nth });
      throw e;
    }
  };
  const { sleep } = SimClock.prototype;
  SimClock.prototype.sleep = function (ms) {
    const store = context.getStore();
    (store?.log ?? current).items.push({ e: "sleep", step: store?.step, ms });
    return sleep.call(this, ms);
  };
}

export function patchVi(vi) {
  for (const [name, flag] of [["spyOn", "mocked"], ["useFakeTimers", "mocked"], ["setSystemTime", "mocked"], ["stubGlobal", "mocked"], ["stubEnv", "environment"]]) {
    const inner = vi[name];
    if (typeof inner !== "function") continue;
    vi[name] = (...args) => {
      current.flags.add(flag);
      return inner.apply(vi, args);
    };
  }
}

export function beginTest() {
  if (current === prelude) for (const s of databases.values()) if (s.world?.log === prelude) s.shared = true;
  current = newLog();
  for (const s of databases.values()) s.touched = false;
}

export async function endTest(meta, dir) {
  const mine = current;
  await context.run({ kind: "harvest" }, async () => {
    for (const s of databases.values()) {
      if (s.world?.log === prelude && mine.items.some((i) => i.e === "step" && !i.pure)) s.touched = true;
      if (s.persistent) continue;
      await snapshot(s);
    }
  });
  const shared = prelude.items.length > 0 && mine.items.length > 0;
  if (shared) mine.flags.add("shared_setup");
  current = newLog();
  mkdirSync(dir, { recursive: true });
  const name = createHash("sha256").update(`${meta.file} ${meta.test}`).digest("hex").slice(0, 24);
  const out = (l) => ({ items: l.items, worlds: l.worlds.map((w) => w.tables ?? null) });
  writeFileSync(join(dir, `${name}.json`), JSON.stringify({ ...meta, written: REAL_NOW(), flags: [...mine.flags].sort(), ...(shared ? { prelude: out(prelude) } : {}), ...out(mine) }));
}
