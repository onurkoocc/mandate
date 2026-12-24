import { createHash, createPublicKey } from "node:crypto";
import { canonical, sha256, sortKeys } from "./canonical.mjs";

export const FORMAT = "mandate/run-trace/0.1";
const LARGE_GIVEN = 700;
const LARGE_SEEN = 2000;
const DAY = 86_400_000;

const STEP_NAMES = {
  startRun: "start", approveEnvelope: "approve_envelope", promote: "promote", resume: "resume", submitInput: "answer", decideAction: "decide",
  decideReview: "review", decideAmendment: "amend", raiseLimits: "raise_limits", tick: "tick", cancelRun: "cancel", cancelAction: "cancel_action",
  halt: "halt", liftHalt: "lift", reconcileAction: "reconcile", replayRun: "replay", "cli.main": "cli",
};

function stepName(name) {
  if (STEP_NAMES[name]) return STEP_NAMES[name];
  const parts = name.split(".");
  return (parts.length === 3 ? parts.slice(1) : parts).map((p) => p.replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/-/g, "_").toLowerCase()).join(".");
}

const NEVER_COMPARED = new Set(["hash", "fence", "revision", "created_at", "updated_at", "accepted_at", "received_at", "manifest_hash", "public_key", "publicKey"]);
const RUN_KEYS = new Set(["run", "run_id", "runId", "owner_run", "previous_run", "confirmed_run"]);
const MARK = "\u0001";
const SERVER = "\u0002";

const isObj = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const put = (o, key, value) => Object.defineProperty(o, key, { value, writable: true, enumerable: true, configurable: true });
const isPackage = (v) => isObj(v) && typeof v.hash === "string" && isObj(v.program) && typeof v.program.language === "string" && isObj(v.program.defs);
const isRunRow = (v) => isObj(v) && typeof v.run_id === "string" && typeof v.state === "string" && "package_hash" in v && "fence" in v;
const isCode = (s) => typeof s === "string" && /^[A-Za-z0-9_.:-]{1,64}$/.test(s);

