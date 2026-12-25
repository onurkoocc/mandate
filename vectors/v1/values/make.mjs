import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import * as o from "./oracle.mjs";

const check = process.argv.includes("--check");
const problems = [];
let total = 0;

let state = 20261225n;
const next = () => {
  state = (state + 0x9e3779b97f4a7c15n) & (2n ** 64n - 1n);
  let z = state;
  z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & (2n ** 64n - 1n);
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & (2n ** 64n - 1n);
  return z ^ (z >> 31n);
};
const below = (n) => Number(next() % BigInt(n));
const pick = (list) => list[below(list.length)];
const between = (a, b) => a + below(b - a + 1);

const write = (file, page, about, cases) => {
  total += cases.length;
  const head = JSON.stringify({ format: "mandate/vectors/1.0", page: `spec/v1/${page}`, about }, null, 1).slice(0, -2);
  const text = `${head},\n "cases": [\n${cases.map((x) => `  ${JSON.stringify(x)}`).join(",\n")}\n ]\n}\n`;
  const target = new URL(file, import.meta.url);
  if (!check) writeFileSync(target, text);
  else if (!existsSync(target) || readFileSync(target, "utf8") !== text) problems.push(`${file} is not what this script writes`);
};
const same = (what, got, expected) => {
  if (JSON.stringify(got) !== JSON.stringify(expected)) problems.push(`${what}: ${JSON.stringify(got)}, by hand ${JSON.stringify(expected)}`);
};

const EDGES = [
  "0", "1", "-1", "0.5", "-0.5", "1.5", "2.5", "10", "0.000000000000000001", "-0.000000000000000001",
  "170141183460469231731687303715884105727", "-170141183460469231731687303715884105727",
  "170141183460469231731.687303715884105727", "-170141183460469231731.687303715884105727",
  "170141183460469231731687303715884105726", "170141183460469231731687303715884105720",
  "85070591730234615865843651857942052864", "13043817825332782212", "13043817825332782213",
  "100000000000000000000000000000000000000", "0.999999999999999999", "9007199254740991", "3", "7", "0.125",
];
const coefficient = (digits) => {
  let text = String(between(1, 9));
  for (let i = 1; i < digits; i++) text += below(4) ? String(below(10)) : pick(["0", "5", "9"]);
  const n = BigInt(text);
  return (n > o.MAX ? n / 10n : n) * (below(2) ? 1n : -1n);
};
const dec = (digits = 39, scale = 18) =>
  below(6) ? o.plain(coefficient(between(1, digits)), below(scale + 1)) : pick(EDGES);
const MODES = ["half_up", "half_even", "down"];
const CODES = Object.keys(o.MINOR);
const amount = (code, digits = 39) => o.plain(coefficient(between(1, digits)), below(o.MINOR[code] + 1));
const int = () => (below(5) ? coefficient(between(1, 16)) : BigInt(pick(["0", "1", "-1", "2", "-2", "7", "-7", "9007199254740991", "-9007199254740991", "94906265", "94906267"])));
const safe = (n) => (n > 9007199254740991n || n < -9007199254740991n ? n % 9007199254740991n : n);

const r = o.rational;
const numbers = [];
const add = (op, args, f) => numbers.push([op, ...args, o.attempt(f)]);
const binary = (a, b) => {
  add("add", [a, b], () => o.held(o.plus(r(a), r(b))));
  add("sub", [a, b], () => o.held(o.minus(r(a), r(b))));
  add("mul", [a, b], () => o.held(o.times(r(a), r(b))));
  add("compare", [a, b], () => String(o.sign(r(a), r(b))));
};
for (const a of EDGES) for (const b of EDGES) binary(a, b);
for (let i = 0; i < 700; i++) {
  const size = pick([3, 9, 19, 39]);
  binary(dec(size), dec(size));
}
for (let i = 0; i < 700; i++) {
  const [a, digits, mode] = [dec(), between(0, 18), pick(MODES)];
  add("round", [a, String(digits), mode], () => o.rounded(r(a), digits, mode));
}
for (const mode of MODES)
  for (const a of ["0.5", "1.5", "2.5", "-0.5", "-1.5", "-2.5", "0.49", "0.51", "-0.49", "-0.51"])
    add("round", [a, "0", mode], () => o.rounded(r(a), 0, mode));
