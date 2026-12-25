import { checkPrimeSync, createHash, createHmac, createPrivateKey, createPublicKey, sign as rawSign, verify as rawVerify } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { strictPoint } from "./canonical/reference.mjs";
import { LIBRARIES } from "./ir/reference.mjs";
import { readProgramText } from "./ir/text.mjs";
import { openSource } from "./lock/reference.mjs";

const here = fileURLToPath(new URL("./", import.meta.url));
const specDir = fileURLToPath(new URL("../../spec/v1/", import.meta.url));
const schemas = Object.fromEntries(["decision", "journal", "lock"].map((n) => [`${n}.schema.json`, JSON.parse(readFileSync(`${specDir}${n}.schema.json`, "utf8"))]));

const MAX_LINE = 16 * 1024 * 1024;
const MAX_DEPTH = 64;
const MAX_CARRIED_DEPTH = 60;
const sha = (...parts) => { const h = createHash("sha256"); for (const p of parts) h.update(p); return h.digest(); };
const tagged = (b) => `sha256:${b.toString("hex")}`;
const b64 = (b) => Buffer.from(b).toString("base64url");
const unb64 = (s) => { const b = Buffer.from(s, "base64url"); if (b64(b) !== s) throw new Refusal("base64url"); return b; };
const copy = (v) => JSON.parse(JSON.stringify(v));
const same = (a, b) => canon(a) === canon(b);

class Refusal extends Error {
  constructor(reason, seq = null, line = null) { super(reason); this.reason = reason; this.seq = seq; this.line = line; }
}

function canon(v, depth = 1) {
  if (depth > MAX_DEPTH) throw new Refusal("depth");
  if (v === null || typeof v === "boolean") return String(v);
  if (typeof v === "number") { if (!Number.isSafeInteger(v) || Object.is(v, -0)) throw new Refusal("not_canonical"); return String(v); }
  if (typeof v === "string") { if (!v.isWellFormed()) throw new Refusal("not_canonical"); return JSON.stringify(v); }
  if (Array.isArray(v)) return `[${v.map((x) => canon(x, depth + 1)).join(",")}]`;
  return `{${Object.keys(v).sort().map((k) => `${canon(k)}:${canon(v[k], depth + 1)}`).join(",")}}`;
}
const deeper = (v, n) => n < 1 || (typeof v === "object" && v !== null && Object.values(v).some((x) => deeper(x, n - 1)));
const framed = (value) => Buffer.from(`${value.format}\n${canon(value)}`);
const digest = (value) => tagged(sha(framed(value)));
const commitTo = (of, salt, value) => digest({ format: "mandate/commitment/1.0", of, salt, value });

const isTime = (t) => { const d = new Date(t); return !Number.isNaN(d.getTime()) && d.getTime() >= YEAR_ONE && d.toISOString() === t && t.length === 24; };
const YEAR_ONE = Date.parse("0001-01-01T00:00:00.000Z");
function shapeFault(schema, v, file) {
  if (schema === true) return null;
  let fault = null;
  const check = (s, x) => { fault ??= shapeFault(s, x, file); return fault; };
  if (schema.$ref) {
    const [f, path] = schema.$ref.split("#");
    const doc = f || file;
    let target = schemas[doc];
    for (const p of path.split("/").slice(1)) target = target[p];
    fault = shapeFault(target, v, doc);
    if (fault) return fault;
    if (/^[/][$]defs[/][tT]ime$/.test(path) && !isTime(v)) return "time";
  }
  if ("const" in schema && v !== schema.const) return "shape";
  if (schema.enum && !schema.enum.includes(v)) return "shape";
  if (schema.type) {
    const t = v === null ? "null" : Array.isArray(v) ? "array" : typeof v === "number" ? "integer" : typeof v;
    if (t !== schema.type) return "shape";
  }
  if (typeof v === "string" && schema.pattern && !new RegExp(schema.pattern, "u").test(v)) return "shape";
  if (typeof v === "string" && [...v].length < (schema.minLength ?? 0)) return "shape";
  if (typeof v === "number" && (v < (schema.minimum ?? v) || v > (schema.maximum ?? v))) return "shape";
  if (Array.isArray(v)) {
    if (v.length < (schema.minItems ?? 0)) return "shape";
    if (schema.uniqueItems && new Set(v.map((x) => canon(x))).size !== v.length) return "shape";
    if (schema.items) for (const x of v) if (check(schema.items, x)) return fault;
  } else if (v !== null && typeof v === "object") {
    for (const k of Object.keys(v)) {
      if (schema.propertyNames && check(schema.propertyNames, k)) return fault;
      if (schema.properties && Object.hasOwn(schema.properties, k)) { if (check(schema.properties[k], v[k])) return fault; }
      else if (schema.additionalProperties === false) return "unknown_field";
      else if (schema.additionalProperties && check(schema.additionalProperties, v[k])) return fault;
    }
    if (schema.required?.some((k) => !Object.hasOwn(v, k))) return "missing_field";
  }
  for (const s of schema.allOf ?? []) if (check(s, v)) return fault;
  if (schema.anyOf) {
    const all = schema.anyOf.map((s) => shapeFault(s, v, file));
    if (!all.includes(null)) return all[0];
  }
  if (schema.if && shapeFault(schema.if, v, file) === null) return check(schema.then, v);
  return null;
}
const needShape = (file, name, v) => {
  const fault = shapeFault({ $ref: `${file}.schema.json#/$defs/${name}` }, v, `${file}.schema.json`);
  if (fault) throw new Refusal(fault);
};
const readFeatures = (holder, seq = null) => {
  if (Array.isArray(holder?.features) && holder.features.some((f) => typeof f === "string")) throw new Refusal("unsupported_feature", seq);
};

const seed = (name) => sha(`made-up ${name}`);
const modpow = (b, e, m) => { let r = 1n; b %= m; for (; e > 0n; e >>= 1n) { if (e & 1n) r = (r * b) % m; b = (b * b) % m; } return r; };
const big = (b) => BigInt(`0x${b.toString("hex")}`);
const bytesOf = (n, size) => Buffer.from(n.toString(16).padStart(size * 2, "0"), "hex");
function inverse(a, m) { let [r0, r1, s0, s1] = [m, ((a % m) + m) % m, 0n, 1n]; while (r1) { const q = r0 / r1; [r0, r1, s0, s1] = [r1, r0 - q * r1, s1, s0 - q * s1]; } return ((s0 % m) + m) % m; }

const P = 0xffffffff00000001000000000000000000000000ffffffffffffffffffffffffn;
const N = 0xffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551n;
const G = [0x6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296n, 0x4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5n];
function add(a, b) {
  if (!a) return b;
  if (!b) return a;
  if (a[0] === b[0] && (a[1] + b[1]) % P === 0n) return null;
  const m = a[0] === b[0] ? (3n * a[0] * a[0] - 3n) * inverse(2n * a[1], P) : (b[1] - a[1]) * inverse(b[0] - a[0], P);
  const x = (((m * m - a[0] - b[0]) % P) + P) % P;
  return [x, (((m * (a[0] - x) - a[1]) % P) + P) % P];
}
function times(k) { let r = null; let q = G; for (; k > 0n; k >>= 1n) { if (k & 1n) r = add(r, q); q = add(q, q); } return r; }
const derInt = (n) => { let b = bytesOf(n, Math.ceil(n.toString(16).length / 2)); if (b[0] & 128) b = Buffer.concat([Buffer.from([0]), b]); return Buffer.concat([Buffer.from([2, b.length]), b]); };
const derPair = (r, s) => { const body = Buffer.concat([derInt(r), derInt(s)]); return Buffer.concat([Buffer.from([48, body.length]), body]); };
function ecdsa(d, message, high = false) {
  const h = sha(message);
  const z = big(h);
  const x = Buffer.concat([bytesOf(d, 32), bytesOf(z % N, 32)]);
  let K = Buffer.alloc(32);
  let V = Buffer.alloc(32, 1);
  const mac = (...p) => { const m = createHmac("sha256", K); for (const q of p) m.update(q); return m.digest(); };
  for (const tag of [0, 1]) { K = mac(V, Buffer.from([tag]), x); V = mac(V); }
  V = mac(V);
  const k = big(V);
  if (k === 0n || k >= N) throw new Error("choose another message");
  const r = times(k)[0] % N;
  let s = (inverse(k, N) * (z + r * d)) % N;
  if (s > N / 2n !== high) s = N - s;
  return derPair(r, s);
}

const spki = (key) => key.export({ type: "spki", format: "der" });
function edKey(name) {
  const key = createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed(name)]), format: "der", type: "pkcs8" });
  return { public: spki(createPublicKey(key)), sign: (m) => rawSign(null, m, key) };
}
function ecKey(name) {
  const d = big(seed(name)) % N;
  const [x, y] = times(d);
  const pub = createPublicKey({ format: "jwk", key: { kty: "EC", crv: "P-256", x: b64(bytesOf(x, 32)), y: b64(bytesOf(y, 32)) } });
  return { public: spki(pub), sign: (m) => ecdsa(d, m), signHigh: (m) => ecdsa(d, m, true) };
}
function rsaKey(name) {
  const prime = (tag) => {
    let c = big(Buffer.concat([0, 1, 2, 3].map((i) => sha(`made-up ${name} ${tag} ${i}`)))) | (3n << 1022n) | 1n;
    while (c % 65537n === 1n || !checkPrimeSync(c)) c += 2n;
    return c;
  };
  const [p, q] = [prime("p"), prime("q")];
  const e = 65537n;
  const d = inverse(e, (p - 1n) * (q - 1n));
  const n = p * q;
  const u = (v) => b64(bytesOf(v, Math.ceil(v.toString(16).length / 2)));
  const key = createPrivateKey({ format: "jwk", key: { kty: "RSA", n: u(n), e: u(e), d: u(d), p: u(p), q: u(q), dp: u(d % (p - 1n)), dq: u(d % (q - 1n)), qi: u(inverse(q, p)) } });
  return { public: spki(createPublicKey(key)), sign: (m) => rawSign("sha256", m, key) };
}

const ALG = {
  ed25519: { type: "ed25519", hash: null },
  "webauthn-es256": { type: "ec", hash: "sha256" },
  "webauthn-rs256": { type: "rsa", hash: "sha256" },
  "webauthn-ed25519": { type: "ed25519", hash: null },
};
function publicKey(alg, text, id) {
  const der = unb64(text);
  if (tagged(sha(der)) !== id) throw new Refusal("bad_key");
  let key;
  try { key = createPublicKey({ key: der, format: "der", type: "spki" }); } catch { throw new Refusal("bad_key"); }
  if (!spki(key).equals(der) || (key.asymmetricKeyType === "ec" && (der.length !== 91 || key.asymmetricKeyDetails.namedCurve !== "prime256v1"))) throw new Refusal("bad_key");
  const d = key.asymmetricKeyDetails;
  if (key.asymmetricKeyType !== ALG[alg].type) throw new Refusal("alg_mismatch");
  if (ALG[alg].type === "rsa" && (d.modulusLength < 2048 || d.modulusLength > 4096 || d.publicExponent !== 65537n)) throw new Refusal("bad_key");
  return key;
}
const signatureOk = (alg, key, message, sig) => {
  try { if (!rawVerify(ALG[alg].hash, message, key, sig)) return false; } catch { return false; }
  return ALG[alg].type !== "ed25519" || (strictPoint(sig.subarray(0, 32)) && strictPoint(spki(key).subarray(12)));
};

function topNames(text) {
  const names = [];
  let depth = 0;
  for (const m of text.matchAll(/"(?:[^"\\]|\\.)*"(\s*:)?|[[\]{}]/gu)) {
    if (m[0] === "{" || m[0] === "[") depth += 1;
    else if (m[0] === "}" || m[0] === "]") depth -= 1;
    else if (m[1] && depth === 1) names.push(JSON.parse(m[0].slice(0, m[0].length - m[1].length)));
  }
  return names;
}
function clientData(bytes) {
  try {
    const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    const v = JSON.parse(text);
    const names = topNames(text);
    if (v === null || typeof v !== "object" || Array.isArray(v) || new Set(names).size !== names.length) throw new Error("shape");
    return v;
  } catch { throw new Refusal("bad_client_data"); }
}

export function checkDecision(envelope, keys, ctx) {
  readFeatures(envelope?.record);
  needShape("decision", "envelope", envelope);
  const { record, signature } = envelope;
  const wire = (record.kind === "answer") === (record.payload !== null)
    && (record.kind === "erase") === (record.package === null) && (record.package === null) === (record.binding === null)
    && ["erase", "approve_package"].includes(record.kind) === (record.run === null)
    && (record.run === null) === (record.revision === null) && (record.run === null) === (record.command === null);
  if (!wire) throw new Refusal("shape");
  const entry = keys.find((k) => k.key === record.key);
  if (!entry) throw new Refusal("unknown_key");
  if (entry.until !== null && ctx.at > entry.until) throw new Refusal("key_ended");
  if (entry.member !== record.member) throw new Refusal("wrong_member");
  if (!entry.roles.includes(record.role)) throw new Refusal("role_not_held");
  if (ctx.holders !== null && !ctx.holders.includes(record.key)) throw new Refusal("key_not_bound");
  if (signature.alg !== entry.alg) throw new Refusal("alg_mismatch");
  const plain = entry.alg === "ed25519";
  if ((entry.protection === "software") !== plain || (entry.rp_id === null) !== plain) throw new Refusal("bad_key");
  const key = publicKey(entry.alg, entry.public_key, entry.key);
  const message = framed(record);
  const sig = unb64(signature.sig);
  if (plain) {
    if (ctx.origin !== null) throw new Refusal("origin_mismatch");
    if (!signatureOk(entry.alg, key, message, sig)) throw new Refusal("signature_invalid");
  } else {
    const auth = unb64(signature.authenticator_data);
    const client = unb64(signature.client_data_json);
    const c = clientData(client);
    if (c.type !== "webauthn.get") throw new Refusal("wrong_ceremony");
    if (c.challenge !== b64(sha(message))) throw new Refusal("challenge_mismatch");
    if (c.origin !== ctx.origin) throw new Refusal("origin_mismatch");
    if (c.crossOrigin !== undefined && c.crossOrigin !== false) throw new Refusal("cross_origin");
    if (auth.length < 37) throw new Refusal("bad_authenticator_data");
    if (!auth.subarray(0, 32).equals(sha(entry.rp_id))) throw new Refusal("rp_mismatch");
    if (!(auth[32] & 1)) throw new Refusal("user_not_present");
    if (!(auth[32] & 4)) throw new Refusal("user_not_verified");
    if (!signatureOk(entry.alg, key, Buffer.concat([auth, sha(client)]), sig)) throw new Refusal("signature_invalid");
  }
  if (record.ledger !== ctx.ledger) throw new Refusal("foreign_ledger");
  if (!ctx.kinds.includes(record.kind)) throw new Refusal("wrong_kind");
  if (record.role !== ctx.role) throw new Refusal("wrong_role");
  for (const [field, reason] of [["package", "wrong_package"], ["binding", "wrong_binding"], ["run", "wrong_run"], ["command", "wrong_command"], ["revision", "stale_revision"], ["subject", "wrong_subject"], ["payload", "payload_mismatch"], ["expires", "wrong_deadline"]]) {
    if (record[field] !== ctx[field]) throw new Refusal(reason);
  }
  if (!same(record.shown, ctx.shown)) throw new Refusal("shown_mismatch");
  if (ctx.hidden > 0) throw new Refusal("not_visible_to_role");
  if (record.expires !== null && ctx.at > record.expires) throw new Refusal("expired");
  return tagged(sha(message));
}

export function holdersOf({ kind, role, binding, run, approvals, bindings }) {
  const latest = () => approvals.findLast((a) => a.package === run.package)?.binding ?? run.binding;
  return bindings[["erase", "reconcile"].includes(kind) ? latest() : binding].roles[role] ?? [];
}

const EVENT_TYPES = Object.keys(schemas["journal.schema.json"].$defs).filter((k) => k.startsWith("data_")).map((k) => k.slice(5));
const TERMINAL = new Set(["succeeded", "failed", "cancelled"]);
const NEXT = {
  run_running: ["accepted", "waiting", "attention_required"],
  run_waiting: ["running"],
  run_attention_required: ["accepted", "running", "waiting"],
  run_succeeded: ["running"],
  run_failed: ["running"],
  run_cancelled: ["accepted", "running", "waiting", "attention_required"],
};
const words = (s) => s.trim().split(/\s+/);
const WORK = words(`budget_exceeded asks_exhausted violation command_dispatched command_completed command_throttled charge_possible charge_settled map_started map_ended
  action_prepared action_committed action_confirmed action_rejected action_not_sent action_unknown action_would_apply
  operation_claimed operation_reused operation_conflict operation_held operation_taken_over operation_reconciled tariff_recorded egress_approved`);
const ANSWER = words("card_shown decision_received decision_refused wait_expired wait_closed limits_raised action_authorized evidence_recorded action_reconciled action_cancelled charge_possible charge_settled lease_acquired lease_revoked cancel_requested");
const ALLOWED = {
  accepted: words("package_approved egress_approved tariff_recorded lease_acquired lease_revoked cancel_requested"),
  running: [...WORK, ...ANSWER, "wait_opened"],
  waiting: ANSWER,
  attention_required: [...ANSWER, "wait_opened"],
  ended: ["charge_settled", "payload_erased"],
};
const ANCHORED = new Set(words("run_accepted run_running run_waiting run_attention_required run_succeeded run_failed run_cancelled package_approved egress_approved decision_received action_committed payload_erased"));
const KINDS = { approve: ["approve", "decline"], answer: ["answer"], budget: ["raise_limits", "decline"], reconcile: ["reconcile"] };
const TOKENS = ["cache_read", "cache_write", "input", "output"];
const DAY = 86400000;
const SILENCE = 600000;
const sorted = (list) => list.every((x, i) => i === 0 || list[i - 1] < x);
const setEq = (a, b) => same([...a].sort(), [...b].sort());

export function slotsIn(v, out = []) {
  if (Array.isArray(v)) v.forEach((x) => slotsIn(x, out));
  else if (v !== null && typeof v === "object") {
    if (["commit", "of", "class"].every((k) => Object.hasOwn(v, k))) out.push(v);
    else Object.values(v).forEach((x) => slotsIn(x, out));
  }
  return out;
}

export function verifyExport(bytes, trust) {
  needShape("journal", "trust", trust);
  try {
    return { result: "verified", ...verifySteps(bytes, trust) };
  } catch (e) {
    if (!(e instanceof Refusal)) throw e;
    const stage = ["unsupported_format", "unsupported_feature", "unknown_event"].includes(e.reason) ? "unsupported" : ["too_large", "depth", "invalid_utf8", "syntax", "not_canonical", "shape", "unknown_field", "missing_field", "time", "base64url", "bad_line_end"].includes(e.reason) && !(e.reason === "shape" && e.line === null) ? "unreadable" : "broken";
    return { result: stage, reason: e.reason, seq: e.seq, line: e.line };
  }
}

const isHeader = (text) => { try { return JSON.parse(text)?.line === "header"; } catch { return false; } };
function readLines(bytes) {
  const out = [];
  let start = 0;
  while (start < bytes.length) {
    const n = out.length + 1;
    const end = bytes.indexOf(10, start);
    if (end < 0) throw new Refusal("bad_line_end", null, n);
    if (end - start > MAX_LINE) throw new Refusal("too_large", null, n);
    let text;
    try { text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes.subarray(start, end)); } catch { throw new Refusal("invalid_utf8", null, n); }
    if (n === 1 && !isHeader(text) && bytes.subarray(0, 4096).includes("mandate/journal-export/")) throw new Refusal("unsupported_format", null, n);
    try {
      let v;
      try { v = JSON.parse(text); } catch { throw new Refusal("syntax"); }
      if (n === 1 && v?.line === "header" && typeof v.format === "string" && v.format !== "mandate/export/1.0") throw new Refusal("unsupported_format");
      readFeatures(v?.line === "event" ? v.event?.data : v?.line === "decision" ? v.envelope?.record : v?.line === "evidence" ? v.record : v);
      if (canon(v) !== text) throw new Refusal("not_canonical");
      if (v.line === "event" && typeof v.event?.type === "string" && !v.event.type.startsWith("x_") && !EVENT_TYPES.includes(v.event.type)) throw new Refusal("unknown_event", v.event.seq);
      needShape("journal", "line", v);
      if (v.line === "event" && v.event.type.startsWith("x_")) for (const slot of slotsIn(v.event.data)) needShape("journal", "slot", slot);
      if (deeper(v.line === "package" ? v.program : v.line === "payload" ? v.value : null, MAX_CARRIED_DEPTH)) throw new Refusal("depth");
      out.push({ v, start, end });
    } catch (e) {
      if (e instanceof Refusal) e.line = n;
      throw e;
    }
    start = end + 1;
  }
  return out;
}