const LANE = /\/branches\/[^/>@#[\]]+|\[\d+\]/g;

export function laneOf(path) {
  if (typeof path !== "string") return undefined;
  const marks = [...path.matchAll(LANE)];
  if (!marks.length) return undefined;
  return { group: path.slice(0, marks[0].index), marks: marks.map((m) => m[0].replace("/branches/", "")) };
}

const markKey = (m) => (m.startsWith("[") ? `0${m.slice(1, -1).padStart(9, "0")}` : `1${m}`);
const laneKey = (l) => l.marks.map(markKey).join("\u0000");

export function inLanes(items, pathOf) {
  const out = [];
  let partial = false;
  for (let i = 0; i < items.length; ) {
    const lane = laneOf(pathOf(items[i]));
    if (!lane) {
      out.push(items[i++]);
      continue;
    }
    const group = [];
    while (i < items.length) {
      const next = laneOf(pathOf(items[i]));
      if (!next || next.group !== lane.group) break;
      group.push({ item: items[i++], key: laneKey(next) });
    }
    if (new Set(group.map((g) => g.key)).size > 1) partial = true;
    group.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
    out.push(...group.map((g) => g.item));
  }
  return { items: out, partial };
}

class Names {
  constructor(raw, known) {
    this.known = known;
    this.written = raw.written;
    this.maps = new Map();
    this.sites = {};
    this.servers = {};
    this.hosts = known.hosts;
  }

  alias(kind, value) {
    let m = this.maps.get(kind);
    if (!m) this.maps.set(kind, (m = new Map()));
    let a = m.get(value);
    if (!a) m.set(value, (a = `${kind}${m.size + 1}`));
    return a;
  }

  digest(d) {
    const bare = d.replace(/^blob:/, "").replace(/^sha256:/, "");
    if (this.known.packages.has(bare)) return this.alias("P", bare);
    for (const [kind, set] of this.known.kinds) if (set.has(bare)) return this.alias(kind, bare);
    return this.alias("dig", bare);
  }

  site(path) {
    const marks = path.match(/@\d+|#(?:all)?\d+|\[\d+\]/g) ?? [];
    const bare = path.replace(/@\d+|#(?:all)?\d+|\[\d+\]/g, "");
    const s = this.alias("s", bare);
    this.sites[s] = bare;
    return marks.length ? `${s}:${marks.join("")}` : s;
  }

  time(v) {
    if (Math.abs(v - this.written) < 600_000) return "<time>";
    if (this.known.t0 !== undefined && v > this.known.t0 - 400 * DAY && v < this.known.t0 + 4000 * DAY) return { clock_ms: v - this.known.t0 };
    if (Math.abs(v - this.written) < 2 * DAY) return "<time>";
    return undefined;
  }

  text(s) {
    if (s.startsWith(MARK)) return this.alias("run", s);
    if (s.startsWith(SERVER)) {
      const name = this.alias("srv", s);
      this.servers[name] ??= this.text(s.slice(SERVER.length));
      return name;
    }
    let t = s;
    for (const [from, to] of this.hosts) t = t.replace(from, to);
    t = t.replace(/<tmp>(?:[\\/]+[A-Za-z0-9_.-]+)?/g, (m) => (m === "<tmp>" ? m : `<${this.alias("tmp", m)}>`));
    t = t.replace(/ed25519:[A-Za-z0-9+/=]{40,}/g, "<signature>").replace(/ED25519:[A-Za-z0-9+/=]{40,}/g, "ED25519:<signature>").replace(/-----BEGIN ([A-Z ]+)-----[\s\S]*?-----END [A-Z ]+-----\n?/g, (m, kind) => this.pem(m, kind));
    t = t.replace(/(?:blob:)?sha256:[0-9a-f]{64}|(?<![0-9a-f])[0-9a-f]{64}(?![0-9a-f])/g, (m) => this.digest(m));
    t = t.replace(/"keys":\s*\[(\s*"(?:dig|key)\d+"\s*,)+\s*"(?:dig|key)\d+"\s*\]/g, (m) => {
      const names = m.match(/(?:dig|key)\d+/g).sort((a, b) => a.length - b.length || (a < b ? -1 : 1));
      return m.replace(/(?:dig|key)\d+/g, () => names.shift());
    });
    t = t.replace(/("at":\s*)(\d{13})(?!\d)/g, (m, head, at) => (this.time(Number(at)) === "<time>" ? `${head}"<time>"` : m));
    t = t.replace(/sha256:[0-9a-f]{12}(?![0-9a-f])/g, (m) => this.alias("short", m));
    t = t.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, (m) => this.alias("id", m));
    t = t.replace(/\/defs\/[A-Za-z_][^\s'"`,;()]*/g, (m) => {
      const tail = /[.:]+$/.exec(m)?.[0] ?? "";
      return this.site(m.slice(0, m.length - tail.length)) + tail;
    });
    t = t.replace(/\d{4}-\d\d-\d\dT\d\d:\d\d(?::\d\d(?:\.\d+)?)?Z/g, (m) => {
      const at = this.time(Date.parse(m));
      return at === undefined ? m : typeof at === "string" ? at : `<clock+${at.clock_ms}ms>`;
    });
    t = t.replace(/\b(gw\.[\w.-]+)\.[0-9a-f]{16}\b/g, (m, at) => `${at}.${this.alias("session", m)}`).replace(/\\+[.?]\\+pipe\\+mandate-egress-test-[0-9a-f]{12}/g, "<admin>");
    t = t.replace(/\b(m-[\w-]+)-1\d{12}\b/g, "$1-<time>");
    t = t.replace(/mdt-ph-[0-9a-f]{32}/g, (m) => this.alias("placeholder", m)).replace(/\bs\d+-[0-9a-f]{6}\b/g, (m) => this.alias("session", m)).replace(/[A-Z][a-z]{2}, \d\d [A-Z][a-z]{2} \d{4} \d\d:\d\d:\d\d GMT/g, "<time>");
    t = t.replace(/(<(?:tmp\d+|repo|home)>)((?:\\+[\w.@+-]+)+)/g, (_, at, rest) => at + rest.replace(/\\+/g, "/"));
    t = t.replace(/(?<=<tmp\d+>\/)(?:init-[A-Za-z0-9]{6}(?![A-Za-z0-9])|c(?!onnectors|onfig)[0-9a-z]{8,13}(?=\.json))/g, (m) => this.alias("name", m));
    return t.replace(/(127\.0\.0\.1|localhost):\d{4,5}/g, "$1:<port>");
  }

  pem(text, kind) {
    try {
      const id = createHash("sha256").update(createPublicKey(text).export({ type: "spki", format: "der" })).digest("hex");
      return `<${kind.toLowerCase().replaceAll(" ", "-")} ${this.digest(id)}>`;
    } catch {
      return "<key>";
    }
  }

  value(v) {
    if (typeof v === "string") return this.text(v);
    if (typeof v === "number" && Number.isInteger(v) && v > 1.4e12 && v < 2.5e12) return this.time(v) ?? v;
    if (Array.isArray(v)) {
      const out = v.map((x) => this.value(x));
      return out.length > 1 && out.every((x) => /^gw\..*session\d+$/.test(x)) ? out.sort() : out;
    }
    if (!isObj(v)) return v;
    const out = {};
    for (const k of Object.keys(v).sort()) put(out, k.startsWith("/defs/") || /[0-9a-f]{64}/.test(k) || k.startsWith(MARK) ? this.text(k) : k, this.value(v[k]));
    for (const k of ["keys", "signed_by"]) if (Array.isArray(out[k]) && out[k].every((x) => /^(dig|key)\d+$/.test(x))) out[k].sort((a, b) => a.length - b.length || (a < b ? -1 : 1));
    return out;
  }
}

function bytesOf(v) {
  const b = Buffer.from(v.$bytes, "base64");
  const text = b.toString("utf8");
  return b.length === v.$size && Buffer.from(text, "utf8").equals(b) ? { $utf8: text } : b.length === v.$size && b.length > 64 ? { $latin1: b.toString("latin1") } : { $bytes: v.$bytes, $size: v.$size };
}

const HEX_ID = /^sha256:[0-9a-f]{64}$/;
const HEX64 = /[0-9a-f]{64}/g;
const blind = (v) => canonical(v).replace(HEX64, "#").replace(/ed25519:[A-Za-z0-9+/=]{40,}/g, "#");

class Shape {
  constructor(raw, sources) {
    this.packages = new Map();
    this.sources = sources;
    this.programs = [];
    this.runs = new Set();
    this.told = new Map();
    for (const w of [...(raw.prelude?.worlds ?? []), ...raw.worlds]) for (const e of w?.events ?? []) for (const [h] of canonical(e.data ?? null).matchAll(HEX64)) if (!this.told.has(h)) this.told.set(h, this.told.size);
  }

  add(pkg) {
    const bare = pkg.hash.replace(/^sha256:/, "");
    const text = canonical([pkg.program, pkg.lock ?? {}, pkg.modules ?? {}, pkg.libraries ?? []]);
    const texts = this.packages.get(bare) ?? this.packages.set(bare, []).get(bare);
    const at = texts.includes(text) ? texts.indexOf(text) : texts.push(text) - 1;
    const key = at ? `${bare}#${at + 1}` : bare;
    if (!this.programs.some((p) => p.key === key)) this.programs.push({ ...pkg, key });
    return { $package: key };
  }

  asTold(list, idOf) {
    const rank = (x) => this.told.get(idOf(x).replace(/^sha256:/, "")) ?? Infinity;
    return list.map((x) => ({ x, at: rank(x), text: blind(x) })).sort((a, b) => (a.at === b.at ? (a.text < b.text ? -1 : a.text > b.text ? 1 : 0) : a.at - b.at)).map(({ x }) => x);
  }

  of(v, world, drop, key) {
    if (typeof v === "string") return RUN_KEYS.has(key) && this.runs.has(`${world} ${v}`) ? `${MARK}${world} ${v}` : v;
    if (Array.isArray(v) && v.length > 1 && v.every((x) => typeof x?.evidence_id === "string")) v = this.asTold(v, (x) => x.evidence_id);
    if (key === "rows" && Array.isArray(v) && v.length > 1 && v.every((x) => x?.length === 7 && HEX_ID.test(x[6]?.text))) v = this.asTold(v, (x) => x[6].text);
    if (Array.isArray(v)) return v.map((x) => this.of(x, world, drop, key === "runs" ? "run" : "$item"));
    if (!isObj(v)) return v;
    if (isPackage(v)) return this.add(v);
    if (v.$function || v.$class) return undefined;
    if (typeof v.$bytes === "string") return bytesOf(v);
    if (Array.isArray(v.$map) && v.$map.every((e) => typeof e?.[0] === "string" && /[0-9a-f]{64}$/.test(e[0]))) {
      return { $map: this.asTold(v.$map, (e) => e[0]).map((e) => this.of(e, world, drop, "$entry")) };
    }
    if (v.$undefined) return key === "$item" ? null : undefined;
    if (isRunRow(v)) return this.run(v, world);
    if (typeof v.$tag === "string") {
      const args = (v.$args ?? []).map((a) => (typeof a === "string" && !isCode(a) ? { raw: a } : this.of(a, world, drop)));
      return { $tag: v.$tag, ...(args.length ? { $args: args } : {}) };
    }
    const out = {};
    for (const [k, x] of Object.entries(v)) {
      if (drop && NEVER_COMPARED.has(k)) continue;
      const y = this.of(x, world, drop, k);
      if (y !== undefined) put(out, k, y);
    }
    return Object.keys(v).length && !Object.keys(out).length && Object.values(v).some((x) => x?.$function || x?.$class) ? undefined : out;
  }

  run(r, world) {
    const some = (k) => (r[k] === null || r[k] === undefined ? {} : { [k]: this.of(r[k], world, true) });
    return { run: `${MARK}${world} ${r.run_id}`, state: r.state, ...some("result"), ...some("error"), ...some("waiting"), ...some("attention"), ...some("summary"), ...(r.cancel_requested ? { cancel_requested: true } : {}) };
  }

  failure(e, world) {
    if (!e) return undefined;
    const { message, ...rest } = e;
    if (rest.crashed) return { crashed: rest.crashed.split(" ")[0] };
    return { ...this.of(rest, world, true), ...(message ? { raw: { message } } : {}) };
  }
}

const each = (o, fn) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, fn(v)]));

