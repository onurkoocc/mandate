import { checkPrimeSync, createHash, createHmac, createPrivateKey, createPublicKey, sign as rawSign, verify as rawVerify } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL("./", import.meta.url));
const specDir = fileURLToPath(new URL("../../spec/v1/", import.meta.url));
const schemas = Object.fromEntries(["decision", "journal"].map((n) => [`${n}.schema.json`, JSON.parse(readFileSync(`${specDir}${n}.schema.json`, "utf8"))]));

const MAX_LINE = 16 * 1024 * 1024;
const MAX_DEPTH = 64;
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
const framed = (value) => Buffer.from(`${value.format}\n${canon(value)}`);
const digest = (value) => tagged(sha(framed(value)));
const commitTo = (of, salt, value) => digest({ format: "mandate/commitment/1.0", of, salt, value });

const isTime = (t) => { const d = new Date(t); return !Number.isNaN(d.getTime()) && d.toISOString() === t; };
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
    if (path === "/$defs/time" && !isTime(v)) return "time";
  }
  if ("const" in schema && v !== schema.const) return "shape";
  if (schema.enum && !schema.enum.includes(v)) return "shape";
  if (schema.type) {
    const t = v === null ? "null" : Array.isArray(v) ? "array" : typeof v === "number" ? "integer" : typeof v;
    if (t !== schema.type) return "shape";
  }
  if (typeof v === "string" && schema.pattern && !new RegExp(schema.pattern, "u").test(v)) return "shape";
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
  if (!spki(key).equals(der)) throw new Refusal("bad_key");
  const d = key.asymmetricKeyDetails;
  if (key.asymmetricKeyType !== ALG[alg].type || (d?.namedCurve && d.namedCurve !== "prime256v1")) throw new Refusal("alg_mismatch");
  if (ALG[alg].type === "rsa" && (d.modulusLength < 2048 || d.modulusLength > 4096 || d.publicExponent !== 65537n)) throw new Refusal("bad_key");
  return key;
}
const signatureOk = (alg, key, message, sig) => { try { return rawVerify(ALG[alg].hash, message, key, sig); } catch { return false; } };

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

