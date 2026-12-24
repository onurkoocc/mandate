import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

export class Refusal extends Error {
  constructor(reason, detail = "") {
    super(detail ? `${reason}: ${detail}` : reason);
    this.reason = reason;
    this.detail = detail;
  }
}
export const refuse = (reason, detail) => {
  throw new Refusal(reason, detail);
};

export const MINOR = JSON.parse(
  readFileSync(new URL("../../../spec/v1/currencies.json", import.meta.url), "utf8"),
).minor_digits;

const MAX_DEPTH = 64;
const MAX_CARRIED_DEPTH = 60;
const MAX_COEFFICIENT = 2n ** 127n - 1n;
const MAX_SCALE = 18;
const NUMBER = /-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?/y;
const ESCAPES = { '"': '"', "\\": "\\", "/": "/", b: "\b", f: "\f", n: "\n", r: "\r", t: "\t" };

export const object = (entries = []) => {
  const out = Object.create(null);
  for (const [k, v] of entries) out[k] = v;
  return out;
};
export const has = (o, k) => Object.prototype.hasOwnProperty.call(o, k);
export const isObject = (v) => typeof v === "object" && v !== null && !Array.isArray(v);

export function readInteger(lexeme) {
  if (!/^-?(0|[1-9][0-9]*)$/.test(lexeme) || lexeme === "-0") refuse("number_form", lexeme);
  const n = BigInt(lexeme);
  if (n > 9007199254740991n || n < -9007199254740991n) refuse("number_range", lexeme);
  return Number(n);
}

export function parse(bytes, { number = readInteger, name = () => {} } = {}) {
  if (bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf) refuse("byte_order_mark");
  let s;
  try {
    s = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    refuse("invalid_utf8");
  }
  let i = 0;
  const space = () => {
    while (i < s.length && " \t\r\n".includes(s[i])) i++;
  };
  const string = () => {
    let out = "";
    i++;
    for (;;) {
      if (i >= s.length) refuse("syntax", "unterminated string");
      const c = s[i];
      if (c === '"') break;
      if (c < " ") refuse("syntax", "raw control character");
      if (c !== "\\") {
        out += c;
        i++;
        continue;
      }
      const e = s[i + 1];
      if (e === "u") {
        const hex = s.slice(i + 2, i + 6);
        if (!/^[0-9a-fA-F]{4}$/.test(hex)) refuse("syntax", "bad escape");
        out += String.fromCharCode(parseInt(hex, 16));
        i += 6;
      } else {
        if (e === undefined || !has(ESCAPES, e)) refuse("syntax", "bad escape");
        out += ESCAPES[e];
        i += 2;
      }
    }
    i++;
    if (!out.isWellFormed()) refuse("lone_surrogate");
    return out;
  };
  const value = (depth) => {
    if (depth > MAX_DEPTH) refuse("depth");
    space();
    const c = s[i];
    if (c === "{") {
      const out = object();
      i++;
      space();
      if (s[i] === "}") {
        i++;
        return out;
      }
      for (;;) {
        space();
        if (s[i] !== '"') refuse("syntax", "a name expected");
        const k = string();
        name(k);
        if (has(out, k)) refuse("duplicate_name", k);
        space();
        if (s[i++] !== ":") refuse("syntax", "a colon expected");
        out[k] = value(depth + 1);
        space();
        const d = s[i++];
        if (d === "}") return out;
        if (d !== ",") refuse("syntax", "a comma expected");
      }
    }
    if (c === "[") {
      const out = [];
      i++;
      space();
      if (s[i] === "]") {
        i++;
        return out;
      }
      for (;;) {
        out.push(value(depth + 1));
        space();
        const d = s[i++];
        if (d === "]") return out;
        if (d !== ",") refuse("syntax", "a comma expected");
      }
    }
    if (c === '"') return string();
    for (const [word, v] of [["true", true], ["false", false], ["null", null]]) {
      if (s.startsWith(word, i)) {
        i += word.length;
        return v;
      }
    }
    NUMBER.lastIndex = i;
    const m = NUMBER.exec(s);
    if (!m) refuse("syntax", "a value expected");
    i += m[0].length;
    return number(m[0]);
  };
  const out = value(1);
  space();
  if (i !== s.length) refuse("syntax", "text after the value");
  return out;
}