function verifySteps(bytes, trust) {
  const read = readLines(bytes);
  const order = ["header", "package", "event", "anchor", "decision", "evidence", "payload", "seal"];
  let at = 0;
  const by = Object.fromEntries(order.map((k) => [k, []]));
  read.forEach(({ v }, i) => {
    const k = order.indexOf(v.line);
    if (k < at) throw new Refusal("line_order", null, i + 1);
    at = k;
    by[v.line].push(v);
  });
  if (read[0]?.v.line !== "header" || by.header.length !== 1 || by.package.length !== 1 || by.event.length === 0) throw new Refusal("line_order", null, 1);
  if (by.seal.length !== 1) throw new Refusal("seal_missing");
  const header = by.header[0];
  const keyOf = new Map(trust.ledger_keys.map((k) => [k.key, publicKey("ed25519", k.public_key, k.key)]));
  const signedBy = (st, sig, unknown, bad, seq = null) => {
    if (!keyOf.has(st.key)) throw new Refusal(unknown, seq);
    if (!signatureOk("ed25519", keyOf.get(st.key), framed(st), unb64(sig))) throw new Refusal(bad, seq);
  };

  const seal = by.seal[0];
  signedBy(seal.statement, seal.sig, "unknown_key", "seal_invalid");
  if (seal.statement.digest !== tagged(sha(bytes.subarray(0, read.at(-1).start))) || seal.statement.lines !== read.length - 1 || seal.statement.ledger !== header.ledger || seal.statement.run !== header.run) throw new Refusal("seal_invalid");
  const counts = { events: by.event.length, anchors: by.anchor.length, decisions: by.decision.length, evidence: by.evidence.length, payloads: by.payload.length };
  if (!same(counts, header.counts)) throw new Refusal("count_mismatch");

  if (header.ledger !== trust.ledger) throw new Refusal("ledger_mismatch");
  let prev = null;
  let revision = 0;
  const events = by.event.map(({ event, hash }, i) => {
    if (event.ledger !== header.ledger) throw new Refusal("ledger_mismatch", event.seq);
    if (event.run !== header.run) throw new Refusal("run_mismatch", event.seq);
    if (event.seq !== i + 1) throw new Refusal("seq_gap", i + 1);
    if (event.prev !== prev) throw new Refusal("prev_mismatch", event.seq);
    if (digest(event) !== hash) throw new Refusal("hash_mismatch", event.seq);
    if (event.type === "run_accepted" || Object.hasOwn(NEXT, event.type)) revision += 1;
    if (event.revision !== revision) throw new Refusal("revision_mismatch", event.seq);
    prev = hash;
    return { ...event, hash };
  });
  const first = events[0];
  if (first.type !== "run_accepted") throw new Refusal("run_order", 1);

  checkPackage(by.package[0], header, first.data);

  const anchors = new Map();
  let last = 0;
  for (const { statement: s, sig } of by.anchor) {
    if (s.seq <= last) throw new Refusal("line_order", s.seq);
    last = s.seq;
    const e = events[s.seq - 1];
    if (!e || !ANCHORED.has(e.type)) throw new Refusal("anchor_unreferenced", s.seq);
    if (s.ledger !== header.ledger || s.run !== header.run || s.hash !== e.hash || s.at !== e.at) throw new Refusal("anchor_mismatch", s.seq);
    signedBy(s, sig, "unknown_key", "signature_invalid", s.seq);
    anchors.set(s.seq, s);
  }
  for (const e of events) if (ANCHORED.has(e.type) && !anchors.has(e.seq)) throw new Refusal("anchor_missing", e.seq);

  const cited = new Map();
  const cite = (holder, seq) => slotsIn(holder).forEach((s) => {
    const old = cited.get(s.commit);
    if (old && (old.of !== s.of || old.class !== s.class)) throw new Refusal("payload_mismatch", seq);
    if (!old) cited.set(s.commit, { ...s, seq });
  });
  events.forEach((e) => cite(e.data, e.seq));
  by.evidence.forEach((l) => cite(l.record, null));
  const { defs } = by.package[0].program;
  const places = Object.keys(defs).filter((name) => ["input", "output"].includes(defs[name]?.kind));
  const erasedAt = new Map();
  events.filter((e) => e.type === "payload_erased").forEach((e) => {
    if (!sorted(e.data.commits) || !e.data.commits.some((c) => cited.has(c))) throw new Refusal("erasure_mismatch", e.seq);
    e.data.commits.forEach((c) => erasedAt.set(c, e.seq));
  });
  if (!sorted(by.payload.map((p) => p.commit))) throw new Refusal("line_order");
  const payload = new Map();
  const tally = { present: 0, erased: 0, withheld: 0, digest_only: 0 };
  for (const p of by.payload) {
    const slot = cited.get(p.commit);
    if (!slot) throw new Refusal("payload_unreferenced");
    if (p.of !== slot.of) throw new Refusal("payload_mismatch", slot.seq);
    if (p.state === "present" ? p.salt === null : p.salt !== null || p.value !== null || p.data !== null) throw new Refusal("shape", slot.seq);
    if (p.data !== null && p.of !== "file") throw new Refusal("shape", slot.seq);
    if (erasedAt.has(p.commit) && p.state !== "erased") throw new Refusal("payload_after_erase", erasedAt.get(p.commit));
    if (!erasedAt.has(p.commit) && p.state === "erased") throw new Refusal("erasure_unrecorded", slot.seq);
    tally[p.state] += 1;
    if (p.state !== "present") continue;
    if (commitTo(p.of, p.salt, p.value) !== p.commit) throw new Refusal("payload_mismatch", slot.seq);
    if (p.data !== null && tagged(sha(unb64(p.data))) !== p.value) throw new Refusal("payload_mismatch", slot.seq);
    if (p.of === "card" ? typeof p.value !== "string" : p.of === "file" && !/^sha256:[0-9a-f]{64}$/.test(p.value)) throw new Refusal("payload_mismatch", slot.seq);
    if ((p.of === "tariff" && !isTariff(p.value)) || (p.of === "manifest" && !(isManifest(p.value) && setEq(Object.keys(p.value.paths), places)))) throw new Refusal("payload_mismatch", slot.seq);
    if (p.of === "file" && p.data === null) tally.digest_only += 1;
    payload.set(p.commit, p.value);
  }
  for (const [c, s] of cited) if (!by.payload.some((p) => p.commit === c)) throw new Refusal("payload_missing", s.seq);

  for (const e of events.filter((x) => x.type === "command_dispatched" && x.data.kind === "infer")) {
    const request = payload.get(e.data.request.commit);
    if (request !== undefined && !isAsking(request)) throw new Refusal("payload_mismatch", e.seq);
  }

  const contracts = contractsOf(by.package[0].program);
  const evidence = new Map();
  for (const l of by.evidence) {
    if (digest(l.record) !== l.id) throw new Refusal("evidence_mismatch");
    if (evidence.has(l.id)) throw new Refusal("evidence_unreferenced");
    signedBy(l.record, l.sig, "unknown_key", "signature_invalid");
    if (!contracts(l.record, l.record.method === "static" ? "static" : "human")) throw new Refusal("contract_mismatch");
    evidence.set(l.id, l.record);
  }
  const seenEvidence = new Set();
  for (const e of events.filter((x) => x.type === "evidence_recorded")) {
    const r = evidence.get(e.data.evidence);
    if (!r) throw new Refusal("evidence_missing", e.seq);
    const fields = ["command", "contract", "criterion", "method", "passed", "decision"];
    if (seenEvidence.has(e.data.evidence) || r.ledger !== header.ledger || r.run !== header.run || r.package !== header.package || r.at > e.at || fields.some((f) => r[f] !== e.data[f])) throw new Refusal("evidence_mismatch", e.seq);
    seenEvidence.add(e.data.evidence);
  }
  if (seenEvidence.size !== evidence.size) throw new Refusal("evidence_unreferenced");
  if (!same([...seenEvidence], [...evidence.keys()])) throw new Refusal("line_order");

  const decisions = new Map();
  for (const l of by.decision) {
    if (digest(l.envelope.record) !== l.id) throw new Refusal("decision_mismatch");
    if (decisions.has(l.id)) throw new Refusal("line_order");
    decisions.set(l.id, l.envelope);
  }
  const roles = new Set(Object.entries(by.package[0].program.defs).filter(([, d]) => d?.kind === "role").map(([name]) => name));
  const report = replay(events, header, trust, decisions, evidence, cited, contracts, roles, payload);
  return { ...report, events: events.length, anchored_through: last, unanchored: events.length - last, payloads: tally, evidence: evidence.size };
}

const isManifest = (v) => { try { needShape("journal", "manifest", v); return true; } catch { return false; } };
const isTariff = (v) => {
  try { needShape("lock", "Tariff", v); } catch { return false; }
  if (v.bands.at(-1).to !== 1440 || !v.bands.every((b, i) => b.from === (v.bands[i - 1]?.to ?? 0) && b.from < b.to)) return false;
  return v.bands.every((b) => TOKENS.every((k) => BigInt(b[k].replace(".", "")) < 1n << 127n));
};
const isAsking = (v) => v !== null && typeof v === "object" && same(Object.keys(v).sort(), ["give", "model", "prompt", "provider", "schema", "step"]) && ["model", "provider", "step"].every((k) => typeof v[k] === "string" && v[k] !== "");
const isKnown = ({ request, tariffs }) => request !== undefined && !tariffs.includes(undefined);
function costFits(cost, { kind, at, request, tariffs }, limits) {
  if (cost === null) return true;
  if (kind !== "infer") return ["by_kind", "spend", "tokens"].every((k) => cost[k] === undefined);
  if (cost.by_kind === undefined || cost.tokens !== TOKENS.reduce((sum, k) => sum + cost.by_kind[k], 0)) return false;
  const paid = Object.keys(cost.spend ?? {});
  if (paid.length !== 1 || limits.spend?.[paid[0]] === undefined || tariffs.length === 0) return false;
  if (!isKnown({ request, tariffs })) return true;
  const own = tariffs.filter((t) => t.model === request.model && t.provider === request.provider);
  if (own.length !== 1 || own[0].currency !== paid[0]) return false;
  const minute = Math.floor(Date.parse(at) / 60000) % 1440;
  const band = own[0].bands.find((b) => b.from <= minute && minute < b.to);
  const exact = TOKENS.reduce((sum, k) => sum + BigInt(cost.by_kind[k]) * cents(band[k]), 0n);
  const unit = 10n ** 18n;
  return cents(cost.spend[paid[0]]) === ((exact + unit - 1n) / unit) * 10n ** 12n;
}
const unitsOf = (x) => [...["asks", "seconds", "steps", "tokens"].filter((k) => x[k] !== undefined).map((k) => [k, BigInt(x[k])]), ...Object.entries(x.spend ?? {}).map(([k, n]) => [k, cents(n)])];
function contractsOf(program) {
  return (x, method, role = null) => {
    const definition = Object.hasOwn(program.defs, x.contract) ? program.defs[x.contract] : null;
    if (definition?.kind !== "contract" || !Array.isArray(definition.accept)) return false;
    const by = definition.accept.find((a) => a?.name === x.criterion)?.by;
    return by?.method === method && (role === null || by.role === role) && digest({ format: "mandate/definition/1.0", definition, name: x.contract }) === x.contract_digest;
  };
}
function withinBudget(limits, budget) {
  const whole = [["seconds", budget?.time_minutes * 60], ["tokens", budget?.tokens], ["asks", budget?.asks]];
  if (whole.some(([k, max]) => max !== undefined && !(limits[k] <= max))) return false;
  if (budget.spend === undefined) return true;
  const { amount, currency } = budget.spend ?? {};
  const given = limits.spend?.[currency];
  return typeof amount === "string" && /^[0-9]+([.][0-9]{1,18})?$/.test(amount) && given !== undefined && cents(given) <= cents(amount);
}
const asStrict = (a, b) => (b.retest === "auto" || a.retest === "stop") && a.sample_rows >= b.sample_rows && a.supervised_runs >= b.supervised_runs;
function checkPackage(line, header, accepted) {
  if (header.package !== accepted.package || header.binding !== accepted.binding) throw new Refusal("package_mismatch", 1);
  if (packageDigest(line) !== header.package) throw new Refusal("package_mismatch", 1);
  const { defs } = line.program;
  const flows = defs !== null && typeof defs === "object" ? Object.entries(defs).filter(([, d]) => d?.kind === "workflow") : [];
  if (flows.length !== 1 || flows[0][0] !== accepted.workflow || flows[0][1].owner !== accepted.owner) throw new Refusal("workflow_mismatch", 1);
  if (!withinBudget(accepted.limits, flows[0][1].budget)) throw new Refusal("limits_mismatch", 1);
  if (!asStrict(accepted.assurance, line.document.assurance)) throw new Refusal("assurance_loosened", 1);
}
const packageDigest = (line) => {
  if (line.document.program !== digest(line.program)) throw new Refusal("package_mismatch", 1);
  return digest(line.document);
};

function replay(events, header, trust, decisions, evidence, cited, contracts, roles, payload) {
  let state = null;
  let fence = 0;
  let leased = false;
  let accepted = null;
  let limits = null;
  let worked = 0, deaths = 0;
  let last = null;
  const approved = new Set();
  let stopping = false;
  let endedAt = null;
  const waits = new Map();
  const commands = new Map();
  const actions = new Map();
  const maps = new Map();
  const received = new Map();
  const claims = new Map();
  const proved = new Set();
  const elsewhere = new Set();
  const reused = new Set();
  const used = new Set();
  const listed = new Set();
  const tariffs = [];
  const calls = new Map();
  const owed = new Set();
  const inUse = new Map();
  const use = (x, sign) => unitsOf(x).forEach(([k, n]) => inUse.set(k, (inUse.get(k) ?? 0n) + sign * n));
  let asks = 0;
  let sample = null;
  let unchecked = 0;
  const protection = { authenticator: 0, software: 0 };
  let notes = 0;
  let unknown = 0;

  for (const e of events) {
    const { type, data: d, seq } = e;
    const need = (ok, reason) => { if (!ok) throw new Refusal(reason, seq); };
    const decide = (id, ctx, once = true) => {
      const envelope = decisions.get(id);
      need(envelope, "decision_missing");
      need(!once || !used.has(id), "decision_reused");
      if (once) used.add(id);
      try { checkDecision(envelope, trust.member_keys, { holders: null, ledger: header.ledger, at: e.at, ...ctx }); } catch (x) { if (x instanceof Refusal) x.seq = seq; throw x; }
      if (!listed.has(id)) protection[trust.member_keys.find((k) => k.key === envelope.record.key).protection] += 1;
      listed.add(id);
      return envelope.record;
    };
    const spend = (id, fits, reason) => {
      const g = received.get(id);
      need(g, reason);
      need(!g.spent, "decision_reused");
      need(fits(g), reason);
      g.spent = true;
      return g;
    };
    const cardOf = (c) => ({ shown: { locale: c.locale, template: c.template, text: c.text.commit }, hidden: c.hidden });
    const unjudged = () => [...received.values()].some((g) => g.wait.about !== null && !g.spent);
    const openWaits = () => [...waits].filter(([, w]) => w.open).map(([k]) => k);
    const openActions = () => [...actions].filter(([, a]) => a.open.size > 0).map(([k]) => k);

    const died = type === "lease_acquired" && d.reason === "worker_gone";
    if (state === "running" && died) deaths += 1;
    if (type === "run_running") deaths = 0;
    if (state === "running" && (!died || deaths > 3)) worked += Math.min(Math.max(Date.parse(e.at) - last, 0), SILENCE);
    last = Date.parse(e.at);
    if (type.startsWith("x_")) { notes += 1; continue; }
    if (type === "run_accepted") {
      need(state === null, "run_order");
      state = "accepted"; accepted = d; limits = d.limits;
      continue;
    }
    if (Object.hasOwn(NEXT, type)) {
      need(NEXT[type].includes(state), "run_order");
      state = type.slice(4);
      if (type === "run_running") {
        need(leased, "lease_order");
        need(!["supervised", "live"].includes(accepted.mode) || approved.has("live") || approved.has(accepted.mode), "package_not_approved");
      }
      if (type === "run_waiting") need(setEq(d.waits, openWaits()), "wait_order");
      if (type === "run_attention_required") need(setEq(d.actions, openActions()), "action_order");
      if (TERMINAL.has(state)) {
        need(openWaits().length === 0, "wait_left_open");
        need([...actions.values()].every((a) => a.done) && (state !== "succeeded" || unknown === 0), "open_action_at_end");
        for (const c of commands.values()) need(c.state !== "dispatched" || Object.keys(c.reserved).length === 0, "open_command_at_end");
        need(state !== "succeeded" || !unjudged(), "evidence_missing");
        need(state !== "succeeded" || sample !== "open", "sample_refused");
        if (state === "succeeded") need([...commands.values()].every((c) => ["succeeded", "failed"].includes(c.state)) && [...maps.values()].every((m) => m === null), "open_command_at_end");
        endedAt = e.at;
      }
      continue;
    }
    need(ALLOWED[TERMINAL.has(state) ? "ended" : state].includes(type), TERMINAL.has(state) ? "event_after_end" : "run_order");
    const c = commands.get(d.command);
    const call = `${d.attempt} ${d.command}`;
    const charge = () => {
      need(costFits(d.cost, calls.get(call), limits), "cost_mismatch");
      if (d.cost === null) return;
      owed.delete(call);
      use(calls.get(call).reserved, -1n);
      use(d.cost, 1n);
      if (calls.get(call).kind === "infer" && !isKnown(calls.get(call))) unchecked += 1;
    };
    const w = waits.get(d.command);
    const a = actions.get(d.command);

    switch (type) {
      case "egress_approved":
      case "package_approved": {
        const starts = type === "package_approved";
        const p = decide(d.decision, { kinds: ["approve_package"], role: accepted.owner, package: header.package, binding: header.binding, run: null, command: null, revision: null, subject: header.package, payload: null, expires: decisions.get(d.decision)?.record.expires ?? null, origin: d.origin, ...cardOf(d.card) }, starts);
        need(p.terms.mode === d.mode, "terms_mismatch");
        if (starts) approved.add(d.mode);
        else need(["test", "dry_run", d.mode].includes(accepted.mode) || d.mode === "live", "egress_not_approved");
        break;
      }
      case "tariff_recorded": tariffs.push(payload.get(d.tariff.commit)); break;
      case "lease_acquired": need(d.fence > fence, "lease_order"); fence = d.fence; leased = true; break;
      case "lease_revoked": need(leased && d.fence === fence, "lease_order"); leased = false; break;
      case "cancel_requested": stopping = true; break;
      case "budget_exceeded": need(d.dimension !== "seconds" || worked >= limits.seconds * 1000, "limits_mismatch"); break;
      case "command_dispatched": {
        need(!stopping, "send_after_stop");
        need(d.attempt === (c?.attempt ?? 0) + 1, "command_order");
        need(!c || ["throttled", "lost"].includes(c.state) || (c.state === "dispatched" && Object.keys(c.reserved).length === 0), "command_order");
        const request = payload.get(d.request.commit);
        need(worked < limits.seconds * 1000 && unitsOf(d.reserved).every(([k, n]) => (inUse.get(k) ?? 0n) + n <= (new Map(unitsOf(limits)).get(k) ?? Infinity)), "limits_mismatch");
        use(d.reserved, 1n);
        calls.set(call, { kind: d.kind, reserved: d.reserved, at: e.at, request, tariffs: [...tariffs] });
        if (d.kind === "infer") owed.add(call);
        commands.set(d.command, { state: "dispatched", attempt: d.attempt, reserved: d.reserved, charges: c?.charges ?? new Set() });
        break;
      }
      case "command_completed":
        need(c?.state === "dispatched" && c.attempt === d.attempt, "command_order");
        need(d.outcome === "succeeded" ? d.result !== null && d.fault === null : d.fault !== null, "command_order");
        c.state = d.outcome;
        if (d.cost === null) { c.charges.add(d.attempt); owed.add(call); }
        charge();
        break;
      case "command_throttled": need(c?.state === "dispatched" && c.attempt === d.attempt, "command_order"); c.state = "throttled"; owed.delete(call); use(c.reserved, -1n); break;
      case "charge_possible":
        need(c?.state === "dispatched" && c.attempt === d.attempt && same(c.reserved, d.reserved), "command_order");
        c.state = "lost"; c.charges.add(d.attempt); owed.add(call);
        break;
      case "charge_settled":
        need(c?.charges.delete(d.attempt), "command_order");
        charge();
        break;
      case "map_started": need(!maps.has(d.command), "command_order"); maps.set(d.command, d.items); break;
      case "map_ended": need(maps.has(d.command) && maps.get(d.command) !== null && d.succeeded + d.failed <= maps.get(d.command), "command_order"); maps.set(d.command, null); break;
      case "wait_opened":
        need(!w && roles.has(d.role) && (d.kind !== "budget" || d.role === accepted.owner), "wait_order");
        need(d.kind === "reconcile" ? actions.get(d.action)?.open.size > 0 : d.action === null || (d.kind === "approve" && actions.has(d.action)), "wait_order");
        need((d.about !== null) === (d.kind === "approve" && d.action === null), "wait_order");
        if (d.kind === "answer" && payload.get(d.request.commit)?.ask === "sample") {
          need(sample === null && d.role === accepted.owner, "wait_order");
          sample = "open";
        }
        need(d.about === null || contracts(d.about, "human", d.role), "contract_mismatch");
        if (d.kind === "budget" || d.about !== null || (d.kind === "answer" && payload.get(d.request.commit)?.ask === "question")) asks += 1;
        need(limits.asks === undefined || asks <= limits.asks, "limits_mismatch");
        waits.set(d.command, { ...d, open: true, hash: e.hash, cards: [], visits: actions.get(d.action)?.visits });
        break;
      case "card_shown": need(w?.open, "wait_order"); w.cards.push({ ...d.card, revision: e.revision }); break;
      case "decision_received": {
        need(w?.open, "wait_order");
        need(w.cards.length > 0, "shown_mismatch");
        const text = decisions.get(d.decision)?.record.shown.text;
        const card = w.cards.findLast((k) => k.text.commit === text) ?? w.cards.at(-1);
        const r = decide(d.decision, { kinds: KINDS[w.kind], role: w.role, package: header.package, binding: header.binding, run: header.run, command: d.command, revision: e.revision, subject: w.hash, payload: d.payload?.commit ?? null, expires: w.deadline, origin: d.origin, ...cardOf(card) });
        need(card.revision === e.revision, "shown_mismatch");
        w.open = false;
        received.set(d.decision, { record: r, wait: w, spent: false });
        if (w.kind === "answer" && payload.get(w.request.commit)?.ask === "sample" && [true, undefined].includes(payload.get(d.payload?.commit))) sample = "passed";
        if (r.kind === "decline" && w.action !== null) actions.get(w.action).declined = true;
        if (r.kind === "reconcile" && r.terms.answer !== "not_applied") actions.get(w.action).settled = true;
        break;
      }
      case "wait_expired": need(w?.open && w.deadline !== null && e.at > w.deadline, "wait_order"); w.open = false; break;
      case "wait_closed": need(w?.open, "wait_order"); w.open = false; break;
      case "limits_raised": {
        const g = spend(d.decision, (x) => x.record.kind === "raise_limits", "decision_mismatch");
        need(same(d.from, limits) && raises(d.from, d.to), "limits_mismatch");
        need(same(g.record.terms, { limits: d.to }), "terms_mismatch");
        limits = d.to;
        break;
      }
      case "evidence_recorded": {
        const r = evidence.get(d.evidence);
        const about = { command: r.command, contract: r.contract, contract_digest: r.contract_digest, criterion: r.criterion, subject: r.subject };
        if (d.method === "static") need(d.decision === null, "decision_mismatch");
        else spend(d.decision, (g) => g.wait.about !== null && same(g.wait.about, about) && d.passed === (g.record.kind === "approve"), "decision_mismatch");
        if (d.passed) proved.add(d.evidence);
        break;
      }
      case "action_prepared":
        need(!a, "action_order");
        need(d.evidence.every((id) => proved.has(id)), "evidence_missing");
        need(worked < limits.seconds * 1000, "limits_mismatch");
        actions.set(d.command, { ...d, visits: 0, open: new Set(), auths: [], done: false, declined: false, settled: false, lost: new Set() });
        break;
      case "action_authorized": {
        need(a && !a.done, "action_order");
        need(!a.declined, "action_declined");
        if (d.by === "policy") need(d.decision === null && d.expires !== null && !a.irreversible && accepted.mode !== "supervised", "authorization_missing");
        else spend(d.decision, (g) => g.record.kind === "approve" && g.wait.action === d.command && g.record.expires === d.expires, "authorization_missing");
        a.auths.push(d);
        break;
      }
      case "action_committed":
        need(a && !a.done && d.visit === a.visits + 1, "action_order");
        need(!["test", "dry_run"].includes(accepted.mode), "mode_forbids_send");
        need(!a.declined, "action_declined");
        need(a.auths.length > 0, "authorization_missing");
        need(a.auths.some((x) => x.expires === null || e.at <= x.expires), "authorization_expired");
        need(leased && d.fence === fence, "lease_order");
        need(!stopping, "send_after_stop");
        need(!a.settled && (a.open.size === 0 || a.retry === "idempotent"), "resend_forbidden");
        need(!unjudged(), "evidence_missing");
        need(sample !== "open", "sample_refused");
        need(a.operation === null || (claims.get(a.operation)?.command === d.command && claims.get(a.operation).params === a.params.commit), "claim_missing");
        need(!reused.has(a.operation), "claim_order");
        a.visits += 1; a.open.add(d.visit);
        break;
      case "action_confirmed": need(a?.open.has(d.visit), "action_order"); a.open.clear(); a.done = true; break;
      case "action_rejected": need(a?.open.has(d.visit) && a.open.size === 1, "action_order"); a.open.clear(); a.done = true; break;
      case "action_not_sent": need(a?.open.delete(d.visit) && !a.lost.has(d.visit), "action_order"); break;
      case "action_unknown": need(a?.open.has(d.visit), "action_order"); a.lost.add(d.visit); break;
      case "action_reconciled": {
        need(a?.open.size > 0, "action_order");
        need((d.answer === "applied" && d.source === "adapter") === (d.receipt !== null), "action_order");
        if (d.source === "person") {
          const g = spend(d.decision, (x) => x.record.kind === "reconcile" && x.wait.action === d.command && x.wait.visits === a.visits, "decision_mismatch");
          need(g.record.terms.answer === d.answer, "terms_mismatch");
        } else need(d.decision === null, "decision_mismatch");
        if (d.answer !== "unknown" || d.source === "person") a.open.clear();
        if (d.answer === "applied" || (d.answer === "unknown" && d.source === "person")) a.done = true;
        if (d.answer === "unknown" && d.source === "person") unknown += 1;
        break;
      }
      case "action_cancelled": need(a && !a.done && a.open.size === 0, "action_order"); a.done = true; break;
      case "action_would_apply": need(a && !a.done && !a.declined && a.visits === 0 && ["test", "dry_run"].includes(accepted.mode), "action_order"); a.done = true; break;
      case "operation_claimed":
      case "operation_taken_over": need(!claims.has(d.operation) && !elsewhere.has(d.operation), "claim_order"); claims.set(d.operation, { command: d.command, params: d.params.commit }); break;
      case "operation_reused":
      case "operation_conflict":
      case "operation_held": need(!claims.has(d.operation) || claims.get(d.operation).command !== d.command, "claim_order");
        if (type !== "operation_held") elsewhere.add(d.operation);
        if (type === "operation_reused") reused.add(d.operation);
        break;
      case "payload_erased": {
        if (d.reason === "request") {
          need(d.decision !== null && d.card !== null, "erasure_unauthorized");
          decide(d.decision, { kinds: ["erase"], role: accepted.owner, package: null, binding: null, run: null, command: null, revision: null, payload: null, subject: digest({ format: "mandate/erasure/1.0", commits: d.commits, ledger: header.ledger }), expires: decisions.get(d.decision)?.record.expires ?? null, origin: d.origin, ...cardOf(d.card) });
        } else need(d.decision === null && d.card === null && d.origin === null && accepted.retention_days !== null && Date.parse(e.at) >= Date.parse(endedAt) + accepted.retention_days * DAY, "erasure_unauthorized");
        need(d.commits.every((k) => !cited.has(k) || cited.get(k).seq === null || cited.get(k).seq < seq), "erasure_mismatch");
        break;
      }
      default: break;
    }
  }
  if (listed.size !== decisions.size) throw new Refusal("decision_unreferenced");
  if (!same([...listed], [...decisions.keys()])) throw new Refusal("line_order");
  const idle = [...received.values()].filter((g) => !g.spent && g.record.kind !== "answer" && (g.record.kind !== "decline" || g.wait.about !== null)).length;
  return { state, final: TERMINAL.has(state), decisions: listed.size, protection, notes, unknown_outcomes: unknown, unused_decisions: idle, unknown_costs: owed.size, unchecked_costs: unchecked };
}

