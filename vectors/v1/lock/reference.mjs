import {
  Refusal, checkCarried, checkDigest, compareUtf16, decimal, digest, fromBase64url, has, isObject, money, parse, rawDigest, readCanonical, refuse, time, verifyEd25519, write,
} from "../canonical/reference.mjs";
import { LIBRARIES, NAME, PATH, VERSION, array, checkProgram, programDigest, shape, sortedSet, string } from "../ir/reference.mjs";
import { decodeText, readProgramText } from "../ir/text.mjs";

const LINE = "--- mandate portable 1.0";
const LIMIT = 1048576;
const HOOKS = { shadow: "shadow", question_rate: "question_rate" };
const TARGETS = ["linux-aarch64", "linux-x86_64", "macos-aarch64", "macos-x86_64", "windows-x86_64"];
const integer = (v, min, max = Number.MAX_SAFE_INTEGER) =>
  Number.isSafeInteger(v) && v >= min && v <= max ? v : refuse("wrong_shape", String(v));
const oneOf = (v, list) => (list.includes(v) ? v : refuse("wrong_shape", String(v)));
const map = (v) => (isObject(v) ? Object.keys(v).sort(compareUtf16) : refuse("wrong_shape", "an object expected"));
const filled = (v) => (typeof v === "string" && v !== "" ? v : refuse("wrong_shape", "a text expected"));
export function format(d, name) {
  if (!isObject(d)) refuse("wrong_shape");
  if (!has(d, "format")) refuse("missing_field", "format");
  if (d.format !== `mandate/${name}/1.0`) refuse("unsupported_format", String(d.format));
}