const seenValue = (v) => {
  const text = canonical(v);
  return text.length > LARGE_SEEN ? { $large: text.length, $sha256: sha256(text) } : v;
};

function shrink(body, sources) {
  const given = (v) => {
    const text = canonical(v);
    if (text.length <= LARGE_GIVEN) return v;
    const name = `${sha256(text).slice(0, 16)}.json`;
    sources.set(name, `${text}\n`);
    return { $source: name };
  };
  body.given.steps = body.given.steps.map((s) => each(s, given));
  if (body.given.world) body.given.world.script = body.given.world.script.map((s) => each(s, given));
  body.seen.steps = body.seen.steps.map((s) => each(s, seenValue));
  if (body.seen.world) body.seen.world.calls = body.seen.world.calls.map((c) => each(c, seenValue));
  if (body.seen.actions) body.seen.actions = body.seen.actions.map((a) => each(a, seenValue));
  for (const [id, { events, ...run }] of Object.entries(body.seen.runs ?? {})) body.seen.runs[id] = { ...each(run, seenValue), events: events.map((e) => each(e, seenValue)) };
}

function publicArgs(step, shape, started) {
  const w = step.world ?? 0;
  if (step.do === "cli.main") return { argv: shape.of(step.args[0], w, false), ...(step.files?.length ? { files: step.files } : {}), ...(Object.keys(step.args[2] ?? {}).length ? { env: Object.keys(step.args[2]).sort() } : {}) };
  if (step.do === "egress-world.send") return { request: step.args[1] };
  if (step.do === "control.readConfig") return { file: step.file ?? null };
  if (step.do === "startRun") {
    const { pkg, runId = started, ...rest } = step.args[0] ?? {};
    return { ...shape.of(rest, w, false), ...(isPackage(pkg) ? { program: shape.add(pkg) } : {}), ...(typeof runId === "string" ? { run: `${MARK}${w} ${runId}` } : {}) };
  }
  const args = step.args.filter((a) => !isObj(a) || !(a.$function || a.$class || a.$undefined));
  const first = args[0];
  if (typeof first === "string" && shape.runs.has(`${w} ${first}`)) return { run: `${MARK}${w} ${first}`, ...(args.length > 1 ? { args: args.slice(1).map((a) => shape.of(a, w, false)).filter((a) => a !== undefined) } : {}) };
  const kept = args.map((a) => shape.of(a, w, false)).filter((a) => a !== undefined);
  return kept.length ? { args: kept } : {};
}