for (const digits of [-1, 19]) {
  add("round", ["1.5", String(digits), "down"], () => o.rounded(r("1.5"), digits, "down"));
  add("ratio", ["1", "3", String(digits), "down"], () => o.rounded(r("1"), digits, "down"));
}
for (let i = 0; i < 900; i++) {
  const size = pick([3, 9, 39]);
  const [a, b, digits, mode] = [dec(size), dec(size), between(0, 18), pick(MODES)];
  add("ratio", [a, b, String(digits), mode], () => o.rounded(o.divided(r(a), r(b)), digits, mode));
}
for (let i = 0; i < 900; i++) {
  const [code, size, mode] = [pick(CODES), pick([4, 9, 39]), pick(MODES)];
  const [m, a, b] = [amount(code, size), dec(size), dec(size)];
  add("portion", [m, code, a, b, mode], () => o.rounded(o.divided(o.times(r(m), r(a)), r(b)), o.MINOR[code], mode));
}
for (let i = 0; i < 500; i++) {
  const [code, to, size, mode] = [pick(CODES), pick(CODES), pick([4, 9, 39]), pick(MODES)];
  const [m, rate] = [amount(code, size), dec(size)];
  add("convert", [m, code, rate, to, mode], () => o.rounded(o.times(r(m), r(rate)), o.MINOR[to], mode));
}
for (let i = 0; i < 600; i++) {
  const [a, b] = [safe(int()), safe(int())];
  const s = [String(a), String(b)];
  add("int_add", s, () => o.heldInt(a + b));
  add("int_sub", s, () => o.heldInt(a - b));
  add("int_mul", s, () => o.heldInt(a * b));
  add("int_div", s, () => String(o.floorDiv(a, b)[0]));
  add("int_mod", s, () => String(o.floorDiv(a, b)[1]));
}
for (let i = 0; i < 150; i++) {
  const size = pick([4, 39]);
  const list = Array.from({ length: below(12) }, () => dec(size));
  if (below(2)) list.push(...list.map((x) => (x.startsWith("-") ? x.slice(1) : x === "0" ? x : `-${x}`)));
  add("sum", list, () => o.held(list.map(r).reduce(o.plus, r("0"))));
}
write("numbers.json", "ir.md", "The operation, its arguments and the exact result, or `!` and the name of the stop. From rational arithmetic on BigInt.", numbers);

const dates = [];
const when = (op, args, f) => dates.push([op, ...args, o.attempt(f)]);
const date = () => (below(8) ? o.addDays("0001-01-01", below(3652059)) : pick(["0001-01-01", "9999-12-31", "2024-02-29", "2026-02-28", "1900-02-28", "2000-02-29", "2026-12-31"]));
for (let i = 0; i < 500; i++) {
  const [a, b] = [date(), date()];
  const n = pick([1, 40, 800, 4000000]);
  const days = between(-n, n);
  const months = between(-Math.min(n, 130000), Math.min(n, 130000));
  when("add_days", [a, days], () => o.addDays(a, days));
  when("add_months", [a, months], () => o.addMonths(a, months));
  when("days_between", [a, b], () => o.daysBetween(a, b));
  when("last_day", [a.slice(0, 7)], () => o.lastDay(a.slice(0, 7)));
}
for (const n of [9007199254740991, -9007199254740991]) {
  dates.push(["add_days", "2026-12-25", n, "!date_range"], ["add_months", "2026-12-25", n, "!date_range"]);
}
for (let i = 0; i < 300; i++) {
  const a = o.addDays("1990-01-01", below(20000));
  const b = o.addDays(a, between(-5, pick([3, 10, 40, 900])));
  const holidays = Array.from({ length: below(6) }, () => o.addDays(a, between(-3, 12)));
  when("workdays", [a, b, holidays], () => o.workdays(a, b, holidays));
}
write("dates.json", "ir.md", "The function, its arguments and the result, or `!` and the name of the stop. From the calendar of ECMAScript.", dates);

