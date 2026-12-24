import { readFileSync } from "node:fs";
import { compareUtf16, has, isObject, write } from "./reference.mjs";

const KNOWN = new Set(
  ("$schema $id $ref $defs title description type const enum pattern minLength minimum maximum required properties " +
    "additionalProperties propertyNames minProperties items minItems maxItems uniqueItems oneOf not").split(" "),
);
const typeOf = (v) =>
  v === null ? "null" : Array.isArray(v) ? "array" : typeof v === "number" ? "integer" : typeof v;

export function loadSchema(name) {
  return JSON.parse(readFileSync(new URL(`../../../spec/v1/${name}`, import.meta.url), "utf8"));
}

export function matches(root, v, schema = root) {
  if (schema === true) return true;
  if (schema === false) return false;
  for (const k of Object.keys(schema)) if (!KNOWN.has(k)) throw new Error(`schema keyword ${k} is not supported`);
  if (schema.$ref) {
    const target = schema.$ref.slice(2).split("/").reduce((o, k) => o[k], root);
    if (!target) throw new Error(`no ${schema.$ref}`);
    if (!matches(root, v, target)) return false;
  }
  const t = typeOf(v);
  if (schema.type && ![schema.type].flat().includes(t)) return false;
  if (has(schema, "const") && write(schema.const) !== write(v)) return false;
  if (schema.enum && !schema.enum.some((x) => write(x) === write(v))) return false;
  if (t === "string") {
    if (schema.pattern && !new RegExp(schema.pattern, "u").test(v)) return false;
    if (has(schema, "minLength") && [...v].length < schema.minLength) return false;
  }
  if (t === "integer") {
    if (has(schema, "minimum") && v < schema.minimum) return false;
    if (has(schema, "maximum") && v > schema.maximum) return false;
  }
  if (t === "array") {
    if (has(schema, "minItems") && v.length < schema.minItems) return false;
    if (has(schema, "maxItems") && v.length > schema.maxItems) return false;
    if (schema.uniqueItems && new Set(v.map(write)).size !== v.length) return false;
    if (has(schema, "items") && !v.every((x) => matches(root, x, schema.items))) return false;
  }
  if (isObject(v)) {
    const names = Object.keys(v);
    if (has(schema, "minProperties") && names.length < schema.minProperties) return false;
    if ((schema.required ?? []).some((k) => !has(v, k))) return false;
    if (schema.propertyNames && !names.every((k) => matches(root, k, schema.propertyNames))) return false;
    for (const k of names) {
      const sub = has(schema.properties ?? {}, k) ? schema.properties[k] : (schema.additionalProperties ?? true);
      if (!matches(root, v[k], sub)) return false;
    }
  }
  if (schema.not && matches(root, v, schema.not)) return false;
  if (schema.oneOf && schema.oneOf.filter((s) => matches(root, v, s)).length !== 1) return false;
  return true;
}

export function checkSharedDefs(names) {
  const seen = new Map();
  for (const name of names) {
    for (const [k, v] of Object.entries(loadSchema(name).$defs)) {
      const text = write(v);
      if (seen.has(k) && seen.get(k) !== text) throw new Error(`${name}: $defs/${k} differs from another schema`);
      seen.set(k, text);
    }
  }
  return [...seen.keys()].sort(compareUtf16);
}