const deeper = (v, n) => n < 1 || (typeof v === "object" && v !== null && Object.values(v).some((x) => deeper(x, n - 1)));
export const checkCarried = (v) => (deeper(v, MAX_CARRIED_DEPTH) ? refuse("depth", "a carried document") : v);

const SHORT = { "\b": "\\b", "\t": "\\t", "\n": "\\n", "\f": "\\f", "\r": "\\r", '"': '\\"', "\\": "\\\\" };
const quote = (s) => {
  let out = '"';
  for (const c of s) {
    if (has(SHORT, c)) out += SHORT[c];
    else if (c < " ") out += `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`;
    else out += c;
  }
  return `${out}"`;
};
export const compareUtf16 = (a, b) => {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) {
    const d = a.charCodeAt(i) - b.charCodeAt(i);
    if (d) return d;
  }
  return a.length - b.length;
};
export function write(v) {
  if (v === null || typeof v === "boolean") return String(v);
  if (typeof v === "number") {
    if (!Number.isSafeInteger(v) || Object.is(v, -0)) refuse("number_form", String(v));
    return String(v);
  }
  if (typeof v === "string") return quote(v);
  if (Array.isArray(v)) return `[${v.map(write).join(",")}]`;
  return `{${Object.keys(v)
    .sort(compareUtf16)
    .map((k) => `${quote(k)}:${write(v[k])}`)
    .join(",")}}`;
}
export function readCanonical(bytes) {
  const v = parse(bytes);
  if (!Buffer.from(write(v), "utf8").equals(Buffer.from(bytes))) refuse("not_canonical");
  return v;
}

export const rawDigest = (bytes) => `sha256:${createHash("sha256").update(bytes).digest("hex")}`;
export const signedBytes = (document) => Buffer.from(`${document.format}\n${write(document)}`, "utf8");
export const digest = (document) => rawDigest(signedBytes(document));
export const isDigest = (v) => typeof v === "string" && /^sha256:[0-9a-f]{64}$/.test(v);
export const checkDigest = (v) => (isDigest(v) ? v : refuse("digest", String(v)));

export function decimal(text) {
  const m = typeof text === "string" && /^(-?)(0|[1-9][0-9]*)(?:\.([0-9]*[1-9]))?$/.exec(text);
  if (!m || text === "-0") refuse("decimal_form", String(text));
  const scale = (m[3] ?? "").length;
  if (scale > MAX_SCALE) refuse("decimal_scale", text);
  if (BigInt(m[2] + (m[3] ?? "")) > MAX_COEFFICIENT) refuse("decimal_range", text);
  return { negative: m[1] === "-", digits: m[2] + (m[3] ?? ""), scale };
}
export function money(amount, currency) {
  if (typeof currency !== "string" || !has(MINOR, currency)) refuse("currency", String(currency));
  if (decimal(amount).scale > MINOR[currency]) refuse("money_scale", `${amount} ${currency}`);
}
export function outsideDecimal(lexeme) {
  const m = /^(-?)([0-9]+)(?:\.([0-9]+))?(?:[eE]([+-]?)([0-9]+))?$/.exec(lexeme);
  const digits = (m[2] + (m[3] ?? "")).replace(/^0+/, "");
  if (digits === "") return "0";
  const trimmed = digits.replace(/0+$/, "");
  const exponentDigits = (m[5] ?? "0").replace(/^0+(?=.)/, "");
  const huge = exponentDigits.length > 9;
  if (huge) refuse(m[4] === "-" ? "decimal_scale" : "decimal_range", lexeme);
  const exponent = Number(`${m[4] ?? ""}${exponentDigits}`) - (m[3] ?? "").length + (digits.length - trimmed.length);
  if (-exponent > MAX_SCALE) refuse("decimal_scale", lexeme);
  if (trimmed.length + Math.max(exponent, 0) > 40) refuse("decimal_range", lexeme);
  let text = trimmed;
  if (exponent >= 0) text += "0".repeat(exponent);
  else {
    const p = trimmed.padStart(1 - exponent, "0");
    text = `${p.slice(0, exponent)}.${p.slice(exponent)}`;
  }
  text = m[1] + text;
  decimal(text);
  return text;
}
export function outsideInteger(lexeme) {
  let text;
  try {
    text = outsideDecimal(lexeme);
  } catch (e) {
    if (e.reason === "decimal_scale") refuse("not_whole", lexeme);
    if (e.reason === "decimal_range") refuse("number_range", lexeme);
    throw e;
  }
  if (text.includes(".")) refuse("not_whole", lexeme);
  return readInteger(text);
}