export function split(bytes) {
  const s = decodeAny(bytes);
  let at = 0;
  while (at < s.length) {
    let end = s.indexOf("\n", at);
    if (end < 0) end = s.length;
    const line = s.slice(at, end).replace(/\r$/, "");
    if (line.startsWith("--- mandate")) {
      if (line !== LINE) refuse("unsupported_trailer", line);
      const rest = s.slice(end + 1).replace(/\r?\n$/, "");
      if (rest === "" || /[\r\n]/.test(rest)) refuse("trailer");
      return { program: s.slice(0, at), portable: rest };
    }
    at = end + 1;
  }
  return { program: s, portable: null };
}
function decodeAny(bytes) {
  if (bytes.length > 2 * LIMIT + 64) refuse("size");
  const parts = [];
  for (let i = 0; i < bytes.length; i += LIMIT) parts.push(bytes.subarray(i, i + LIMIT));
  return parts.length === 1 ? decodeText(bytes) : new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

export function checkPortable(d) {
  checkCarried(d);
  format(d, "portable");
  shape(d, ["adapters", "assurance", "format", "isolation", "libraries", "lineage", "signatures"]);
  for (const [kind, member] of [["libraries", "digest"], ["adapters", "manifest"]]) {
    for (const n of map(d[kind])) {
      if (!PATH.test(n) || n.startsWith("adapters.") !== (kind === "adapters")) refuse("wrong_shape", n);
      shape(d[kind][n], [member, "version"]);
      checkDigest(d[kind][n][member]);
      string(d[kind][n].version, VERSION);
    }
  }
  checkAssurance(d.assurance);
  if (d.isolation === "isolated") refuse("unavailable_isolation");
  oneOf(d.isolation, ["defined"]);
  if (d.lineage !== null) checkDigest(d.lineage);
  for (const s of array(d.signatures)) {
    shape(s, ["at", "public_key", "scheme", "signature"]);
    if (s.scheme === "webauthn") refuse("unsupported_feature", "webauthn");
    if (s.scheme !== "ed25519") refuse("unknown_scheme", String(s.scheme));
    time(s.at);
    fromBase64url(s.signature);
  }
  sortedSet(d.signatures, keyId);
}
function checkAssurance(a) {
  shape(a, ["retest", "sample_rows", "supervised_runs"], [], HOOKS);
  if (a.retest === "ask") refuse("unsupported_feature", "ask");
  oneOf(a.retest, ["auto", "stop"]);
  integer(a.sample_rows, 0, 1000);
  integer(a.supervised_runs, 0);
}
export const keyId = (s) => rawDigest(fromBase64url(s.public_key));
export function strictest(...settings) {
  settings.forEach(checkAssurance);
  return {
    retest: settings.some((x) => x.retest === "stop") ? "stop" : "auto",
    sample_rows: Math.max(...settings.map((x) => x.sample_rows)),
    supervised_runs: Math.max(...settings.map((x) => x.supervised_runs)),
  };
}
export const packageDocument = (program, d) => ({
  format: "mandate/package/1.0",
  program: programDigest(program),
  libraries: d.libraries,
  adapters: d.adapters,
  assurance: d.assurance,
  isolation: d.isolation,
});
export const statement = (K, d, s) => ({ format: "mandate/preparer/1.0", at: s.at, key: keyId(s), lineage: d.lineage, package: K });

export function checkPins(program, d, libraries) {
  const wanted = { adapters: new Set(), libraries: new Set() };
  const queue = program.uses.map((u) => u.from);
  while (queue.length) {
    const n = queue.shift();
    const kind = n.startsWith("adapters.") ? "adapters" : "libraries";
    if (wanted[kind].has(n)) continue;
    wanted[kind].add(n);
    if (!has(d[kind], n)) refuse("pin_missing", n);
    if (kind === "adapters") continue;
    const document = libraries.find((x) => x.name === n);
    if (!document || libraryDigest(document) !== d.libraries[n].digest || document.version !== d.libraries[n].version) refuse("library_mismatch", n);
    for (const r of map(document.requires)) {
      if (!has(d.libraries, r)) refuse("pin_missing", r);
      if (d.libraries[r].digest !== document.requires[r]) refuse("library_mismatch", r);
      queue.push(r);
    }
  }
  for (const kind of ["adapters", "libraries"]) for (const n of map(d[kind])) if (!wanted[kind].has(n)) refuse("pin_unused", n);
}

function finish(program, portable, libraries) {
  checkPortable(portable);
  checkPins(program, portable, libraries);
  const K = digest(packageDocument(program, portable));
  for (const s of portable.signatures) verifyEd25519(s.public_key, s.signature, statement(K, portable, s));
  return { program_digest: programDigest(program), package_digest: K };
}
export function openText(bytes, libraries) {
  const { program, portable } = split(bytes);
  const p = readProgramText(decodeText(Buffer.from(program, "utf8")));
  if (portable === null) refuse("not_locked", programDigest(p));
  if (Buffer.byteLength(portable) > LIMIT) refuse("size");
  return finish(p, readCanonical(Buffer.from(portable, "utf8")), libraries);
}
export function openSource(bytes, libraries) {
  const d = parse(bytes);
  format(d, "source");
  shape(d, ["format", "portable", "program"]);
  checkProgram(d.program);
  return finish(d.program, d.portable, libraries);
}

export function checkLibrary(d) {
  format(d, "library");
  shape(d, ["format", "intrinsics", "modules", "name", "requires", "version"]);
  string(d.name, PATH);
  string(d.version, VERSION);
  for (const k of ["modules", "requires"]) {
    for (const n of map(d[k])) {
      string(n, PATH);
      checkDigest(d[k][n]);
    }
  }
  const want = d.name === "std.table" ? Object.keys(LIBRARIES["std.table"]).sort(compareUtf16) : [];
  if (write(array(d.intrinsics)) !== write(want)) refuse("intrinsics");
}
export function libraryDigest(d) {
  checkLibrary(d);
  return digest(d);
}

const TYPES = ["array", "boolean", "integer", "null", "object", "string"];
const count = (v, min) => Number.isSafeInteger(v) && v >= min;
const WORDS = {
  type: (v) => TYPES.includes(v),
  properties: (v) => isObject(v) && Object.values(v).every((x) => !checkSchema(x)),
  required: (v) => Array.isArray(v) && v.every((x) => typeof x === "string"),
  additionalProperties: (v) => typeof v === "boolean",
  items: (v) => !checkSchema(v),
  enum: (v) => Array.isArray(v) && v.length > 0,
  const: () => true,
  minimum: (v) => count(v, Number.MIN_SAFE_INTEGER),
  maximum: (v) => count(v, Number.MIN_SAFE_INTEGER),
  minLength: (v) => count(v, 0),
  maxLength: (v) => count(v, 0),
  minItems: (v) => count(v, 0),
  maxItems: (v) => count(v, 0),
  title: (v) => typeof v === "string",
  description: (v) => typeof v === "string",
};
function checkSchema(s) {
  if (!isObject(s)) refuse("adapter_schema", "a schema is an object");
  if (has(s, "enum") && has(s, "const")) refuse("adapter_schema", "const");
  for (const [word, v] of Object.entries(s)) if (!has(WORDS, word) || !WORDS[word](v)) refuse("adapter_schema", word);
}
export function checkAdapter(d) {
  format(d, "adapter");
  shape(d, ["destinations", "format", "isolation", "name", "operations", "secrets", "targets", "version"]);
  if (!string(d.name, PATH).startsWith("adapters.")) refuse("wrong_shape", d.name);
  string(d.version, VERSION);
  if (map(d.targets).length === 0) refuse("wrong_shape", "targets");
  for (const n of map(d.targets)) {
    oneOf(n, TARGETS);
    shape(d.targets[n], ["bytes", "digest"]);
    integer(d.targets[n].bytes, 1);
    checkDigest(d.targets[n].digest);
  }
  if (d.isolation === "isolated") refuse("unavailable_isolation");
  oneOf(d.isolation, ["defined"]);
  for (const x of array(d.destinations)) {
    shape(x, ["company", "country", "host"]);
    filled(x.company);
    string(x.country, /^[A-Z]{2}$/);
    string(x.host, /^[a-z0-9.-]+$/);
  }
  sortedSet(d.destinations, write);
  for (const x of array(d.secrets)) string(x, /^[A-Z][A-Z0-9_]*$/);
  sortedSet(d.secrets);
  if (map(d.operations).length === 0) refuse("wrong_shape", "operations");
  for (const n of map(d.operations)) {
    string(n, NAME);
    const o = d.operations[n];
    shape(o, ["effect", "input_schema", "key", "output_bytes", "output_schema", "reconcile", "retry", "time_ms", "touches"]);
    oneOf(o.effect, ["read_only", "write", "irreversible"]);
    oneOf(o.retry, ["read_only", "idempotent", "reconcilable", "non_retryable"]);
    for (const s of [o.input_schema, o.output_schema]) {
      map(s);
      checkSchema(s);
    }
    integer(o.output_bytes, 1);
    integer(o.time_ms, 1);
    for (const x of array(o.touches)) oneOf(x, ["input", "output"]);
    sortedSet(o.touches);
    if (o.key !== null) string(o.key, NAME);
    if (o.reconcile !== null) string(o.reconcile, NAME);
    const wrong = (what) => refuse("operation", `${n}: ${what}`);
    if ((o.effect === "read_only") !== (o.retry === "read_only")) wrong("retry");
    if ((o.key !== null) !== ["idempotent", "reconcilable"].includes(o.retry)) wrong("key");
    if (o.key !== null && !has(o.input_schema.properties ?? {}, o.key)) wrong("key");
    if ((o.reconcile !== null) !== (o.retry === "reconcilable")) wrong("reconcile");
    if (o.reconcile !== null && !(has(d.operations, o.reconcile) && d.operations[o.reconcile].effect === "read_only")) wrong("reconcile");
    if (o.effect === "read_only" && o.touches.includes("output")) wrong("touches");
  }
}

function checkModel(m) {
  shape(m, ["destination", "effort", "endpoint", "max_output_tokens", "model", "provider", "revision", "secret"]);
  if (m.revision !== null) filled(m.revision);
  string(m.provider, /^[a-z][a-z0-9_]*$/);
  filled(m.model);
  if (m.effort !== null) filled(m.effort);
  if (m.secret !== null) filled(m.secret);
  integer(m.max_output_tokens, 1);
  let u;
  try {
    u = new URL(string(m.endpoint));
  } catch (e) {
    if (e instanceof Refusal) throw e;
    refuse("binding", "endpoint");
  }
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(u.hostname);
  if (!(u.protocol === "https:" || (u.protocol === "http:" && local)) || u.username || u.password || /[?#]/.test(m.endpoint)) refuse("binding", "endpoint");
  if (m.destination !== null) {
    shape(m.destination, ["company", "country"]);
    filled(m.destination.company);
    string(m.destination.country, /^[A-Z]{2}$/);
  }
  if ((m.destination === null) !== local) refuse("binding", "destination");
}
export function checkBinding(d) {
  format(d, "binding");
  shape(d, ["format", "model", "package", "roles", "secrets"], ["models_by_step"]);
  checkDigest(d.package);
  if (d.model !== null) checkModel(d.model);
  if (has(d, "models_by_step")) {
    for (const n of map(d.models_by_step)) {
      string(n, NAME);
      checkModel(d.models_by_step[n]);
    }
    if (map(d.models_by_step).length === 0) refuse("binding", "models_by_step");
  }
  for (const n of map(d.roles)) {
    string(n, NAME);
    const keys = array(d.roles[n]);
    keys.forEach(checkDigest);
    if (keys.length === 0 || keys.some((k, i) => i > 0 && compareUtf16(keys[i - 1], k) >= 0)) refuse("binding", "roles");
  }
  for (const n of map(d.secrets)) {
    string(n, PATH);
    if (map(d.secrets[n]).length === 0) refuse("wrong_shape", "secrets");
    for (const k of map(d.secrets[n])) {
      string(k, /^[A-Z][A-Z0-9_]*$/);
      filled(d.secrets[n][k]);
    }
  }
}
export function modelSteps(program) {
  const out = [];
  const walk = (x) => {
    if (typeof x !== "object" || x === null) return;
    if (x.do === "let" && x.value.op === "call" && x.value.fn === "infer_each") out.push(x.name);
    if (Array.isArray(x.steps)) {
      walk(x.steps);
      return walk(x.result);
    }
    if (x.op === "if") return [x.cond, x.then, x.else].forEach(walk);
    Object.values(x).forEach(walk);
  };
  for (const d of Object.values(program.defs)) if (d.kind === "workflow") walk(d.body);
  return out;
}
export function sample(run, rows, most) {
  const rank = (row) => digest({ format: "mandate/sample/1.0", row, run });
  return Array.from({ length: rows }, (_, row) => [rank(row), row])
    .sort((a, b) => compareUtf16(a[0], b[0]))
    .slice(0, most)
    .map((x) => x[1])
    .sort((a, b) => a - b);
}
export function bind(program, K, adapters, d) {
  checkBinding(d);
  if (d.package !== K) refuse("binding_package");
  if ((d.model !== null) !== program.features.includes("infer")) refuse("binding", "model");
  if (has(d, "models_by_step")) {
    const steps = modelSteps(program);
    const own = map(d.models_by_step);
    if (own.some((n) => steps.filter((x) => x === n).length !== 1) || own.length === steps.length) refuse("binding", "models_by_step");
  }
  const roles = Object.keys(program.defs).filter((n) => program.defs[n].kind === "role").sort(compareUtf16);
  if (write(roles) !== write(map(d.roles))) refuse("binding", "roles");
  const need = {};
  for (const a of adapters) if (a.secrets.length) need[a.name] = a.secrets;
  const have = {};
  for (const n of map(d.secrets)) have[n] = map(d.secrets[n]);
  if (write(need) !== write(have)) refuse("binding", "secrets");
  return digest(d);
}

const KINDS = ["cache_read", "cache_write", "input", "output"];
export function checkTariff(d) {
  format(d, "tariff");
  shape(d, ["as_of", "bands", "currency", "format", "model", "provider", "source"]);
  time(d.as_of);
  money("0", d.currency);
  filled(d.model);
  string(d.provider, /^[a-z][a-z0-9_]*$/);
  shape(d.source, ["kind", "ref"]);
  oneOf(d.source.kind, ["endpoint", "table"]);
  filled(d.source.ref);
  let at = 0;
  for (const b of array(d.bands, 1)) {
    shape(b, ["from", "to", ...KINDS]);
    integer(b.from, 0, 1440);
    integer(b.to, 0, 1440);
    if (b.from !== at || b.to <= b.from) refuse("tariff", "bands");
    at = b.to;
    for (const k of KINDS) if (decimal(b[k]).negative) refuse("tariff", k);
  }
  if (at !== 1440) refuse("tariff", "bands");
}
const at18 = (t) => {
  const x = decimal(t);
  return BigInt(x.digits) * 10n ** BigInt(18 - x.scale);
};
const wholeUp = (sum) => Number((sum + 10n ** 18n - 1n) / 10n ** 18n);
export function cost(d, minute, byKind) {
  checkTariff(d);
  const band = d.bands.find((b) => b.from <= minute && minute < b.to);
  return wholeUp(KINDS.reduce((sum, k) => sum + BigInt(byKind[k]) * at18(band[k]), 0n));
}
export function reserve(d, tokensIn, tokensOut) {
  checkTariff(d);
  const top = (kinds) => d.bands.flatMap((b) => kinds.map((k) => at18(b[k]))).reduce((a, b) => (a > b ? a : b));
  return wholeUp(BigInt(tokensIn) * top(["cache_read", "cache_write", "input"]) + BigInt(tokensOut) * top(["output"]));
}