const cents = (t) => { const [i, f = ""] = t.split("."); return BigInt(i + f.padEnd(18, "0")); };
function raises(from, to) {
  const { spend: a = {}, ...x } = from;
  const { spend: b = {}, ...y } = to;
  return setEq(Object.keys(x), Object.keys(y)) && setEq(Object.keys(a), Object.keys(b)) && Object.keys(x).every((k) => y[k] >= x[k]) && Object.keys(a).every((k) => cents(b[k]) >= cents(a[k]));
}

const T0 = Date.parse("2026-12-01T09:00:00.000Z");
const time = (ms) => new Date(ms).toISOString();
const LEDGER = `ldg_${seed("ledger").toString("hex").slice(0, 32)}`;
const OTHER_LEDGER = `ldg_${seed("another ledger").toString("hex").slice(0, 32)}`;
const ORIGIN = "http://localhost:56091";
const MODEL = { provider: "made_up", model: "made-up-model" };
const TARIFF = {
  format: "mandate/tariff/1.0", ...MODEL, currency: "USD", source: { kind: "table", ref: "made-up price list" }, as_of: "2026-12-01T00:00:00.000Z",
  bands: [{ from: 0, to: 990, input: "3", output: "15", cache_read: "0.3", cache_write: "3.75" }, { from: 990, to: 1440, input: "1.5", output: "7.5", cache_read: "0.15", cache_write: "1.875" }],
};
const asking = (text = "made-up", more = {}) => ({ give: { text }, prompt: "made-up", schema: { type: "object" }, step: "one", ...MODEL, ...more });
const bill = (usd, kinds) => {
  const by_kind = { cache_read: 0, cache_write: 0, input: 0, output: 0, ...kinds };
  return { by_kind, tokens: Object.values(by_kind).reduce((a, b) => a + b), ...(usd === null ? {} : { spend: { USD: usd } }) };
};
const SMALL = bill("0.0006", { input: 100, output: 20 });
const requestOf = (kind, text, action, about) => {
  if (kind === "sample") return { ask: "sample", rows: [{ no: "A-1" }], of: 1 };
  if (kind === "budget") return { ask: "budget", dimension: "spend", limits: [{ name: "spend", currency: "USD", amount: { $dec: "1" } }], used: [{ name: "spend", currency: "USD", amount: { $dec: "1" } }] };
  if (kind === "reconcile") return { ask: "reconcile", output: "Reports", file: "made-up.xlsx", shown: [] };
  if (about !== null) return { ask: "criterion", label: text, shown: [] };
  return action === null ? { ask: "question", question: text, shown: [], answer: { is: "text" } } : { ask: "write", output: "Reports", file: "made-up.xlsx", shown: [], irreversible: false };
};
const LEDGER_SECRET = seed("ledger value");
const TEXT = `mandate @ 1.0
module office.match @ 1.0
use adapters.excel.{sheet, write_new_workbook}
use adapters.text.{read_text_folder}
use std.table.{check, infer_each, select}
role owner "Owner"
role accounting "Accounting"
role mainBoss "Chief"
input invoices: Folder "Invoices"
output reports: Folder "Reports"
type Choice = enum { pay "Pay", dispute "Dispute" }
type Total = { total: Money<TRY> "Total" }
contract SameAmount(e: Reading<Document, Total>) {
  accept amount "The total stands in the document" by static mentions(e.row.text, e.value.total)
}
contract Seen(rows: Table<Total>) {
  accept seen "Accounting agrees" by human.approve(role: accounting)
  accept totalOk "The chief agrees" by human.approve(role: mainBoss)
}
workflow MatchInvoices(month: Month) -> Receipt
  owner owner
  caps [fs.read(invoices), fs.write_new(reports), model.infer(max_class: confidential)]
  budget { time: 30m, tokens: 200k, spend: 2.00 USD, asks: 5 }
{
  let d = read_text_folder(invoices)
  ignore(d.rejected, "listed by the reader")
  let r = infer_each(d.rows, as: Total, give: x => x.text, prompt: "Write the total.")
  ignore(r.failed, "read by hand")
  let c = check(r.done, SameAmount)
  ignore(c.open, "read by hand")
  if ask(role: accounting, question: "Pay F-2 too?", answer: Choice) == Choice.dispute { stop "disputed" }
  let rows = select(c.accepted, e => e.value)
  verify rows against Seen(rows)
  write_new_workbook(reports, "result-{month}.xlsx", [sheet("Totals", rows)])
}
`;
const TABLE = { format: "mandate/library/1.0", name: "std.table", version: "1.0.0", requires: {}, modules: {}, intrinsics: Object.keys(LIBRARIES["std.table"]).sort() };
const packaged = (text) => {
  const program = readProgramText(text);
  const pins = {
    libraries: { "std.table": { digest: digest(TABLE), version: "1.0.0" } },
    adapters: Object.fromEntries(["adapters.excel", "adapters.text"].map((n) => [n, { manifest: tagged(seed(n)), version: "1.0.0" }])),
    assurance: { retest: "stop", sample_rows: 10, supervised_runs: 3 },
    isolation: "defined",
  };
  const document = { format: "mandate/package/1.0", program: digest(program), ...pins };
  const source = { format: "mandate/source/1.0", program, portable: { format: "mandate/portable/1.0", ...pins, lineage: null, signatures: [] } };
  if (openSource(Buffer.from(canon(source)), [TABLE]).package_digest !== digest(document)) throw new Error("the two readers give two package digests");
  return { program, document, package: digest(document) };
};
const MAIN = packaged(TEXT);
const PACKAGE = MAIN.package;
const contractDigest = (name) => digest({ format: "mandate/definition/1.0", definition: MAIN.program.defs[name], name });
const BINDING = tagged(seed("binding"));
const TEMPLATE = tagged(seed("card template"));
const ADAPTER = tagged(seed("adapter"));
const mac = (name, value) => `hmac-sha256:${createHmac("sha256", LEDGER_SECRET).update(framed({ format: `mandate/${name}/1.0`, ...value })).digest("hex")}`;
const operation = (key) => mac("operation", { destination: "made-up", effect: "ledger.write", key });

const signers = {};
const member = (name, alg, maker, who, roles, until = null) => {
  const k = maker(`${name} key`);
  const plain = alg === "ed25519";
  signers[name] = { ...k, entry: { key: tagged(sha(k.public)), member: who, roles, alg, public_key: b64(k.public), protection: plain ? "software" : "authenticator", rp_id: plain ? null : "localhost", until } };
};
member("es256", "webauthn-es256", ecKey, "member_one", ["owner", "accounting", "mainBoss"]);
member("rs256", "webauthn-rs256", rsaKey, "member_two", ["accounting"]);
member("touch_ed25519", "webauthn-ed25519", edKey, "member_three", ["owner", "accounting"]);
member("ed25519", "ed25519", edKey, "member_four", ["accounting"]);
member("ended", "ed25519", edKey, "member_six", ["owner", "accounting"], "2026-11-30T00:00:00.000Z");
member("stranger", "ed25519", edKey, "member_five", ["owner", "accounting"]);
const ledgerKey = edKey("ledger key");
const strangeKey = edKey("strange ledger key");
const LEDGER_KEY = tagged(sha(ledgerKey.public));
const known = ["es256", "rs256", "touch_ed25519", "ed25519", "ended"].map((n) => signers[n].entry);
const TRUST = { format: "mandate/trust/1.0", ledger: LEDGER, ledger_keys: [{ key: LEDGER_KEY, public_key: b64(ledgerKey.public) }], member_keys: known };

function envelopeOf(record, signer, how = {}) {
  const message = framed(record);
  const { alg } = signer.entry;
  if (alg === "ed25519") return { record, signature: { alg, sig: b64(signer.sign(message)) } };
  const fields = { type: how.type ?? "webauthn.get", challenge: how.challenge ?? b64(sha(message)), origin: how.origin ?? ORIGIN, crossOrigin: how.crossOrigin ?? false };
  const client = Buffer.from(how.client?.(fields) ?? JSON.stringify(fields));
  const count = Buffer.alloc(4);
  count.writeUInt32BE(how.count ?? 7);
  const auth = Buffer.concat([sha(how.rp ?? "localhost"), Buffer.from([how.flags ?? 5]), count, how.extra ?? Buffer.alloc(0)]);
  const signed = Buffer.concat([auth, sha(client)]);
  return { record, signature: { alg, sig: b64(how.high ? signer.signHigh(signed) : signer.sign(signed)), authenticator_data: b64(auth), client_data_json: b64(client) } };
}

class Run {
  constructor({ name = "run", mode = "live", ledger = LEDGER, retention = null, limits = { asks: 5, seconds: 1800, spend: { USD: "2" }, tokens: 200000 }, features = [], source = MAIN, owner = "owner", assurance = source.document.assurance, workflow = "MatchInvoices", paths = { invoices: "C:/made-up/invoices", reports: "C:/made-up/reports" } } = {}) {
    Object.assign(this, { source, owner, package: source.package, ledger, mode, events: [], anchors: [], decisions: [], evidence: [], payloads: new Map(), now: T0, revision: 0, salts: 0, nonces: 0, name, waits: {}, limits });
    this.run = `run_${seed(name).toString("hex").slice(0, 32)}`;
    this.ev("run_accepted", { features, package: this.package, binding: BINDING, workflow, owner, mode, trigger: "manual", assurance, limits, input: this.slot("input", { month: { $month: "2026-11" } }), manifest: this.slot("manifest", { paths }), retention_days: retention });
  }
  slot(of, value, bytes = null, cls = "confidential") {
    this.salts += 1;
    const salt = seed(`${this.name} salt ${this.salts}`).toString("hex");
    const commit = commitTo(of, salt, value);
    this.payloads.set(commit, { line: "payload", commit, state: "present", of, salt, value, data: bytes && b64(bytes), enc: null });
    return { commit, of, class: cls };
  }
  file(text) { const b = Buffer.from(text); return this.slot("file", tagged(sha(b)), b); }
  ev(type, data = {}, how = {}) {
    this.now += how.wait ?? 1000;
    if (type === "run_accepted" || Object.hasOwn(NEXT, type)) this.revision += 1;
    const event = { format: "mandate/event/1.0", ledger: this.ledger, run: this.run, seq: this.events.length + 1, revision: this.revision, at: time(this.now), prev: this.events.at(-1)?.hash ?? null, type, data };
    const hash = digest(event);
    this.events.push({ line: "event", event, hash });
    if (ANCHORED.has(type) && !how.noAnchor) {
      const statement = { format: "mandate/anchor/1.0", ledger: this.ledger, run: this.run, seq: event.seq, hash, at: event.at, key: LEDGER_KEY };
      this.anchors.push({ line: "anchor", statement, sig: b64(ledgerKey.sign(framed(statement))) });
    }
    return event;
  }
  card(text, hidden = 0, locale = "tr-TR") { return { locale, template: TEMPLATE, text: this.slot("card", text), hidden }; }
  sign(fields, card, signer, how = {}) {
    this.nonces += 1;
    const s = signers[signer];
    const record = { format: "mandate/decision/1.0", features: [], ledger: this.ledger, package: this.package, binding: BINDING, run: null, revision: null, command: null, terms: null, payload: null, shown: { locale: card.locale, template: card.template, text: card.text.commit }, member: s.entry.member, role: "accounting", key: s.entry.key, nonce: seed(`${this.name} nonce ${this.nonces}`).toString("hex"), at: time(this.now), expires: null, ...fields, ...how.record };
    const envelope = envelopeOf(record, s, how);
    how.after?.(envelope);
    const id = digest(envelope.record);
    this.decisions.push({ line: "decision", id, envelope });
    return id;
  }
  approvePackage(how = {}) {
    const card = this.card("Kargo fişlerini eşleştirir. En çok 2,00 USD harcar.");
    const signer = how.signer ?? "es256";
    const decision = this.sign({ kind: "approve_package", role: this.owner, subject: this.package, terms: { mode: how.signedMode ?? this.mode } }, card, signer, how);
    return this.ev("package_approved", { decision, mode: this.mode, card, origin: signers[signer].entry.alg === "ed25519" ? null : ORIGIN });
  }
  letOut(how = {}) {
    const card = this.card("Kargo fişlerini eşleştirir. Bir modele sorar.");
    const decision = this.sign({ kind: "approve_package", role: this.owner, subject: this.package, terms: { mode: how.signedMode ?? "live" }, ...how.fields }, card, "es256", how);
    return this.ev("egress_approved", { decision, mode: how.mode ?? how.signedMode ?? "live", card, origin: ORIGIN }, how.event);
  }
  start(how = {}) {
    if (["live", "supervised"].includes(this.mode) && !how.skipApproval) this.approvePackage(how);
    for (const tariff of how.tariffs ?? [TARIFF]) this.ev("tariff_recorded", { tariff: this.slot("tariff", tariff, null, "public") });
    this.fence = 1;
    this.ev("lease_acquired", { fence: 1, reason: "start" });
    this.ev("run_running");
  }
  command(command, kind, request, result, cost = {}, how = {}) {
    const attempt = how.attempt ?? 1;
    this.ev("command_dispatched", { command, attempt, kind, request: this.slot("request", request), reserved: how.reserved ?? {} });
    if (result === undefined) return;
    this.ev("command_completed", { command, attempt, outcome: "succeeded", fault: null, result: this.slot("result", result), cost });
  }
  about(command, contract, criterion) { return { command, contract, contract_digest: contractDigest(contract), criterion, subject: this.slot("subject", { rows: 1 }) }; }
  proveSeen(about, passed, decision) { return this.prove(about.command, about.criterion, "human.approve", passed, decision, about); }
  prove(command, criterion, method, passed, decision = null, about = null) {
    const { contract, contract_digest, subject } = about ?? { contract: "SameAmount", contract_digest: contractDigest("SameAmount"), subject: this.slot("subject", { invoice: "F-1", total: { $currency: "TRY", $money: "1250" } }) };
    const record = { format: "mandate/evidence/1.0", features: [], ledger: this.ledger, run: this.run, package: this.package, command, contract, contract_digest, criterion, method, passed, subject, detail: null, decision, at: time(this.now), key: LEDGER_KEY };
    const id = digest(record);
    this.evidence.push({ line: "evidence", id, record, sig: b64(ledgerKey.sign(framed(record))) });
    this.ev("evidence_recorded", { evidence: id, command, contract: record.contract, criterion, method, passed, decision });
    return id;
  }
  open(command, kind, text, { action = null, minutes = 60, hidden = 0, role = "accounting", unseen = false, about = null, sample = false } = {}) {
    const deadline = minutes === null ? null : time(this.now + minutes * 60000);
    const e = this.ev("wait_opened", { command, kind, role, action, about, request: this.slot("request", requestOf(sample ? "sample" : kind, text, action, about)), deadline });
    const w = { subject: this.events.at(-1).hash, deadline, role };
    this.waits[command] = w;
    this.hold ??= [];
    this.hold.push(() => { if (!unseen) { w.card = this.card(text, hidden); w.revision = this.revision; this.ev("card_shown", { command, card: w.card }); } });
    return e;
  }
  pause(waits) { this.ev("run_waiting", { waits }); this.show(); }
  show() { for (const f of this.hold.splice(0)) f(); }
  decide(command, kind, signer, value, how = {}) {
    const w = this.waits[command];
    const payload = kind === "answer" ? this.slot("decision_payload", value) : null;
    const terms = kind === "answer" ? null : (value ?? null);
    const origin = signers[signer].entry.alg === "ed25519" ? null : ORIGIN;
    const card = w.card ?? this.card("görülmedi");
    const id = this.sign({ kind, run: this.run, revision: w.revision ?? this.revision, command, subject: w.subject, role: w.role, terms, payload: payload?.commit ?? null, expires: w.deadline }, card, signer, how);
    if (how.late) this.now += how.late;
    this.ev("decision_received", { command, decision: id, payload, origin });
    return id;
  }
  erase(commits, how = {}) {
    const list = [...commits].sort();
    const card = this.card("1 yük silinecek.");
    const decision = this.sign({ kind: "erase", role: "owner", package: null, binding: null, subject: digest({ format: "mandate/erasure/1.0", commits: list, ledger: this.ledger }) }, card, "es256", how);
    this.ev("payload_erased", { commits: how.listed ?? list, reason: "request", decision, card, origin: ORIGIN });
    list.forEach((c) => this.wipe(c));
  }
  wipe(commit, state = "erased") { Object.assign(this.payloads.get(commit), { state, salt: null, value: null, data: null }); }
  lines() {
    const payloads = [...this.payloads.values()].sort((a, b) => (a.commit < b.commit ? -1 : 1));
    const header = { line: "header", format: "mandate/export/1.0", features: [], ledger: this.ledger, run: this.run, package: this.package, binding: BINDING, exported_at: time(this.now + 60000), counts: {} };
    return copy([header, { line: "package", document: this.source.document, program: this.source.program }, ...this.events, ...this.anchors, ...this.decisions, ...this.evidence, ...payloads]);
  }
}

function sealed(lines, { key = ledgerKey, recount = true, claims = {} } = {}) {
  if (recount) lines[0].counts = Object.fromEntries([["events", "event"], ["anchors", "anchor"], ["decisions", "decision"], ["evidence", "evidence"], ["payloads", "payload"]].map(([n, k]) => [n, lines.filter((l) => l.line === k).length]));
  const body = Buffer.from(lines.map((l) => `${canon(l)}\n`).join(""));
  const statement = { format: "mandate/seal/1.0", ledger: lines[0].ledger, run: lines[0].run, lines: lines.length, digest: tagged(sha(body)), at: lines[0].exported_at, key: tagged(sha(key.public)), ...claims };
  return Buffer.concat([body, Buffer.from(`${canon({ line: "seal", statement, sig: b64(key.sign(framed(statement))) })}\n`)]);
}

function fullRun(name, how = {}) {
  const r = new Run({ name, ...how.options });
  r.start(how.start);
  r.command("/clock", "clock", {}, { $date: "2026-12-01" });
  r.command("/read", "file", { file: "F-1.xml" }, { total: { $currency: "TRY", $money: "1250" } });
  r.ev("map_started", { command: "/map", items: 1, parallel: 1 });
  r.command("/map[0]", "infer", asking("Toplam 1.250,00 TL", { step: "r", prompt: "Write the total." }), { $inferred: { total: "1250" } }, bill("0.00111", { cache_read: 100, input: 300, output: 12 }), { reserved: { spend: { USD: "0.01" }, tokens: 2000 } });
  r.ev("map_ended", { command: "/map", succeeded: 1, failed: 0 });
  r.failed = r.prove("/check[0]", "amount", "static", false);
  const proof = r.prove("/check[1]", "amount", "static", true);
  r.open("/ask", "answer", "F-2 için ne yapılsın?");
  const about = r.about("/verify", "Seen", "seen");
  r.open("/verify/person", "approve", "Tutar 1.250,00 TL. Uygun mu?", { about });
  r.pause(["/ask", "/verify/person"]);
  r.decide("/ask", "answer", "ed25519", { $enum: "Choice.pay" }, how.answer);
  const yes = r.decide("/verify/person", "approve", "rs256", undefined, how.verify);
  r.proveSeen(about, true, yes);
  r.ev("run_running");
  const params = { file: "sonuc.xlsx", rows: 1 };
  const op = operation("sonuc-2026-11");
  const write = r.slot("params", params);
  r.ev("operation_claimed", { command: "/write", operation: op, params: how.otherClaim ? r.slot("params", { ...params, rows: 2 }) : write });
  r.ev("action_prepared", { command: "/write", operation: op, effect: "fs.write_new", adapter: ADAPTER, irreversible: false, retry: "reconcilable", params: write, files: [r.file("made-up workbook\n")], evidence: [how.badProof ? r.failed : proof] });
  r.open("/write/authorize", "approve", "sonuc.xlsx yazılacak: 1 satır, toplam 1.250,00 TL.", { action: "/write", hidden: how.hidden ?? 0, unseen: how.unseen });
  r.pause(["/write/authorize"]);
  how.beforeApprove?.(r);
  const go = r.decide("/write/authorize", how.kind ?? "approve", "touch_ed25519", undefined, how.approve);
  r.ev("action_authorized", { command: "/write", ...(how.policy ? { by: "policy", decision: null } : { by: "person", decision: go }), expires: r.waits["/write/authorize"].deadline });
  r.ev("run_running");
  if (how.skipDispatch) return r;
  r.ev("action_committed", { command: "/write", visit: 1, fence: 1 }, how.commit);
  r.ev("action_confirmed", { command: "/write", visit: 1, receipt: r.slot("receipt", { $receipt: { bytes: 17, digest: tagged(sha("made-up workbook\n")), file: "sonuc.xlsx", output: "reports" } }) });
  if (how.stopBeforeEnd) return r;
  r.output = r.file("made-up workbook\n");
  r.ev("run_succeeded", { result: r.slot("result", null), outputs: [r.output] });
  return r;
}

function longRun(name, seconds, steps) {
  const r = new Run({ name, limits: { asks: 5, seconds, spend: { USD: "2" }, tokens: 200000 } });
  r.start();
  steps(r, (wait) => r.ev("violation", { command: null, code: "made_up", detail: null }, { wait }));
  r.ev("budget_exceeded", { episode: 1, dimension: "seconds", currency: null }, { wait: 0 });
  return r;
}

function hardRun(name, how = {}) {
  const r = new Run({ name, limits: { asks: 5, seconds: 1800, spend: { USD: "1" }, tokens: 1000 } });
  r.start();
  r.command("/one", "infer", asking(), undefined, null, { reserved: { spend: { USD: "0.5" } } });
  r.ev("command_throttled", { command: "/one", attempt: 1 });
  r.command("/one", "infer", asking(), undefined, null, { attempt: 2, reserved: { spend: { USD: "0.5" } } });
  r.ev("lease_acquired", { fence: 2, reason: "takeover" });
  if (!how.skipPossible) r.ev("charge_possible", { command: "/one", attempt: 2, reserved: { spend: { USD: "0.5" } } });
  r.ev("command_dispatched", { command: "/one", attempt: 3, kind: "infer", request: r.slot("request", asking()), reserved: { spend: { USD: "0.5" } } });
  r.ev("command_completed", { command: "/one", attempt: 3, outcome: "failed", fault: "schema_mismatch", result: null, cost: null });
  r.ev("violation", { command: "/one", code: "schema_mismatch", detail: r.slot("detail", "beklenen alan yok: total") });
  r.ev("budget_exceeded", { episode: 1, dimension: "spend", currency: "USD" });
  r.open("/budget@1", "budget", "Harcama sınırı doldu. 2,00 USD olsun mu?", { minutes: null, role: how.budgetRole ?? "owner" });
  r.pause(["/budget@1"]);
  r.ev("decision_refused", { command: "/budget@1", reason: "signature_invalid", key: null });
  const to = how.signedTo ?? { asks: 5, seconds: 1800, spend: { USD: "2" }, tokens: 1000 };
  const more = r.decide("/budget@1", "raise_limits", "es256", { limits: to });
  r.ev("limits_raised", { decision: more, from: r.limits, to: how.to ?? to });
  r.ev("run_running");
  const op = operation("payment-42");
  const owner = { owner_run: `run_${seed("owner run").toString("hex").slice(0, 32)}`, owner_event: tagged(seed("owner event")) };
  r.ev("operation_reconciled", { command: "/send", operation: op, ...owner, answer: "not_applied" });
  const params = r.slot("params", { amount: "1250" });
  r.ev("operation_taken_over", { command: "/send", operation: op, params, ...owner, reason: "owner_cancelled" });
  r.ev("action_prepared", { command: "/send", operation: op, effect: "ledger.write", adapter: ADAPTER, irreversible: how.irreversible ?? false, retry: how.retry ?? "non_retryable", params, files: [], evidence: [] });
  const allow = (minutes) => r.ev("action_authorized", { command: "/send", by: "policy", decision: null, expires: time(r.now + minutes * 60000) });
  allow(15);
  r.ev("action_committed", { command: "/send", visit: 1, fence: 2 });
  r.ev("action_not_sent", { command: "/send", visit: 1 });
  r.ev("action_committed", { command: "/send", visit: 2, fence: 2 });
  if (how.blindResend) r.ev("action_committed", { command: "/send", visit: 3, fence: 2 });
  r.ev("action_unknown", { command: "/send", visit: 2, detail: r.slot("detail", "yanıt gelmedi") });
  r.ev("action_reconciled", { command: "/send", answer: "unknown", source: "adapter", decision: null, receipt: null });
  if (how.endOpen) { r.ev("run_succeeded", { result: r.slot("result", null), outputs: [] }); return r; }
  r.open("/send/reconcile", "reconcile", "Gönderim yapıldı mı?", { action: "/send" });
  r.ev("run_attention_required", { reason: "open_actions", actions: ["/send"], detail: null });
  r.show();
  const no = r.decide("/send/reconcile", "reconcile", "rs256", { answer: how.receipt ? "applied" : "not_applied" });
  r.ev("action_reconciled", { command: "/send", answer: how.contradict || how.receipt ? "applied" : "not_applied", source: "person", decision: no, receipt: how.receipt ? r.slot("receipt", {}) : null });
  r.ev("lease_acquired", { fence: 3, reason: "resume" });
  r.ev("run_running");
  allow(15);
  r.ev("action_committed", { command: "/send", visit: 3, fence: how.oldFence ? 2 : 3 });
  r.ev("action_rejected", { command: "/send", visit: 3, fault: "period_closed", detail: null });
  for (const [type, extra] of [["operation_reused", { receipt: r.slot("receipt", { no: "42" }) }], ["operation_conflict", {}], ["operation_held", { reason: "owner_active" }]]) r.ev(type, { command: `/${type}`, operation: operation(type), ...owner, ...extra });
  r.ev("asks_exhausted", { command: "/ask9", limit: 5 });
  r.ev("run_failed", { fault: "period_closed", command: "/send", detail: null });
  r.ev("charge_settled", { command: "/one", attempt: 2, cost: SMALL });
  r.ev("charge_settled", { command: "/one", attempt: 3, cost: bill("0.000115", { cache_read: 1, input: 33, output: 1 }) });
  return r;
}

