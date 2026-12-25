import { MINOR, compareUtf16, has } from "../canonical/reference.mjs";
import { compareText } from "../ir/reference.mjs";

export { MINOR, compareText, compareUtf16 };
export const MAX = 2n ** 127n - 1n;
const MAX_INT = 2n ** 53n - 1n;
const big = (n) => (n < 0n ? -n : n);
const ten = (n) => 10n ** BigInt(n);

export class Stop extends Error {}
const stop = (name) => {
  throw new Stop(name);
};
export const attempt = (f) => {
  try {
    return f();
  } catch (e) {
    if (e instanceof Stop) return `!${e.message}`;
    throw e;
  }
};

export const rational = (text) => {
  const [whole, fraction = ""] = text.split(".");
  return { n: BigInt(whole + fraction), d: ten(fraction.length) };
};
const over = (n, d) => (d < 0n ? { n: -n, d: -d } : { n, d });
export const plus = (a, b) => over(a.n * b.d + b.n * a.d, a.d * b.d);
export const minus = (a, b) => plus(a, { n: -b.n, d: b.d });
export const times = (a, b) => over(a.n * b.n, a.d * b.d);
export const divided = (a, b) => (b.n === 0n ? stop("division_by_zero") : over(a.n * b.d, a.d * b.n));
export const sign = (a, b) => {
  const d = minus(a, b).n;
  return d < 0n ? -1 : d > 0n ? 1 : 0;
};

export const plain = (coefficient, scale) => {
  const digits = String(big(coefficient)).padStart(scale + 1, "0");
  const text = scale ? `${digits.slice(0, -scale)}.${digits.slice(-scale)}` : digits;
  const short = text.includes(".") ? text.replace(/\.?0+$/, "") : text;
  return (coefficient < 0n && short !== "0" ? "-" : "") + short;
};
export const held = (a) => {
  const wide = a.n * ten(18);
  if (wide % a.d !== 0n) stop("overflow");
  const text = plain(wide / a.d, 18);
  if (big(BigInt(text.replace(".", ""))) > MAX) stop("overflow");
  return text;
};
export const heldInt = (n) => (big(n) > MAX_INT ? stop("overflow") : String(n));
export const rounded = (a, digits, mode) => {
  if (digits < 0 || digits > 18) stop("decimal_scale");
  const n = big(a.n) * ten(digits);
  let q = n / a.d;
  const twice = 2n * (n % a.d);
  if (mode === "half_up" && twice >= a.d) q += 1n;
  if (mode === "half_even" && (twice > a.d || (twice === a.d && q % 2n === 1n))) q += 1n;
  return held({ n: a.n < 0n ? -q : q, d: ten(digits) });
};
export const floorDiv = (a, b) => {
  if (b === 0n) stop("division_by_zero");
  for (let q = a / b - 2n; ; q++) {
    const rest = a - q * b;
    if (big(rest) < big(b) && (rest === 0n || rest < 0n === b < 0n)) return [q, rest];
  }
};

const DAY = 86400000;
const at = (text) => {
  const [y, m, d] = text.split("-").map(Number);
  const t = new Date(0);
  t.setUTCFullYear(y, m - 1, d ?? 1);
  return t;
};
const iso = (t) => {
  const y = t.getUTCFullYear();
  if (!(y >= 1 && y <= 9999)) stop("date_range");
  return `${String(y).padStart(4, "0")}-${t.toISOString().slice(-19, -14)}`;
};
export const addDays = (d, n) => iso(new Date(at(d).getTime() + n * DAY));
export const daysBetween = (a, b) => (at(b) - at(a)) / DAY;
export const lastDay = (m) => {
  const t = at(m);
  t.setUTCMonth(t.getUTCMonth() + 1, 0);
  return iso(t);
};
export const addMonths = (d, n) => {
  const t = at(d);
  const day = t.getUTCDate();
  t.setUTCDate(1);
  t.setUTCMonth(t.getUTCMonth() + n);
  const last = lastDay(iso(t).slice(0, 7));
  t.setUTCDate(Math.min(day, Number(last.slice(8))));
  return iso(t);
};
export const workdays = (a, b, holidays) => {
  let n = 0;
  for (let t = at(a).getTime(); t <= at(b).getTime(); t += DAY) {
    const d = new Date(t);
    if (![0, 6].includes(d.getUTCDay()) && !holidays.includes(iso(d))) n++;
  }
  return n;
};