function known(raw, items, worlds, hosts, runtimes, owners) {
  const bare = (d) => String(d).replace(/^sha256:/, "");
  const op = new Set();
  const auth = new Set();
  const claim = new Set();
  const key = new Set();
  const decision = new Set();
  for (const t of worlds) {
    for (const a of t?.actions ?? []) op.add(bare(a.operation_key));
    for (const a of t?.authorizations ?? []) auth.add(bare(a.authorization_id));
    for (const o of t?.operations ?? []) {
      claim.add(bare(o.claim_key));
      op.add(bare(o.owner_operation));
    }
    for (const e of t?.evidence ?? []) if (e.key_id) key.add(bare(e.key_id));
    for (const d of t?.decisions ?? []) {
      decision.add(bare(d.decision_id));
      key.add(bare(d.key_id));
    }
  }
  for (const k of owners.keys()) key.add(k);
  for (const { decisions: d, evidence: e } of runtimes) for (const k of [...d.keys, e.signer, ...(e.trusted ?? []), ...(e.verifiers ?? [])]) key.add(bare(k));
  for (const i of items) if (i.e === "call" && i.adapter === "tool" && i.request?.op) op.add(bare(i.request.op));
  const clock = items.find((i) => i.clock?.sim);
  return { kinds: [["op", op], ["auth", auth], ["claim", claim], ["decision", decision], ["key", key]], t0: clock?.clock.t, hosts };
}