function stoppedRun(name, how = {}) {
  const r = new Run({ name, mode: how.mode ?? "supervised" });
  r.start();
  r.ev("action_prepared", { command: "/a", operation: null, effect: "fs.write_new", adapter: ADAPTER, irreversible: false, retry: "idempotent", params: r.slot("params", {}), files: [], evidence: [] });
  r.open("/w1", "answer", "Bir?", { minutes: 5 });
  r.open("/w2", "answer", "İki?");
  r.pause(["/w1", "/w2"]);
  r.ev("wait_expired", { command: "/w1" }, { wait: how.early ? 1000 : 6 * 60000 });
  r.ev("cancel_requested", { by: "halt" });
  r.ev("lease_revoked", { fence: 1, reason: "halt" });
  if (!how.leaveOpen) r.ev("wait_closed", { command: "/w2", reason: "cancelled" });
  r.ev("action_cancelled", { command: "/a" });
  r.ev("run_cancelled");
  return r;
}

function dryRun(name, how = {}) {
  const r = new Run({ name, mode: "dry_run", retention: how.retention ?? null });
  r.start();
  r.ev("action_prepared", { command: "/a", operation: null, effect: "fs.write_new", adapter: ADAPTER, irreversible: false, retry: "idempotent", params: r.slot("params", { name: "made-up" }), files: [], evidence: [] });
  if (how.send) {
    r.ev("action_authorized", { command: "/a", by: "policy", decision: null, expires: time(r.now + 900000) });
    r.ev("action_committed", { command: "/a", visit: 1, fence: 1 });
    return r;
  }
  r.ev("action_would_apply", { command: "/a" });
  r.ev("x_note", { text: r.slot("detail", "bu tür yalnız özetlenir") });
  r.ev("run_succeeded", { result: r.slot("result", null), outputs: [] });
  return r;
}

const commitOf = (r, type, pick) => pick(r.events.find((l) => l.event.type === type).event.data).commit;
const inputOf = (r) => commitOf(r, "run_accepted", (d) => d.input);
const rehash = (lines, from) => {
  let prev = null;
  for (const l of lines.filter((x) => x.line === "event")) {
    if (l.event.seq >= from) { l.event.prev = prev; l.hash = digest(l.event); }
    prev = l.hash;
  }
  return lines;
};
const eventLine = (lines, type) => lines.find((l) => l.line === "event" && l.event.type === type);
const changed = (r, edit, how) => { const lines = r.lines(); const out = edit(lines) ?? lines; return sealed(Array.isArray(out) ? out : lines, how); };