const DAYS = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
export function date(text) {
  const m = typeof text === "string" && /^([0-9]{4})-([0-9]{2})-([0-9]{2})$/.exec(text);
  if (!m) refuse("date", String(text));
  const [y, mo, d] = m.slice(1).map(Number);
  const leap = y % 4 === 0 && (y % 100 !== 0 || y % 400 === 0);
  if (y < 1 || mo < 1 || mo > 12 || d < 1 || d > DAYS[mo - 1] + (leap && mo === 2 ? 1 : 0)) refuse("date", text);
}
export function month(text) {
  const m = typeof text === "string" && /^([0-9]{4})-(0[1-9]|1[0-2])$/.exec(text);
  if (!m || m[1] === "0000") refuse("month", String(text));
}
export function time(text) {
  const m = typeof text === "string" && /^(.{10})T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]\.[0-9]{3}Z$/.exec(text);
  if (!m) refuse("time", String(text));
  try {
    date(m[1]);
  } catch {
    refuse("time", text);
  }
}

const NAME = /^[a-z][A-Za-z0-9_]{0,63}$/;
const TAGS = {
  $dec: ["$dec"],
  $money: ["$currency", "$money"],
  $currency: ["$currency"],
  $date: ["$date"],
  $month: ["$month"],
  $enum: ["$enum"],
  $some: ["$some"],
  $row: ["$row", "$source"],
  $source: ["$source"],
  $inferred: ["$inferred"],
  $receipt: ["$receipt"],
};
const text = (v) => (typeof v === "string" ? v : refuse("tag_shape"));
const members = (v, required, optional = []) =>
  isObject(v) &&
  required.every((k) => has(v, k)) &&
  Object.keys(v).every((k) => required.includes(k) || optional.includes(k));
function origins(list) {
  if (!Array.isArray(list) || list.length === 0) refuse("origin");
  const seen = new Set();
  for (const o of list) {
    if (!members(o, ["input", "name"], ["part", "row"])) refuse("origin");
    if (typeof o.input !== "string" || !NAME.test(o.input)) refuse("origin");
    if (typeof o.name !== "string" || o.name === "") refuse("origin");
    if (has(o, "part") && typeof o.part !== "string") refuse("origin");
    if (has(o, "row") && !(Number.isSafeInteger(o.row) && o.row >= 1)) refuse("origin");
    const key = write(o);
    if (seen.has(key)) refuse("origin", "twice");
    seen.add(key);
  }
}
export function checkValue(v) {
  if (v === null || ["boolean", "number", "string"].includes(typeof v)) return;
  if (Array.isArray(v)) return v.forEach(checkValue);
  const names = Object.keys(v).sort(compareUtf16);
  const tagged = names.filter((n) => n.startsWith("$"));
  if (tagged.length === 0) {
    for (const n of names) {
      if (!NAME.test(n)) refuse("field_name", n);
      checkValue(v[n]);
    }
    return;
  }
  const unknown = tagged.find((n) => !has(TAGS, n));
  if (unknown) refuse("unknown_tag", unknown);
  const tag = ["$money", "$row"].find((n) => tagged.includes(n)) ?? tagged[0];
  if (TAGS[tag].join() !== names.join()) refuse("tag_shape", names.join());
  switch (tag) {
    case "$dec":
      return void decimal(text(v.$dec));
    case "$money":
      return money(text(v.$money), text(v.$currency));
    case "$currency":
      return money("0", text(v.$currency));
    case "$date":
      return date(text(v.$date));
    case "$month":
      return month(text(v.$month));
    case "$enum":
      if (!/^[A-Z][A-Za-z0-9_]{0,63}\.[a-z][A-Za-z0-9_]{0,63}$/.test(text(v.$enum))) refuse("tag_shape");
      return;
    case "$some":
      return checkValue(v.$some);
    case "$row":
      if (!isObject(v.$row) || Object.keys(v.$row).some((n) => n.startsWith("$"))) refuse("tag_shape");
      checkValue(v.$row);
      return origins(v.$source);
    case "$source":
      return origins(v.$source);
    case "$inferred":
      if (isObject(v.$inferred) && has(v.$inferred, "$inferred")) refuse("tag_shape");
      return checkValue(v.$inferred);
    case "$receipt": {
      const r = v.$receipt;
      if (!members(r, ["bytes", "digest", "file", "output"])) refuse("tag_shape");
      if (!Number.isSafeInteger(r.bytes) || r.bytes < 0 || text(r.file) === "") refuse("tag_shape");
      if (!NAME.test(text(r.output))) refuse("tag_shape");
      return void checkDigest(r.digest);
    }
  }
}