const texts = [];
const text = (f, input, expected, fn) => {
  same(`${f} ${JSON.stringify(input)}`, fn(input), expected);
  texts.push([f, input, expected]);
};
for (const [a, b] of [
  ["ışık İğne IŞIK", "IŞIK İĞNE IŞIK"], ["i", "İ"], ["ı", "I"], ["straße", "STRASSE"], ["ﬁş", "FIŞ"], ["ŉ", "ʼN"], ["", ""],
  ["\u{27c}\u{a7d3}", "\u{27c}\u{a7d3}"],
]) text("upper", a, b, o.upper);
for (const [a, b] of [
  ["IŞIK İĞNE", "ışık iğne"], ["I\u0307", "i"], ["I\u0323\u0307", "i\u0323"], ["I\u0301\u0307", "ı\u0301\u0307"],
  ["I\u0307\u0307", "i\u0307"], ["II\u0307I", "ıiı"], ["ΟΔΟΣ ΣΑΣ.", "οδος σας."], ["ΑΣ\u{295}", "ασ\u{295}"], ["İ\u0307", "i\u0307"],
]) text("lower", a, b, o.lower);
for (const [a, b] of [["INFO@İŞ.TR", "info@i\u0307ş.tr"], ["I\u0307", "i\u0307"], ["ΑΣ", "ας"]]) text("lower_en", a, b, o.lowerEn);
for (const [a, b] of [
  ["  ACME\u00a0 \t\r\n LİMİTED  ŞTİ. ", "acme limited şti."], ["IŞIK", "ışık"], [" \u2003\u3000 ", ""], ["a\u200bB", "a\u200bb"], ["\ufeffA", "\ufeffa"], ["\u0085A\u2028B", "a b"],
]) text("normalize", a, b, o.normalize);
const POOL = ["I", "İ", "i", "ı", "\u0307", "\u0323", "\u0301", "Σ", "σ", "Ş", "ß", "a", " ", "\u00a0", ".", "\u{295}", "ʼ", "\u{a7d2}", "\u{16ea0}", "Ǆ", "ŉ", "\u{1e921}", "\u0345", "😀"];
for (let i = 0; i < 500; i++) {
  const t = Array.from({ length: between(1, 9) }, () => pick(POOL)).join("");
  for (const [f, fn] of [["upper", o.upper], ["lower", o.lower], ["lower_en", o.lowerEn], ["normalize", o.normalize]]) texts.push([f, t, fn(t)]);
}
const TRY = (n) => ({ $money: n, $currency: "TRY" });
const DEC = (n) => ({ $dec: n });
for (const [t, value, expected] of [
  ["Toplam 1250.00 TL", TRY("1250"), true], ["Toplam 1250,00 TL", TRY("1250"), true], ["Toplam 1.250,00 TL", TRY("1250"), true],
  ["Toplam 1.250 TL", TRY("1250"), true], ["Toplam 1250", TRY("1250"), true], ["₺1.250,00.", TRY("1250"), true],
  ["11.250,00", TRY("1250"), false], ["1.250,005", TRY("1250"), false], ["1.250,00", TRY("250"), false], ["1.250", TRY("1.25"), false],
  ["1,25", TRY("1.25"), true], ["750,50", TRY("750.5"), true], ["750,5", TRY("750.5"), true], ["750.50", TRY("750.5"), true], ["750,05", TRY("750.5"), false],
  ["-5,00", TRY("5"), false], ["\u22125,00", TRY("5"), false], ["-5,00", TRY("-5"), true], ["5,00", TRY("-5"), false], ["1.234.567,89", TRY("1234567.89"), true],
  ["1.234", DEC("1.234"), false], ["1,234", DEC("1.234"), true], ["0.125", DEC("0.125"), true], ["0,20", DEC("0.2"), true], ["0.2", DEC("0.2"), true], ["1234.567", DEC("1234.567"), true],
  ["12 adet", 12, true], ["12 adet", 1, false], ["1.200 adet", 1200, true], ["12.", 12, true], ["12,5", 12, false], ["12.5", 5, false], ["", 0, false], ["0", 0, true],
  ["1.125 KWD", { $money: "1.125", $currency: "KWD" }, false], ["1,125 KWD", { $money: "1.125", $currency: "KWD" }, true], ["1.200 JPY", { $money: "1200", $currency: "JPY" }, true],
  ["31.12.2026", { $date: "2026-12-31" }, true], ["2026-12-31", { $date: "2026-12-31" }, true], ["31/12/2026", { $date: "2026-12-31" }, false], ["2026-12-311", { $date: "2026-12-31" }, false], ["1.2.2026", { $date: "2026-02-01" }, false], ["Tarih:01.02.2026,", { $date: "2026-02-01" }, true],
  ["No: F-1", "F-1", true], ["No: F-12", "F-1", false], ["No: AF-1", "F-1", false], ["F-1-A", "F-1", false], ["X-F-1", "F-1", false], ["F-12 F-1", "F-1", true], ["F-2,F-1", "F-1", true], ["(F-1)", "F-1", true], ["F-1'in", "F-1", true], ["f-1", "F-1", false], ["F -1", "F-1", false], ["F-1_2", "F-1", false],
  ["", "", false], ["a b", "", false], ["a b", " ", false], ["ACME A.Ş. Ankara", "ACME A.Ş.", true], ["ışıklı", "ışık", false],
  ["Bas\u0327 geldi", "Bas", false], ["Bas\u0327 geldi", "Bas\u0327", true], ["cafe\u0301 x", "cafe", false], ["s\u0327F-1", "F-1", false], ["I\u0307", "I", false], ["\u0327a", "a", false],
  ["12\u20e3", 12, false], ["F-1\ufe0f", "F-1", false], ["\u093f\u094d1", 1, false], ["F-1\u1acf", "F-1", true],
]) {
  same(`mentions ${JSON.stringify([t, value])}`, o.mentions(t, value), expected);
  texts.push(["mentions", t, value, expected]);
}
const PIECES = ["1", "12", "250", "1.250", "1.250,00", "1250.00", ",", ".", "-", " ", "0", "F-1", "a", "TL", "5", "_", "−", "00"];
for (let i = 0; i < 600; i++) {
  const t = Array.from({ length: between(1, 5) }, () => pick(PIECES)).join("");
  const value = pick([1, 12, 250, 1250, TRY("1250"), TRY("-1250"), TRY("1.25"), DEC("1.25"), DEC("12.5"), "F-1", "12", "1.250"]);
  texts.push(["mentions", t, value, o.mentions(t, value)]);
}
const ORDER = ["a", "A", "â", "Â", "b", "ç", "c", "ı", "I", "i", "İ", "î", "Î", "u", "û", "Û", "ü", "z", "1", "9", "-", " ", "ß", "Ж"];
for (let i = 0; i < 500; i++) {
  const [a, b] = [0, 0].map(() => Array.from({ length: below(4) }, () => pick(ORDER)).join(""));
  texts.push(["compare", a, b, Math.sign(o.compareText(a, b))]);
}
write("texts.json", "ir.md", "The function, its arguments and the result. By the case rules of ECMAScript for Turkish, held to Unicode 16.0.", texts);