function journalCases() {
  const list = [];
  const ok = (name, why, r, report = {}) => list.push({ name, why, bytes: Buffer.isBuffer(r) ? r : sealed(r.lines()), expect: { result: "verified", ...report } });
  const no = (name, why, reason, r, seq, result = "broken") => list.push({ name, why, bytes: Buffer.isBuffer(r) ? r : sealed(r.lines()), expect: { result, reason, ...(seq === undefined ? {} : { seq }) } });
  const unread = (name, why, reason, r) => no(name, why, reason, r, undefined, "unreadable");
  const unsupported = (name, why, reason, r) => no(name, why, reason, r, undefined, "unsupported");
  const full = fullRun("full");
  const seqOf = (r, type, n = 0) => r.events.filter((l) => l.event.type === type)[n].event.seq;

  ok("full", "Evidence, an answer, two approvals and one file written; four signature algorithms.", full, { state: "succeeded", decisions: 4 });
  ok("hard", "A throttled and a lost call, a raised budget, a send with no answer that a person settles, late charges.", hardRun("hard"), { state: "failed", unanchored: 2 });
  ok("stopped", "A halt closes the open question and ends the run.", stoppedRun("stopped"), { state: "cancelled" });
  ok("dry-run", "Nothing is sent, and an x_ note is only hashed.", dryRun("dry-run"), { state: "succeeded", notes: 1 });
  ok("unfinished", "An export of a run that has not ended.", fullRun("unfinished", { stopBeforeEnd: true }), { state: "running", final: false });
  const erased = fullRun("erased");
  erased.erase([inputOf(erased), commitOf(erased, "card_shown", (d) => d.card.text)]);
  ok("erased", "Two payloads and their salts are erased by a signed decision; the chain still verifies.", erased, { payloads_erased: 2 });
  const retained = dryRun("retention", { retention: 30 });
  retained.ev("payload_erased", { commits: [inputOf(retained)], reason: "retention", decision: null, card: null, origin: null }, { wait: 31 * DAY });
  retained.wipe(inputOf(retained));
  ok("erased-by-retention", "The retention time of the run has passed, so no decision is needed.", retained, { payloads_erased: 1 });
  const partial = fullRun("withheld");
  partial.wipe(inputOf(partial), "withheld");
  partial.payloads.get(partial.output.commit).data = null;
  ok("withheld", "The exporter says that it left one payload out and gives only the digest of a file.", partial, { payloads_withheld: 1 });

  const good = sealed(full.lines());
  const flip = (find, by) => { const b = Buffer.from(good); const i = b.indexOf(find); b.write(by, i); return b; };
  no("changed-byte", "One digit of an event changed, nothing signed again.", "seal_invalid", flip("\"attempt\":1", "\"attempt\":2"));
  no("changed-hash", "The same change, sealed again by the exporter.", "hash_mismatch", changed(full, (l) => { eventLine(l, "command_dispatched").event.data.attempt = 2; }), seqOf(full, "command_dispatched"));
  no("changed-and-chained", "The same change with every later hash computed again; the anchors do not follow.", "anchor_mismatch", changed(full, (l) => { eventLine(l, "command_dispatched").event.data.attempt = 2; rehash(l, seqOf(full, "command_dispatched")); }), seqOf(full, "run_waiting"));
  unread("white-space", "A space after a comma.", "not_canonical", Buffer.concat([Buffer.from(good.toString().replace(",", ", "))]));
  unread("repeated-name", "A name twice in one object.", "not_canonical", Buffer.from(good.toString().replace("{\"binding\"", `{"binding":"${BINDING}","binding"`)));
  unread("no-last-line-end", "The last line feed is cut.", "bad_line_end", good.subarray(0, -1));
  unread("broken-utf8", "A byte that UTF-8 does not allow.", "invalid_utf8", flip("MatchInvoices", "\u0000").map((b) => (b === 0 ? 255 : b)));
  unread("unknown-member", "An event carries a member that the format does not have.", "unknown_field", changed(full, (l) => { eventLine(l, "run_running").event.data.host = "made-up"; }));
  no("reordered", "Two events change places.", "seq_gap", changed(full, (l) => { const i = l.findIndex((x) => x.line === "event") + 4; [l[i], l[i + 1]] = [l[i + 1], l[i]]; }), 5);
  no("reordered-and-numbered", "Two events change places and numbers.", "prev_mismatch", changed(full, (l) => { const i = l.findIndex((x) => x.line === "event") + 5; [l[i], l[i + 1]] = [l[i + 1], l[i]]; [l[i].event.seq, l[i + 1].event.seq] = [i - 1, i]; [i, i + 1].forEach((k) => { l[k].hash = digest(l[k].event); }); }), 6);
  no("dropped-event", "An event is left out.", "seq_gap", changed(full, (l) => l.filter((x) => x.event?.type !== "map_ended")), seqOf(full, "map_ended"));
  no("cut-tail", "Seal, count and last events are cut; no seal is left.", "seal_missing", Buffer.from(`${good.toString().split("\n").slice(0, -2).join("\n")}\n`));
  no("foreign-seal", "Sealed with a key the reader does not trust.", "unknown_key", changed(full, () => {}, { key: strangeKey }));
  no("wrong-count", "The header counts one payload too many.", "count_mismatch", changed(full, (l) => { l[0].counts = { anchors: full.anchors.length, decisions: 4, events: full.events.length, evidence: 3, payloads: full.payloads.size + 1 }; }, { recount: false }));
  no("wrong-line-order", "A decision stands before the anchors.", "line_order", changed(full, (l) => { const i = l.findIndex((x) => x.line === "decision"); const [x] = l.splice(i, 1); l.splice(l.findIndex((y) => y.line === "anchor"), 0, x); }));
  no("foreign-ledger", "A complete export of another ledger, signed with the same key.", "ledger_mismatch", fullRun("foreign", { options: { ledger: OTHER_LEDGER } }));
  no("foreign-event", "One event of another run.", "run_mismatch", changed(full, (l) => { eventLine(l, "run_running").event.run = `run_${"0".repeat(32)}`; }), seqOf(full, "run_running"));
  no("wrong-revision", "An event claims a later state of the run.", "revision_mismatch", changed(full, (l) => { eventLine(l, "map_started").event.revision = 3; rehash(l, seqOf(full, "map_started")); }), seqOf(full, "map_started"));
  no("other-package", "The package in the file is not the one the run began with.", "package_mismatch", changed(full, (l) => { l[1].program.version = "1.1"; l[1].document.program = digest(l[1].program); }), 1);
  const bare = new Run({ name: "no-anchor", mode: "dry_run" });
  bare.ev("lease_acquired", { fence: 1, reason: "start" });
  bare.ev("run_running", {}, { noAnchor: true });
  no("no-anchor", "A state event without its anchor.", "anchor_missing", bare, 3);
  no("forged-anchor", "An anchor signed by an unknown key under the known key's id.", "signature_invalid", changed(full, (l) => { const a = l.find((x) => x.line === "anchor"); a.sig = b64(strangeKey.sign(framed(a.statement))); }), 1);

  const first = inputOf(full);
  const pay = (l, c = first) => l.find((x) => x.commit === c);
  no("changed-payload", "A payload is changed after the fact.", "payload_mismatch", changed(full, (l) => { pay(l).value = { month: { $month: "2026-10" } }; }), 1);
  no("changed-salt", "A payload keeps its value and loses its salt.", "payload_mismatch", changed(full, (l) => { pay(l).salt = "0".repeat(64); }), 1);
  no("changed-file", "The bytes of a file are not those of its digest.", "payload_mismatch", changed(full, (l) => { l.find((x) => x.data).data = b64("another file"); }));
  no("missing-payload", "A payload is absent and nobody says so.", "payload_missing", changed(full, (l) => l.filter((x) => x.commit !== first)), 1);
  no("extra-payload", "A payload that no event names.", "payload_unreferenced", changed(full, (l) => { const salt = "1".repeat(64); const commit = commitTo("input", salt, 1); l.push({ line: "payload", commit, state: "present", of: "input", salt, value: 1, data: null, enc: null }); const p = l.splice(l.findIndex((x) => x.line === "payload")); l.push(...p.sort((a, b) => (a.commit < b.commit ? -1 : 1))); }));
  no("quiet-erasure", "A payload is marked erased without an event.", "erasure_unrecorded", changed(full, (l) => { Object.assign(pay(l), { state: "erased", salt: null, value: null }); }), 1);
  const back = fullRun("payload-back");
  const kept = copy(back.payloads.get(inputOf(back)));
  back.erase([inputOf(back)]);
  Object.assign(back.payloads.get(inputOf(back)), kept);
  no("payload-back", "An erased payload is still in the file.", "payload_after_erase", back, back.events.length);
  const more = fullRun("erased-more");
  more.erase([inputOf(more)], { listed: [inputOf(more), commitOf(more, "run_accepted", (d) => d.manifest)].sort() });
  more.wipe(commitOf(more, "run_accepted", (d) => d.manifest));
  no("erased-more", "More was erased than the person signed.", "wrong_subject", more, more.events.length);
  const early = dryRun("retention-early", { retention: 30 });
  early.ev("payload_erased", { commits: [inputOf(early)], reason: "retention", decision: null, card: null, origin: null }, { wait: 29 * DAY });
  early.wipe(inputOf(early));
  no("retention-early", "Erased a day before the retention time.", "erasure_unauthorized", early, early.events.length);

  const failedSubject = full.evidence[0].record.subject.commit;
  no("dropped-evidence", "The record of a failed check is left out.", "evidence_missing", changed(full, (l) => l.filter((x) => x.id !== full.failed && x.commit !== failedSubject)), seqOf(full, "evidence_recorded"));
  no("dropped-evidence-and-event", "The failed check is left out together with its event.", "seq_gap", changed(full, (l) => l.filter((x) => x.id !== full.failed && x.commit !== failedSubject && x.event?.data.evidence !== full.failed)), seqOf(full, "evidence_recorded"));
  no("changed-evidence", "The failed check now says that it passed.", "evidence_mismatch", changed(full, (l) => { l.find((x) => x.id === full.failed).record.passed = true; }));
  no("forged-evidence", "Evidence signed by an unknown key under the known key's id.", "signature_invalid", changed(full, (l) => { const x = l.find((y) => y.line === "evidence"); x.sig = b64(strangeKey.sign(framed(x.record))); }));
  no("unproved-action", "An action is prepared on a check that failed.", "evidence_missing", fullRun("unproved", { badProof: true }));

  no("dropped-decision", "The signed answer of a person is left out.", "decision_missing", changed(full, (l) => l.filter((x) => x.id !== full.decisions[1].id)), seqOf(full, "decision_received"));
  const extra = fullRun("extra-decision");
  extra.sign({ kind: "approve_package", role: "owner", subject: PACKAGE, terms: { mode: "live" } }, extra.card("made-up"), "es256");
  extra.payloads.delete(extra.decisions.at(-1).envelope.record.shown.text);
  no("extra-decision", "A decision that no event names.", "decision_unreferenced", extra);
  no("no-user-verification", "The authenticator did not verify the person.", "user_not_verified", fullRun("no-uv", { approve: { flags: 1 } }));
  no("wrong-origin", "Signed on another local page.", "origin_mismatch", fullRun("wrong-origin", { approve: { origin: "http://localhost:56092" } }));
  no("unknown-member-key", "Signed with a key that is not on the reader's list.", "unknown_key", fullRun("stranger", { start: { signer: "stranger" } }));
  no("other-revision", "A decision signed for an earlier state.", "stale_revision", fullRun("other-revision", { approve: { record: { revision: 4 } } }));
  no("foreign-decision", "A decision signed for another ledger.", "foreign_ledger", fullRun("foreign-decision", { approve: { record: { ledger: OTHER_LEDGER } } }));
  const unseen = fullRun("unseen", { unseen: true });
  unseen.payloads.delete(unseen.decisions[3].envelope.record.shown.text);
  no("unseen", "Approved without a card.", "shown_mismatch", unseen);
  no("hidden-field", "Approved while a field was hidden from the role.", "not_visible_to_role", fullRun("hidden", { hidden: 1 }));
  no("late-decision", "Decided after the time shown to the person.", "expired", fullRun("late-decision", { approve: { late: 61 * 60000 } }));
  no("late-send", "Sent after the approval ended.", "authorization_expired", fullRun("late-send", { commit: { wait: 61 * 60000 } }));
  no("declined-and-sent", "The person declined and the action was authorized.", "action_declined", fullRun("declined", { kind: "decline" }));
  no("package-not-approved", "A live run began without an approval of its package.", "package_not_approved", fullRun("not-approved", { start: { skipApproval: true } }));
  no("other-mode", "The person approved supervised runs and the event says live.", "terms_mismatch", fullRun("other-mode", { start: { signedMode: "supervised" } }));

  no("limits-beyond-decision", "The budget was raised further than the person signed.", "terms_mismatch", hardRun("limits", { to: { asks: 5, seconds: 1800, spend: { USD: "2000" }, tokens: 1000 } }));
  ok("time-used-up", "The time limit is reached exactly, by work alone.", longRun("time-used-up", 600, (x, work) => { work(400000); work(200000); }), { state: "running" });
  no("time-not-used-up", "The time limit is said to be reached a second too early.", "limits_mismatch", longRun("time-not-used-up", 600, (x, work) => { work(400000); work(199000); }));
  ok("asleep-counts-once", "A worker that went on after three hours of silence worked ten minutes of them.", longRun("asleep", 600, (x, work) => work(3 * 3600000)), { state: "running" });
  no("asleep-counted-whole", "Three hours of silence count as more than ten minutes.", "limits_mismatch", longRun("asleep-whole", 660, (x, work) => work(3 * 3600000)));
  no("dead-worker-counted", "The time before another worker took the run counts as work.", "limits_mismatch", longRun("dead-worker", 300, (x) => x.ev("lease_acquired", { fence: 2, reason: "worker_gone" }, { wait: 3 * 3600000 })));
  ok("silent-worker-counts", "The time before a run was taken from a worker that nobody knows to be dead counts.", longRun("silent-worker", 600, (x) => x.ev("lease_acquired", { fence: 2, reason: "takeover" }, { wait: 11 * 60000 })), { state: "running" });
  const deaths = (x, n) => { for (let i = 0; i < n; i += 1) x.ev("lease_acquired", { fence: i + 2, reason: "worker_gone" }, { wait: 9 * 60000 }); };
  ok("fourth-death-counts", "Three deaths of a worker in a row cost no time, and the time before the next one counts.", longRun("fourth-death", 540, (x) => deaths(x, 4)), { state: "running" });
  no("three-deaths-counted", "The time before the third death in a row counts as work.", "limits_mismatch", longRun("three-deaths", 540, (x) => deaths(x, 3)));
  no("deaths-before-a-wait", "Deaths before a person was waited for are added to those after it.", "limits_mismatch", longRun("deaths-wait", 540, (x) => { deaths(x, 2); x.open("/ask", "answer", "Ödensin mi?"); x.pause(["/ask"]); x.decide("/ask", "answer", "es256", true); x.ev("run_running"); for (const fence of [4, 5]) x.ev("lease_acquired", { fence, reason: "worker_gone" }, { wait: 9 * 60000 }); }));
  no("wait-counted", "The time in which a person was waited for counts as work.", "limits_mismatch", longRun("wait-counted", 300, (x) => { x.open("/ask", "answer", "Ödensin mi?"); x.pause(["/ask"]); x.decide("/ask", "answer", "es256", true, { late: 30 * 60000 }); x.ev("run_running"); }));
  no("blind-resend", "A send with no answer is sent again though its class forbids it.", "resend_forbidden", hardRun("blind", { blindResend: true }));
  no("open-action-at-end", "The run ends as succeeded while a send has no answer.", "open_action_at_end", hardRun("open-end", { endOpen: true }));
  no("contradicted-person", "The person said not applied and the journal says applied.", "terms_mismatch", hardRun("contradict", { contradict: true }));
  no("old-fence", "A send under a lease that was taken over.", "lease_order", hardRun("old-fence", { oldFence: true }));
  no("irreversible-by-policy", "An irreversible action without a person.", "authorization_missing", hardRun("irreversible", { irreversible: true }));
  no("lost-charge", "A paid call is sent again and its first charge is not kept.", "command_order", hardRun("lost-charge", { skipPossible: true }));
  no("question-left-open", "The run ends while a question is open.", "wait_left_open", stoppedRun("left-open", { leaveOpen: true }));
  no("expired-early", "A question is closed as expired before its time.", "wait_order", stoppedRun("early", { early: true }));
  no("dry-run-sends", "A dry run sends.", "mode_forbids_send", dryRun("dry-send", { send: true }));
  const after = dryRun("after-end");
  after.ev("violation", { command: null, code: "made_up", detail: null });
  no("event-after-end", "Work after the last state.", "event_after_end", after);

  const simple = (name, steps, options = {}) => { const x = new Run({ name, ...options }); x.start(); steps(x); return x; };
  const prepared = (x, extra = {}) => { x.ev("action_prepared", { command: "/a", operation: null, effect: "ledger.write", adapter: ADAPTER, irreversible: false, retry: "idempotent", params: extra.params ?? x.slot("params", {}), files: [], evidence: [], ...extra }); x.ev("action_authorized", { command: "/a", by: "policy", decision: null, expires: time(x.now + 900000) }); };
  const send = (x, visit = 1) => x.ev("action_committed", { command: "/a", visit, fence: 1 });
  ok("same-key-resend", "An idempotent action is sent again with the first send still unanswered.", simple("resend", (x) => { prepared(x); send(x); send(x, 2); x.ev("action_confirmed", { command: "/a", visit: 2, receipt: x.slot("receipt", {}) }); }), { state: "running" });
  no("refused-after-unknown", "A refusal of the second send does not settle the first.", "action_order", simple("refused-second", (x) => { prepared(x); send(x); send(x, 2); x.ev("action_rejected", { command: "/a", visit: 2, fault: "made_up", detail: null }); }), 10);
  no("not-sent-keeps-unknown", "The second send never left; the first is still open at the end.", "open_action_at_end", simple("not-sent", (x) => { prepared(x); send(x); send(x, 2); x.ev("action_not_sent", { command: "/a", visit: 2 }); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); }), 11);
  no("confirmed-twice", "One send is confirmed twice.", "action_order", simple("twice", (x) => { prepared(x); send(x); for (let i = 0; i < 2; i += 1) x.ev("action_confirmed", { command: "/a", visit: 1, receipt: x.slot("receipt", {}) }); }), 10);
  no("send-after-stop", "Something is sent after the run was asked to stop.", "send_after_stop", simple("after-stop", (x) => { prepared(x); x.ev("cancel_requested", { by: "person" }); send(x); }), 9);
  no("claim-missing", "A keyed action is sent without its claim.", "claim_missing", simple("no-claim", (x) => { prepared(x, { operation: operation("k") }); send(x); }), 8);
  no("claimed-twice", "Two commands claim one operation.", "claim_order", simple("claims", (x) => { for (const command of ["/a", "/b"]) x.ev("operation_claimed", { command, operation: operation("k"), params: x.slot("params", {}) }); }), 7);
  no("wrong-state-order", "A run goes from accepted to succeeded.", "run_order", (() => { const x = new Run({ name: "order" }); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); return x; })(), 2);
  no("decision-reused", "One decision is used for two events.", "decision_reused", (() => { const x = new Run({ name: "reuse" }); const e = x.approvePackage(); x.ev("package_approved", copy(e.data)); return x; })(), 3);
  no("changed-decision-id", "A decision line carries another id.", "decision_mismatch", changed(full, (l) => { l.find((x) => x.line === "decision").id = tagged(seed("another id")); }));
  const chained = (l) => {
    for (const a of l.filter((y) => y.line === "anchor")) {
      a.statement.hash = l.find((y) => y.line === "event" && y.event.seq === a.statement.seq).hash;
      a.sig = b64(ledgerKey.sign(framed(a.statement)));
    }
    return l;
  };
  no("limits-from-other", "The raise starts from limits that the run did not have.", "limits_mismatch", (() => { const x = hardRun("limits-from"); const l = x.lines(); const e = eventLine(l, "limits_raised"); e.event.data.from.tokens = 1001; rehash(l, e.event.seq); for (const a of l.filter((y) => y.line === "anchor" && y.statement.seq > e.event.seq)) { a.statement.hash = l.find((y) => y.line === "event" && y.event.seq === a.statement.seq).hash; a.sig = b64(ledgerKey.sign(framed(a.statement))); } return sealed(l); })());
  no("anchor-of-other-event", "An anchor over an event that is never anchored.", "anchor_unreferenced", changed(full, (l) => { const e = eventLine(l, "lease_acquired"); const statement = { format: "mandate/anchor/1.0", ledger: LEDGER, run: full.run, seq: e.event.seq, hash: e.hash, at: e.event.at, key: LEDGER_KEY }; const i = l.findIndex((x) => x.line === "anchor" && x.statement.seq > e.event.seq); l.splice(i, 0, { line: "anchor", statement, sig: b64(ledgerKey.sign(framed(statement))) }); }), seqOf(full, "lease_acquired"));
  no("extra-evidence", "An evidence record that no event names.", "evidence_unreferenced", (() => { const x = new Run({ name: "extra-evidence" }); x.start(); x.prove("/c", "amount", "static", true); x.ev("x_note", { subject: x.evidence[0].record.subject }); x.events = x.events.filter((l) => l.event.type !== "evidence_recorded"); const l = x.lines(); eventLine(l, "x_note").event.seq = 6; rehash(l, 6); return sealed(l); })());
  no("erased-in-no-order", "The list of erased payloads is not sorted.", "erasure_mismatch", (() => { const x = dryRun("unsorted"); const two = [inputOf(x), commitOf(x, "run_accepted", (d) => d.manifest)]; x.erase(two, { listed: two.sort().reverse() }); return x; })());
  unread("missing-member", "An event lacks a member.", "missing_field", changed(full, (l) => { delete eventLine(l, "lease_acquired").event.data.reason; }));
  unread("bad-time", "30 February.", "time", changed(full, (l) => { eventLine(l, "lease_acquired").event.at = "2026-02-30T09:00:00.000Z"; }));
  unread("not-json", "A line that is not JSON.", "syntax", Buffer.concat([good, Buffer.from("{\n")]));
  const deep = (n) => { let v = 0; for (let i = 0; i < n; i += 1) v = [v]; return v; };
  ok("deepest", "A payload value as deep as a line allows.", simple("deepest", (x) => x.ev("violation", { command: null, code: "made_up", detail: x.slot("detail", deep(59)) })));
  unread("too-deep-payload", "A payload value one deeper.", "depth", simple("too-deep-payload", (x) => x.ev("violation", { command: null, code: "made_up", detail: x.slot("detail", deep(60)) })));
  unread("too-deep", "A line deeper than any document may be.", "depth", Buffer.concat([good, Buffer.from(`${JSON.stringify(deep(64))}\n`)]));


  ok("supervised", "A supervised run: a person authorizes the write.", fullRun("supervised", { options: { mode: "supervised" } }), { state: "succeeded" });
  no("supervised-by-policy", "In a supervised run the write is authorized by a policy.", "authorization_missing", fullRun("supervised-policy", { options: { mode: "supervised" }, policy: true }));
  no("declined-sent-by-policy", "The person declined and a policy authorized the same action.", "action_declined", fullRun("declined-policy", { kind: "decline", policy: true }));
  no("other-claim", "The action is sent with other parameters than those of its claim.", "claim_missing", fullRun("other-claim", { otherClaim: true }));
  no("ended-key", "Signed with a key whose time has ended.", "key_ended", fullRun("ended-key", { start: { signer: "ended" } }), 2);
  no("other-owner", "The run names another owner than the program, and that role approves the package.", "workflow_mismatch", fullRun("other-owner", { options: { owner: "accounting" }, start: { signer: "ed25519" } }), 1);
  no("assurance-loosened", "The run shows fewer rows than the package asks for.", "assurance_loosened", fullRun("loosened", { options: { assurance: { retest: "stop", sample_rows: 9, supervised_runs: 3 } } }), 1);
  ok("assurance-stricter", "The computer asks for more than the package.", new Run({ name: "stricter", mode: "dry_run", assurance: { retest: "stop", sample_rows: 50, supervised_runs: 3 } }), { state: "accepted" });
  no("limits-over-budget", "The run begins with a higher limit than the program has.", "limits_mismatch", new Run({ name: "over-budget", mode: "dry_run", limits: { asks: 5, seconds: 1800, spend: { USD: "2.01" }, tokens: 200000 } }), 1);
  no("limit-left-out", "The run begins without the time limit of the program.", "limits_mismatch", new Run({ name: "left-out", mode: "dry_run", limits: { asks: 5, spend: { USD: "2" }, tokens: 200000 } }), 1);
  no("limit-dropped", "A raise takes a limit away. The person signed it.", "limits_mismatch", (() => { const to = { asks: 5, seconds: 1800, spend: { USD: "2" } }; return hardRun("dropped-limit", { signedTo: to, to }); })());
  unread("other-package-shape", "The package document has a member that lock.md does not define.", "unknown_field", changed(full, (l) => { l[1].document.portable = null; }));
  no("receipt-of-a-person", "A person's answer carries a receipt.", "action_order", hardRun("person-receipt", { receipt: true }));
  no("card-not-text", "The text of a card is an object.", "payload_mismatch", simple("card-object", (x) => { x.open("/ask", "answer", { text: "Bir?" }); x.pause(["/ask"]); }), 8);

  const criterion = (name, steps, seen = "seen", role = "accounting") => simple(name, (x) => { const about = x.about("/v", "Seen", seen); x.open("/v/person", "approve", "Uygun mu?", { about, role }); x.pause(["/v/person"]); const yes = x.decide("/v/person", "approve", "es256", undefined, { record: { role } }); steps(x, about, yes); });
  ok("capital-inside", "A role and a criterion with a capital inside their names.", criterion("capital", (x, about, yes) => x.proveSeen(about, true, yes), "totalOk", "mainBoss"), { state: "waiting", evidence: 1 });
  no("approval-for-other-criterion", "An approval of one criterion is used for another.", "decision_mismatch", criterion("other-criterion", (x, about, yes) => x.proveSeen({ ...about, criterion: "totalOk" }, true, yes)), 10);
  no("approval-for-other-subject", "An approval is used for another value.", "decision_mismatch", criterion("other-subject", (x, about, yes) => x.proveSeen({ ...about, subject: x.slot("subject", { rows: 2 }) }, true, yes)), 10);
  no("approval-used-twice", "One approval gives two evidence records.", "decision_reused", criterion("approval-twice", (x, about, yes) => { x.proveSeen(about, true, yes); x.proveSeen(about, true, yes); }), 11);
  no("other-contract", "Evidence for a contract that the program does not have in this form.", "contract_mismatch", simple("other-contract", (x) => x.prove("/c", "amount", "static", true, null, { contract: "SameAmount", contract_digest: tagged(seed("another contract")), subject: x.slot("subject", {}) })));
  no("question-for-other-role", "A criterion is put to another role than the contract names.", "contract_mismatch", criterion("other-role", () => {}, "totalOk"), 6);

  const settle = (x, visit, answer, signer = "rs256") => { const at = `/a/reconcile@${visit}`; x.open(at, "reconcile", "Gönderim yapıldı mı?", { action: "/a" }); x.ev("run_attention_required", { reason: "open_actions", actions: ["/a"], detail: null }); x.show(); return x.decide(at, "reconcile", signer, { answer }); };
  const reconciled = (x, answer, decision) => x.ev("action_reconciled", { command: "/a", answer, source: "person", decision, receipt: null });
  const lost = (x, visit) => x.ev("action_unknown", { command: "/a", visit, detail: null });
  const receipt = (x, visit) => x.ev("action_confirmed", { command: "/a", visit, receipt: x.slot("receipt", {}) });
  no("reconcile-used-twice", "The answer about the first send is used for the second.", "decision_reused", simple("reconcile-twice", (x) => { prepared(x, { retry: "non_retryable" }); send(x); lost(x, 1); const no1 = settle(x, 1, "not_applied"); reconciled(x, "not_applied", no1); x.ev("run_running"); send(x, 2); lost(x, 2); reconciled(x, "not_applied", no1); }), 18);
  no("reconcile-of-earlier-send", "A send that began after the question is settled by its answer.", "decision_mismatch", simple("reconcile-earlier", (x) => { prepared(x); send(x); x.open("/a/reconcile@1", "reconcile", "Gönderim yapıldı mı?", { action: "/a" }); send(x, 2); x.ev("run_attention_required", { reason: "open_actions", actions: ["/a"], detail: null }); x.show(); reconciled(x, "not_applied", x.decide("/a/reconcile@1", "reconcile", "rs256", { answer: "not_applied" })); }));
  ok("approval-covers-resend", "The approval still holds after a person says that nothing was applied.", simple("covers-resend", (x) => {
    x.ev("action_prepared", { command: "/a", operation: null, effect: "ledger.write", adapter: ADAPTER, irreversible: true, retry: "non_retryable", params: x.slot("params", {}), files: [], evidence: [] });
    x.open("/a/authorize", "approve", "Gönderilsin mi?", { action: "/a" });
    x.pause(["/a/authorize"]);
    const go = x.decide("/a/authorize", "approve", "es256");
    x.ev("action_authorized", { command: "/a", by: "person", decision: go, expires: x.waits["/a/authorize"].deadline });
    x.ev("run_running");
    send(x); lost(x, 1); reconciled(x, "not_applied", settle(x, 1, "not_applied")); x.ev("run_running"); send(x, 2); receipt(x, 2);
  }), { state: "running" });
  ok("earlier-authorization-holds", "A second authorization ends early; the first one still covers the send.", simple("earlier-authorization", (x) => { prepared(x); x.ev("action_authorized", { command: "/a", by: "policy", decision: null, expires: time(x.now + 5000) }); x.ev("action_committed", { command: "/a", visit: 1, fence: 1 }, { wait: 60000 }); }), { state: "running" });
  const nobodyKnows = (name, end) => simple(name, (x) => { prepared(x, { retry: "non_retryable" }); send(x); lost(x, 1); reconciled(x, "unknown", settle(x, 1, "unknown")); x.ev("run_running"); end(x); });
  const unknownEnd = nobodyKnows("unknown-end", (x) => x.ev("run_failed", { fault: "unknown_outcome", command: "/a", detail: null }));
  unknownEnd.erase([inputOf(unknownEnd)]);
  ok("outcome-never-known", "A person signs that nobody can know the outcome; the run ends and its payloads can be erased.", unknownEnd, { state: "failed", unknown_outcomes: 1, payloads_erased: 1 });
  no("unknown-as-success", "A run with an outcome that nobody knows ends as succeeded.", "open_action_at_end", nobodyKnows("unknown-success", (x) => x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] })));
  const asked = (name, answer, held) => simple(name, (x) => { prepared(x, { retry: "reconcilable" }); send(x); lost(x, 1); x.ev("action_reconciled", { command: "/a", answer, source: "adapter", decision: null, receipt: held ? x.slot("receipt", {}) : null }); });
  ok("adapter-says-applied", "The adapter finds the first send and gives its receipt.", asked("adapter-applied", "applied", true), { state: "running" });
  no("applied-without-receipt", "The adapter says applied and gives no receipt.", "action_order", asked("adapter-no-receipt", "applied", false), 10);
  no("one-commitment-two-classes", "One payload is confidential in one event and public in another.", "payload_mismatch", simple("two-classes", (x) => { const s = x.slot("detail", "made-up"); x.ev("x_note", { detail: s }); x.ev("x_note", { detail: { ...s, class: "public" } }); }), 7);
  ok("late-answer", "The answer to the first send arrives after the second.", simple("late-answer", (x) => { prepared(x); send(x); send(x, 2); receipt(x, 1); }), { state: "running" });
  no("unknown-then-not-sent", "A send without an answer is later called not sent.", "action_order", simple("lost-not-sent", (x) => { prepared(x); send(x); lost(x, 1); x.ev("action_not_sent", { command: "/a", visit: 1 }); }), 10);
  no("prepared-at-end", "The run ends with an action that was neither sent nor cancelled.", "open_action_at_end", simple("prepared-end", (x) => { prepared(x); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); }), 8);
  const paid = (x) => x.command("/one", "infer", asking(), undefined, null, { reserved: { spend: { USD: "1" } } });
  no("lost-charge-at-end", "The run ends while a paid call has no answer, and nobody says that it may have cost something.", "open_command_at_end", simple("lost-at-end", (x) => { paid(x); x.ev("run_failed", { fault: "made_up", command: "/one", detail: null }); }), 7);
  ok("possible-charge-at-end", "The same with the possible charge written down.", simple("possible-at-end", (x) => { paid(x); x.ev("charge_possible", { command: "/one", attempt: 1, reserved: { spend: { USD: "1" } } }); x.ev("run_failed", { fault: "made_up", command: "/one", detail: null }); }), { state: "failed", unknown_costs: 1 });
  no("infer-after-stop", "A model is called after the run was asked to stop.", "send_after_stop", simple("infer-stop", (x) => { x.ev("cancel_requested", { by: "person" }); paid(x); }), 7);
  no("work-while-waiting", "A step begins while the run waits.", "run_order", simple("work-waiting", (x) => { x.open("/ask", "answer", "Bir?"); x.pause(["/ask"]); x.command("/clock", "clock", {}, null); }), 9);
  ok("old-name-inside", "The program's own text holds the name of the old export format.", new Run({ name: "old-name", mode: "dry_run", source: packaged(TEXT.replace("Accounting agrees", "mandate/journal-export/0.1")) }), { state: "accepted" });

  const last = (name, why, reason, r) => no(name, why, reason, r, r.events.length);
  no("evidence-after-send", "An action names a check that is recorded only after the send.", "evidence_missing", (() => {
    const x = simple("late-evidence", (y) => y.prove("/c", "amount", "static", true));
    const { event } = x.events.pop();
    prepared(x, { evidence: [event.data.evidence] });
    send(x);
    receipt(x, 1);
    x.now += 1000;
    x.ev("evidence_recorded", event.data);
    return x;
  })(), 6);
  const possible = (x) => { paid(x); x.ev("charge_possible", { command: "/one", attempt: 1, reserved: { spend: { USD: "1" } } }); };
  last("answer-after-possible-charge", "An attempt that was given up gets an answer with a second cost.", "command_order", simple("answer-after-lost", (x) => { possible(x); x.ev("command_completed", { command: "/one", attempt: 1, outcome: "succeeded", fault: null, result: x.slot("result", {}), cost: SMALL }); }));
  ok("dry-run-calls-model", "A dry run reads a file and calls a model; only a write is forbidden.", simple("dry-model", (x) => { x.command("/read", "file", { file: "F-1.xml" }, { rows: 1 }); x.command("/one", "infer", asking(), {}, SMALL, { reserved: { spend: { USD: "1" } } }); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); }, { mode: "dry_run" }), { state: "succeeded" });
  unread("note-with-odd-slot", "An object in a note has the three members of a slot and is none.", "shape", simple("odd-slot", (x) => x.ev("x_note", { deep: [{ commit: "a", of: "b", class: "c" }] })));
  no("note-payload-missing", "A payload that only a note cites is absent.", "payload_missing", simple("note-payload", (x) => { const slot = x.slot("detail", "made-up"); x.ev("x_note", { deep: [{ slot }] }); x.payloads.delete(slot.commit); }), 6);
  ok("approved-twice", "A package approved as live and then also as supervised runs as live.", (() => { const x = new Run({ name: "approved-twice" }); x.approvePackage(); x.mode = "supervised"; x.approvePackage(); x.start({ skipApproval: true }); return x; })(), { state: "running", decisions: 2 });
  last("reconcile-after-unsent-visit", "A visit began after the question. It was not sent, and the answer still covers only what was asked.", "decision_mismatch", simple("reconcile-unsent", (x) => { prepared(x); send(x); x.open("/a/reconcile@1", "reconcile", "Gönderim yapıldı mı?", { action: "/a" }); send(x, 2); x.ev("action_not_sent", { command: "/a", visit: 2 }); x.ev("run_attention_required", { reason: "open_actions", actions: ["/a"], detail: null }); x.show(); reconciled(x, "not_applied", x.decide("/a/reconcile@1", "reconcile", "rs256", { answer: "not_applied" })); }));

  const k = operation("k");
  const other = { owner_run: `run_${seed("owner run").toString("hex").slice(0, 32)}`, owner_event: tagged(seed("owner event")) };
  const claimed = (x, command = "/a", type = "operation_claimed", more = {}) => { const params = x.slot("params", {}); x.ev(type, { command, operation: k, params, ...more }); return params; };
  const keyedSend = (x, params) => { prepared(x, { operation: k, params }); send(x); };
  last("claimed-after-reuse", "The journal says that the payment was made, and then claims it.", "claim_order", simple("reuse-claim", (x) => { x.ev("operation_reused", { command: "/a", operation: k, ...other, receipt: x.slot("receipt", {}) }); claimed(x); }));
  last("taken-over-after-conflict", "The key belongs to other parameters, and then it is taken over.", "claim_order", simple("conflict-claim", (x) => { x.ev("operation_conflict", { command: "/a", operation: k, ...other }); claimed(x, "/a", "operation_taken_over", { ...other, reason: "owner_cancelled" }); }));
  last("sent-after-reuse", "Another command calls the operation done, and its owner sends it afterwards.", "claim_order", simple("reuse-send", (x) => { const params = claimed(x); x.ev("operation_reused", { command: "/b", operation: k, ...other, receipt: x.slot("receipt", {}) }); keyedSend(x, params); }));
  ok("conflict-with-own-run", "Two rows have one key and other values. The first is sent, the second is not.", simple("own-conflict", (x) => { const params = claimed(x); x.ev("operation_conflict", { command: "/b", operation: k, owner_run: x.run, owner_event: x.events.at(-1).hash }); keyedSend(x, params); }), { state: "running" });
  ok("claimed-after-held", "An operation is held while its owner runs, and claimed later.", simple("held-claim", (x) => { x.ev("operation_held", { command: "/a", operation: k, ...other, reason: "owner_active" }); keyedSend(x, claimed(x, "/a", "operation_taken_over", { ...other, reason: "owner_cancelled" })); }), { state: "running" });
  ok("reused-without-receipt", "The owner was settled by a person, so there is no receipt to name.", simple("reuse-bare", (x) => x.ev("operation_reused", { command: "/a", operation: k, ...other, receipt: null })), { state: "running" });

  no("budget-asked-of-other-role", "Another role than the owner raises the limits that the owner approved.", "wait_order", hardRun("budget-role", { budgetRole: "accounting" }));
  last("role-not-in-program", "A question goes to a role that the program does not have.", "wait_order", simple("ghost", (x) => { prepared(x); x.open("/a/authorize", "approve", "Gönderilsin mi?", { action: "/a", role: "ghost" }); }));
  last("sent-against-answer", "A person signs that the send was applied, the adapter says not applied, and it is sent again.", "resend_forbidden", simple("against-answer", (x) => { prepared(x, { retry: "reconcilable" }); send(x); lost(x, 1); settle(x, 1, "applied"); x.ev("action_reconciled", { command: "/a", answer: "not_applied", source: "adapter", decision: null, receipt: null }); x.ev("run_running"); send(x, 2); }));
  const ignored = (name, end) => simple(name, (x) => { prepared(x); x.open("/v/person", "approve", "Uygun mu?", { about: x.about("/v", "Seen", "seen") }); x.pause(["/v/person"]); x.decide("/v/person", "decline", "rs256"); x.ev("run_running"); end(x); });
  last("declined-criterion-and-sent", "A person declines a criterion, no evidence says so, and an action is sent.", "evidence_missing", ignored("ignored-send", (x) => send(x)));
  last("declined-criterion-and-success", "The same, and the run ends as succeeded.", "evidence_missing", ignored("ignored-end", (x) => { x.ev("action_cancelled", { command: "/a" }); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); }));
  ok("unused-decision", "A signed answer that no event uses is counted.", ignored("unused", (x) => { x.ev("action_cancelled", { command: "/a" }); x.ev("run_failed", { fault: "made_up", command: null, detail: null }); }), { state: "failed", unused_decisions: 1 });

  const raw = (x, extra = {}) => x.ev("action_prepared", { command: "/a", operation: null, effect: "ledger.write", adapter: ADAPTER, irreversible: false, retry: "idempotent", params: x.slot("params", {}), files: [], evidence: [], ...extra });
  const allow = (x, extra = {}) => x.ev("action_authorized", { command: "/a", by: "policy", decision: null, expires: time(x.now + 900000), ...extra });
  const packageDecision = (x) => x.decisions[0].id;
  const succeed = (x) => x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] });
  const fails = (name, why, reason, steps, options) => last(name, why, reason, simple(name, steps, options));

  const dryly = { mode: "dry_run" };
  const answered = (x, cost = SMALL) => x.command("/one", "infer", asking(), {}, cost, { reserved: { spend: { USD: "1" } } });
  const priced = (name, tariffs, steps) => { const x = new Run({ name, ...dryly }); x.start({ tariffs }); steps(x); return x; };
  ok("egress-approved", "A dry run may ask a model that is elsewhere: the approval stands in its journal, and data leaves on it.", simple("egress", (x) => { x.letOut(); answered(x); succeed(x); }, dryly), { state: "succeeded", decisions: 1, notes: 0 });
  ok("egress-on-used-approval", "Data leaves on the approval that started the run, then on a newer one, then on the first again.", simple("egress-again", (x) => { const { card, decision } = x.events[1].event.data; const first = () => x.ev("egress_approved", { decision, mode: "live", card, origin: ORIGIN }); first(); x.letOut(); first(); }), { state: "running", decisions: 2 });
  ok("egress-before-start", "A supervised run names the approval that covers data leaving before that of its package.", (() => { const x = new Run({ name: "egress-first", mode: "supervised" }); const { card, decision, origin } = x.letOut().data; x.ev("package_approved", { decision, mode: "live", card, origin }); x.start({ skipApproval: true }); return x; })(), { state: "running", decisions: 1 });
  ok("egress-by-supervised-approval", "In a mode that writes nothing an approval of any mode covers data leaving.", simple("egress-supervised", (x) => x.letOut({ signedMode: "supervised" }), dryly), { state: "running" });
  fails("egress-below-mode", "Data of a live run leaves on an approval of supervised runs.", "egress_not_approved", (x) => x.letOut({ signedMode: "supervised" }));
  fails("egress-for-other-mode", "The event names another mode than the person signed.", "terms_mismatch", (x) => x.letOut({ mode: "supervised" }), dryly);
  fails("egress-for-other-binding", "Data leaves on the approval of another binding.", "wrong_binding", (x) => x.letOut({ fields: { binding: tagged(seed("other binding")) } }), dryly);
  fails("egress-after-approval-ended", "Data leaves on an approval whose time is over.", "expired", (x) => x.letOut({ fields: { expires: time(x.now + 60000) }, event: { wait: 61000 } }), dryly);
  fails("egress-on-hidden-card", "The card left out a field that the person may not see.", "not_visible_to_role", (x) => { const e = x.letOut; x.card = (text) => Run.prototype.card.call(x, text, 1); e.call(x); }, dryly);
  last("egress-is-no-package-approval", "A supervised run starts on the event that lets data leave alone.", "package_not_approved", (() => { const x = new Run({ name: "egress-only", mode: "supervised" }); x.letOut(); x.start({ skipApproval: true }); return x; })());
  fails("egress-while-waiting", "Data leaves while the run waits.", "run_order", (x) => { x.open("/ask", "answer", "Bir?"); x.pause(["/ask"]); x.letOut(); }, dryly);
  no("egress-decision-missing", "The approval on which data left is not in the file.", "decision_missing", changed(simple("egress-dropped", (x) => x.letOut(), dryly), (l) => l.filter((x) => x.line !== "decision")), 5);

  ok("cost-in-other-band", "The same tokens cost less in the second band of the day.", simple("cost-band", (x) => { x.now = Date.parse("2026-12-01T16:29:59.000Z"); answered(x, bill("0.0003", { input: 100, output: 20 })); }, dryly), { state: "running", unknown_costs: 0, unchecked_costs: 0 });
  ok("cost-over-two-bands", "The call is sent in the last second of the first band and answered in the second band. It costs what the first says.", simple("cost-bands", (x) => { x.now = Date.parse("2026-12-01T16:29:58.000Z"); answered(x); }, dryly), { state: "running" });
  ok("late-cost-in-band-of-call", "The cost becomes known an hour later, in the second band. It is that of the band in which the call was sent.", simple("late-band", (x) => { x.now = Date.parse("2026-12-01T16:00:00.000Z"); possible(x); x.ev("charge_settled", { command: "/one", attempt: 1, cost: SMALL }, { wait: 3600000 }); }, dryly), { state: "running", unknown_costs: 0 });
  ok("cost-of-every-kind", "One token of each kind: 22.05 millionths are 23.", simple("cost-kinds", (x) => answered(x, bill("0.000023", { cache_read: 1, cache_write: 1, input: 1, output: 1 })), dryly), { state: "running" });
  ok("cost-of-withheld-request", "The request is withheld, so the amount cannot be computed again and only the sum of the tokens is checked.", (() => { const x = simple("cost-withheld", (y) => answered(y, bill("9", { input: 100 })), dryly); x.payloads.forEach((p) => { if (p.of === "request") x.wipe(p.commit, "withheld"); }); return x; })(), { state: "running", payloads_withheld: 1, unknown_costs: 0, unchecked_costs: 1 });
  const costs = (name, why, cost, tariffs = [TARIFF]) => last(name, why, "cost_mismatch", priced(name, tariffs, (x) => answered(x, cost)));
  costs("cost-without-kinds", "The cost of a call does not say which kinds of tokens it is made of.", { spend: { USD: "0.0006" }, tokens: 120 });
  costs("cost-of-other-sum", "The tokens are not the sum of their kinds.", { ...SMALL, tokens: 121 });
  costs("cost-without-sum", "The kinds are there and their sum is not.", { by_kind: SMALL.by_kind, spend: SMALL.spend });
  costs("cost-of-other-amount", "The amount is one millionth too low.", { ...SMALL, spend: { USD: "0.000599" } });
  costs("cost-of-other-band", "The amount is that of another part of the day.", { ...SMALL, spend: { USD: "0.0003" } });
  costs("cost-finer-than-millionths", "The amount is not rounded up to a millionth.", bill("0.00002205", { cache_read: 1, cache_write: 1, input: 1, output: 1 }));
  costs("cost-without-spend", "The model has a tariff and the cost names no amount.", bill(null, { input: 100, output: 20 }));
  costs("cost-in-other-currency", "The amount is in another currency than the tariff.", { ...SMALL, spend: { EUR: "0.0006" } });
  costs("cost-in-two-currencies", "The amount of the tariff has another one beside it.", { ...SMALL, spend: { EUR: "0.0006", USD: "0.0006" } });
  costs("cost-of-other-model", "The only tariff is that of another model.", SMALL, [{ ...TARIFF, model: "another-model" }]);
  costs("cost-of-other-provider", "The only tariff is that of another provider.", SMALL, [{ ...TARIFF, provider: "another" }]);
  costs("cost-by-two-tariffs", "Two tariffs price one model.", SMALL, [TARIFF, { ...TARIFF, currency: "EUR" }]);
  costs("cost-without-tariff", "A run calls a model and no tariff was recorded, although its limit is in money.", bill(null, { input: 100, output: 20 }), []);
  last("cost-by-late-tariff", "The tariff is recorded only after the model was asked.", "cost_mismatch", priced("cost-late-tariff", [], (x) => { paid(x); x.ev("tariff_recorded", { tariff: x.slot("tariff", TARIFF, null, "public") }); x.ev("command_completed", { command: "/one", attempt: 1, outcome: "succeeded", fault: null, result: x.slot("result", {}), cost: SMALL }); }));
  costs("cost-in-currency-of-no-limit", "The tariff and the amount are in euros and the limit is in dollars.", { ...SMALL, spend: { EUR: "0.0006" } }, [{ ...TARIFF, currency: "EUR" }]);
  no("cost-withheld-without-spend", "The request is withheld, and the cost names no amount.", "cost_mismatch", (() => { const x = simple("withheld-bare", (y) => answered(y, bill(null, { input: 100 })), dryly); x.payloads.forEach((p) => { if (p.of === "request") x.wipe(p.commit, "withheld"); }); return x; })(), 6);
  no("cost-withheld-without-tariff", "The request is withheld, and no tariff was recorded.", "cost_mismatch", (() => { const x = priced("withheld-untariffed", [], (y) => answered(y)); x.payloads.forEach((p) => { if (p.of === "request") x.wipe(p.commit, "withheld"); }); return x; })(), 5);
  const oddly = (name, why, request) => fails(name, why, "payload_mismatch", (x) => x.command("/one", "infer", request, undefined, null, { reserved: { spend: { USD: "1" } } }), dryly);
  oddly("request-without-model", "A model is asked and the request does not say which one.", (({ provider, model, ...rest }) => rest)(asking()));
  oddly("request-of-nothing", "A model is asked and its request is null.", null);
  oddly("request-with-more", "The request of a model has a member that the page does not name.", asking("made-up", { price: "0" }));
  oddly("request-of-empty-model", "The request of a model names it with an empty text.", asking("made-up", { model: "" }));
  fails("spend-of-a-read", "A step that asks no model says that it cost money.", "cost_mismatch", (x) => x.command("/read", "file", { file: "F-1.xml" }, { rows: 1 }, { spend: { USD: "0.0006" } }));
  fails("tokens-of-a-read", "A step that asks no model says that it used tokens.", "cost_mismatch", (x) => x.command("/read", "adapter", { ...asking() }, { rows: 1 }, { tokens: 120 }));
  fails("cost-of-a-read-by-kind", "A step that asks no model has a cost by kinds of tokens.", "cost_mismatch", (x) => x.command("/read", "file", { file: "F-1.xml" }, { rows: 1 }, { by_kind: SMALL.by_kind, tokens: 120 }));
  fails("late-cost-of-other-amount", "A cost that became known later is not that of its tokens.", "cost_mismatch", (x) => { possible(x); x.ev("charge_settled", { command: "/one", attempt: 1, cost: { ...SMALL, spend: { USD: "0.4" } } }); });
  no("tariff-of-other-form", "The value under a tariff is no tariff.", "payload_mismatch", priced("tariff-form", [{ model: "made-up", usd_per_mtok: "3" }], () => {}), 2);
  no("tariff-with-gap", "The bands of a tariff leave out a part of the day.", "payload_mismatch", priced("tariff-gap", [{ ...TARIFF, bands: [TARIFF.bands[1]] }], () => {}), 2);
  no("tariff-with-overlap", "Two bands of a tariff hold the same minutes, the first for nothing.", "payload_mismatch", priced("tariff-overlap", [{ ...TARIFF, bands: [{ from: 0, to: 1440, input: "0", output: "0", cache_read: "0", cache_write: "0" }, { ...TARIFF.bands[0], to: 1440 }] }], () => {}), 2);
  no("tariff-out-of-range", "A price has more digits than a decimal can have.", "payload_mismatch", priced("tariff-range", [{ ...TARIFF, bands: [{ ...TARIFF.bands[0], input: "9".repeat(45) }] }], () => {}), 2);
  no("manifest-of-other-form", "The value under a manifest does not say where the paths stand.", "payload_mismatch", changed(simple("manifest-form", () => {}, dryly), (l) => { const p = l.find((x) => x.of === "manifest"); p.value = { invoices: "C:/made-up/invoices" }; const e = l.find((x) => x.line === "event").event.data.manifest; const old = p.commit; p.commit = commitTo("manifest", p.salt, p.value); e.commit = p.commit; rehash(l, 1); chained(l); const at = l.findIndex((x) => x.line === "payload"); l.push(...l.splice(at).sort((a, b) => (a.commit < b.commit ? -1 : 1))); if (old === p.commit) throw new Error("the same commitment"); }), 1);

  const placed = (name, why, paths) => no(name, why, "payload_mismatch", new Run({ name, ...dryly, paths }), 1);
  placed("manifest-without-a-name", "The manifest does not say where the output of the program is.", { invoices: "C:/made-up/invoices" });
  placed("manifest-with-more", "The manifest names a place that the program does not have.", { invoices: "C:/made-up/invoices", reports: "C:/made-up/reports", archive: "C:/made-up/archive" });
  placed("manifest-names-a-role", "The manifest names a role of the program beside its input and its output.", { invoices: "C:/made-up/invoices", reports: "C:/made-up/reports", owner: "C:/made-up/owner" });
  no("tariff-of-no-day", "A tariff was read on a day that does not exist.", "payload_mismatch", priced("tariff-day", [{ ...TARIFF, as_of: "2026-02-30T00:00:00.000Z" }], () => {}), 2);
  no("tariff-of-year-zero", "A tariff was read in the year 0000, which no document can name.", "payload_mismatch", priced("tariff-year", [{ ...TARIFF, as_of: "0000-01-01T00:00:00.000Z" }], () => {}), 2);
  no("odd-request-and-forged-evidence", "Two faults: the request of a model is null, and a record of evidence was not signed by the ledger. The payloads are checked first.", "payload_mismatch", changed(simple("two-faults", (x) => { x.command("/one", "infer", null, undefined, null, { reserved: { spend: { USD: "1" } } }); x.prove("/c", "amount", "static", true); }, dryly), (l) => { l.find((x) => x.line === "evidence").sig = b64(strangeKey.sign(Buffer.from("made-up"))); }), 5);

  const checked = (name, answer, end, options) => simple(name, (x) => { x.open("/sample", "answer", "Bu satırlar doğru mu?", { role: "owner", sample: true }); x.pause(["/sample"]); x.decide("/sample", "answer", "es256", answer); x.ev("run_running"); end(x); }, options);
  const written = (x) => { prepared(x); send(x); };
  const hide = (x, of) => { x.payloads.forEach((p) => { if (p.of === of) x.wipe(p.commit, "withheld"); }); return x; };
  ok("sample-accepted", "The owner says that the rows are right. Then the run writes.", checked("sample-yes", true, written), { state: "running" });
  ok("sample-refused", "The owner says that the rows are wrong. The run writes nothing and fails.", checked("sample-no", false, (x) => x.ev("run_failed", { fault: "sample_refused", command: "/sample", detail: null })), { state: "failed" });
  last("sample-refused-and-written", "The owner says that the rows are wrong, and the run writes.", "sample_refused", checked("sample-no-write", false, written));
  last("sample-refused-and-succeeded", "The owner says that the rows are wrong, and the run ends as succeeded.", "sample_refused", checked("sample-no-end", false, succeed, dryly));
  ok("sample-answer-withheld", "The same with the answer withheld: a reader cannot tell.", hide(checked("sample-hidden", false, succeed, dryly), "decision_payload"), { state: "succeeded", payloads_withheld: 1 });
  ok("sample-request-withheld", "The same with the question withheld: a reader cannot tell it from one of the program.", hide(checked("sample-asked", false, succeed, dryly), "request"), { state: "succeeded", payloads_withheld: 1 });
  last("sample-answered-in-words", "The owner answers the check of the rows with a text and not with true or false, and the run writes.", "sample_refused", checked("sample-words", "no", written));
  fails("sample-open-and-written", "The run writes while the check of the rows has no answer.", "sample_refused", (x) => { x.open("/sample", "answer", "Bu satırlar doğru mu?", { role: "owner", sample: true }); written(x); });
  fails("sample-expired-and-succeeded", "Nobody answers the check of the rows in time, and the run ends as succeeded.", "sample_refused", (x) => { x.open("/sample", "answer", "Bu satırlar doğru mu?", { role: "owner", minutes: 5, sample: true }); x.pause(["/sample"]); x.ev("wait_expired", { command: "/sample" }, { wait: 6 * 60000 }); x.ev("run_running"); succeed(x); }, dryly);
  fails("sample-of-other-role", "The check of the rows is put to another role than the owner.", "wait_order", (x) => x.open("/sample", "answer", "Bu satırlar doğru mu?", { sample: true }));
  fails("sample-asked-twice", "The check of the rows is opened a second time.", "wait_order", (x) => ["/sample", "/sample2"].forEach((at) => x.open(at, "answer", "Bu satırlar doğru mu?", { role: "owner", sample: true })));
  ok("question-answered-no", "A question of the program is answered with false, and the run goes on.", simple("question-no", (x) => { x.open("/ask", "answer", "Yine de yazılsın mı?"); x.pause(["/ask"]); x.decide("/ask", "answer", "ed25519", false); x.ev("run_running"); written(x); }), { state: "running" });

  const few = (asks) => ({ limits: { asks, seconds: 1800, spend: { USD: "2" }, tokens: 200000 } });
  const asksAll = (x) => { prepared(x); x.open("/ask", "answer", "Bir?"); x.open("/v/person", "approve", "Uygun mu?", { about: x.about("/v", "Seen", "seen") }); x.open("/budget", "budget", "Sınır artsın mı?", { role: "owner" }); x.open("/sample", "answer", "Bu satırlar doğru mu?", { role: "owner", sample: true }); x.open("/a/authorize", "approve", "Gönderilsin mi?", { action: "/a" }); };
  ok("asks-used-up", "Three questions count against three: the check of the rows and the permission to write do not.", simple("asks-three", asksAll, few(3)), { state: "running" });
  fails("asks-over-limit", "The program asks a second question and may ask one.", "limits_mismatch", (x) => { x.open("/ask", "answer", "Bir?"); x.open("/ask2", "answer", "İki?"); }, few(1));
  fails("asks-over-limit-by-criterion", "The question about a criterion is one more than the run may ask.", "limits_mismatch", (x) => { x.open("/ask", "answer", "Bir?"); x.open("/v/person", "approve", "Uygun mu?", { about: x.about("/v", "Seen", "seen") }); }, few(1));
  fails("asks-over-limit-by-budget", "The question about the budget is one more than the run may ask.", "limits_mismatch", (x) => { x.open("/ask", "answer", "Bir?"); x.open("/budget", "budget", "Sınır artsın mı?", { role: "owner" }); }, few(1));
  ok("asks-withheld", "What was asked is withheld, so a question of the program cannot be told from the check of the rows and is not counted.", hide(simple("asks-hidden", (x) => { x.open("/ask", "answer", "Bir?"); x.open("/ask2", "answer", "İki?"); }, few(1)), "request"), { state: "running", payloads_withheld: 2 });

  const holds = (x, command, reserved, attempt = 1) => x.command(command, "infer", asking(), undefined, null, { attempt, reserved });
  ok("reserved-up-to-limit", "A throttled call holds nothing. What a call cost, what a lost one may have cost and what is held for the next make the limit.", simple("reserved-all", (x) => { holds(x, "/one", { spend: { USD: "2" } }); x.ev("command_throttled", { command: "/one", attempt: 1 }); holds(x, "/one", { spend: { USD: "0.9994" } }, 2); x.ev("charge_possible", { command: "/one", attempt: 2, reserved: { spend: { USD: "0.9994" } } }); x.command("/two", "infer", asking(), {}, SMALL, { reserved: { spend: { USD: "1" } } }); holds(x, "/three", { spend: { USD: "1" } }); }, dryly), { state: "running" });
  fails("reserved-over-limit", "One call holds more money than the run may spend.", "limits_mismatch", (x) => holds(x, "/one", { spend: { USD: "2.000001" } }), dryly);
  fails("reserved-tokens-over-limit", "One call holds more tokens than the run may use.", "limits_mismatch", (x) => holds(x, "/one", { tokens: 200001 }), dryly);
  fails("reserved-over-rest", "The call before has cost a part of the limit, and the next holds all of it.", "limits_mismatch", (x) => { answered(x); holds(x, "/two", { spend: { USD: "2" } }); }, dryly);
  fails("reserved-after-possible-charge", "A lost call may have cost a part of the limit, and the next holds all of it.", "limits_mismatch", (x) => { possible(x); holds(x, "/two", { spend: { USD: "1.000001" } }); }, dryly);
  fails("reserved-beside-open-call", "Two calls at the same time hold more than the limit.", "limits_mismatch", (x) => { paid(x); holds(x, "/two", { spend: { USD: "1.000001" } }); }, dryly);

  const timed = { limits: { asks: 5, seconds: 60, spend: { USD: "2" }, tokens: 200000 } };
  const silent = (x, ms) => x.ev("violation", { command: null, code: "made_up", detail: null }, { wait: ms });
  const read = (x) => x.ev("command_dispatched", { command: "/read", attempt: 1, kind: "file", request: x.slot("request", { file: "F-1.xml" }), reserved: {} });
  ok("called-before-time-used-up", "A step begins one second before the time is used up and ends after it.", simple("time-left", (x) => { silent(x, 58000); read(x); x.ev("command_completed", { command: "/read", attempt: 1, outcome: "succeeded", fault: null, result: x.slot("result", {}), cost: {} }, { wait: 5000 }); }, timed), { state: "running" });
  fails("called-after-time-used-up", "A step begins when the time of the run is used up.", "limits_mismatch", (x) => { silent(x, 59000); read(x); }, timed);
  fails("prepared-after-time-used-up", "A write is prepared when the time of the run is used up.", "limits_mismatch", (x) => { silent(x, 59000); raw(x); }, timed);

  fails("accepted-twice", "A run is accepted a second time.", "run_order", (x) => x.ev("run_accepted", { ...copy(x.events[0].event.data), input: x.slot("input", null) }));
  last("no-worker", "A run is running and no worker owns it.", "lease_order", (() => { const x = new Run({ name: "no-worker" }); x.approvePackage(); x.ev("run_running"); return x; })());
  ok("live-covers-supervised", "A package that was approved as live runs as supervised.", (() => { const x = new Run({ name: "live-covers", mode: "supervised" }); x.mode = "live"; x.approvePackage(); x.mode = "supervised"; x.start({ skipApproval: true }); return x; })(), { state: "running" });
  fails("waits-for-other", "The run says that it waits for a question that nobody opened.", "wait_order", (x) => { x.open("/ask", "answer", "Bir?"); x.ev("run_waiting", { waits: ["/ask", "/other"] }); });
  fails("attention-for-other", "The run needs attention for an action that was never sent.", "action_order", (x) => { raw(x); x.ev("run_attention_required", { reason: "open_actions", actions: ["/a"], detail: null }); });
  ok("open-read-at-end", "A run fails while a call without a reservation has no answer.", simple("open-read", (x) => { x.command("/read", "file", { file: "F-1.xml" }); x.ev("run_failed", { fault: "made_up", command: "/read", detail: null }); }), { state: "failed" });
  fails("open-read-at-success", "The same, and the run ends as succeeded.", "open_command_at_end", (x) => { x.command("/read", "file", { file: "F-1.xml" }); succeed(x); });
  fails("open-map-at-success", "A run succeeds before a map has ended.", "open_command_at_end", (x) => { x.ev("map_started", { command: "/map", items: 1, parallel: 1 }); succeed(x); });
  fails("fence-again", "A second worker takes the run under the same number.", "lease_order", (x) => x.ev("lease_acquired", { fence: 1, reason: "takeover" }));
  fails("revoked-twice", "A lease is revoked twice.", "lease_order", (x) => { for (let i = 0; i < 2; i += 1) x.ev("lease_revoked", { fence: 1, reason: "halt" }); });
  fails("revoked-other-lease", "A lease is revoked that nobody holds.", "lease_order", (x) => x.ev("lease_revoked", { fence: 2, reason: "halt" }));
  fails("attempt-skipped", "The first attempt of a command is called the second.", "command_order", (x) => x.command("/read", "file", { file: "F-1.xml" }, undefined, null, { attempt: 2 }));
  fails("called-after-answer", "A command that has its answer is sent again.", "command_order", (x) => { x.command("/read", "file", { file: "F-1.xml" }, { rows: 1 }); x.command("/read", "file", { file: "F-1.xml" }, undefined, null, { attempt: 2 }); });
  ok("read-again", "A read without an answer had no reservation and is made again.", simple("read-again", (x) => { x.command("/read", "file", { file: "F-1.xml" }); x.command("/read", "file", { file: "F-1.xml" }, { rows: 1 }, {}, { attempt: 2 }); }), { state: "running" });
  fails("answer-of-other-attempt", "An answer names an attempt that was not made.", "command_order", (x) => { paid(x); x.ev("command_completed", { command: "/one", attempt: 2, outcome: "succeeded", fault: null, result: x.slot("result", 1), cost: SMALL }); });
  fails("success-without-result", "A command succeeds and gives no result.", "command_order", (x) => { paid(x); x.ev("command_completed", { command: "/one", attempt: 1, outcome: "succeeded", fault: null, result: null, cost: SMALL }); });
  fails("success-with-fault", "A command succeeds and names a fault.", "command_order", (x) => { paid(x); x.ev("command_completed", { command: "/one", attempt: 1, outcome: "succeeded", fault: "made_up", result: x.slot("result", 1), cost: SMALL }); });
  fails("failure-without-fault", "A command fails and does not say with which fault.", "command_order", (x) => { paid(x); x.ev("command_completed", { command: "/one", attempt: 1, outcome: "failed", fault: null, result: null, cost: SMALL }); });
  fails("throttled-twice", "One attempt is throttled twice.", "command_order", (x) => { paid(x); for (let i = 0; i < 2; i += 1) x.ev("command_throttled", { command: "/one", attempt: 1 }); });
  fails("throttled-other-attempt", "An attempt is throttled that was not made.", "command_order", (x) => { paid(x); x.ev("command_throttled", { command: "/one", attempt: 2 }); });
  const mayCost = (x, attempt = 1, usd = "1") => x.ev("charge_possible", { command: "/one", attempt, reserved: { spend: { USD: usd } } });
  fails("charge-after-answer", "An attempt with an answer is given up.", "command_order", (x) => { paid(x); x.ev("command_completed", { command: "/one", attempt: 1, outcome: "succeeded", fault: null, result: x.slot("result", 1), cost: SMALL }); mayCost(x); });
  fails("charge-of-other-attempt", "An attempt is given up that was not made.", "command_order", (x) => { paid(x); mayCost(x, 2); });
  fails("charge-of-other-amount", "An attempt that is given up may have cost less than was kept for it.", "command_order", (x) => { paid(x); mayCost(x, 1, "0.5"); });
  fails("settled-twice", "One unknown cost is settled twice.", "command_order", (x) => { possible(x); for (let i = 0; i < 2; i += 1) x.ev("charge_settled", { command: "/one", attempt: 1, cost: SMALL }); });
  const map = (x, items = 1) => x.ev("map_started", { command: "/map", items, parallel: 1 });
  const mapped = (x, succeeded, failed) => x.ev("map_ended", { command: "/map", succeeded, failed });
  fails("map-started-twice", "A map starts twice.", "command_order", (x) => { map(x); map(x); });
  fails("map-ended-unstarted", "A map ends that did not start.", "command_order", (x) => mapped(x, 0, 0));
  fails("map-ended-twice", "A map ends twice.", "command_order", (x) => { map(x); mapped(x, 0, 0); mapped(x, 0, 0); });
  fails("map-of-too-many", "A map of one item gives two results.", "command_order", (x) => { map(x); mapped(x, 1, 1); });

  const asks = (x) => { x.open("/ask", "answer", "Bir?"); x.pause(["/ask"]); };
  const shut = (x) => x.ev("wait_closed", { command: "/ask", reason: "cancelled" });
  fails("asked-twice", "One question is opened twice.", "wait_order", (x) => { x.open("/ask", "answer", "Bir?"); x.open("/ask", "answer", "Bir?"); });
  fails("reconcile-of-nothing", "A person is asked about a send that was not made.", "wait_order", (x) => { raw(x); x.open("/a/reconcile@1", "reconcile", "Gönderim yapıldı mı?", { action: "/a" }); });
  fails("answer-about-action", "A question of the program names an action.", "wait_order", (x) => { raw(x); x.open("/ask", "answer", "Bir?", { action: "/a" }); });
  fails("approval-of-nothing", "A person is asked to approve neither an action nor a criterion.", "wait_order", (x) => x.open("/v", "approve", "Uygun mu?"));
  fails("card-after-answer", "A card is shown for a question that is answered.", "wait_order", (x) => { asks(x); x.decide("/ask", "answer", "ed25519", true); x.ev("card_shown", { command: "/ask", card: x.card("Bir?") }); });
  fails("answer-after-close", "An answer arrives for a question that is closed.", "wait_order", (x) => { asks(x); shut(x); x.decide("/ask", "answer", "ed25519", true); });
  fails("card-of-earlier-state", "The person signs the state of now and saw the card in an earlier one.", "shown_mismatch", (x) => { x.open("/ask", "answer", "Bir?"); x.show(); x.ev("run_waiting", { waits: ["/ask"] }); x.decide("/ask", "answer", "ed25519", true, { record: { revision: x.revision } }); });
  fails("expired-after-close", "A closed question expires.", "wait_order", (x) => { x.open("/ask", "answer", "Bir?", { minutes: 5 }); x.pause(["/ask"]); shut(x); x.ev("wait_expired", { command: "/ask" }, { wait: 6 * 60000 }); });
  fails("expired-without-deadline", "A question without a deadline expires.", "wait_order", (x) => { x.open("/ask", "answer", "Bir?", { minutes: null }); x.pause(["/ask"]); x.ev("wait_expired", { command: "/ask" }, { wait: DAY }); });
  fails("closed-twice", "A question is closed twice.", "wait_order", (x) => { asks(x); shut(x); shut(x); });
  no("limits-from-lower", "The raise starts from lower limits than the run had.", "limits_mismatch", (() => { const x = hardRun("limits-lower"); const l = x.lines(); const e = eventLine(l, "limits_raised"); e.event.data.from.tokens = 999; rehash(l, e.event.seq); return sealed(chained(l)); })());
  fails("static-with-decision", "A check that a program makes names a decision.", "decision_mismatch", (x) => x.prove("/c", "amount", "static", true, packageDecision(x)));

  fails("prepared-twice", "One action is prepared twice.", "action_order", (x) => { raw(x); raw(x); });
  fails("allowed-unprepared", "An action is authorized that nobody prepared.", "action_order", (x) => allow(x));
  fails("allowed-after-cancel", "A cancelled action is authorized.", "action_order", (x) => { raw(x); x.ev("action_cancelled", { command: "/a" }); allow(x); });
  fails("allowed-by-other-decision", "An authorization names a decision that no question received.", "authorization_missing", (x) => { raw(x); allow(x, { by: "person", decision: packageDecision(x), expires: null }); });
  fails("policy-with-decision", "A policy authorizes and names the decision of a person.", "authorization_missing", (x) => { raw(x); allow(x, { decision: packageDecision(x) }); });
  fails("policy-without-end", "A policy authorizes without an end.", "authorization_missing", (x) => { raw(x); allow(x, { expires: null }); });
  fails("sent-unprepared", "An action is sent that nobody prepared.", "action_order", (x) => send(x));
  fails("sent-after-receipt", "An action that has its receipt is sent again.", "action_order", (x) => { prepared(x); send(x); receipt(x, 1); send(x, 2); });
  fails("visit-skipped", "The first visit is called the second.", "action_order", (x) => { prepared(x); send(x, 2); });
  fails("declined-after-policy", "A policy authorizes, a person declines and the action is sent.", "action_declined", (x) => { prepared(x); x.open("/a/authorize", "approve", "Gönderilsin mi?", { action: "/a" }); x.pause(["/a/authorize"]); x.decide("/a/authorize", "decline", "rs256"); x.ev("run_running"); send(x); });
  fails("sent-unauthorized", "An action is sent that nobody authorized.", "authorization_missing", (x) => { raw(x); send(x); });
  fails("sent-without-lease", "An action is sent after the lease was revoked.", "lease_order", (x) => { prepared(x); x.ev("lease_revoked", { fence: 1, reason: "halt" }); send(x); });
  fails("receipt-of-other-visit", "A receipt names a visit that was not made.", "action_order", (x) => { prepared(x); send(x); receipt(x, 2); });
  fails("unsent-other-visit", "A visit that was not made is called not sent.", "action_order", (x) => { prepared(x); send(x); x.ev("action_not_sent", { command: "/a", visit: 2 }); });
  fails("refused-other-visit", "A refusal names a visit that was not made.", "action_order", (x) => { prepared(x); send(x); x.ev("action_rejected", { command: "/a", visit: 2, fault: "made_up", detail: null }); });
  fails("unknown-other-visit", "A visit that was not made has no answer.", "action_order", (x) => { prepared(x); send(x); lost(x, 2); });
  const found = (x, extra = {}) => x.ev("action_reconciled", { command: "/a", answer: "not_applied", source: "adapter", decision: null, receipt: null, ...extra });
  fails("found-without-visit", "An action that was not sent is settled.", "action_order", (x) => { raw(x); found(x); });
  fails("found-with-decision", "The answer of an adapter names a decision.", "decision_mismatch", (x) => { prepared(x); send(x); lost(x, 1); found(x, { decision: packageDecision(x) }); });
  const cancel = (x) => x.ev("action_cancelled", { command: "/a" });
  fails("cancelled-unprepared", "An action is cancelled that nobody prepared.", "action_order", (x) => cancel(x));
  fails("cancelled-twice", "An action is cancelled twice.", "action_order", (x) => { raw(x); cancel(x); cancel(x); });
  fails("cancelled-after-send", "An action is cancelled while a send has no answer.", "action_order", (x) => { prepared(x); send(x); cancel(x); });
  const would = (x) => x.ev("action_would_apply", { command: "/a" });
  const dry = { mode: "dry_run" };
  fails("would-apply-unprepared", "A dry run would apply an action that nobody prepared.", "action_order", (x) => would(x), dry);
  fails("would-apply-twice", "A dry run would apply one action twice.", "action_order", (x) => { raw(x); would(x); would(x); }, dry);
  fails("would-apply-declined", "A dry run would apply an action that a person declined.", "action_order", (x) => { raw(x); x.open("/a/authorize", "approve", "Gönderilsin mi?", { action: "/a" }); x.pause(["/a/authorize"]); x.decide("/a/authorize", "decline", "rs256"); x.ev("run_running"); would(x); }, dry);
  fails("would-apply-live", "A live run says only that it would apply.", "action_order", (x) => { raw(x); would(x); });
  const unsent = (x) => x.ev("action_not_sent", { command: "/a", visit: 1 });
  const refusal = (x) => x.ev("action_rejected", { command: "/a", visit: 1, fault: "made_up", detail: null });
  fails("prepared-after-cancel", "A cancelled action is prepared again.", "action_order", (x) => { raw(x); cancel(x); raw(x); });
  fails("allowed-after-receipt", "An action that has its receipt is authorized.", "action_order", (x) => { prepared(x); send(x); receipt(x, 1); allow(x); });
  fails("sent-after-cancel", "A cancelled action is sent.", "action_order", (x) => { prepared(x); cancel(x); send(x); });
  fails("sent-after-refusal", "An action that was refused is sent again.", "action_order", (x) => { prepared(x); send(x); refusal(x); send(x, 2); });
  fails("cancelled-after-receipt", "An action that has its receipt is cancelled.", "action_order", (x) => { prepared(x); send(x); receipt(x, 1); cancel(x); });
  fails("cancelled-after-refusal", "An action that was refused is cancelled.", "action_order", (x) => { prepared(x); send(x); refusal(x); cancel(x); });
  fails("receipt-unprepared", "A receipt names an action that nobody prepared.", "action_order", (x) => receipt(x, 1));
  fails("receipt-after-unsent", "A visit that was not sent has a receipt.", "action_order", (x) => { prepared(x); send(x); unsent(x); receipt(x, 1); });
  fails("found-after-receipt", "An action that has its receipt is settled again.", "action_order", (x) => { prepared(x); send(x); receipt(x, 1); found(x); });
  fails("would-apply-after-cancel", "A dry run would apply a cancelled action.", "action_order", (x) => { raw(x); cancel(x); would(x); }, dry);
  fails("cancelled-after-would-apply", "An action that a dry run would apply is cancelled.", "action_order", (x) => { raw(x); would(x); cancel(x); }, dry);
  const between = (name, why, steps) => ok(name, why, simple(name, (x) => { prepared(x); send(x); unsent(x); steps(x); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); }), { state: "succeeded" });
  between("cancelled-after-unsent", "An action whose send never left is cancelled.", cancel);
  between("sent-after-unsent", "An action whose send never left is sent again.", (x) => { send(x, 2); receipt(x, 2); });
  fails("held-by-itself", "The owner of an operation holds it.", "claim_order", (x) => { claimed(x); x.ev("operation_held", { command: "/a", operation: k, ...other, reason: "owner_active" }); });

  const gone = (name, why, reason, data, options = {}, wait = 31 * DAY) => {
    const x = dryRun(name, { retention: 30, ...options });
    x.ev("payload_erased", { commits: [inputOf(x)], reason: "retention", decision: null, card: null, origin: null, ...data(x) }, { wait });
    if (options.wipe !== false) x.wipe(inputOf(x));
    last(name, why, reason, x);
  };
  gone("erased-without-decision", "A payload is erased on request and nobody signed.", "erasure_unauthorized", (x) => ({ reason: "request", card: x.card("1 yük silinecek.") }));
  gone("erased-without-card", "A payload is erased on request without a card.", "erasure_unauthorized", (x) => {
    const card = x.card("1 yük silinecek.");
    const decision = x.sign({ kind: "erase", role: "owner", package: null, binding: null, subject: digest({ format: "mandate/erasure/1.0", commits: [inputOf(x)], ledger: x.ledger }) }, card, "es256");
    x.payloads.delete(card.text.commit);
    return { reason: "request", decision, origin: ORIGIN };
  });
  gone("retention-with-decision", "An erasure by retention names a decision.", "erasure_unauthorized", (x) => {
    const card = x.card("1 yük silinecek.");
    const decision = x.sign({ kind: "erase", role: "owner", package: null, binding: null, subject: digest({ format: "mandate/erasure/1.0", commits: [inputOf(x)], ledger: x.ledger }) }, card, "es256");
    x.payloads.delete(card.text.commit);
    return { decision };
  });
  gone("retention-with-card", "An erasure by retention names a card.", "erasure_unauthorized", (x) => ({ card: x.card("1 yük silinecek.") }));
  gone("retention-with-origin", "An erasure by retention names a page.", "erasure_unauthorized", () => ({ origin: ORIGIN }));
  gone("retention-without-days", "A run without a retention time erases by retention.", "erasure_unauthorized", () => ({}), { retention: null });
  fails("erased-before-end", "A payload is erased while the run works.", "run_order", (x) => { x.ev("payload_erased", { commits: [inputOf(x)], reason: "retention", decision: null, card: null, origin: null }); x.wipe(inputOf(x)); });
  no("erased-of-another", "The list of erased payloads names none of this run.", "erasure_mismatch", (() => { const x = dryRun("of-another", { retention: 30 }); x.ev("payload_erased", { commits: [tagged(seed("another run"))], reason: "retention", decision: null, card: null, origin: null }, { wait: 31 * DAY }); return x; })());
  last("erased-twice-by-one-decision", "One decision is used for two erasures.", "decision_reused", (() => { const x = fullRun("erased-twice"); x.erase([inputOf(x)]); x.ev("payload_erased", copy(x.events.at(-1).event.data)); return x; })());
  last("erased-own-card", "An erasure removes the card that it names itself.", "erasure_mismatch", (() => {
    const x = dryRun("own-card");
    const card = x.card("1 yük silinecek.");
    const commits = [inputOf(x), card.text.commit].sort();
    const decision = x.sign({ kind: "erase", role: "owner", package: null, binding: null, subject: digest({ format: "mandate/erasure/1.0", commits, ledger: x.ledger }) }, card, "es256");
    x.ev("payload_erased", { commits, reason: "request", decision, card, origin: ORIGIN });
    commits.forEach((c) => x.wipe(c));
    return x;
  })());

  const textual = (name, why, from, to) => unread(name, why, "not_canonical", Buffer.from(good.toString().replace(from, to)));
  textual("number-with-fraction", "A number has a fraction.", "\"attempt\":1,", "\"attempt\":1.5,");
  textual("half-character", "A text holds half of a character.", "F-1.xml", "\\ud800");
  const goodLines = good.toString().trimEnd().split("\n");
  const lined = (pick) => Buffer.from(`${goodLines.filter(pick).join("\n")}\n`);
  no("no-header", "The header is left out.", "line_order", lined((_, i) => i !== 0));
  no("two-headers", "The header stands twice.", "line_order", Buffer.from(`${goodLines[0]}\n${good}`));
  no("no-package", "The package is left out.", "line_order", lined((_, i) => i !== 1));
  unsupported("other-export-format", "An export of a later format.", "unsupported_format", changed(full, (l) => { l[0].format = "mandate/export/1.1"; }));
  no("seal-of-other-length", "The seal counts one line too few.", "seal_invalid", changed(full, () => {}, { claims: { lines: 40 } }));
  no("seal-of-other-ledger", "The seal names another ledger.", "seal_invalid", changed(full, () => {}, { claims: { ledger: OTHER_LEDGER } }));
  no("seal-of-other-run", "The seal names another run.", "seal_invalid", changed(full, () => {}, { claims: { run: `run_${"0".repeat(32)}` } }));
  no("event-of-other-ledger", "One event of another ledger.", "ledger_mismatch", changed(full, (l) => { eventLine(l, "run_running").event.ledger = OTHER_LEDGER; }), seqOf(full, "run_running"));
  no("begins-running", "A run begins as running.", "run_order", (() => { const x = new Run({ name: "begins-running" }); Object.assign(x, { events: [], anchors: [], payloads: new Map(), revision: 0 }); x.ev("run_running"); return x; })(), 1);
  no("anchors-out-of-order", "Two anchors change places.", "line_order", changed(full, (l) => { const i = l.findIndex((x) => x.line === "anchor"); [l[i], l[i + 1]] = [l[i + 1], l[i]]; }));
  const anchored = (name, why, reason, edit) => no(name, why, reason, changed(full, (l) => { const a = l.findLast((x) => x.line === "anchor"); edit(a.statement); a.sig = b64(ledgerKey.sign(framed(a.statement))); }));
  no("anchor-of-no-event", "An anchor stands for an event that the export does not have.", "anchor_unreferenced", changed(full, (l) => {
    const i = l.findLastIndex((x) => x.line === "anchor");
    const a = copy(l[i]);
    a.statement.seq += 1;
    a.sig = b64(ledgerKey.sign(framed(a.statement)));
    l.splice(i + 1, 0, a);
  }));
  anchored("anchor-under-other-key", "An anchor names a key that the reader does not trust.", "unknown_key", (s) => { s.key = tagged(sha(strangeKey.public)); });
  anchored("anchor-of-other-ledger", "An anchor names another ledger.", "anchor_mismatch", (s) => { s.ledger = OTHER_LEDGER; });
  anchored("anchor-of-other-run", "An anchor names another run.", "anchor_mismatch", (s) => { s.run = `run_${"0".repeat(32)}`; });
  anchored("anchor-of-other-time", "An anchor names another time than its event.", "anchor_mismatch", (s) => { s.at = time(T0); });
  for (const [kind, two] of [["decision", "decisions"], ["evidence", "evidence"]]) no(`${two}-out-of-order`, `Two ${two === "evidence" ? "evidence records" : two} change places.`, "line_order", changed(full, (l) => { const i = l.findIndex((x) => x.line === kind); [l[i], l[i + 1]] = [l[i + 1], l[i]]; }));
  no("payloads-out-of-order", "Two payloads change places.", "line_order", changed(full, (l) => { const i = l.findIndex((x) => x.line === "payload"); [l[i], l[i + 1]] = [l[i + 1], l[i]]; }));
  no("withheld-as-other-purpose", "A payload that was left out is called a card.", "payload_mismatch", changed(full, (l) => { Object.assign(pay(l), { state: "withheld", salt: null, value: null, of: "card" }); }));
  no("withheld-with-value", "A payload is called withheld and is there.", "shape", changed(full, (l) => { Object.assign(pay(l), { state: "withheld", salt: null }); }));
  no("withheld-with-bytes", "A file is called withheld and its bytes are there.", "shape", changed(full, (l) => { Object.assign(l.find((x) => x.data), { state: "withheld", salt: null, value: null }); }));
  no("value-with-bytes", "A payload that is no file has bytes.", "shape", changed(full, (l) => { pay(l).data = b64("made-up"); }));

  const evidenced = (name, why, reason, edit) => no(name, why, reason, simple(name, (x) => { x.prove("/c", "amount", "static", true); edit(x, x.evidence[0], x.events.at(-1)); }));
  evidenced("evidence-line-twice", "One evidence record stands twice.", "evidence_unreferenced", (x, line) => x.evidence.push(copy(line)));
  evidenced("evidence-named-twice", "Two events name one evidence record.", "evidence_mismatch", (x, line, e) => x.ev("evidence_recorded", copy(e.event.data)));
  for (const [name, why, edit] of [
    ["evidence-of-other-ledger", "An evidence record is of another ledger.", { ledger: OTHER_LEDGER }],
    ["evidence-of-other-run", "An evidence record is of another run.", { run: `run_${"0".repeat(32)}` }],
    ["evidence-of-other-package", "An evidence record is of another package.", { package: tagged(seed("another package")) }],
    ["evidence-of-later", "An evidence record is later than its event.", { at: time(T0 + DAY) }],
    ["evidence-of-other-command", "An evidence record and its event name two commands.", { command: "/other" }],
  ]) no(name, why, "evidence_mismatch", simple(name, (x) => {
    x.prove("/c", "amount", "static", true);
    const { event } = x.events.pop();
    const line = x.evidence[0];
    Object.assign(line.record, edit);
    line.id = digest(line.record);
    line.sig = b64(ledgerKey.sign(framed(line.record)));
    x.ev("evidence_recorded", { ...event.data, evidence: line.id });
  }));
  no("decision-line-twice", "One decision stands twice.", "line_order", (() => { const x = fullRun("decision-line-twice"); x.decisions.push(copy(x.decisions[0])); return x; })());
  no("other-binding", "The header names another binding than the run.", "package_mismatch", changed(full, (l) => { l[0].binding = tagged(seed("another binding")); }), 1);
  no("other-program", "The program in the file is not the one of its package.", "package_mismatch", changed(full, (l) => { l[1].program.version = "1.1"; }), 1);
  const twoFlows = copy(MAIN);
  twoFlows.program.defs.ZSecond = copy(twoFlows.program.defs.MatchInvoices);
  twoFlows.document.program = digest(twoFlows.program);
  twoFlows.package = digest(twoFlows.document);
  no("two-workflows", "The program has two workflows.", "workflow_mismatch", new Run({ name: "two-workflows", mode: "dry_run", source: twoFlows }), 1);
  no("other-workflow", "The run names a workflow that the program does not have.", "workflow_mismatch", new Run({ name: "other-workflow", mode: "dry_run", workflow: "MatchOthers" }), 1);

  unsupported("unknown-feature", "The run needs a feature this format only reserves.", "unsupported_feature", new Run({ name: "feature", features: ["journal.schedule"] }));
  unsupported("unknown-export-feature", "The export needs an unknown feature.", "unsupported_feature", changed(full, (l) => { l[0].features = ["export.made_up"]; }));
  const odd = dryRun("unknown-event");
  odd.ev("made_up", {});
  unsupported("unknown-event", "An event type that the format does not have.", "unknown_event", odd);
  unsupported("old-export", "An export of format 0.1.", "unsupported_format", Buffer.from("{\n  \"format\": \"mandate/journal-export/0.1\",\n  \"run\": \"r1\"\n}\n"));
  return list;
}