export const commitment = (of, salt, value) => ({ format: "mandate/commitment/1.0", of, salt, value });
export function readCommitment(d, format = "mandate/commitment/1.0") {
  if (!isObject(d)) refuse("wrong_shape");
  if (!has(d, "format")) refuse("missing_field", "format");
  if (d.format !== format) refuse("unsupported_format", String(d.format));
  const known = ["format", "of", "salt", "value"];
  for (const k of Object.keys(d)) if (!known.includes(k)) refuse("unknown_field", k);
  for (const k of known) if (!has(d, k)) refuse("missing_field", k);
  if (typeof d.of !== "string" || !/^[a-z][a-z0-9_]*$/.test(d.of)) refuse("wrong_shape", "of");
  if (typeof d.salt !== "string" || !/^[0-9a-f]{64}$/.test(d.salt)) refuse("wrong_shape", "salt");
}

export function fromBase64url(text) {
  if (typeof text !== "string" || !/^[A-Za-z0-9_-]*$/.test(text)) refuse("base64url");
  const bytes = Buffer.from(text, "base64url");
  if (bytes.toString("base64url") !== text) refuse("base64url");
  return bytes;
}
const ED25519_SPKI = Buffer.from("302a300506032b6570032100", "hex");
const ORDER = 2n ** 252n + 27742317777372353535851937790883648493n;
const Q = 2n ** 255n - 19n;
const field = (a) => ((a % Q) + Q) % Q;
const power = (b, e) => {
  let r = 1n;
  for (let x = field(b); e > 0n; e >>= 1n, x = (x * x) % Q) if (e & 1n) r = (r * x) % Q;
  return r;
};
const inverse = (a) => power(a, Q - 2n);
const D = field(-121665n * inverse(121666n));
const ROOT = power(2n, (Q - 1n) / 4n);
const little = (bytes) => BigInt(`0x${Buffer.from(bytes).reverse().toString("hex")}`);
const bytes32 = (n) => Buffer.from(n.toString(16).padStart(64, "0"), "hex").reverse();
export const curve = {
  ORDER,
  little,
  bytes32,
  decode(bytes) {
    const n = little(bytes);
    const y = n & (2n ** 255n - 1n);
    if (y >= Q) return null;
    const square = field((y * y - 1n) * inverse(D * y * y + 1n));
    let x = power(square, (Q + 3n) / 8n);
    if ((x * x) % Q !== square) x = (x * ROOT) % Q;
    if ((x * x) % Q !== square || (x === 0n && n >> 255n === 1n)) return null;
    return [(x & 1n) === n >> 255n ? x : field(-x), y];
  },
  encode: ([x, y]) => bytes32(y | ((x & 1n) << 255n)),
  add([a, b], [c, d]) {
    const t = D * a * b * c * d;
    return [field((a * d + b * c) * inverse(1n + t)), field((b * d + a * c) * inverse(1n - t))];
  },
  times(p, k) {
    let r = [0n, 1n];
    for (; k > 0n; k >>= 1n, p = curve.add(p, p)) if (k & 1n) r = curve.add(r, p);
    return r;
  },
};
export const strictPoint = (bytes) => {
  const p = curve.decode(bytes);
  return p !== null && curve.encode(curve.times(p, 8n)).compare(bytes32(1n)) !== 0;
};
export function verifyEd25519(publicKey, signature, statement) {
  const key = fromBase64url(publicKey);
  const sig = fromBase64url(signature);
  const invalid = () => refuse("signature_invalid");
  if (key.length !== 44 || !key.subarray(0, 12).equals(ED25519_SPKI) || sig.length !== 64) invalid();
  if (little(sig.subarray(32)) >= ORDER || !strictPoint(key.subarray(12)) || !strictPoint(sig.subarray(0, 32))) invalid();
  let ok = false;
  try {
    ok = verify(null, signedBytes(statement), createPublicKey({ key, format: "der", type: "spki" }), sig);
  } catch {
    invalid();
  }
  if (!ok) invalid();
}