const BLOCK = 0x1000;
const blocks = [];
for (let start = 0; start < 0x110000; start += BLOCK) {
  const hash = createHash("sha256");
  for (let p = start; p < start + BLOCK; p++) {
    if (p >= 0xd800 && p < 0xe000) continue;
    const c = String.fromCodePoint(p);
    const parts = [
      o.upper(c), o.lower(c), o.lowerEn(c), o.lowerEn(`a${c}Σ`), o.lowerEn(`aΣ${c}a`), o.lower(`I${c}\u0307`),
      o.isWord(c) ? "word" : "", o.isSpace(c) ? "space" : "",
    ];
    hash.update(`${parts.join("|")}\n`);
  }
  blocks.push([start.toString(16), hash.digest("hex")]);
}
write("characters.json", "ir.md", "For each 4096 characters from the first one, without surrogates, the SHA-256 of one line for each character c: upper(c), lower(c), lower_en(c), lower_en(acΣ), lower_en(aΣca), lower(Ic and U+0307), `word` if it is a letter, a digit, a combining mark or `_`, and `space` if it is white space, joined by `|`.", blocks);

const keyed = (v) => (typeof v === "number" ? `{"$dec":"${v}"}` : JSON.stringify(v));
const KEYS = [["A-1", "A-2", "a-1", "B", "ç"], [1, 2, DEC("1"), DEC("2"), DEC("1.5")], [{ $date: "2026-12-25" }, { $date: "2026-12-26" }]];
const tables = [];
for (let i = 0; i < 250; i++) {
  const keys = pick(KEYS);
  const table = (prefix) => Array.from({ length: below(9) }, (_, k) => [`${prefix}${k}`, pick(keys), String(below(3))]);
  const [left, right] = [table("l"), table("r")];
  const ids = (rows) => rows.map((row) => row[0]);
  const by = (rows, row) => rows.filter((x) => keyed(x[1]) === keyed(row[1]));
  const firsts = left.filter((row) => by(left, row)[0] === row);
  const match = (many) => {
    const out = { matched: [], only_left: [], only_right: [], ambiguous: [] };
    for (const row of left) {
      const [ls, rs] = [by(left, row), by(right, row)];
      if (rs.length === 0) out.only_left.push(row[0]);
      else if (rs.length === 1 && (many || ls.length === 1)) {
        if (row[2] === rs[0][2]) out.matched.push([row[0], rs[0][0]]);
        else out.ambiguous.push([[row[0]], ids(rs), ["same"]]);
      } else if (ls[0] === row) out.ambiguous.push([ids(ls), ids(rs), []]);
    }
    for (const row of right) if (by(left, row).length === 0) out.only_right.push(row[0]);
    return out;
  };
  const sorted = left
    .map((row, at) => ({ row, at }))
    .sort((a, b) => Number(b.row[2]) - Number(a.row[2]) || a.at - b.at)
    .map((x) => x.row[0]);
  tables.push({
    left,
    right,
    group: firsts.map((row) => ids(by(left, row))),
    kept: ids(firsts),
    repeated: ids(left.filter((row) => !firsts.includes(row))),
    sorted,
    sum: String(left.reduce((n, row) => n + Number(row[2]), 0)),
    one: match(false),
    many: match(true),
  });
}
write("tables.json", "ir.md", "Rows of an id, a key and an amount, and the ids each function gives: `sorted` by the amount, greatest first; `one` and `many` are match_exact without and with `many: left`, whose contract `same` wants equal amounts.", tables);

for (const p of problems) console.error(p);
console.log(`${total} vectors, ${problems.length} problems`);
process.exitCode = problems.length ? 1 : 0;