const oddKey = (entry, der) => [{ ...entry, key: tagged(sha(der)), public_key: b64(der) }];
const rsaPublic = (bits, e) => { const n = Buffer.alloc(bits / 8, 0xff); return spki(createPublicKey({ format: "jwk", key: { kty: "RSA", n: b64(n), e } })); };
const shortPoint = (der) => Buffer.concat([Buffer.from("3039301306072a8648ce3d020106082a8648ce3d030107032200", "hex"), Buffer.from([2 + (der.at(-1) & 1)]), der.subarray(-64, -32)]);
const ODD_KEYS = {
  trailing: oddKey(signers.es256.entry, Buffer.concat([signers.es256.public, Buffer.from([0])])),
  other_curve: oddKey(signers.es256.entry, Buffer.from("3076301006072a8648ce3d020106052b8104002203620004aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab73617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f", "hex")),
  compressed: oddKey(signers.es256.entry, shortPoint(signers.es256.public)),
  small_rsa: oddKey(signers.rs256.entry, rsaPublic(1024, "AQAB")),
  exponent_three: oddKey(signers.rs256.entry, rsaPublic(2048, "Aw")),
  wrong_protection: [{ ...signers.ed25519.entry, protection: "authenticator" }],
  wrong_page: [{ ...signers.ed25519.entry, rp_id: "localhost" }],
};

