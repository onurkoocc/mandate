import { MINOR, checkValue, has, isObject, refuse } from "../canonical/reference.mjs";
import { Stop, addDays, addMonths, divided, floorDiv, mentions, rational, rounded, times, workdays } from "../values/oracle.mjs";

export function textOf(v, labels) {
  checkValue(v);
  if (typeof v === "string") return v;
  if (["boolean", "number"].includes(typeof v)) return String(v);
  if (!isObject(v)) refuse("type_error");
  if (has(v, "$inferred")) refuse("not_accepted");
  if (has(v, "$dec")) return v.$dec;
  if (has(v, "$money")) return `${v.$money} ${v.$currency}`;
  if (has(v, "$currency")) return v.$currency;
  if (has(v, "$date")) return v.$date;
  if (has(v, "$month")) return v.$month;
  if (has(v, "$enum")) return labels?.[v.$enum] ?? v.$enum.split(".")[1];
  return refuse("type_error");
}

const slice = (t, a, b) => (a < 0 || a > b ? refuse("slice_range") : [...t].slice(a, b).join(""));

const money = (code, x, mode) => ({ $currency: code, $money: rounded(x, MINOR[code], mode) });

const FUNCTIONS = {
  add_days: (d, n) => ({ $date: addDays(d.$date, n) }),
  add_months: (d, n) => ({ $date: addMonths(d.$date, n) }),
  convert: (m, rate, to, mode) => money(to.$currency, times(rational(m.$money), rational(rate.$dec)), mode),
  div: (a, b) => Number(floorDiv(BigInt(a), BigInt(b))[0]),
  mentions,
  mod: (a, b) => Number(floorDiv(BigInt(a), BigInt(b))[1]),
  portion: (m, a, b, mode) => money(m.$currency, divided(times(rational(m.$money), rational(String(a))), rational(String(b))), mode),
  ratio: (a, b, digits, mode) => ({ $dec: rounded(divided(rational(a.$dec), rational(b.$dec)), digits, mode) }),
  round: (d, digits, mode) => ({ $dec: rounded(rational(d.$dec), digits, mode) }),
  slice,
  workdays: (a, b, days) => workdays(a.$date, b.$date, days.map((d) => d.$date)),
};

export function apply(fn, args) {
  args.forEach(checkValue);
  try {
    return FUNCTIONS[fn](...args);
  } catch (e) {
    if (e instanceof Stop) refuse(e.message);
    throw e;
  }
}