const AFTER_16 = `
558 58b-58c 5c8-5c9 88f b53-b54 c5c cdc 1acf-1af0 208f 209d-209f 20c1-20c4 2b96 2e60-2e63
a7ce-a7cf a7d2 a7d4 a7dd a7e2 a7f1 ab6c-ab6d fbc3-fbd2 fd90-fd91 fdc8-fdce 107bb-107bf
10940-10959 10ec5-10ec7 10ec9-10eee 10ef0-10efb 11b0a 11b60-11b67 11db0-11ddb 11de0-11de9
11df0-11df1 1246f 12475-1247f 12550-12686 16ea0-16eb8 16ebb-16ed3 16ff2-16ff6 187f8-187ff
18cd6-18cda 18d09-18d20 18d80-18df2 18e00-19191 191a0-191d2 1b123-1b128 1b168 1ccfa-1ccfc
1ceba-1ced0 1ced2-1ced4 1cedd-1cefd 1d127-1d128 1d1eb-1d1ff 1d250-1d281 1d6a6 1db00-1db1c
1df1f-1df24 1df2b-1df81 1df90-1df96 1dfcd-1dfff 1e6c0-1e6de 1e6e0-1e6f5 1e6fe-1e6ff 1f1ae
1f6d8-1f6d9 1f777-1f77a 1f7da-1f7db 1f7f1-1f7ff 1f8d0-1f8d8 1fa54-1fa57 1fa8a-1fa8e 1fac8
1facc-1facd 1fadd 1faea-1faeb 1faef 1faf9-1fafa 1fbfa 2b73a-2b73f 2b81e 2cea2-2cead
323b0-33479 3d000-3fc3f`
  .trim()
  .split(/\s+/)
  .map((r) => r.split("-").map((x) => parseInt(x, 16)))
  .map(([a, b = a]) => [a, b]);
const isNew = (c) => AFTER_16.some(([a, b]) => c.codePointAt(0) >= a && c.codePointAt(0) <= b);
const NONE = "\u{378}";
const VOICED = "\u{295}";
const eachKnown = (text, f) => {
  const held = [...text].filter((c) => isNew(c) || c === VOICED);
  const safe = [...text].map((c) => (isNew(c) ? NONE : c === VOICED ? "ĸ" : c)).join("");
  if (held.length && (text.includes(NONE) || text.includes("ĸ"))) throw new Error("a placeholder in the text");
  const out = f(safe);
  return held.length ? [...out].map((c) => (c === NONE || c === "ĸ" ? held.shift() : c)).join("") : out;
};
const keepOld = (f) => (text) => {
  const known = [...text].map((c) => (!isNew(c) && [...f(c)].some(isNew) ? [c, true] : [c, false]));
  if (!known.some(([, kept]) => kept)) return eachKnown(text, f);
  let out = "";
  let run = "";
  for (const [c, kept] of known) {
    if (kept) {
      out += eachKnown(run, f) + c;
      run = "";
    } else run += c;
  }
  return out + eachKnown(run, f);
};
export const upper = keepOld((t) => t.toLocaleUpperCase("tr"));
export const lower = keepOld((t) => t.toLocaleLowerCase("tr"));
export const lowerEn = keepOld((t) => t.toLowerCase());
export const isWord = (c) => /[\p{Alphabetic}\p{N}\p{M}_]/u.test(c) && !isNew(c);
export const isSpace = (c) => /\p{White_Space}/u.test(c);
export const normalize = (t) => lower(t.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "").replace(/\p{White_Space}+/gu, " "));

const numberForms = (text, places) => {
  const [whole, fraction = ""] = text.replace("-", "").split(".");
  const groups = whole.replace(/\B(?=([0-9]{3})+$)/g, ".");
  const out = fraction ? [] : [whole, groups];
  for (const f of new Set([fraction.padEnd(places, "0"), fraction])) {
    if (!f) continue;
    out.push(`${whole},${f}`, `${groups},${f}`);
    if (!/^[1-9][0-9]{0,2}\.[0-9]{3}$/.test(`${whole}.${f}`)) out.push(`${whole}.${f}`);
  }
  return out.map((x) => (text.startsWith("-") ? `-${x}` : x));
};
export const mentions = (text, value) => {
  const forms =
    typeof value === "string"
      ? [value]
      : typeof value === "number"
        ? numberForms(String(value), 2)
        : has(value, "$dec")
          ? numberForms(value.$dec, 2)
          : has(value, "$money")
            ? numberForms(value.$money, MINOR[value.$currency])
            : [value.$date, value.$date.split("-").reverse().join(".")];
  const chars = [...text];
  return forms.some((form) => {
    const f = [...form];
    if (f.every(isSpace)) return false;
    const digit = (c) => c !== undefined && /[0-9]/.test(c);
    return chars.some((_, i) => {
      if (f.some((c, k) => chars[i + k] !== c)) return false;
      const [b2, b1, a1, a2] = [i - 2, i - 1, i + f.length, i + f.length + 1].map((k) => chars[k]);
      if (b1 !== undefined && (isWord(b1) || "-−".includes(b1))) return false;
      if (b1 && ".,".includes(b1) && digit(b2) && digit(f[0])) return false;
      if (a1 !== undefined && isWord(a1)) return false;
      if (a1 && ".,".includes(a1) && digit(a2) && digit(f.at(-1))) return false;
      return !(a1 === "-" && a2 !== undefined && isWord(a2));
    });
  });
};