function decisionCases() {
  const list = [];
  const shown = { locale: "tr-TR", template: TEMPLATE, text: tagged(seed("card text")) };
  const base = { ledger: LEDGER, package: PACKAGE, binding: BINDING, run: `run_${seed("decision run").toString("hex").slice(0, 32)}`, revision: 3, command: "/write/authorize", subject: tagged(seed("wait event")), payload: null, expires: time(T0 + 3600000) };
  const context = { ...base, kinds: ["approve", "decline"], role: "accounting", shown, hidden: 0, holders: null, origin: ORIGIN, at: time(T0 + 60000) };
  const make = (signer, how = {}) => envelopeOf({ format: "mandate/decision/1.0", features: [], kind: "approve", terms: null, ...base, shown: copy(shown), member: signers[signer].entry.member, role: "accounting", key: signers[signer].entry.key, nonce: seed("decision nonce").toString("hex"), at: time(T0), ...how.record }, signers[signer], how);
  const put = (name, why, envelope, reason = null, ctx = {}, keys = "known") => list.push({ name, why, envelope, context: { ...context, ...(envelope.signature.alg === "ed25519" ? { origin: null } : {}), ...ctx }, keys, expect: reason === null ? { result: "accepted", id: digest(envelope.record) } : { result: "refused", reason } });
  const broken = (signer, edit, how) => { const e = make(signer, how); edit(e); return e; };
  const client = (s) => JSON.parse(Buffer.from(s.signature.client_data_json, "base64url"));

  put("ed25519", "Plain Ed25519 over the record.", make("ed25519"));
  put("webauthn-es256", "An authenticator signs with ES256; S is low.", make("es256"));
  put("webauthn-es256-high-s", "The same with a high S. Authenticators make these.", make("es256", { high: true }));
  put("webauthn-rs256", "An authenticator signs with RS256.", make("rs256"));
  put("webauthn-ed25519", "An authenticator signs with Ed25519.", make("touch_ed25519"));
  put("browser-extra-member", "The browser added a member to the client data.", make("es256", { client: (f) => JSON.stringify({ ...f, other_keys_can_be_added_here: "made-up" }) }));
  put("extension-data", "Extension data follows the counter.", make("es256", { flags: 0x85, extra: Buffer.from("a0", "hex") }));
  put("backed-up-key", "The key is marked as backed up.", make("es256", { flags: 0x1d }));
  put("counter-zero", "The authenticator does not count.", make("es256", { count: 0 }));
  put("decline", "A person declines.", make("ed25519", { record: { kind: "decline" } }));

  put("changed-card", "The text on the card is another one.", broken("es256", (e) => { e.record.shown.text = tagged(seed("another text")); }), "challenge_mismatch");
  put("changed-kind", "Approve became decline.", broken("rs256", (e) => { e.record.kind = "decline"; }), "challenge_mismatch");
  put("changed-record-plain", "A changed record under a plain signature.", broken("ed25519", (e) => { e.record.revision = 4; }), "signature_invalid");
  put("changed-challenge", "The challenge was written again to fit a changed record.", broken("es256", (e) => { e.record.revision = 4; e.signature.client_data_json = b64(JSON.stringify({ ...client(e), challenge: b64(sha(framed(e.record))) })); }), "signature_invalid", { revision: 4 });
  put("changed-counter", "One bit of the authenticator data.", broken("touch_ed25519", (e) => { const a = unb64(e.signature.authenticator_data); a[36] ^= 1; e.signature.authenticator_data = b64(a); }), "signature_invalid");
  put("changed-signature", "One bit of the signature.", broken("rs256", (e) => { const a = unb64(e.signature.sig); a[100] ^= 1; e.signature.sig = b64(a); }), "signature_invalid");
  put("rewritten-client-data", "The same client data with a space in it.", broken("es256", (e) => { e.signature.client_data_json = b64(JSON.stringify(client(e)).replace(",", ", ")); }), "signature_invalid");
  put("uv-missing", "The person was not verified. The signature itself is valid.", make("es256", { flags: 1 }), "user_not_verified");
  put("up-missing", "The person was not present.", make("es256", { flags: 4 }), "user_not_present");
  put("uv-bit-set-later", "The verified bit was set after signing.", broken("es256", (e) => { const a = unb64(e.signature.authenticator_data); a[32] |= 4; e.signature.authenticator_data = b64(a); }, { flags: 1 }), "signature_invalid");
  put("wrong-port", "Signed on another port of localhost.", make("es256", { origin: "http://localhost:56092" }), "origin_mismatch");
  put("wrong-host", "Signed on an address in place of the name.", make("es256", { origin: "http://127.0.0.1:56091" }), "origin_mismatch");
  put("wrong-rp", "The key belongs to another relying party.", make("es256", { rp: "example.com" }), "rp_mismatch");
  put("cross-origin", "Signed inside a frame of another page.", make("es256", { crossOrigin: true }), "cross_origin");
  put("registration", "Client data of a registration.", make("es256", { type: "webauthn.create" }), "wrong_ceremony");
  put("repeated-client-member", "The client data names its origin twice.", make("es256", { client: (f) => JSON.stringify(f).replace("\"origin\"", "\"origin\":\"http://localhost:1\",\"origin\"") }), "bad_client_data");
  put("short-authenticator-data", "Fewer than 37 bytes.", broken("es256", (e) => { e.signature.authenticator_data = b64(unb64(e.signature.authenticator_data).subarray(0, 36)); }), "bad_authenticator_data");
  put("padded-base64", "Padding after base64url.", broken("es256", (e) => { e.signature.authenticator_data += "="; }), "shape");
  put("loose-base64", "Unused bits that are not zero.", broken("ed25519", (e) => { const s = e.signature.sig; const last = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".indexOf(s.at(-1)); e.signature.sig = s.slice(0, -1) + "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"[last + 1]; }), "base64url");
  put("algorithm-swap", "The envelope names another algorithm than the key's record.", broken("touch_ed25519", (e) => { e.signature = { alg: "ed25519", sig: e.signature.sig }; }), "alg_mismatch", { origin: null });
  put("key-of-other-type", "The key's record names an algorithm that its key does not have.", make("es256"), "alg_mismatch", {}, "mistyped");
  put("changed-key-record", "The key's record holds a key with another id.", make("es256"), "bad_key", {}, "wrong_id");
  put("unknown-key", "A key that is not on the list.", make("stranger"), "unknown_key");
  put("borrowed-name", "A known key signs under another member's name.", make("ed25519", { record: { member: "member_one" } }), "wrong_member");
  put("role-not-held", "The member does not hold the role.", make("ed25519", { record: { role: "owner" } }), "role_not_held", { role: "owner" });
  put("unknown-feature", "The record needs a feature that is only reserved.", make("ed25519", { record: { features: ["decision.delegate"] } }), "unsupported_feature");
  put("unknown-member", "The record holds a member that the format does not have.", make("ed25519", { record: { note: "made-up" } }), "unknown_field");
  put("missing-member", "The record lacks its nonce.", broken("ed25519", (e) => { delete e.record.nonce; }), "missing_field");
  put("bad-time", "30 February.", make("ed25519", { record: { at: "2026-02-30T09:00:00.000Z" } }), "time");
  put("answer-without-payload", "An answer that carries no answer.", make("ed25519", { record: { kind: "answer" } }), "shape", { kinds: ["answer"] });
  for (const [name, why, record, reason] of [
    ["foreign-ledger", "Signed for another ledger.", { ledger: OTHER_LEDGER }, "foreign_ledger"],
    ["wrong-package", "Signed for another package.", { package: tagged(seed("another package")) }, "wrong_package"],
    ["wrong-binding", "Signed while another model was bound.", { binding: tagged(seed("another binding")) }, "wrong_binding"],
    ["wrong-run", "Signed for another run.", { run: `run_${"1".repeat(32)}` }, "wrong_run"],
    ["wrong-command", "Signed for another question of the run.", { command: "/other" }, "wrong_command"],
    ["stale-revision", "Signed for an earlier state of the run.", { revision: 2 }, "stale_revision"],
    ["wrong-subject", "Signed for another request.", { subject: tagged(seed("another request")) }, "wrong_subject"],
    ["wrong-deadline", "Signed with a later deadline than the one shown.", { expires: time(T0 + 7200000) }, "wrong_deadline"],
    ["wrong-card", "Signed over another card.", { shown: { ...shown, locale: "en-US" } }, "shown_mismatch"],
    ["wrong-kind", "An erasure in answer to an approval question.", { kind: "erase", package: null, binding: null, run: null, revision: null, command: null }, "wrong_kind"],
  ]) put(name, why, make("ed25519", { record }), reason);
  put("raised-limits", "New limits stand in the record in the clear.", make("ed25519", { record: { kind: "raise_limits", terms: { limits: { spend: { USD: "2" } } } } }), null, { kinds: ["raise_limits", "decline"] });
  put("reconciled", "What became of a send, in the clear.", make("ed25519", { record: { kind: "reconcile", terms: { answer: "unknown" } } }), null, { kinds: ["reconcile"] });
  put("terms-missing", "New limits that the record does not name.", make("ed25519", { record: { kind: "raise_limits" } }), "shape", { kinds: ["raise_limits"] });
  put("terms-as-payload", "New limits behind a commitment, where a reader cannot see them.", make("ed25519", { record: { kind: "raise_limits", payload: tagged(seed("limits")), terms: { limits: {} } } }), "shape", { kinds: ["raise_limits"], payload: tagged(seed("limits")) });
  put("terms-on-approval", "An approval that carries terms.", make("ed25519", { record: { terms: { mode: "live" } } }), "shape");
  put("terms-of-other-kind", "A reconcile answer that the format does not have.", make("ed25519", { record: { kind: "reconcile", terms: { answer: "ask" } } }), "shape", { kinds: ["reconcile"] });
  put("capital-inside", "A role with a capital inside its name.", make("es256", { record: { role: "mainBoss" } }), null, { role: "mainBoss" });
  put("bound-key", "The binding lists the key under the role.", make("ed25519"), null, { holders: [signers.ed25519.entry.key] });
  put("key-not-bound", "The key is on the list of the computer, but the approved binding does not name it for the role.", make("ed25519"), "key_not_bound", { holders: [signers.es256.entry.key] });
  put("key-ended", "The time of the key has ended.", make("ended"), "key_ended");
  put("key-before-its-end", "The same key before its end.", make("ended"), null, { at: "2026-11-30T00:00:00.000Z" });
  put("small-order-r", "An Ed25519 signature whose R is a point of small order.", broken("ed25519", (e) => { e.signature.sig = b64(Buffer.concat([Buffer.from([1]), Buffer.alloc(63)])); }), "signature_invalid");
  put("payload-mismatch", "The answer is not the one signed.", make("ed25519", { record: { kind: "answer", payload: tagged(seed("yes")) } }), "payload_mismatch", { kinds: ["answer"], payload: tagged(seed("no")) });
  put("other-role", "The question was for another role.", make("es256"), "wrong_role", { role: "owner" });
  put("expired", "Received after the deadline.", make("ed25519"), "expired", { at: time(T0 + 3600001) });
  put("at-deadline", "Received in the last millisecond.", make("ed25519"), null, { at: time(T0 + 3600000) });
  put("hidden-field", "The card hid a field from the role.", make("ed25519"), "not_visible_to_role", { hidden: 1 });
  put("page-for-plain-key", "A decision under a key in a file names the page that it came from.", make("ed25519"), "origin_mismatch", { origin: ORIGIN });
  put("plain-key-as-authenticator", "The record of a key in a file calls it an authenticator.", make("ed25519"), "bad_key", {}, "wrong_protection");
  for (const [name, why, keys, reason] of [
    ["key-with-more-bytes", "One byte follows the key.", "trailing", "bad_key"],
    ["key-with-short-point", "The point of the key is written in the short form.", "compressed", "bad_key"],
    ["key-on-other-curve", "The key is a point of P-384.", "other_curve", "bad_key"],
    ["key-of-1024-bits", "An RSA key of 1024 bits.", "small_rsa", "bad_key"],
    ["key-with-exponent-3", "An RSA key with the exponent 3.", "exponent_three", "bad_key"],
  ]) put(name, why, make(keys.includes("rsa") || keys.includes("three") ? "rs256" : "es256", { record: { key: ODD_KEYS[keys][0].key, member: ODD_KEYS[keys][0].member } }), reason, {}, keys);
  put("plain-key-with-page", "The record of a key in a file names a relying party.", make("ed25519"), "bad_key", {}, "wrong_page");

  return list;
}

function bindingCases() {
  const [old, fresh, other] = ["binding", "new binding", "other binding"].map((n) => tagged(seed(n)));
  const [lost, mine] = [signers.ended.entry.key, signers.es256.entry.key];
  const another = tagged(seed("another package"));
  const bindings = { [old]: { package: PACKAGE, roles: { owner: [lost] } }, [fresh]: { package: PACKAGE, roles: { owner: [mine] } }, [other]: { package: another, roles: { owner: [lost] } } };
  const run = { package: PACKAGE, binding: old };
  const before = [{ package: PACKAGE, binding: old }];
  const after = [...before, { package: PACKAGE, binding: fresh }, { package: another, binding: other }];
  const cases = [
    ["erase-after-new-binding", "The owner lost the key of the run and approved a binding with a new one.", "erase", null, after, [mine]],
    ["erase-under-old-binding", "No later binding was approved.", "erase", null, before, [lost]],
    ["erase-of-dry-run", "The package was never approved, so the binding of the run counts.", "erase", null, [], [lost]],
    ["reconcile-after-new-binding", "An open send is settled with the new key. The record still names the binding of the run.", "reconcile", old, after, [mine]],
    ["approve-after-new-binding", "Any other question of the run keeps its binding.", "approve", old, after, [lost]],
    ["package-under-new-binding", "A package approval is checked with the binding that it names.", "approve_package", fresh, before, [mine]],
  ].map(([name, why, kind, binding, approvals, expect]) => ({ name, why, rules: ["DEC-64"], kind, role: "owner", binding, run, approvals, expect }));
  return { about: "Whose keys count for a decision (DEC-64). Approvals stand in the order in which the ledger received them. Written and checked by make-b.mjs.", bindings, cases };
}

function browserVectors(stored) {
  for (const v of stored.signatures) {
    const key = publicKey(v.alg, v.public_key, tagged(sha(unb64(v.public_key))));
    const challenge = sha(`${stored.domain}${canon(v.statement)}`);
    const client = unb64(v.client_data_json);
    if (clientData(client).challenge !== b64(challenge)) throw new Error(`${v.alg}: challenge`);
    if (!signatureOk(v.alg, key, Buffer.concat([unb64(v.authenticator_data), sha(client)]), unb64(v.sig))) throw new Error(`${v.alg}: signature`);
  }
  return stored.signatures.length;
}

const KEYED = [["operation", { destination: "made-up", effect: "ledger.write", key: "payment-42" }], ["idempotency", { destination: "made-up", effect: "ledger.write", key: "payment-42" }]];
const keyed = () => ({ about: "Keyed values. The 32 byte secret is the SHA-256 of these words.", words: "made-up ledger value", values: KEYED.map(([name, rest]) => ({ rules: [name === "operation" ? "JNL-13" : "JNL-14"], statement: { format: `mandate/${name}/1.0`, ...rest }, result: mac(name, rest) })) });
const text = (v) => `${JSON.stringify(v, null, 1)}\n`;
const EXPORTS_OF = {
  "DEC-7": "erased erased-more",
  "JNL-1": "changed-hash changed-and-chained",
  "JNL-2": "reordered reordered-and-numbered dropped-event dropped-evidence-and-event changed-hash",
  "JNL-3": "foreign-ledger foreign-event event-of-other-ledger",
  "JNL-4": "wrong-revision",
  "JNL-5": "unknown-event dry-run note-with-odd-slot note-payload-missing",
  "JNL-6": "unknown-feature unknown-export-feature",
  "JNL-10": "changed-payload changed-salt changed-file card-not-text withheld-as-other-purpose tariff-of-other-form tariff-out-of-range manifest-of-other-form manifest-without-a-name manifest-with-more manifest-names-a-role tariff-of-no-day tariff-of-year-zero tariff-with-gap tariff-with-overlap",
  "JNL-15": "deepest too-deep-payload one-commitment-two-classes",
  "JNL-20": "wrong-state-order accepted-twice begins-running stopped",
  "JNL-21": "event-after-end work-while-waiting erased-before-end",
  "JNL-22": "package-not-approved other-mode approved-twice live-covers-supervised",
  "JNL-23": "old-fence no-worker fence-again revoked-twice revoked-other-lease sent-without-lease",
  "JNL-24": "lost-charge answer-after-possible-charge attempt-skipped called-after-answer answer-of-other-attempt success-without-result success-with-fault failure-without-fault throttled-twice throttled-other-attempt charge-after-answer charge-of-other-attempt charge-of-other-amount settled-twice map-started-twice map-ended-unstarted map-ended-twice map-of-too-many read-again",
  "JNL-25": "expired-early budget-asked-of-other-role role-not-in-program waits-for-other asked-twice reconcile-of-nothing answer-about-action approval-of-nothing card-after-answer answer-after-close expired-after-close expired-without-deadline closed-twice question-left-open",
  "JNL-26": "no-user-verification wrong-origin unknown-member-key other-revision card-of-earlier-state foreign-decision unseen hidden-field late-decision ended-key decision-reused approval-used-twice reconcile-used-twice erased-twice-by-one-decision",
  "JNL-93": "egress-approved egress-on-used-approval egress-before-start egress-by-supervised-approval egress-below-mode egress-for-other-mode egress-for-other-binding egress-after-approval-ended egress-on-hidden-card egress-is-no-package-approval egress-while-waiting egress-decision-missing",
  "JNL-94": "full hard cost-in-other-band cost-of-every-kind cost-without-tariff cost-of-withheld-request cost-without-kinds cost-of-other-sum cost-without-sum cost-of-other-amount cost-of-other-band cost-finer-than-millionths cost-without-spend cost-in-other-currency cost-in-two-currencies cost-of-other-model cost-of-other-provider cost-by-two-tariffs cost-of-a-read-by-kind late-cost-of-other-amount cost-over-two-bands late-cost-in-band-of-call cost-by-late-tariff cost-in-currency-of-no-limit cost-withheld-without-spend cost-withheld-without-tariff request-without-model request-of-nothing request-with-more request-of-empty-model spend-of-a-read tokens-of-a-read",
  "JNL-96": "sample-accepted sample-refused sample-refused-and-written sample-refused-and-succeeded sample-answered-in-words sample-open-and-written sample-expired-and-succeeded sample-of-other-role sample-asked-twice sample-answer-withheld sample-request-withheld question-answered-no",
  "LOCK-16": "sample-accepted sample-refused sample-refused-and-written sample-refused-and-succeeded sample-answered-in-words sample-of-other-role",
  "LOCK-17": "sample-refused sample-refused-and-written sample-refused-and-succeeded asks-used-up",
  "JNL-97": "asks-used-up asks-over-limit asks-over-limit-by-criterion asks-over-limit-by-budget asks-withheld reserved-up-to-limit reserved-over-limit reserved-tokens-over-limit reserved-over-rest reserved-after-possible-charge reserved-beside-open-call called-before-time-used-up called-after-time-used-up prepared-after-time-used-up",
  "JNL-27": "allowed-by-other-decision reconcile-of-earlier-send reconcile-after-unsent-visit found-with-decision",
  "JNL-28": "other-mode limits-beyond-decision contradicted-person",
  "JNL-29": "limits-from-other limits-from-lower limit-dropped hard",
  "JNL-91": "time-used-up time-not-used-up asleep-counts-once asleep-counted-whole dead-worker-counted silent-worker-counts fourth-death-counts three-deaths-counted deaths-before-a-wait wait-counted",
  "JNL-30": "static-with-decision approval-for-other-criterion approval-for-other-subject declined-criterion-and-sent declined-criterion-and-success",
  "JNL-31": "unproved-action evidence-after-send",
  "JNL-32": "sent-unauthorized late-send irreversible-by-policy policy-with-decision policy-without-end",
  "JNL-80": "declined-and-sent declined-sent-by-policy declined-after-policy sent-against-answer",
  "JNL-81": "supervised supervised-by-policy",
  "JNL-84": "approval-covers-resend earlier-authorization-holds",
  "JNL-33": "visit-skipped same-key-resend blind-resend late-answer sent-after-receipt sent-unprepared confirmed-twice receipt-of-other-visit refused-other-visit unknown-other-visit unsent-other-visit",
  "JNL-92": "prepared-twice prepared-after-cancel allowed-unprepared allowed-after-cancel allowed-after-receipt sent-unprepared sent-after-cancel sent-after-receipt sent-after-refusal cancelled-unprepared cancelled-twice cancelled-after-send cancelled-after-receipt cancelled-after-refusal cancelled-after-would-apply cancelled-after-unsent sent-after-unsent would-apply-unprepared would-apply-twice would-apply-after-cancel would-apply-declined would-apply-live receipt-unprepared receipt-after-unsent confirmed-twice found-without-visit found-after-receipt",
  "JNL-34": "refused-after-unknown not-sent-keeps-unknown unknown-then-not-sent",
  "JNL-83": "found-without-visit receipt-of-a-person applied-without-receipt adapter-says-applied outcome-never-known hard",
  "JNL-36": "send-after-stop infer-after-stop dry-run-sends dry-run-calls-model",
  "JNL-37": "attention-for-other open-action-at-end prepared-at-end unknown-as-success",
  "JNL-82": "lost-charge-at-end possible-charge-at-end open-read-at-end open-read-at-success open-map-at-success",
  "JNL-38": "claim-missing other-claim claimed-twice claimed-after-reuse taken-over-after-conflict sent-after-reuse held-by-itself conflict-with-own-run claimed-after-held reused-without-receipt",
  "JNL-40": "no-anchor changed-and-chained anchor-of-other-ledger anchor-of-other-run anchor-of-other-time anchor-of-other-event anchor-of-no-event anchor-under-other-key forged-anchor",
  "JNL-45": "changed-evidence forged-evidence",
  "JNL-46": "dropped-evidence extra-evidence evidence-line-twice evidence-named-twice evidence-of-other-ledger evidence-of-other-run evidence-of-other-package evidence-of-later evidence-of-other-command",
  "JNL-48": "other-contract question-for-other-role capital-inside",
  "JNL-51": "erased-before-end erased-in-no-order erased-of-another erased-own-card",
  "JNL-52": "erased erased-by-retention erased-more retention-early erased-without-decision erased-without-card retention-with-decision retention-with-card retention-with-origin retention-without-days",
  "JNL-60": "white-space repeated-name number-with-fraction half-character not-json broken-utf8 too-deep no-last-line-end unknown-member missing-member bad-time value-with-bytes",
  "JNL-61": "wrong-line-order no-header two-headers no-package anchors-out-of-order decisions-out-of-order evidence-out-of-order payloads-out-of-order decision-line-twice wrong-count",
  "JNL-62": "changed-byte cut-tail foreign-seal seal-of-other-length seal-of-other-ledger seal-of-other-run",
  "JNL-63": "withheld withheld-with-value withheld-with-bytes value-with-bytes payload-back",
  "JNL-64": "missing-payload note-payload-missing extra-payload quiet-erasure",
  "JNL-65": "other-package other-binding other-program other-package-shape",
  "JNL-66": "dropped-decision extra-decision changed-decision-id",
  "JNL-68": "other-owner two-workflows other-workflow limits-over-budget limit-left-out assurance-loosened assurance-stricter old-name-inside",
  "JNL-71": "changed-byte changed-hash changed-and-chained odd-request-and-forged-evidence",
  "JNL-72": "full changed-byte not-json unknown-feature",
  "JNL-73": "full hard unfinished dry-run erased withheld outcome-never-known unused-decision possible-charge-at-end cost-of-withheld-request",
  "JNL-74": "old-export other-export-format",
};
const DECISIONS_OF = {
  "DEC-1": "ed25519 webauthn-es256",
  "DEC-2": "unknown-feature",
  "DEC-3": "unknown-member missing-member bad-time answer-without-payload",
  "DEC-65": "raised-limits reconciled terms-missing terms-as-payload terms-on-approval terms-of-other-kind",
  "DEC-10": "changed-challenge changed-card changed-kind",
  "DEC-11": "rewritten-client-data changed-counter",
  "DEC-12": "webauthn-es256-high-s",
  "DEC-13": "browser-extra-member",
  "DEC-20": "changed-key-record key-of-other-type key-with-more-bytes key-with-short-point key-on-other-curve key-of-1024-bits key-with-exponent-3",
  "DEC-21": "plain-key-as-authenticator plain-key-with-page",
  "DEC-61": "key-ended key-before-its-end",
  "DEC-30": "unknown-feature unknown-member padded-base64 decline",
  "DEC-31": "unknown-key",
  "DEC-32": "borrowed-name",
  "DEC-33": "role-not-held capital-inside",
  "DEC-64": "bound-key key-not-bound",
  "DEC-34": "algorithm-swap changed-key-record",
  "DEC-35": "repeated-client-member",
  "DEC-36": "registration",
  "DEC-37": "changed-card changed-kind",
  "DEC-38": "wrong-port wrong-host page-for-plain-key",
  "DEC-39": "cross-origin",
  "DEC-40": "short-authenticator-data extension-data",
  "DEC-41": "wrong-rp",
  "DEC-42": "up-missing",
  "DEC-43": "uv-missing backed-up-key",
  "DEC-44": "changed-record-plain changed-challenge changed-counter changed-signature rewritten-client-data uv-bit-set-later small-order-r webauthn-rs256 webauthn-ed25519",
  "DEC-45": "foreign-ledger",
  "DEC-46": "wrong-kind",
  "DEC-47": "other-role",
  "DEC-48": "wrong-package wrong-binding wrong-run wrong-command",
  "DEC-49": "stale-revision",
  "DEC-50": "wrong-subject",
  "DEC-51": "payload-mismatch",
  "DEC-52": "wrong-deadline",
  "DEC-53": "wrong-card",
  "DEC-54": "hidden-field",
  "DEC-59": "counter-zero",
  "DEC-55": "expired at-deadline",
  "DEC-56": "loose-base64",
};
function named(of, names) {
  const out = new Map(names.map((n) => [n, []]));
  for (const [rule, list] of Object.entries(of)) for (const n of list.split(" ")) {
    if (!out.has(n)) throw new Error(`${rule} names ${n}, which is no vector`);
    out.get(n).push(rule);
  }
  return out;
}
function build() {
  const files = new Map([["journal/trust.json", Buffer.from(text(TRUST))]]);
  const exported = journalCases();
  const exportRules = named(EXPORTS_OF, exported.map((c) => c.name));
  const cases = exported.map(({ name, why, bytes, expect }) => { files.set(`journal/${name}.ndjson`, bytes); return { file: `${name}.ndjson`, why, rules: exportRules.get(name), expect }; });
  files.set("journal/keyed.json", Buffer.from(text(keyed())));
  files.set("journal/index.json", Buffer.from(text({ about: "Exports read with trust.json. Written and checked by make-b.mjs.", cases })));
  const rulesOf = named(DECISIONS_OF, decisionCases().map((c) => c.name));
  const list = decisionCases().map(({ name, why, ...rest }) => ({ name, why, rules: rulesOf.get(name), ...rest }));
  const es = known[0];
  const keys = { known, wrong_id: [{ ...es, public_key: signers.touch_ed25519.entry.public_key }], mistyped: [{ ...es, key: signers.touch_ed25519.entry.key, public_key: signers.touch_ed25519.entry.public_key }], ...ODD_KEYS };
  const swap = list.find((c) => c.keys === "mistyped");
  swap.envelope = envelopeOf({ ...swap.envelope.record, key: keys.mistyped[0].key }, signers.es256);
  files.set("decision/cases.json", Buffer.from(text({ about: "One decision each, with what the reader expects. Written and checked by make-b.mjs.", keys, cases: list })));
  files.set("decision/bindings.json", Buffer.from(text(bindingCases())));
  return files;
}

const namePattern = JSON.parse(readFileSync(`${specDir}ir.schema.json`, "utf8")).$defs.Name.pattern;
if (schemas["decision.schema.json"].$defs.name.pattern !== namePattern || schemas["lock.schema.json"].$defs.Name.pattern !== namePattern) throw new Error("the formats do not agree on what a name is");

const problems = [];
const problem = (p) => problems.push(p);
function check() {
  const load = (f) => JSON.parse(readFileSync(here + f, "utf8"));
  const seen = new Set();
  const { keys, cases } = load("decision/cases.json");
  for (const c of cases) {
    let got;
    try { got = { result: "accepted", id: checkDecision(c.envelope, keys[c.keys], c.context) }; } catch (e) { if (!(e instanceof Refusal)) throw e; got = { result: "refused", reason: e.reason }; }
    if (!same(got, c.expect)) problem(`decision ${c.name}: expected ${canon(c.expect)}, got ${canon(got)}`);
  }
  const held = load("decision/bindings.json");
  for (const c of held.cases) if (!same(holdersOf({ ...c, bindings: held.bindings }), c.expect)) problem(`binding ${c.name}: got ${canon(holdersOf({ ...c, bindings: held.bindings }))}`);
  for (const c of load("canonical/times.json").cases) if (isTime(c.time) !== (c.refused === undefined)) problem(`time ${c.name}: expected ${c.refused ?? "accepted"}`);
  const trust = load("journal/trust.json");
  const index = load("journal/index.json");
  for (const c of index.cases) {
    const bytes = readFileSync(`${here}journal/${c.file}`);
    const r = verifyExport(bytes, trust);
    const got = { ...r, payloads_erased: r.payloads?.erased, payloads_withheld: r.payloads?.withheld };
    for (const [k, v] of Object.entries(c.expect)) if (got[k] !== v) problem(`journal ${c.file}: ${k} should be ${v}, got ${JSON.stringify(r)}`);
    if (r.result === "verified") for (const l of bytes.toString().trimEnd().split("\n")) { const v = JSON.parse(l); if (v.line === "event") seen.add(v.event.type); }
  }
  if (problems.length) throw new Error(problems.join("\n"));
  const page = ["canonical", "decision", "journal"].map((n) => readFileSync(`${specDir}${n}.md`, "utf8")).join("");
  const unnamed = [...EVENT_TYPES, ...cases.map((c) => c.expect.reason), ...index.cases.map((c) => c.expect.reason)].filter((r) => r && !page.includes(`\`${r}\``));
  if (unnamed.length) throw new Error(`the pages do not name ${unnamed.join(", ")}`);
  const absent = EVENT_TYPES.filter((t) => !seen.has(t));
  if (absent.length) throw new Error(`no verified export holds ${absent.join(", ")}`);
  let refused = 0;
  const full = readFileSync(`${here}journal/full.ndjson`);
  for (let i = 0; i < full.length; i += process.argv.includes("--every-byte") ? 1 : 97) {
    const b = Buffer.from(full);
    b[i] ^= 1;
    if (verifyExport(b, trust).result === "verified") throw new Error(`byte ${i} of full.ndjson can change`);
    refused += 1;
  }
  if (verifyExport(Buffer.concat([Buffer.alloc(MAX_LINE + 1, 32), Buffer.from("\n")]), trust).reason !== "too_large") throw new Error("a line over the limit is read");
  const real = browserVectors(load("decision/browser.json"));
  console.log(`${cases.length} decisions, ${index.cases.length} exports, ${real} browser signatures, ${refused} changed bytes: as expected`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const files = build();
  const listed = ["journal", "decision"].flatMap((d) => (existsSync(here + d) ? readdirSync(here + d).map((f) => `${d}/${f}`) : []));
  const stale = listed.filter((f) => !files.has(f) && f !== "decision/browser.json");
  if (process.argv.includes("--write")) {
    for (const d of ["journal", "decision"]) mkdirSync(here + d, { recursive: true });
    for (const [f, b] of files) writeFileSync(here + f, b);
  } else for (const [f, b] of files) if (!existsSync(here + f) || !readFileSync(here + f).equals(b)) throw new Error(`${f} is not what this script writes`);
  if (stale.length) throw new Error(`files nobody writes: ${stale.join(", ")}`);
  check();
}