function keyOwners(programs) {
  const out = new Map();
  for (const p of programs) for (const [member, m] of Object.entries(p.lock?.members ?? {})) for (const k of Array.isArray(m?.keys) ? m.keys : []) {
    const id = String(k).replace(/^sha256:/, "");
    if (!out.has(id)) out.set(id, { member, at: out.size });
  }
  return out;
}

function settings(r, owners) {
  const owner = (k) => owners.get(k.replace(/^sha256:/, ""));
  const keys = r.settings.decisions.keys.map((key, i) => ({ key, member: owner(key)?.member, at: owner(key)?.at ?? 1e9 + i })).sort((a, b) => a.at - b.at);
  return { ...r.settings, decisions: { ...r.settings.decisions, keys: keys.map(({ key, member }) => ({ key, member })) } };
}

function sourceOf(program, print) {
  try {
    return { name: "mdt", text: print(program) };
  } catch {
    return { name: "json", text: `${canonical(sortKeys(program))}\n` };
  }
}

export function normalise(raw, { print, hosts, phase = 1, id, commit, wordless = false }) {
  const items = [...(raw.prelude?.items ?? []), ...raw.items];
  const offset = raw.prelude ? raw.prelude.worlds.length : 0;
  const lastStep = raw.prelude ? Math.max(0, ...raw.prelude.items.filter((i) => i.e === "step").map((i) => i.id)) : 0;
  const lastCall = raw.prelude ? Math.max(0, ...raw.prelude.items.filter((i) => i.e === "call").map((i) => i.id)) : 0;
  const own = new Set(raw.items);
  const log = items.map((i) => {
    if (!own.has(i)) return i;
    const c = { ...i };
    if (c.e === "step" || c.e === "end") c.id += lastStep;
    if (c.e === "call" || c.e === "answer") c.id += lastCall;
    if (c.step !== undefined) c.step += lastStep;
    if (c.during !== undefined) c.during += lastStep;
    if (c.world !== undefined) c.world += offset;
    return c;
  });
  const worlds = [...(raw.prelude?.worlds ?? []), ...raw.worlds];
  const sources = new Map();
  const shape = new Shape(raw, sources);
  worlds.forEach((t, w) => (t?.runs ?? []).forEach((r) => shape.runs.add(`${w} ${r.run_id}`)));
  for (const i of log) {
    if (i.e === "step" && i.do === "startRun" && typeof i.args[0]?.runId === "string") shape.runs.add(`${i.world ?? 0} ${i.args[0].runId}`);
    if (i.e === "end" && isRunRow(i.value)) shape.runs.add(`${log.find((s) => s.e === "step" && s.id === i.id)?.world ?? 0} ${i.value.run_id}`);
  }

  const steps = [];
  const used = [];
  const named = (id) => `rt${(used.includes(id) ? used.indexOf(id) : used.push(id) - 1) + 1}`;
  const results = [];
  const ends = new Map(log.filter((i) => i.e === "end").map((i) => [i.id, i]));
  const answers = new Map(log.filter((i) => i.e === "answer").map((i) => [i.id, i]));
  const crashes = log.filter((i) => i.e === "crash");
  const numbers = new Map();
  let clock;
  let slept = 0;
  for (const i of log) {
    if (i.e === "sleep") slept += i.ms;
    if (i.e === "step") {
      if (i.clock?.sim) {
        if (clock !== undefined && i.clock.t - clock - slept !== 0) {
          steps.push({ do: "advance", ms: i.clock.t - clock - slept });
          results.push({});
        }
        clock = i.clock.t;
        slept = 0;
      }
      const crash = crashes.filter((c) => c.step === i.id).map((c) => ({ point: c.point, at: c.command, kind: c.kind, ...(c.nth > 1 ? { nth: c.nth } : {}) }));
      steps.push({
        do: stepName(i.do),
        ...(i.world ? { world: i.world + 1 } : {}),
        ...(i.during !== undefined ? { during: numbers.get(i.during) } : {}),
        ...(i.runtime ? { runtime: named(i.runtime) } : {}),
        ...(i.uses ? { uses: i.uses.map(named) } : {}),
        ...(i.server ? { server: `${SERVER}${i.server}` } : {}),
        ...(i.with ? { with: shape.of(i.with, i.world ?? 0, false) } : {}),
        ...publicArgs(i, shape, ends.get(i.id)?.value?.run_id),
        ...(crash.length ? { crash } : {}),
      });
      numbers.set(i.id, steps.length);
      const end = ends.get(i.id);
      const w = i.world ?? 0;
      results.push(!end ? { unfinished: true } : end.error ? shape.failure(end.error, w) : { result: shape.of(end.value, w, true) ?? null });
    }
    if (i.e === "end" && i.clock?.sim) {
      if (clock !== undefined && i.clock.t - clock - slept > 0) {
        steps.push({ do: "advance", ms: i.clock.t - clock - slept, during: numbers.get(i.id) });
        results.push({});
      }
      clock = i.clock.t;
      slept = 0;
    }
  }

  const opSite = new Map();
  worlds.forEach((t) => (t?.actions ?? []).forEach((a) => opSite.set(a.operation_key, a.command_id)));
  const digestSite = new Map();
  worlds.forEach((t) => (t?.actions ?? []).forEach((a) => digestSite.set(a.action_digest, a.command_id)));
  const calls = [];
  const byStep = new Map();
  for (const c of log.filter((i) => i.e === "call")) (byStep.get(c.step) ?? byStep.set(c.step, []).get(c.step)).push(c);
  let partialCalls = false;
  for (const group of byStep.values()) {
    const sorted = inLanes(group, (c) => c.request?.commandId ?? opSite.get(c.request?.op));
    partialCalls ||= sorted.partial;
    calls.push(...sorted.items);
  }
  const worldOfStep = new Map(log.filter((i) => i.e === "step").map((i) => [i.id, i.world ?? 0]));
  const tools = {};
  const script = [];
  const seenCalls = [];
  const nth = new Map();
  for (const c of calls) {
    const w = worldOfStep.get(c.step) ?? 0;
    const { on = c.request?.url ? undefined : c.adapter, retry_class, commandId, sandbox: _s, system: _y, budget: _b, isolated: _i, agent: _a, skill: _k, contract: _c, criterion: _r, method, ...request } = c.request ?? {};
    const target = on ?? c.request?.body?.name ?? c.request?.url;
    const server = c.adapter === "mcp" ? { server: `${SERVER}${c.request.url}` } : {};
    if (c.adapter === "mcp") {
      delete request.url;
      if (isObj(request.body)) request.body = Object.fromEntries(Object.entries(request.body).filter(([k]) => k !== "_meta" && k !== "name"));
    }
    if (retry_class) tools[target] = { retry_class };
    const k = `${c.adapter} ${c.do} ${target} ${server.server}`;
    const n = (nth.get(k) ?? 0) + 1;
    nth.set(k, n);
    const a = answers.get(c.id);
    const head = { adapter: c.adapter, do: c.do, on: target, ...server };
    script.push({ ...head, nth: n, ...(!a ? { no_answer: true } : a.error ? { fails: shape.failure(a.error, w) } : { returns: shape.of(a.value, w, true) ?? null }), ...(a?.applied !== undefined ? { applied: a.applied } : {}) });
    const site = commandId ?? opSite.get(c.request?.op);
    seenCalls.push({ ...head, ...(c.step !== undefined ? { step: numbers.get(c.step) } : {}), ...(site ? { site } : {}), ...(method && c.adapter === "verifier" ? { method } : {}), ...shape.of(request, w, false) });
  }

  const runs = [];
  const actions = [];
  const operations = [];
  const evidence = [];
  const decisions = [];
  const halts = [];
  worlds.forEach((t, w) => {
    if (!t) return;
    for (const p of t.packages ?? []) shape.add({ hash: p.package_hash, program: p.program, lock: p.lock, modules: p.modules ?? {}, libraries: p.libraries ?? undefined });
    const order = new Map((t.runs ?? []).map((r) => [r.run_id, r]));
    const first = (id) => steps.findIndex((s) => s.run === `${MARK}${w} ${id}`);
    const sorted = [...order.values()].sort((a, b) => {
      const [x, y] = [first(a.run_id), first(b.run_id)].map((n) => (n < 0 ? 1e9 : n));
      return x - y || a.created_at - b.created_at || (canonical(a.input) < canonical(b.input) ? -1 : 1);
    });
    for (const r of sorted) {
      const events = (t.events ?? []).filter((e) => e.run_id === r.run_id).sort((a, b) => a.seq - b.seq);
      const pathOf = (e) => e.data?.command ?? opSite.get(e.data?.operation) ?? digestSite.get(e.data?.digest) ?? e.data?.delegate ?? e.data?.node ?? e.data?.map;
      const lanes = inLanes(events, pathOf);
      const budget = {};
      for (const b of (t.budgets ?? []).filter((x) => x.run_id === r.run_id)) {
        const active = (t.reservations ?? []).filter((x) => x.run_id === r.run_id && x.dimension === b.dimension && x.state === "active");
        budget[b.dimension] = { limit: Number(b.limit_value), settled: Number(b.settled), reserved: active.reduce((n, x) => n + Number(x.amount), 0) };
      }
      const { run: _run, ...end } = shape.run(r, w);
      runs.push({
        run: `${MARK}${w} ${r.run_id}`,
        ...(w ? { world: w + 1 } : {}),
        program: `sha256:${r.package_hash.replace(/^sha256:/, "")}`,
        workflow: r.workflow,
        ...end,
        ...(r.manifest?.mode && r.manifest.mode !== "live" ? { mode: r.manifest.mode } : {}),
        order: lanes.partial ? "partial" : "total",
        budget,
        events: lanes.items.map((e, n) => {
          const data = shape.of(e.data ?? {}, w, true);
          const lane = lanes.partial ? laneOf(pathOf(e)) : undefined;
          const deadline = isObj(data) ? relative(data, e.at, Math.abs(e.at - raw.written) < 600_000) : data;
          const { type, n: count, ...rest } = isObj(deadline) ? deadline : { value: deadline };
          return { n: n + 1, type: e.type, ...rest, ...(type !== undefined ? { data_type: type } : {}), ...(count !== undefined ? { data_n: count } : {}), ...(lane ? { lane: lane.marks.join("/") } : {}) };
        }),
      });
    }
    const attempts = new Map((t.outbox ?? []).map((o) => [o.operation_key, Number(o.attempts)]));
    const place = new Map(sorted.map((r, i) => [r.run_id, i]));
    const seq = new Map((t.events ?? []).filter((e) => e.type === "action_prepared").map((e) => [e.data?.operation, Number(e.seq)]));
    const within = (a, b) => (place.get(a.run_id) ?? 1e9) - (place.get(b.run_id) ?? 1e9);
    const rows = [...(t.actions ?? [])].sort((a, b) => within(a, b) || (seq.get(a.operation_key) ?? 0) - (seq.get(b.operation_key) ?? 0));
    for (const a of inLanes(rows, (x) => x.command_id).items) {
      const authorised = (t.authorizations ?? []).find((x) => x.consumed_by === a.operation_key);
      actions.push({ run: `${MARK}${w} ${a.run_id}`, op: a.operation_key, site: a.command_id, effect: a.effect, retry_class: a.retry_class, params: shape.of(a.params, w, false), state: a.state, attempts: attempts.get(a.operation_key) ?? 0, ...(a.receipt !== null ? { receipt: shape.of(a.receipt, w, true) } : {}), ...(a.detail !== null ? { detail: shape.of(a.detail, w, true) } : {}), ...(authorised ? { authorised_by: authorised.decided_by } : {}) });
    }
    for (const o of [...(t.operations ?? [])].sort((a, b) => (place.get(a.owner_run) ?? 0) - (place.get(b.owner_run) ?? 0) || (seq.get(a.owner_operation) ?? 0) - (seq.get(b.owner_operation) ?? 0))) operations.push({ claim: o.claim_key, destination: o.destination, effect: o.effect, owner_run: `${MARK}${w} ${o.owner_run}`, owner_op: o.owner_operation, state: o.state, ...(o.confirmed_run ? { confirmed_run: `${MARK}${w} ${o.confirmed_run}` } : {}) });
    const byText = (list) => list.map((x) => [canonical(x), x]).sort((a, b) => (a[0] < b[0] ? -1 : 1)).map((x) => x[1]);
    evidence.push(...byText((t.evidence ?? []).map((e) => ({ run: `${MARK}${w} ${e.run_id}`, contract: e.contract, criterion: e.criterion, method: e.method, passed: e.passed, signed: e.key_id !== null && e.key_id !== undefined }))));
    const signed = byText((t.decisions ?? []).map((d) => ({ ...(d.run_id ? { run: `${MARK}${w} ${d.run_id}` } : {}), kind: d.kind, member: d.member, ...(d.role ? { role: d.role } : {}), ...(d.command_id ? { site: d.command_id } : {}) })));
    decisions.push(...(!log.some((i) => i.clock?.sim) ? signed.filter((d, i) => i === 0 || canonical(d) !== canonical(signed[i - 1])) : signed));
    halts.push(...(t.halts ?? []).sort((a, b) => a.halted_at - b.halted_at).map((h) => ({ scope: h.tenant ?? "all", ...(h.reason ? { reason: h.reason } : {}), ...(h.halted_by ? { by: h.halted_by } : {}), lifted: h.lifted_at !== null })));
  });

  const programs = shape.programs.map((p) => {
    const put = (name, text) => {
      let t = text;
      for (const [from, to] of hosts) t = t.replace(from, to);
      const file = `${sha256(t).slice(0, 16)}.${name}`;
      sources.set(file, t);
      return file;
    };
    const { name, text } = sourceOf(p.program, print);
    const modules = Object.fromEntries(Object.entries(p.modules ?? {}).map(([m, program]) => {
      const s = sourceOf(program, print);
      return [m, put(s.name, s.text)];
    }));
    return {
      as: { $package: p.key },
      language: p.program.language,
      module: p.program.module,
      source: put(name, text),
      ...(Object.keys(modules).length ? { modules } : {}),
      ...(p.libraries?.length ? { libraries: p.libraries.map((l) => put("library.json", `${canonical(l)}\n`)) } : {}),
      ...(Object.keys(p.lock ?? {}).length ? { lock: shape.of(p.lock, 0, false) } : {}),
    };
  });

  const seen = {
    steps: results,
    ...(runs.length ? { runs } : {}),
    ...(actions.length ? { actions } : {}),
    ...(operations.length ? { operations } : {}),
    ...(evidence.length ? { evidence } : {}),
    ...(decisions.length ? { decisions } : {}),
    ...(halts.length ? { halts } : {}),
    ...(seenCalls.length ? { world: { order: partialCalls ? "partial" : "total", calls: seenCalls } } : {}),
  };
  const owners = keyOwners(shape.programs);
  const byId = new Map((raw.runtimes ?? []).map((r) => [r.id, r]));
  const runtimes = used.map((id) => byId.get(id));
  const first = (r) => runtimes.find((x) => x.of === r.of);
  const given = {
    ...(programs.length ? { programs } : {}),
    ...(runtimes.length ? { runtimes: runtimes.map((r) => ({ as: named(r.id), ...(first(r) !== r ? { same_as: named(first(r).id) } : {}), ...settings(r, owners) })) } : {}),
    steps,
    ...(script.length ? { world: { ...(Object.keys(tools).length ? { tools } : {}), script } } : {}),
  };
  const facts = known(raw, log, worlds, hosts, runtimes.map((r) => r.settings), owners);
  facts.packages = shape.packages;
  const names = new Names(raw, facts);
  const strip = (v) => {
    if (Array.isArray(v)) return v.map(strip);
    if (!isObj(v)) return v;
    if (typeof v.$package === "string" && Object.keys(v).length === 1) return `sha256:${v.$package}`;
    return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, strip(x)]));
  };
  const body = names.value(strip({ given, seen }));
  if (body.seen.runs) body.seen.runs = Object.fromEntries(body.seen.runs.map(({ run, ...r }) => [run, r]));
  if (wordless) for (const s of body.seen.steps) delete s.raw;
  shrink(body, sources);
  const flags = raw.flags.filter((f) => f !== "environment");
  if (cut(given)) flags.push("given_cut");
  if (log.some((i) => i.e === "step" && i.clock && !i.clock.sim)) flags.push("wall_clock");
  if (runtimes.some((r) => r.settings.host_probe === "system") && shape.programs.some((p) => p.lock?.host)) flags.push("outside_not_recorded");
  const trace = { format: FORMAT, id, phase, source: { commit, file: `runtime/test/${raw.file}`, test: raw.test }, flags: [...new Set(flags)].sort(), ...(Object.keys(names.sites).length ? { sites: names.sites } : {}), ...(Object.keys(names.servers).length ? { servers: names.servers } : {}), ...body };
  return { trace, sources };
}

const cut = (v) => v !== null && typeof v === "object" && (typeof v.$long === "number" || Object.values(v).some(cut));

function relative(data, at, wall) {
  const out = {};
  for (const [k, v] of Object.entries(data)) out[k] = typeof v === "number" && /deadline|expires|until|retry_at/i.test(k) && v > 1.4e12 ? { after_ms: wall ? "<time>" : v - at } : isObj(v) ? relative(v, at, wall) : v;
  return out;
}

export function hostPatterns(paths) {
  const escaped = (p) => p.split(/[\\/]+/).map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("[\\\\/]+");
  return paths.map(([p, to]) => [typeof p === "string" ? new RegExp(escaped(p), "gi") : p, to]);
}
