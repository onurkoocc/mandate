import { createHash } from "node:crypto";

const byUnits = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

export function canonical(v) {
  if (v === null || typeof v !== "object") return JSON.stringify(v).replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
  if (Array.isArray(v)) return `[${v.map((x) => canonical(x === undefined ? null : x)).join(",")}]`;
  return `{${Object.keys(v).filter((k) => v[k] !== undefined).sort(byUnits).map((k) => `${canonical(k)}:${canonical(v[k])}`).join(",")}}`;
}

export const sha256 = (text) => createHash("sha256").update(text).digest("hex");

export function sortKeys(v) {
  if (v === null || typeof v !== "object") return v;
  if (Array.isArray(v)) return v.map(sortKeys);
  return Object.fromEntries(Object.keys(v).filter((k) => v[k] !== undefined).sort(byUnits).map((k) => [k, sortKeys(v[k])]));
}

export function slug(text) {
  const words = text.normalize("NFKD").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  return words.length <= 60 ? words : `${words.slice(0, 51).replace(/-$/, "")}-${sha256(text).slice(0, 8)}`;
}