const HAS_PAYLOAD = new Set(["answer", "raise_limits", "reconcile", "approve_package"]);
export function checkDecision(envelope, keys, ctx) {
  readFeatures(envelope?.record);
  needShape("decision", "envelope", envelope);
  const { record, signature } = envelope;
  const wire = (HAS_PAYLOAD.has(record.kind) === (record.payload !== null))
    && (record.kind === "erase") === (record.package === null) && (record.package === null) === (record.binding === null)
    && ["erase", "approve_package"].includes(record.kind) === (record.run === null)
    && (record.run === null) === (record.revision === null) && (record.run === null) === (record.command === null);
  if (!wire) throw new Refusal("shape");
  const entry = keys.find((k) => k.key === record.key);
  if (!entry) throw new Refusal("unknown_key");
  if (entry.member !== record.member) throw new Refusal("wrong_member");
  if (!entry.roles.includes(record.role)) throw new Refusal("role_not_held");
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
  operation_claimed operation_reused operation_conflict operation_held operation_taken_over operation_reconciled tariff_recorded`);
const ANSWER = words("card_shown decision_received decision_refused wait_expired wait_closed limits_raised action_authorized evidence_recorded action_reconciled action_cancelled lease_acquired lease_revoked cancel_requested");
const ALLOWED = {
  accepted: words("package_approved tariff_recorded lease_acquired lease_revoked cancel_requested"),
  running: [...WORK, ...ANSWER, "wait_opened"],
  waiting: ANSWER,
  attention_required: [...ANSWER, "wait_opened"],
  ended: ["charge_settled", "payload_erased"],
};
const ANCHORED = new Set(words("run_accepted run_running run_waiting run_attention_required run_succeeded run_failed run_cancelled package_approved decision_received action_committed payload_erased"));
const KINDS = { approve: ["approve", "decline"], answer: ["answer"], budget: ["raise_limits", "decline"], reconcile: ["reconcile"] };
const DAY = 86400000;
const sorted = (list) => list.every((x, i) => i === 0 || list[i - 1] < x);
const setEq = (a, b) => same([...a].sort(), [...b].sort());

export function slotsIn(v, out = []) {
  if (Array.isArray(v)) v.forEach((x) => slotsIn(x, out));
  else if (v !== null && typeof v === "object") {
    if (typeof v.commit === "string" && typeof v.of === "string" && typeof v.class === "string") out.push(v);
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
    const stage = ["unsupported_format", "unsupported_feature", "unknown_event"].includes(e.reason) ? "unsupported" : ["too_large", "depth", "invalid_utf8", "syntax", "not_canonical", "shape", "unknown_field", "missing_field", "time", "base64url", "bad_line_end"].includes(e.reason) ? "unreadable" : "broken";
    return { result: stage, reason: e.reason, seq: e.seq, line: e.line };
  }
}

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
    try {
      let v;
      try { v = JSON.parse(text); } catch { throw new Refusal("syntax"); }
      if (n === 1 && v?.line === "header" && typeof v.format === "string" && v.format !== "mandate/export/1.0") throw new Refusal("unsupported_format");
      readFeatures(v?.line === "event" ? v.event?.data : v?.line === "decision" ? v.envelope?.record : v?.line === "evidence" ? v.record : v);
      if (canon(v) !== text) throw new Refusal("not_canonical");
      if (v.line === "event" && typeof v.event?.type === "string" && !v.event.type.startsWith("x_") && !EVENT_TYPES.includes(v.event.type)) throw new Refusal("unknown_event", v.event.seq);
      needShape("journal", "line", v);
      out.push({ v, start, end });
    } catch (e) {
      if (e instanceof Refusal) {
        if (n === 1 && bytes.subarray(0, 4096).includes("mandate/journal-export/")) e.reason = "unsupported_format";
        e.line = n;
      }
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
    if (p.state === "present" ? p.salt === null : p.salt !== null || p.value !== null || p.data !== null) throw new Refusal("shape");
    if (p.data !== null && p.of !== "file") throw new Refusal("shape");
    if (erasedAt.has(p.commit) && p.state !== "erased") throw new Refusal("payload_after_erase", erasedAt.get(p.commit));
    if (!erasedAt.has(p.commit) && p.state === "erased") throw new Refusal("erasure_unrecorded", slot.seq);
    tally[p.state] += 1;
    if (p.state !== "present") continue;
    if (commitTo(p.of, p.salt, p.value) !== p.commit) throw new Refusal("payload_mismatch", slot.seq);
    if (p.data !== null && tagged(sha(unb64(p.data))) !== p.value) throw new Refusal("payload_mismatch", slot.seq);
    if (p.of === "file" && p.data === null) tally.digest_only += 1;
    payload.set(p.commit, p.value);
  }
  for (const [c, s] of cited) if (!by.payload.some((p) => p.commit === c)) throw new Refusal("payload_missing", s.seq);

  const evidence = new Map();
  for (const l of by.evidence) {
    if (digest(l.record) !== l.id || evidence.has(l.id)) throw new Refusal("evidence_mismatch");
    signedBy(l.record, l.sig, "unknown_key", "signature_invalid");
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

  const decisions = new Map();
  for (const l of by.decision) {
    if (digest(l.envelope.record) !== l.id || decisions.has(l.id)) throw new Refusal("decision_mismatch");
    decisions.set(l.id, l.envelope);
  }
  const report = replay(events, header, trust, decisions, payload, evidence, cited);
  return { ...report, events: events.length, anchored_through: last, unanchored: events.length - last, payloads: tally, evidence: evidence.size };
}

function checkPackage(line, header, accepted) {
  if (header.package !== accepted.package || header.binding !== accepted.binding) throw new Refusal("package_mismatch", 1);
  if (packageDigest(line) !== header.package) throw new Refusal("package_mismatch", 1);
}
const packageDigest = (line) => {
  if (line.document.program !== digest(line.program)) throw new Refusal("package_mismatch", 1);
  return digest(line.document);
};

function replay(events, header, trust, decisions, payload, evidence, cited) {
  let state = null;
  let fence = 0;
  let leased = false;
  let accepted = null;
  let limits = null;
  let approved = null;
  let stopping = false;
  let endedAt = null;
  const waits = new Map();
  const commands = new Map();
  const actions = new Map();
  const maps = new Map();
  const received = new Map();
  const claims = new Map();
  const used = new Set();
  const protection = { authenticator: 0, software: 0 };
  let notes = 0;

  for (const e of events) {
    const { type, data: d, seq } = e;
    const need = (ok, reason) => { if (!ok) throw new Refusal(reason, seq); };
    const decide = (id, ctx) => {
      const envelope = decisions.get(id);
      need(envelope, "decision_missing");
      need(!used.has(id), "decision_reused");
      used.add(id);
      try { checkDecision(envelope, trust.member_keys, { ledger: header.ledger, at: e.at, ...ctx }); } catch (x) { if (x instanceof Refusal) x.seq = seq; throw x; }
      protection[trust.member_keys.find((k) => k.key === envelope.record.key).protection] += 1;
      return envelope.record;
    };
    const cardOf = (c) => ({ shown: { locale: c.locale, template: c.template, text: c.text.commit }, hidden: c.hidden });
    const openWaits = () => [...waits].filter(([, w]) => w.open).map(([k]) => k);
    const openActions = () => [...actions].filter(([, a]) => a.open.size > 0).map(([k]) => k);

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
        need(!["supervised", "live"].includes(accepted.mode) || approved === "live" || approved === accepted.mode, "package_not_approved");
      }
      if (type === "run_waiting") need(setEq(d.waits, openWaits()), "wait_order");
      if (type === "run_attention_required") need(setEq(d.actions, openActions()), "action_order");
      if (TERMINAL.has(state)) {
        need(openWaits().length === 0, "wait_left_open");
        need(openActions().length === 0, "open_action_at_end");
        endedAt = e.at;
      }
      continue;
    }
    need(ALLOWED[TERMINAL.has(state) ? "ended" : state].includes(type), TERMINAL.has(state) ? "event_after_end" : "run_order");
    const c = commands.get(d.command);
    const w = waits.get(d.command);
    const a = actions.get(d.command);

    switch (type) {
      case "package_approved": {
        const p = decide(d.decision, { kinds: ["approve_package"], role: accepted.owner, package: header.package, binding: header.binding, run: null, command: null, revision: null, subject: header.package, payload: d.payload.commit, expires: decisions.get(d.decision)?.record.expires ?? null, origin: d.origin, ...cardOf(d.card) });
        need(p && (!payload.has(d.payload.commit) || same(payload.get(d.payload.commit), { mode: d.mode })), "payload_contradicts");
        approved = d.mode;
        break;
      }
      case "lease_acquired": need(d.fence > fence, "lease_order"); fence = d.fence; leased = true; break;
      case "lease_revoked": need(leased && d.fence === fence, "lease_order"); leased = false; break;
      case "cancel_requested": stopping = true; break;
      case "command_dispatched": {
        need(d.attempt === (c?.attempt ?? 0) + 1, "command_order");
        need(!c || c.state === "throttled" || (c.state === "dispatched" && (Object.keys(c.reserved).length === 0 || c.possible === c.attempt)), "command_order");
        commands.set(d.command, { ...c, state: "dispatched", attempt: d.attempt, reserved: d.reserved, charges: c?.charges ?? new Set() });
        break;
      }
      case "command_completed":
        need(c?.state === "dispatched" && c.attempt === d.attempt, "command_order");
        need(d.outcome === "succeeded" ? d.result !== null && d.fault === null : d.fault !== null, "command_order");
        c.state = d.outcome;
        if (d.cost === null) c.charges.add(d.attempt);
        break;
      case "command_throttled": need(c?.state === "dispatched" && c.attempt === d.attempt, "command_order"); c.state = "throttled"; break;
      case "charge_possible":
        need(c?.state === "dispatched" && c.attempt === d.attempt && c.possible !== d.attempt && same(c.reserved, d.reserved), "command_order");
        c.possible = d.attempt; c.charges.add(d.attempt);
        break;
      case "charge_settled": need(c?.charges.delete(d.attempt), "command_order"); break;
      case "map_started": need(!maps.has(d.command), "command_order"); maps.set(d.command, d.items); break;
      case "map_ended": need(maps.has(d.command) && maps.get(d.command) !== null && d.succeeded + d.failed <= maps.get(d.command), "command_order"); maps.set(d.command, null); break;
      case "wait_opened":
        need(!w, "wait_order");
        need(d.kind === "reconcile" ? actions.get(d.action)?.open.size > 0 : d.action === null || (d.kind === "approve" && actions.has(d.action)), "wait_order");
        waits.set(d.command, { ...d, open: true, hash: e.hash, cards: [] });
        break;
      case "card_shown": need(w?.open, "wait_order"); w.cards.push({ ...d.card, revision: e.revision }); break;
      case "decision_received": {
        need(w?.open, "wait_order");
        need(w.cards.length > 0, "shown_mismatch");
        const text = decisions.get(d.decision)?.record.shown.text;
        const card = w.cards.findLast((k) => k.text.commit === text) ?? w.cards.at(-1);
        const r = decide(d.decision, { kinds: KINDS[w.kind], role: w.role, package: header.package, binding: header.binding, run: header.run, command: d.command, revision: e.revision, subject: w.hash, payload: d.payload?.commit ?? null, expires: w.deadline, origin: d.origin, ...cardOf(card) });
        need(card.revision === e.revision, "stale_revision");
        w.open = false;
        received.set(d.decision, { record: r, wait: w, value: payload.get(r.payload) });
        break;
      }
      case "wait_expired": need(w?.open && w.deadline !== null && e.at > w.deadline, "wait_order"); w.open = false; break;
      case "wait_closed": need(w?.open, "wait_order"); w.open = false; break;
      case "limits_raised": {
        const g = received.get(d.decision);
        need(g?.record.kind === "raise_limits" && !g.spent, "decision_mismatch");
        g.spent = true;
        need(same(d.from, limits) && raises(d.from, d.to), "limits_mismatch");
        need(g.value === undefined || same(g.value, d.to), "payload_contradicts");
        limits = d.to;
        break;
      }
      case "evidence_recorded": {
        const g = received.get(d.decision);
        if (d.method === "static") need(d.decision === null, "decision_mismatch");
        else need(g && g.wait.kind === "approve" && g.wait.action === null && d.passed === (g.record.kind === "approve"), "decision_mismatch");
        break;
      }
      case "action_prepared":
        need(!a, "action_order");
        need(d.evidence.every((id) => evidence.get(id)?.passed), "evidence_missing");
        actions.set(d.command, { ...d, visits: 0, open: new Set(), auth: null, done: false });
        break;
      case "action_authorized": {
        need(a && !a.done, "action_order");
        if (d.by === "policy") need(d.decision === null && d.expires !== null && !a.irreversible, "authorization_missing");
        else {
          const g = received.get(d.decision);
          need(g?.record.kind === "approve" && g.wait.action === d.command && g.record.expires === d.expires, "authorization_missing");
        }
        a.auth = d;
        break;
      }
      case "action_committed":
        need(a && !a.done && d.visit === a.visits + 1, "action_order");
        need(!["test", "dry_run"].includes(accepted.mode), "mode_forbids_send");
        need(a.auth, "authorization_missing");
        need(a.auth.expires === null || e.at <= a.auth.expires, "authorization_expired");
        need(leased && d.fence === fence, "lease_order");
        need(!stopping, "send_after_stop");
        need(a.open.size === 0 || a.retry === "idempotent", "resend_forbidden");
        need(a.operation === null || claims.get(a.operation) === d.command, "claim_missing");
        a.visits += 1; a.open.add(d.visit);
        break;
      case "action_confirmed": need(a?.open.has(d.visit) && d.visit === a.visits, "action_order"); a.open.clear(); a.done = true; break;
      case "action_rejected": need(a?.open.has(d.visit) && a.open.size === 1, "action_order"); a.open.clear(); a.done = true; break;
      case "action_not_sent": need(a?.open.delete(d.visit) && d.visit === a.visits, "action_order"); break;
      case "action_unknown": need(a?.open.has(d.visit) && d.visit === a.visits, "action_order"); break;
      case "action_reconciled": {
        need(a?.open.size > 0, "action_order");
        need((d.answer === "applied") === (d.receipt !== null), "action_order");
        if (d.source === "person") {
          const g = received.get(d.decision);
          need(g?.record.kind === "reconcile" && g.wait.action === d.command && d.answer !== "unknown", "decision_mismatch");
          need(g.value === undefined || same(g.value, { answer: d.answer }), "payload_contradicts");
        } else need(d.decision === null, "decision_mismatch");
        if (d.answer !== "unknown") a.open.clear();
        if (d.answer === "applied") a.done = true;
        break;
      }
      case "action_cancelled": need(a && !a.done && a.open.size === 0, "action_order"); a.done = true; break;
      case "action_would_apply": need(a && !a.done && a.visits === 0 && ["test", "dry_run"].includes(accepted.mode), "action_order"); a.done = true; break;
      case "operation_claimed":
      case "operation_taken_over": need(!claims.has(d.operation), "claim_order"); claims.set(d.operation, d.command); break;
      case "operation_reused":
      case "operation_conflict":
      case "operation_held": need(!claims.has(d.operation) || claims.get(d.operation) !== d.command, "claim_order"); break;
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
  if (used.size !== decisions.size) throw new Refusal("decision_unreferenced");
  return { state, final: TERMINAL.has(state), decisions: used.size, protection, notes };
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
const LEDGER_SECRET = seed("ledger value");
const program = { format: "mandate/program/1.0", note: "a stand-in: this vector does not test programs" };
const packageDoc = { format: "mandate/package/1.0", program: digest(program), portable: null };
const PACKAGE = digest(packageDoc);
const BINDING = tagged(seed("binding"));
const TEMPLATE = tagged(seed("card template"));
const ADAPTER = tagged(seed("adapter"));
const mac = (name, value) => `hmac-sha256:${createHmac("sha256", LEDGER_SECRET).update(framed({ format: `mandate/${name}/1.0`, ...value })).digest("hex")}`;
const operation = (key) => mac("operation", { destination: "made-up", effect: "ledger.write", key });
const paramsMac = (params) => mac("operation-params", { params });

const signers = {};
const member = (name, alg, maker, who, roles) => {
  const k = maker(`${name} key`);
  const plain = alg === "ed25519";
  signers[name] = { ...k, entry: { key: tagged(sha(k.public)), member: who, roles, alg, public_key: b64(k.public), protection: plain ? "software" : "authenticator", rp_id: plain ? null : "localhost" } };
};
member("es256", "webauthn-es256", ecKey, "member_one", ["owner", "accounting"]);
member("rs256", "webauthn-rs256", rsaKey, "member_two", ["accounting"]);
member("touch_ed25519", "webauthn-ed25519", edKey, "member_three", ["owner", "accounting"]);
member("ed25519", "ed25519", edKey, "member_four", ["accounting"]);
member("stranger", "ed25519", edKey, "member_five", ["owner", "accounting"]);
const ledgerKey = edKey("ledger key");
const strangeKey = edKey("strange ledger key");
const LEDGER_KEY = tagged(sha(ledgerKey.public));
const known = ["es256", "rs256", "touch_ed25519", "ed25519"].map((n) => signers[n].entry);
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
  constructor({ name = "run", mode = "live", ledger = LEDGER, retention = null, limits = { asks: 5, seconds: 1800, spend: { USD: "2" }, tokens: 200000 }, features = [], pkg = PACKAGE } = {}) {
    Object.assign(this, { ledger, mode, events: [], anchors: [], decisions: [], evidence: [], payloads: new Map(), now: T0, revision: 0, salts: 0, nonces: 0, name, waits: {}, limits });
    this.run = `run_${seed(name).toString("hex").slice(0, 32)}`;
    this.ev("run_accepted", { features, package: pkg, binding: BINDING, workflow: "MatchInvoices", owner: "owner", mode, trigger: "manual", limits, input: this.slot("input", { month: { $month: "2026-11" } }), manifest: this.slot("manifest", { invoices: "C:/made-up/invoices" }), retention_days: retention });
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
    const record = { format: "mandate/decision/1.0", features: [], ledger: this.ledger, package: PACKAGE, binding: BINDING, run: null, revision: null, command: null, payload: null, shown: { locale: card.locale, template: card.template, text: card.text.commit }, member: s.entry.member, role: "accounting", key: s.entry.key, nonce: seed(`${this.name} nonce ${this.nonces}`).toString("hex"), at: time(this.now), expires: null, ...fields, ...how.record };
    const envelope = envelopeOf(record, s, how);
    how.after?.(envelope);
    const id = digest(envelope.record);
    this.decisions.push({ line: "decision", id, envelope });
    return id;
  }
  approvePackage(how = {}) {
    const card = this.card("Kargo fişlerini eşleştirir. En çok 2,00 USD harcar.");
    const payload = this.slot("decision_payload", { mode: how.signedMode ?? this.mode });
    const signer = how.signer ?? "es256";
    const decision = this.sign({ kind: "approve_package", role: "owner", subject: PACKAGE, payload: payload.commit }, card, signer, how);
    return this.ev("package_approved", { decision, mode: this.mode, card, payload, origin: signers[signer].entry.alg === "ed25519" ? null : ORIGIN });
  }
  start(how = {}) {
    if (["live", "supervised"].includes(this.mode) && !how.skipApproval) this.approvePackage(how);
    this.ev("tariff_recorded", { tariff: this.slot("tariff", { model: "made-up", usd_per_mtok: "3" }, null, "public") });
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
  prove(command, criterion, method, passed, decision = null) {
    const record = { format: "mandate/evidence/1.0", features: [], ledger: this.ledger, run: this.run, package: PACKAGE, command, contract: "SameAmount", contract_digest: tagged(seed("contract")), criterion, method, passed, subject: this.slot("subject", { invoice: "F-1", total: { $currency: "TRY", $money: "1250" } }), detail: null, decision, at: time(this.now), key: LEDGER_KEY };
    const id = digest(record);
    this.evidence.push({ line: "evidence", id, record, sig: b64(ledgerKey.sign(framed(record))) });
    this.ev("evidence_recorded", { evidence: id, command, contract: record.contract, criterion, method, passed, decision });
    return id;
  }
  open(command, kind, text, { action = null, minutes = 60, hidden = 0, role = "accounting", unseen = false } = {}) {
    const deadline = minutes === null ? null : time(this.now + minutes * 60000);
    const e = this.ev("wait_opened", { command, kind, role, action, request: this.slot("request", { text }), deadline });
    const w = { subject: this.events.at(-1).hash, deadline };
    this.waits[command] = w;
    this.hold ??= [];
    this.hold.push(() => { if (!unseen) { w.card = this.card(text, hidden); w.revision = this.revision; this.ev("card_shown", { command, card: w.card }); } });
    return e;
  }
  pause(waits) { this.ev("run_waiting", { waits }); this.show(); }
  show() { for (const f of this.hold.splice(0)) f(); }
  decide(command, kind, signer, value, how = {}) {
    const w = this.waits[command];
    const payload = value === undefined ? null : this.slot("decision_payload", value);
    const origin = signers[signer].entry.alg === "ed25519" ? null : ORIGIN;
    const card = w.card ?? this.card("görülmedi");
    const id = this.sign({ kind, run: this.run, revision: w.revision ?? this.revision, command, subject: w.subject, payload: payload?.commit ?? null, expires: w.deadline }, card, signer, how);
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
    const header = { line: "header", format: "mandate/export/1.0", features: [], ledger: this.ledger, run: this.run, package: PACKAGE, binding: BINDING, exported_at: time(this.now + 60000), counts: {} };
    return copy([header, { line: "package", document: packageDoc, program }, ...this.events, ...this.anchors, ...this.decisions, ...this.evidence, ...payloads]);
  }
}

function sealed(lines, { key = ledgerKey, recount = true } = {}) {
  if (recount) lines[0].counts = Object.fromEntries([["events", "event"], ["anchors", "anchor"], ["decisions", "decision"], ["evidence", "evidence"], ["payloads", "payload"]].map(([n, k]) => [n, lines.filter((l) => l.line === k).length]));
  const body = Buffer.from(lines.map((l) => `${canon(l)}\n`).join(""));
  const statement = { format: "mandate/seal/1.0", ledger: lines[0].ledger, run: lines[0].run, lines: lines.length, digest: tagged(sha(body)), at: lines[0].exported_at, key: tagged(sha(key.public)) };
  return Buffer.concat([body, Buffer.from(`${canon({ line: "seal", statement, sig: b64(key.sign(framed(statement))) })}\n`)]);
}

function fullRun(name, how = {}) {
  const r = new Run({ name, ...how.options });
  r.start(how.start);
  r.command("/clock", "clock", {}, { $date: "2026-12-01" });
  r.command("/read", "file", { file: "F-1.xml" }, { total: { $currency: "TRY", $money: "1250" } });
  r.ev("map_started", { command: "/map", items: 1, parallel: 1 });
  r.command("/map[0]", "infer", { prompt: "Toplamı yaz.", text: "Toplam 1.250,00 TL" }, { $inferred: { total: "1250" } }, { spend: { USD: "0.0021" }, tokens: 412 }, { reserved: { spend: { USD: "0.01" }, tokens: 2000 } });
  r.ev("map_ended", { command: "/map", succeeded: 1, failed: 0 });
  r.failed = r.prove("/check[0]", "amount", "static", false);
  const proof = r.prove("/check[1]", "amount", "static", true);
  r.open("/ask", "answer", "F-2 için ne yapılsın?");
  r.open("/verify/person", "approve", "Tutar 1.250,00 TL. Uygun mu?");
  r.pause(["/ask", "/verify/person"]);
  r.decide("/ask", "answer", "ed25519", { $enum: "Choice.pay" }, how.answer);
  const yes = r.decide("/verify/person", "approve", "rs256", undefined, how.verify);
  r.prove("/verify", "seen", "human.approve", true, yes);
  r.ev("run_running");
  const params = { file: "sonuc.xlsx", rows: 1 };
  const op = operation("sonuc-2026-11");
  r.ev("operation_claimed", { command: "/write", operation: op, params: paramsMac(params) });
  r.ev("action_prepared", { command: "/write", operation: op, effect: "fs.write_new", adapter: ADAPTER, irreversible: false, retry: "reconcilable", params: r.slot("params", params), files: [r.file("made-up workbook\n")], evidence: [how.badProof ? r.failed : proof] });
  r.open("/write/authorize", "approve", "sonuc.xlsx yazılacak: 1 satır, toplam 1.250,00 TL.", { action: "/write", hidden: how.hidden ?? 0, unseen: how.unseen });
  r.pause(["/write/authorize"]);
  how.beforeApprove?.(r);
  const go = r.decide("/write/authorize", how.kind ?? "approve", "touch_ed25519", undefined, how.approve);
  r.ev("action_authorized", { command: "/write", by: "person", decision: go, expires: r.waits["/write/authorize"].deadline });
  r.ev("run_running");
  if (how.skipDispatch) return r;
  r.ev("action_committed", { command: "/write", visit: 1, fence: 1 }, how.commit);
  r.ev("action_confirmed", { command: "/write", visit: 1, receipt: r.slot("receipt", { $receipt: { bytes: 17, digest: tagged(sha("made-up workbook\n")), file: "sonuc.xlsx", output: "reports" } }) });
  if (how.stopBeforeEnd) return r;
  r.output = r.file("made-up workbook\n");
  r.ev("run_succeeded", { result: r.slot("result", null), outputs: [r.output] });
  return r;
}

function hardRun(name, how = {}) {
  const r = new Run({ name, limits: { asks: 5, spend: { USD: "1" }, tokens: 1000 } });
  r.start();
  r.command("/one", "infer", { text: "made-up" }, undefined, null, { reserved: { spend: { USD: "0.5" } } });
  r.ev("command_throttled", { command: "/one", attempt: 1 });
  r.command("/one", "infer", { text: "made-up" }, undefined, null, { attempt: 2, reserved: { spend: { USD: "0.5" } } });
  r.ev("lease_acquired", { fence: 2, reason: "takeover" });
  if (!how.skipPossible) r.ev("charge_possible", { command: "/one", attempt: 2, reserved: { spend: { USD: "0.5" } } });
  r.ev("command_dispatched", { command: "/one", attempt: 3, kind: "infer", request: r.slot("request", { text: "made-up" }), reserved: { spend: { USD: "0.5" } } });
  r.ev("command_completed", { command: "/one", attempt: 3, outcome: "failed", fault: "schema_mismatch", result: null, cost: null });
  r.ev("violation", { command: "/one", code: "schema_mismatch", detail: r.slot("detail", "beklenen alan yok: total") });
  r.ev("budget_exceeded", { episode: 1, dimension: "spend", currency: "USD" });
  r.open("/budget@1", "budget", "Harcama sınırı doldu. 2,00 USD olsun mu?", { minutes: null, role: "accounting" });
  r.pause(["/budget@1"]);
  r.ev("decision_refused", { command: "/budget@1", reason: "signature_invalid", key: null });
  const to = { asks: 5, spend: { USD: "2" }, tokens: 1000 };
  const more = r.decide("/budget@1", "raise_limits", "es256", to);
  r.ev("limits_raised", { decision: more, from: r.limits, to: how.to ?? to });
  r.ev("run_running");
  const op = operation("payment-42");
  const owner = { owner_run: `run_${seed("owner run").toString("hex").slice(0, 32)}`, owner_event: tagged(seed("owner event")) };
  r.ev("operation_reconciled", { command: "/send", operation: op, ...owner, answer: "not_applied" });
  r.ev("operation_taken_over", { command: "/send", operation: op, params: paramsMac({ amount: "1250" }), ...owner, reason: "owner_cancelled" });
  r.ev("action_prepared", { command: "/send", operation: op, effect: "ledger.write", adapter: ADAPTER, irreversible: how.irreversible ?? false, retry: how.retry ?? "non_retryable", params: r.slot("params", { amount: "1250" }), files: [], evidence: [] });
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
  const no = r.decide("/send/reconcile", "reconcile", "rs256", { answer: "not_applied" });
  r.ev("action_reconciled", { command: "/send", answer: how.contradict ? "applied" : "not_applied", source: "person", decision: no, receipt: how.contradict ? r.slot("receipt", {}) : null });
  r.ev("lease_acquired", { fence: 3, reason: "resume" });
  r.ev("run_running");
  allow(15);
  r.ev("action_committed", { command: "/send", visit: 3, fence: how.oldFence ? 2 : 3 });
  r.ev("action_rejected", { command: "/send", visit: 3, fault: "period_closed", detail: null });
  for (const [type, extra] of [["operation_reused", { receipt: r.slot("receipt", { no: "42" }) }], ["operation_conflict", {}], ["operation_held", { reason: "owner_active" }]]) r.ev(type, { command: `/${type}`, operation: operation(type), ...owner, ...extra });
  r.ev("asks_exhausted", { command: "/ask9", limit: 5 });
  r.ev("run_failed", { fault: "period_closed", command: "/send", detail: null });
  r.ev("charge_settled", { command: "/one", attempt: 2, cost: { spend: { USD: "0.4" } } });
  r.ev("charge_settled", { command: "/one", attempt: 3, cost: { spend: { USD: "0.1" } } });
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
  if (!how.leaveOpen) r.ev("wait_closed", { command: "/w2", reason: "halted" });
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
  no("other-package", "The package in the file is not the one the run began with.", "package_mismatch", changed(full, (l) => { l[1].program.note = "another program"; l[1].document.program = digest(l[1].program); }), 1);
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
  extra.sign({ kind: "approve_package", role: "owner", subject: PACKAGE, payload: tagged(seed("nothing")) }, extra.card("made-up"), "es256");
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
  no("declined-and-sent", "The person declined and the action was authorized.", "authorization_missing", fullRun("declined", { kind: "decline" }));
  no("package-not-approved", "A live run began without an approval of its package.", "package_not_approved", fullRun("not-approved", { start: { skipApproval: true } }));
  no("other-mode", "The person approved supervised runs and the event says live.", "payload_contradicts", fullRun("other-mode", { start: { signedMode: "supervised" } }));

  no("limits-beyond-decision", "The budget was raised further than the person signed.", "payload_contradicts", hardRun("limits", { to: { asks: 5, spend: { USD: "3" }, tokens: 1000 } }));
  no("blind-resend", "A send with no answer is sent again though its class forbids it.", "resend_forbidden", hardRun("blind", { blindResend: true }));
  no("open-action-at-end", "The run ends as succeeded while a send has no answer.", "open_action_at_end", hardRun("open-end", { endOpen: true }));
  no("contradicted-person", "The person said not applied and the journal says applied.", "payload_contradicts", hardRun("contradict", { contradict: true }));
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
  const prepared = (x, extra = {}) => { x.ev("action_prepared", { command: "/a", operation: null, effect: "ledger.write", adapter: ADAPTER, irreversible: false, retry: "idempotent", params: x.slot("params", {}), files: [], evidence: [], ...extra }); x.ev("action_authorized", { command: "/a", by: "policy", decision: null, expires: time(x.now + 900000) }); };
  const send = (x, visit = 1) => x.ev("action_committed", { command: "/a", visit, fence: 1 });
  ok("same-key-resend", "An idempotent action is sent again with the first send still unanswered.", simple("resend", (x) => { prepared(x); send(x); send(x, 2); x.ev("action_confirmed", { command: "/a", visit: 2, receipt: x.slot("receipt", {}) }); }), { state: "running" });
  no("refused-after-unknown", "A refusal of the second send does not settle the first.", "action_order", simple("refused-second", (x) => { prepared(x); send(x); send(x, 2); x.ev("action_rejected", { command: "/a", visit: 2, fault: "made_up", detail: null }); }), 10);
  no("not-sent-keeps-unknown", "The second send never left; the first is still open at the end.", "open_action_at_end", simple("not-sent", (x) => { prepared(x); send(x); send(x, 2); x.ev("action_not_sent", { command: "/a", visit: 2 }); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); }), 11);
  no("confirmed-twice", "One send is confirmed twice.", "action_order", simple("twice", (x) => { prepared(x); send(x); for (let i = 0; i < 2; i += 1) x.ev("action_confirmed", { command: "/a", visit: 1, receipt: x.slot("receipt", {}) }); }), 10);
  no("send-after-stop", "Something is sent after the run was asked to stop.", "send_after_stop", simple("after-stop", (x) => { prepared(x); x.ev("cancel_requested", { by: "person" }); send(x); }), 9);
  no("claim-missing", "A keyed action is sent without its claim.", "claim_missing", simple("no-claim", (x) => { prepared(x, { operation: operation("k") }); send(x); }), 8);
  no("claimed-twice", "Two commands claim one operation.", "claim_order", simple("claims", (x) => { for (const command of ["/a", "/b"]) x.ev("operation_claimed", { command, operation: operation("k"), params: paramsMac({}) }); }), 7);
  no("wrong-state-order", "A run goes from accepted to succeeded.", "run_order", (() => { const x = new Run({ name: "order" }); x.ev("run_succeeded", { result: x.slot("result", null), outputs: [] }); return x; })(), 2);
  no("decision-reused", "One decision is used for two events.", "decision_reused", (() => { const x = new Run({ name: "reuse" }); const e = x.approvePackage(); x.ev("package_approved", copy(e.data)); return x; })(), 3);
  no("changed-decision-id", "A decision line carries another id.", "decision_mismatch", changed(full, (l) => { l.find((x) => x.line === "decision").id = tagged(seed("another id")); }));
  no("limits-from-other", "The raise starts from limits that the run did not have.", "limits_mismatch", (() => { const x = hardRun("limits-from"); const l = x.lines(); const e = eventLine(l, "limits_raised"); e.event.data.from.tokens = 1001; rehash(l, e.event.seq); for (const a of l.filter((y) => y.line === "anchor" && y.statement.seq > e.event.seq)) { a.statement.hash = l.find((y) => y.line === "event" && y.event.seq === a.statement.seq).hash; a.sig = b64(ledgerKey.sign(framed(a.statement))); } return sealed(l); })());
  no("anchor-of-other-event", "An anchor over an event that is never anchored.", "anchor_unreferenced", changed(full, (l) => { const e = eventLine(l, "lease_acquired"); const statement = { format: "mandate/anchor/1.0", ledger: LEDGER, run: full.run, seq: e.event.seq, hash: e.hash, at: e.event.at, key: LEDGER_KEY }; const i = l.findIndex((x) => x.line === "anchor" && x.statement.seq > e.event.seq); l.splice(i, 0, { line: "anchor", statement, sig: b64(ledgerKey.sign(framed(statement))) }); }), seqOf(full, "lease_acquired"));
  no("extra-evidence", "An evidence record that no event names.", "evidence_unreferenced", (() => { const x = new Run({ name: "extra-evidence" }); x.start(); x.prove("/c", "amount", "static", true); x.ev("x_note", { subject: x.evidence[0].record.subject }); x.events = x.events.filter((l) => l.event.type !== "evidence_recorded"); const l = x.lines(); eventLine(l, "x_note").event.seq = 6; rehash(l, 6); return sealed(l); })());
  no("erased-in-no-order", "The list of erased payloads is not sorted.", "erasure_mismatch", (() => { const x = dryRun("unsorted"); const two = [inputOf(x), commitOf(x, "run_accepted", (d) => d.manifest)]; x.erase(two, { listed: two.sort().reverse() }); return x; })());
  unread("missing-member", "An event lacks a member.", "missing_field", changed(full, (l) => { delete eventLine(l, "lease_acquired").event.data.reason; }));
  unread("bad-time", "30 February.", "time", changed(full, (l) => { eventLine(l, "lease_acquired").event.at = "2026-02-30T09:00:00.000Z"; }));
  unread("not-json", "A line that is not JSON.", "syntax", Buffer.concat([good, Buffer.from("{\n")]));
  const deep = (n) => { let v = 0; for (let i = 0; i < n; i += 1) v = [v]; return v; };
  ok("deepest", "A payload value as deep as a line allows.", simple("deepest", (x) => x.ev("violation", { command: null, code: "made_up", detail: x.slot("detail", deep(62)) })));
  unread("too-deep", "A value one deeper.", "depth", Buffer.concat([good, Buffer.from(`${JSON.stringify(deep(64))}\n`)]));

  unsupported("unknown-feature", "The run needs a feature this format only reserves.", "unsupported_feature", new Run({ name: "feature", features: ["journal.schedule"] }));
  unsupported("unknown-export-feature", "The export needs an unknown feature.", "unsupported_feature", changed(full, (l) => { l[0].features = ["export.made_up"]; }));
  const odd = dryRun("unknown-event");
  odd.ev("made_up", {});
  unsupported("unknown-event", "An event type that the format does not have.", "unknown_event", odd);
  unsupported("old-export", "An export of format 0.1.", "unsupported_format", Buffer.from("{\n  \"format\": \"mandate/journal-export/0.1\",\n  \"run\": \"r1\"\n}\n"));
  return list;
}

function decisionCases() {
  const list = [];
  const shown = { locale: "tr-TR", template: TEMPLATE, text: tagged(seed("card text")) };
  const base = { ledger: LEDGER, package: PACKAGE, binding: BINDING, run: `run_${seed("decision run").toString("hex").slice(0, 32)}`, revision: 3, command: "/write/authorize", subject: tagged(seed("wait event")), payload: null, expires: time(T0 + 3600000) };
  const context = { ...base, kinds: ["approve", "decline"], role: "accounting", shown, hidden: 0, origin: ORIGIN, at: time(T0 + 60000) };
  const make = (signer, how = {}) => envelopeOf({ format: "mandate/decision/1.0", features: [], kind: "approve", ...base, shown: copy(shown), member: signers[signer].entry.member, role: "accounting", key: signers[signer].entry.key, nonce: seed("decision nonce").toString("hex"), at: time(T0), ...how.record }, signers[signer], how);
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
  put("payload-mismatch", "The answer is not the one signed.", make("ed25519", { record: { kind: "answer", payload: tagged(seed("yes")) } }), "payload_mismatch", { kinds: ["answer"], payload: tagged(seed("no")) });
  put("other-role", "The question was for another role.", make("es256"), "wrong_role", { role: "owner" });
  put("expired", "Received after the deadline.", make("ed25519"), "expired", { at: time(T0 + 3600001) });
  put("at-deadline", "Received in the last millisecond.", make("ed25519"), null, { at: time(T0 + 3600000) });
  put("hidden-field", "The card hid a field from the role.", make("ed25519"), "not_visible_to_role", { hidden: 1 });

  return list;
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

const KEYED = [["operation", { destination: "made-up", effect: "ledger.write", key: "payment-42" }], ["idempotency", { destination: "made-up", effect: "ledger.write", key: "payment-42" }], ["operation-params", { params: { amount: "1250" } }]];
const keyed = () => ({ about: "Keyed values. The 32 byte secret is the SHA-256 of these words.", words: "made-up ledger value", values: KEYED.map(([name, rest]) => ({ statement: { format: `mandate/${name}/1.0`, ...rest }, result: mac(name, rest) })) });
const text = (v) => `${JSON.stringify(v, null, 1)}\n`;
function build() {
  const files = new Map([["journal/trust.json", Buffer.from(text(TRUST))]]);
  const cases = journalCases().map(({ name, why, bytes, expect }) => { files.set(`journal/${name}.ndjson`, bytes); return { file: `${name}.ndjson`, why, expect }; });
  files.set("journal/keyed.json", Buffer.from(text(keyed())));
  files.set("journal/index.json", Buffer.from(text({ about: "Exports read with trust.json. Written and checked by make-b.mjs.", cases })));
  const list = decisionCases();
  const es = known[0];
  const keys = { known, wrong_id: [{ ...es, public_key: signers.touch_ed25519.entry.public_key }], mistyped: [{ ...es, key: signers.touch_ed25519.entry.key, public_key: signers.touch_ed25519.entry.public_key }] };
  const swap = list.find((c) => c.keys === "mistyped");
  swap.envelope = envelopeOf({ ...swap.envelope.record, key: keys.mistyped[0].key }, signers.es256);
  files.set("decision/cases.json", Buffer.from(text({ about: "One decision each, with what the reader expects. Written and checked by make-b.mjs.", keys, cases: list })));
  return files;
}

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
