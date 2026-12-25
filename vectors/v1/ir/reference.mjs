import { MINOR, checkCarried, checkDigest, compareUtf16, date, decimal, digest, has, isObject, money, month, parse, refuse, write } from "../canonical/reference.mjs";

export const FORMAT = "mandate/program/1.0";
export const NAME = /^[a-z][A-Za-z0-9_]{0,63}$/;
export const VALUE_NAME = /^([a-z][A-Za-z0-9_]{0,63}|[A-Z][A-Z0-9_]{0,63})$/;
export const TYPE_NAME = /^[A-Z][A-Za-z0-9_]{0,63}$/;
export const PATH = /^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$/;
export const VERSION = /^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){1,2}$/;
export const CLASSES = ["public", "internal", "confidential", "restricted"];
export const KEYWORDS =
  "against and else false if ignore in let not or stop switch true verify".split(" ");
export const ROUNDING = ["down", "half_even", "half_up"];
const LIMIT_BYTES = 1048576;
const LIMIT_DEFS = 256;

export const FEATURES = ["approve", "ask", "infer"];
export const HOOKS = {
  kind: {
    agent: "agent",
    connector: "http_connector",
    effect: "effect",
    query: "sql_query",
    rule: "learned_rule",
    schedule: "schedule",
    wasm: "wasm_step",
  },
  method: { reread: "blind_reread" },
  role: { escalate: "role_escalation" },
  budget: { parallel: "parallel" },
  definition: { export: "module_export" },
};

export const TYPES = {
  Bool: 0, Int: 0, Dec: 0, Text: 0, Currency: 0, Date: 0, Month: 0, SourceRef: 0, Receipt: 0,
  Rejected: 0, Document: 0, InvoiceKind: 0, Option: 1, List: 1, Table: 1, Open: 1,
  Pair: 2, Ambiguous: 2, Reading: 2, Answered: 2, Money: "currency?", EInvoice: "currency",
};
const RESERVED_TYPES = ["File", "Folder", "None", "Some"];

const f = (args, more = {}) => ({ args, named: {}, optional: {}, ...more });
const CORE = {
  portion: f(["e", "e", "e", "rounding"]),
  ratio: f(["e", "e", "e", "rounding"]),
  round: f(["e", "e", "rounding"]),
  convert: f(["e", "e", "currency", "rounding"]),
  ...Object.fromEntries(
    "currency abs month_of first_day last_day trim upper lower lower_en normalize digits len is_some is_none"
      .split(" ")
      .map((n) => [n, f(["e"])]),
  ),
  ...Object.fromEntries(
    "div mod add_days days_between add_months contains starts_with join mentions or_else must"
      .split(" ")
      .map((n) => [n, f(["e", "e"])]),
  ),
  workdays: f(["e", "e", "e"]),
  slice: f(["e", "e", "e"]),
  replace: f(["e", "e", "e"]),
  ask: f([], { named: { answer: "answer", question: "e", role: "role" }, person: true }),
};
const TABLE = {
  filter: f(["e", "lambda1"]),
  select: f(["e", "lambda1"]),
  sort: f(["e", "key"], { rest: "key" }),
  desc: f(["lambda1"]),
  group: f(["e"], { named: { as: "lambda2", by: "lambda1" } }),
  unique: f(["e"], { named: { by: "lambda1" }, sets: ["kept", "repeated"] }),
  ...Object.fromEntries(["sum", "min", "max", "any", "all"].map((n) => [n, f(["e", "lambda1"])])),
  first: f(["e"]),
  match_exact: f(["e", "e"], {
    named: { left_key: "lambda1", right_key: "lambda1" },
    optional: { accept: "contract2", many: "side" },
    sets: ["ambiguous", "matched", "only_left", "only_right"],
  }),
  check: f(["e", "contract1"], { sets: ["accepted", "open"] }),
  ask_each: f(["e"], { named: { answer: "answer", max: "count", question: "lambda1", role: "role" }, person: true }),
  infer_each: f(["e"], { named: { as: "type", give: "lambda1", prompt: "text" }, model: true, sets: ["done", "failed"] }),
};
const READ = { sets: ["rejected", "rows"], file: "read" };
const WRITE = { file: "write" };
export const LIBRARIES = {
  "std.table": TABLE,
  "adapters.excel": {
    read_sheet: f(["input", "text"], { least: 1, named: { as: "type" }, ...READ }),
    sheet: f(["e", "e"]),
    write_new_workbook: f(["output", "e", "sheets"], WRITE),
  },
  "adapters.csv": {
    read_csv: f(["input"], { named: { as: "type" }, ...READ }),
    write_new_csv: f(["output", "e", "e"], WRITE),
  },
  "adapters.efatura": { read_efatura: f(["input"], { named: { currency: "currency" }, ...READ }) },
  "adapters.text": { read_text_folder: f(["input"], READ) },
  "adapters.tr_checks": { valid_iban: f(["e"]), valid_tckn: f(["e"]), valid_vkn: f(["e"]) },
};
export const FUNCTIONS = Object.assign(Object.create(null), CORE, ...Object.values(LIBRARIES));
const OWNER = Object.fromEntries(Object.entries(LIBRARIES).flatMap(([l, fs]) => Object.keys(fs).map((n) => [n, l])));
export const isCurrency = (n) => has(MINOR, n);

export function shape(o, required, optional = [], hooks = {}) {
  if (!isObject(o)) refuse("wrong_shape", "an object expected");
  for (const k of Object.keys(o).sort(compareUtf16)) {
    if (has(hooks, k)) refuse("unsupported_feature", hooks[k]);
    if (!required.includes(k) && !optional.includes(k)) refuse("unknown_field", k);
  }
  for (const k of required) if (!has(o, k)) refuse("missing_field", k);
}
export const array = (v, min = 0) => (Array.isArray(v) && v.length >= min ? v : refuse("wrong_shape", "a list expected"));
export function string(v, pattern) {
  if (typeof v !== "string" || (pattern && !pattern.test(v))) refuse("wrong_shape", String(v));
  return v;
}
export function sortedSet(list, key = (x) => x) {
  for (let i = 1; i < list.length; i++) {
    const d = compareUtf16(key(list[i - 1]), key(list[i]));
    if (d === 0) refuse("duplicate_item", key(list[i]));
    if (d > 0) refuse("not_sorted", key(list[i]));
  }
}
export const INVISIBLE =
  /[\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u2028-\u202e\u2060-\u206f\u3164\ufe00-\ufe0f\ufeff\uffa0\ufff0-\ufffb\u{1bca0}-\u{1bca3}\u{1d173}-\u{1d17a}\u{e0000}-\u{e0fff}]/u;
export function plainText(s) {
  if (typeof s !== "string") refuse("wrong_shape", "a text expected");
  if (/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/.test(s) || INVISIBLE.test(s)) refuse("text_control");
  return s;
}
const levelled = (s) => s.split(/\s+/).filter((x) => x !== "").join(" ");
const label = (s) => (levelled(plainText(s)) === "" ? refuse("wrong_shape", "an empty label") : s);

export function checkProgram(p) {
  if (!isObject(p)) refuse("wrong_shape");
  checkCarried(p);
  if (!has(p, "format")) refuse("missing_field", "format");
  if (p.format !== FORMAT) refuse("unsupported_format", String(p.format));
  if (Array.isArray(p.features)) {
    for (const x of p.features) if (!FEATURES.includes(x)) refuse("unsupported_feature", String(x));
  }
  shape(p, ["defs", "features", "format", "module", "uses", "version"]);
  sortedSet(array(p.features));
  string(p.module, PATH);
  string(p.version, VERSION);
  if (!isObject(p.defs)) refuse("wrong_shape", "defs");
  const defs = p.defs;
  const names = Object.keys(defs).sort(compareUtf16);
  if (names.length > LIMIT_DEFS) refuse("too_many_definitions");
  const def = (n) => (typeof n === "string" && has(defs, n) ? defs[n] : null);
  for (const u of array(p.uses)) {
    shape(u, ["from", "names"]);
    string(u.from, PATH);
    for (const n of array(u.names, 1)) string(n, NAME);
    sortedSet(u.names);
  }
  sortedSet(p.uses, (u) => u.from);
  const imported = new Set();
  for (const u of p.uses) {
    for (const n of u.names) {
      if (OWNER[n] !== u.from) refuse("unknown_import", `${u.from}.${n}`);
      imported.add(n);
    }
  }

  const released = [];
  const used = new Set();
  const features = new Set();
  const people = { asks: 0, any: false };
  const files = { read: new Set(), write: new Set() };
  const edges = new Map(names.map((n) => [n, new Set()]));
  let here = "";
  const refer = (n) => edges.get(here).add(n);

  const type = (t) => {
    shape(t, ["name"], ["args", "currency"]);
    string(t.name, TYPE_NAME);
    if (def(t.name)) {
      if (!["enum", "record"].includes(def(t.name).kind)) refuse("unknown_type", t.name);
      if (has(t, "args") || has(t, "currency")) refuse("type_arguments", t.name);
      refer(t.name);
      return;
    }
    if (!has(TYPES, t.name)) refuse("unknown_type", t.name);
    const want = TYPES[t.name];
    if (has(t, "currency")) {
      if (typeof want === "number") refuse("type_arguments", t.name);
      money("0", t.currency);
    } else if (want === "currency") refuse("type_arguments", t.name);
    const args = has(t, "args") ? array(t.args, 1) : null;
    if (typeof want === "number" && want > 0 ? args?.length !== want : args !== null) refuse("type_arguments", t.name);
    args?.forEach(type);
  };

  const fresh = (scope, n) => {
    string(n, NAME);
    if (KEYWORDS.includes(n) || ROUNDING.includes(n) || def(n) || scope.has(n)) refuse("name_taken", n);
  };
  const lambda = (e, count, scope, cx) => {
    if (!isObject(e) || e.op !== "lambda") refuse("wrong_argument", "a function value expected");
    shape(e, ["body", "op", "params"]);
    if (array(e.params, 1).length !== count) refuse("wrong_argument", `${count} parameters expected`);
    const inner = new Set(scope);
    for (const n of e.params) {
      fresh(inner, n);
      inner.add(n);
    }
    expr(e.body, inner, { pure: true, workflow: false, tail: false });
  };
  const contract = (e, count) => {
    if (!isObject(e) || e.op !== "contract") refuse("wrong_argument", "a contract expected");
    shape(e, ["name", "op"]);
    const c = def(string(e.name, TYPE_NAME));
    if (c?.kind !== "contract") refuse("unresolved_name", e.name);
    refer(e.name);
    if (array(c.params).length !== count) refuse("contract_parameters", e.name);
    if (c.accept.some((a) => a.by?.method === "human")) refuse("human_criterion", e.name);
  };
  const place = (e, kind) => {
    if (!isObject(e) || e.op !== "name") refuse("wrong_argument", `an ${kind} expected`);
    shape(e, ["name", "op"]);
    if (def(e.name)?.kind !== kind) refuse("wrong_argument", `${e.name} is no ${kind}`);
    refer(e.name);
    return e.name;
  };
  const isText = (e) => isObject(e) && e.op === "text";
  const argument = (want, e, scope, cx, fn) => {
    const only = (op, message) => {
      if (!isObject(e) || e.op !== op) refuse("wrong_argument", message);
      return leaf(e);
    };
    switch (want) {
      case "e":
        return expr(e, scope, { ...cx, workflow: false, tail: false });
      case "lambda1":
        return lambda(e, 1, scope, cx);
      case "lambda2":
        return lambda(e, 2, scope, cx);
      case "key":
        if (isObject(e) && e.op === "call" && e.fn === "desc") return call(e, scope, cx, true);
        return lambda(e, 1, scope, cx);
      case "rounding":
        return only("rounding", "a rounding mode expected");
      case "side":
        return only("side", "left expected");
      case "currency":
        return only("currency", "a currency expected");
      case "text":
        return only("text", "a constant text expected");
      case "type":
        return only("type", "a type expected");
      case "answer":
        only("type", "a type expected");
        if (!["Bool", "Date", "Int", "Text"].includes(e.type.name) && !(e.type.name === "Money" && has(e.type, "currency")) && def(e.type.name)?.kind !== "enum") refuse("answer_type", e.type.name);
        return;
      case "count":
        only("int", "a written number expected");
        if (e.value < 1) refuse("wrong_argument", "at least 1");
        return;
      case "contract1":
        return contract(e, 1);
      case "contract2":
        return contract(e, 2);
      case "role":
        return place(e, "role");
      case "input":
        return files.read.add(place(e, "input"));
      case "output":
        return files.write.add(place(e, "output"));
      case "sheets":
        if (!isObject(e) || e.op !== "list") refuse("wrong_argument", "a list of sheets expected");
        shape(e, ["items", "op"]);
        if (array(e.items).length === 0) refuse("wrong_argument", "a list of sheets expected");
        for (const s of e.items) {
          if (!isObject(s) || s.op !== "call" || s.fn !== "sheet") refuse("wrong_argument", "a sheet expected");
          call(s, scope, cx, true);
        }
        return;
    }
    throw new Error(`no argument kind ${want} for ${fn}`);
  };
  const call = (e, scope, cx, inPlace = false) => {
    shape(e, ["args", "fn", "op"], ["named"]);
    string(e.fn, NAME);
    const args = array(e.args);
    if (has(e, "named") && (!isObject(e.named) || Object.keys(e.named).length === 0)) refuse("wrong_shape", "named");
    const named = has(e, "named") ? e.named : {};
    const d = def(e.fn);
    if (d) {
      if (d.kind !== "fn") refuse("unknown_function", e.fn);
      refer(e.fn);
      const params = d.params.map((x) => x.name);
      if (args.length > params.length) refuse("argument_count", e.fn);
      for (const n of Object.keys(named)) {
        const at = params.indexOf(n);
        if (at < 0) refuse("unknown_argument", n);
        if (at < args.length) refuse("argument_count", `${n} twice`);
      }
      if (args.length + Object.keys(named).length !== params.length) refuse("argument_count", e.fn);
      for (const x of [...args, ...Object.values(named)]) argument("e", x, scope, cx, e.fn);
      return;
    }
    if (!has(FUNCTIONS, e.fn)) refuse("unknown_function", e.fn);
    const g = FUNCTIONS[e.fn];
    if (e.fn === "check" && isObject(args[1])) released.push([args[1].name, [0]]);
    if (has(OWNER, e.fn) && !imported.has(e.fn)) refuse("not_imported", e.fn);
    used.add(e.fn);
    if (["desc", "sheet"].includes(e.fn) && !inPlace) refuse("wrong_place", e.fn);
    if (cx.pure && (g.person || g.model || g.file)) refuse("not_pure", e.fn);
    if (g.file === "write" && !cx.workflow) refuse("wrong_place", e.fn);
    if (args.length < (g.least ?? g.args.length) || (!g.rest && args.length > g.args.length)) refuse("argument_count", e.fn);
    for (const n of Object.keys(named)) if (!has(g.named, n) && !has(g.optional, n)) refuse("unknown_argument", n);
    for (const n of Object.keys(g.named)) if (!has(named, n)) refuse("argument_count", `${n} is missing`);
    args.forEach((x, i) => argument(g.args[i] ?? g.rest, x, scope, cx, e.fn));
    for (const n of Object.keys(named)) argument(g.named[n] ?? g.optional[n], named[n], scope, cx, e.fn);
    if (g.file === "write") checkFile(e.fn, args);
    if (g.model) features.add("infer");
    if (g.person) {
      features.add("ask");
      people.any = true;
      people.asks += e.fn === "ask_each" ? named.max.value : 1;
    }
  };
  const leaf = (e) => {
    switch (e.op) {
      case "bool":
        shape(e, ["op", "value"]);
        if (typeof e.value !== "boolean") refuse("wrong_shape");
        return;
      case "int":
        shape(e, ["op", "value"]);
        if (!Number.isSafeInteger(e.value)) refuse("wrong_shape");
        if (e.value < 0) refuse("negative_literal");
        return;
      case "dec":
        shape(e, ["op", "value"]);
        if (decimal(e.value).negative) refuse("negative_literal");
        return;
      case "money":
        shape(e, ["amount", "currency", "op"]);
        money(e.amount, e.currency);
        if (decimal(e.amount).negative) refuse("negative_literal");
        return;
      case "text":
        shape(e, ["op", "value"]);
        plainText(e.value);
        return;
      case "date":
        shape(e, ["op", "value"]);
        return date(e.value);
      case "month":
        shape(e, ["op", "value"]);
        return month(e.value);
      case "currency":
        shape(e, ["code", "op"]);
        return money("0", e.code);
      case "none":
        return shape(e, ["op"]);
      case "rounding":
        shape(e, ["mode", "op"]);
        if (!ROUNDING.includes(e.mode)) refuse("wrong_shape", String(e.mode));
        return;
      case "side":
        shape(e, ["op", "side"]);
        if (e.side !== "left") refuse("wrong_shape", String(e.side));
        return;
      case "type":
        shape(e, ["op", "type"]);
        return type(e.type);
      case "enum": {
        shape(e, ["op", "type", "value"]);
        string(e.value, NAME);
        const d = def(string(e.type, TYPE_NAME));
        const values = d?.kind === "enum" ? d.values.map((x) => x.name) : e.type === "InvoiceKind" ? ["sale", "refund"] : null;
        if (!values) refuse("unknown_type", e.type);
        if (!values.includes(e.value)) refuse("unknown_enum_value", `${e.type}.${e.value}`);
        if (d) refer(e.type);
        return;
      }
    }
    return undefined;
  };
  const ARGUMENT_ONLY = ["contract", "lambda", "rounding", "side", "type"];
  const LEAVES = ["bool", "int", "dec", "money", "text", "date", "month", "currency", "none", "enum"];
  const message = (e, scope, cx) => {
    if (!isText(e) && !(isObject(e) && e.op === "template")) refuse("wrong_shape", "a text expected");
    expr(e, scope, { ...cx, workflow: false, tail: false });
  };
  function expr(e, scope, cx) {
    if (!isObject(e)) refuse("wrong_shape", "an expression expected");
    if (!has(e, "op")) refuse("missing_field", "op");
    const sub = (x) => expr(x, scope, { ...cx, workflow: false, tail: false });
    if (LEAVES.includes(e.op)) return leaf(e);
    if (ARGUMENT_ONLY.includes(e.op)) refuse("wrong_place", e.op);
    switch (e.op) {
      case "name": {
        shape(e, ["name", "op"]);
        string(e.name, VALUE_NAME);
        if (scope.has(e.name)) return;
        const d = def(e.name);
        if (!d) refuse("unresolved_name", e.name);
        if (d.kind !== "const") refuse("wrong_place", `${d.kind} ${e.name}`);
        return refer(e.name);
      }
      case "template": {
        shape(e, ["op", "parts"]);
        const parts = array(e.parts, 1);
        parts.forEach((x, i) => {
          if (typeof x !== "string") return sub(x);
          if (plainText(x) === "" || typeof parts[i - 1] === "string") refuse("template_form");
        });
        if (parts.every((x) => typeof x === "string")) refuse("template_form");
        return;
      }
      case "list":
        shape(e, ["items", "op"]);
        return array(e.items).forEach(sub);
      case "record": {
        shape(e, ["fields", "op"], ["type"]);
        if (has(e, "type")) {
          const d = def(string(e.type, TYPE_NAME));
          if (d?.kind !== "record") refuse("unknown_type", e.type);
          refer(e.type);
        }
        const seen = new Set();
        for (const x of array(e.fields, 1)) {
          if (isObject(x) && has(x, "spread")) {
            shape(x, ["spread"]);
            sub(x.spread);
            continue;
          }
          shape(x, ["name", "value"]);
          string(x.name, NAME);
          if (seen.has(x.name)) refuse("duplicate_item", x.name);
          seen.add(x.name);
          if (has(e, "type") && !def(e.type).fields.some((y) => y.name === x.name)) refuse("unknown_record_field", x.name);
          sub(x.value);
        }
        return;
      }
      case "field":
        shape(e, ["name", "of", "op"]);
        string(e.name, NAME);
        return sub(e.of);
      case "some":
        shape(e, ["op", "value"]);
        return sub(e.value);
      case "unary":
        shape(e, ["fn", "op", "value"]);
        if (!["-", "not"].includes(e.fn)) refuse("wrong_shape", String(e.fn));
        return sub(e.value);
      case "binary":
        shape(e, ["fn", "left", "op", "right"]);
        if (!["+", "-", "*", "==", "!=", "<", "<=", ">", ">=", "in", "and", "or"].includes(e.fn)) refuse("wrong_shape", String(e.fn));
        sub(e.left);
        return sub(e.right);
      case "if":
        shape(e, ["cond", "else", "op", "then"]);
        sub(e.cond);
        body(e.then, scope, cx);
        return body(e.else, scope, cx);
      case "switch": {
        shape(e, ["arms", "on", "op"]);
        sub(e.on);
        const cases = array(e.arms, 1).map((a) => {
          shape(a, ["case", "value"], ["bind"]);
          string(a.case, /^(Some|None|[a-z][A-Za-z0-9_]{0,63})$/);
          if (has(a, "bind") !== (a.case === "Some")) refuse("switch_cases", a.case);
          const inner = new Set(scope);
          if (has(a, "bind")) {
            fresh(scope, a.bind);
            inner.add(a.bind);
          }
          expr(a.value, inner, { ...cx, tail: true });
          return a.case;
        });
        if (new Set(cases).size !== cases.length) refuse("switch_cases", "twice");
        const option = cases.filter((x) => /^[SN]/.test(x)).length;
        if (option !== 0 && (option !== 2 || cases.length !== 2)) refuse("switch_cases", "Some and None");
        return;
      }
      case "stop":
        shape(e, ["op", "reason"]);
        if (!cx.tail) refuse("wrong_place", "stop");
        return message(e.reason, scope, cx);
      case "verify": {
        shape(e, ["against", "args", "op", "value"]);
        const c = def(string(e.against, TYPE_NAME));
        if (c?.kind !== "contract") refuse("unresolved_name", e.against);
        refer(e.against);
        if (array(e.args, 1).length !== array(c.params).length) refuse("contract_parameters", e.against);
        e.args.forEach(sub);
        if (!e.args.some((x) => write(x) === write(e.value))) refuse("verify_value", e.against);
        released.push([e.against, e.args.flatMap((x, i) => (write(x) === write(e.value) ? [i] : []))]);
        const human = c.accept.filter((a) => a.by?.method === "human").length;
        if (human && cx.pure) refuse("not_pure", e.against);
        people.asks += human;
        if (human) people.any = true;
        return;
      }
      case "call":
        return call(e, scope, cx);
    }
    refuse("unknown_op", String(e.op));
  }
  const partitions = [];
  function body(b, outer, cx) {
    shape(b, ["result", "steps"]);
    const scope = new Set(outer);
    for (const s of array(b.steps)) {
      if (!isObject(s)) refuse("wrong_shape", "a step expected");
      if (!has(s, "do")) refuse("missing_field", "do");
      switch (s.do) {
        case "let":
          shape(s, ["do", "name", "value"]);
          expr(s.value, scope, { ...cx, workflow: false, tail: false });
          fresh(scope, s.name);
          scope.add(s.name);
          break;
        case "verify":
          shape(s, ["do", "value"]);
          if (!isObject(s.value) || s.value.op !== "verify") refuse("wrong_shape", "verify expected");
          expr(s.value, scope, { ...cx, workflow: false, tail: false });
          break;
        case "write":
          shape(s, ["do", "value"]);
          if (!isObject(s.value) || s.value.op !== "call" || FUNCTIONS[s.value.fn]?.file !== "write") refuse("wrong_shape", "a write expected");
          expr(s.value, scope, { ...cx, tail: false });
          break;
        case "ignore":
          shape(s, ["do", "reason", "value"]);
          label(s.reason);
          expr(s.value, scope, { ...cx, workflow: false, tail: false });
          break;
        case "stop_if":
          shape(s, ["cond", "do", "reason"]);
          expr(s.cond, scope, { ...cx, workflow: false, tail: false });
          message(s.reason, scope, cx);
          break;
        default:
          refuse("unknown_step", String(s.do));
      }
    }
    expr(b.result, scope, { ...cx, tail: true });
    partitions.push(b);
  }

  const params = (list) => {
    const scope = new Set();
    for (const x of array(list)) {
      shape(x, ["name", "type"]);
      fresh(scope, x.name);
      type(x.type);
      scope.add(x.name);
    }
    return scope;
  };

  const CAPITAL = ["contract", "enum", "record", "workflow"];
  const SMALL = ["const", "fn", "input", "output", "role"];
  for (const n of names) {
    const d = defs[n];
    if (!isObject(d)) refuse("wrong_shape", n);
    if (!has(d, "kind")) refuse("missing_field", "kind");
    if (has(HOOKS.kind, d.kind)) refuse("unsupported_feature", HOOKS.kind[d.kind]);
    if (has(d, "export")) refuse("unsupported_feature", HOOKS.definition.export);
    if (![...CAPITAL, ...SMALL].includes(d.kind)) refuse("unknown_kind", String(d.kind));
    string(n, CAPITAL.includes(d.kind) ? TYPE_NAME : d.kind === "const" ? VALUE_NAME : NAME);
    if (has(TYPES, n) || RESERVED_TYPES.includes(n) || isCurrency(n) || KEYWORDS.includes(n) || ROUNDING.includes(n) || (d.kind === "fn" && (has(FUNCTIONS, n) || ["date", "month"].includes(n)))) refuse("name_taken", n);
    const FIELDS = {
      const: ["type", "value"], contract: ["accept", "params"], enum: ["values"], fn: ["body", "params", "returns"],
      input: ["class", "label", "type"], output: ["label", "type"], record: ["fields"], role: ["label"],
      workflow: ["body", "budget", "caps", "owner", "params", "returns"],
    };
    shape(d, ["kind", ...FIELDS[d.kind]], [], d.kind === "role" ? HOOKS.role : {});
    const each = { contract: "accept", enum: "values", record: "fields" }[d.kind];
    if (each) for (const x of array(d[each], 1)) if (!isObject(x)) refuse("wrong_shape", each);
    if (has(d, "params")) for (const x of array(d.params, d.kind === "contract" ? 1 : 0)) if (!isObject(x)) refuse("wrong_shape", "params");
  }
  const workflows = names.filter((n) => defs[n].kind === "workflow");
  if (workflows.length !== 1) refuse("workflow_count", String(workflows.length));

  for (const n of names) {
    const d = defs[n];
    here = n;
    const items = (list, check) => {
      const seen = new Set();
      const labels = new Set();
      for (const x of list) {
        check(x);
        string(x.name, NAME);
        if (seen.has(x.name)) refuse("duplicate_item", x.name);
        seen.add(x.name);
        if (has(x, "label") && label(x.label) === x.name) refuse("redundant_label", x.name);
        const more = (k) => (has(x, k) ? array(x[k], 1).map(label) : []);
        for (const l of [x.label ?? x.name, ...more("other_labels"), ...(has(x, "currency_label") ? [label(x.currency_label)] : []), ...more("other_currency_labels")]) {
          const one = levelled(l);
          if (labels.has(one)) refuse("duplicate_label", l);
          labels.add(one);
        }
      }
      return seen;
    };
    switch (d.kind) {
      case "role":
      case "output":
      case "input":
        label(d.label);
        if (d.kind === "input" && !["File", "Folder"].includes(d.type)) refuse("wrong_shape", "type");
        if (d.kind === "output" && d.type !== "Folder") refuse("wrong_shape", "type");
        if (d.kind === "input" && !CLASSES.includes(d.class)) refuse("wrong_shape", "class");
        break;
      case "enum":
        items(d.values, (x) => shape(x, ["name"], ["label"]));
        break;
      case "record": {
        const fields = items(d.fields, (x) => {
          shape(x, ["name", "type"], ["currency_label", "label", "other_currency_labels", "other_labels", "where"]);
          type(x.type);
          if (x.name === "source" && x.type.name !== "SourceRef") refuse("reserved_field", "source");
          if (has(x, "currency_label") && !(x.type.name === "Money" && !has(x.type, "currency"))) refuse("currency_label", x.name);
          if (has(x, "other_currency_labels") && !has(x, "currency_label")) refuse("currency_label", x.name);
        });
        for (const x of d.fields) if (has(x, "where")) expr(x.where, fields, { pure: true });
        break;
      }
      case "const":
        type(d.type);
        expr(d.value, new Set(), { pure: true });
        break;
      case "contract": {
        const scope = params(d.params);
        items(d.accept, (x) => {
          shape(x, ["by", "label", "name"]);
          label(x.label);
          if (!isObject(x.by)) refuse("wrong_shape", "by");
          if (!has(x.by, "method")) refuse("missing_field", "method");
          if (has(HOOKS.method, x.by.method)) refuse("unsupported_feature", HOOKS.method[x.by.method]);
          if (x.by.method === "static") {
            shape(x.by, ["method", "test"]);
            expr(x.by.test, scope, { pure: true });
          } else if (x.by.method === "human") {
            shape(x.by, ["method", "role"]);
            if (def(string(x.by.role, NAME))?.kind !== "role") refuse("unresolved_name", x.by.role);
            features.add("approve");
          } else refuse("unknown_method", String(x.by.method));
        });
        break;
      }
      case "fn":
        type(d.returns);
        body(d.body, params(d.params), { pure: true });
        break;
      case "workflow": {
        const scope = params(d.params);
        type(d.returns);
        if (def(string(d.owner, NAME))?.kind !== "role") refuse("unresolved_name", d.owner);
        body(d.body, scope, { pure: false, workflow: true });
        const caps = new Set();
        for (const c of array(d.caps)) {
          if (!isObject(c)) refuse("wrong_shape", "caps");
          if (!has(c, "cap")) refuse("missing_field", "cap");
          if (c.cap === "fs.read" || c.cap === "fs.write_new") {
            shape(c, ["cap", "place"]);
            const kind = c.cap === "fs.read" ? "input" : "output";
            if (def(string(c.place, NAME))?.kind !== kind) refuse("unresolved_name", c.place);
            caps.add(`${kind === "input" ? "read" : "write"} ${c.place}`);
          } else if (c.cap === "model.infer") {
            shape(c, ["cap", "max_class"]);
            if (!CLASSES.slice(0, 3).includes(c.max_class)) refuse("wrong_shape", "max_class");
            caps.add("infer");
          } else refuse("unknown_capability", String(c.cap));
        }
        sortedSet(d.caps, write);
        if (d.caps.filter((c) => c.cap === "model.infer").length > 1) refuse("duplicate_item", "model.infer");
        const needed = new Set([
          ...[...files.read].map((x) => `read ${x}`),
          ...[...files.write].map((x) => `write ${x}`),
          ...(features.has("infer") ? ["infer"] : []),
        ]);
        for (const c of needed) if (!caps.has(c)) refuse("capability_missing", c);
        for (const c of caps) if (!needed.has(c)) refuse("capability_unused", c);
        const b = d.budget;
        shape(b, ["time_minutes"], ["asks", "spend", "tokens"], HOOKS.budget);
        for (const k of ["asks", "time_minutes", "tokens"]) if (has(b, k) && !(Number.isSafeInteger(b[k]) && b[k] >= 1)) refuse("wrong_shape", k);
        if (has(b, "spend")) {
          shape(b.spend, ["amount", "currency"]);
          money(b.spend.amount, b.spend.currency);
          if (decimal(b.spend.amount).negative) refuse("negative_literal");
          if (b.spend.amount === "0") refuse("wrong_shape", "spend");
        }
        for (const [k, want] of [["tokens", features.has("infer")], ["spend", features.has("infer")], ["asks", people.any]]) {
          if (want && !has(b, k)) refuse("budget_missing", k);
          if (!want && has(b, k)) refuse("budget_unused", k);
        }
        if (people.any && b.asks < people.asks) refuse("asks_too_low", `${b.asks} of ${people.asks}`);
        break;
      }
    }
  }

  const state = new Map();
  const visit = (n) => {
    if (state.get(n) === 1) refuse("cycle", n);
    if (state.get(n) === 2) return;
    state.set(n, 1);
    for (const m of edges.get(n)) visit(m);
    state.set(n, 2);
  };
  names.forEach(visit);
  for (const n of imported) if (!used.has(n)) refuse("unused_import", n);
  for (const [n, places] of released) {
    const { params: own, accept } = defs[n];
    if (accept.some((a) => a.by.method === "human")) continue;
    const reads = (x, y) => {
      if (isObject(x) && x.op === "name") return x.name === y.name;
      if (isObject(x) && x.op === "field" && x.name === "row" && x.of.op === "name" && y.type.name === "Reading") return false;
      return children(x).some((z) => reads(z, y));
    };
    if (!places.some((i) => accept.some((a) => reads(a.by.test, own[i])))) refuse("untested_value", n);
  }
  for (const b of partitions) checkSets(b);
  for (const n of names) checkMade(defs[n].body, new Set());
  const want = [...features].sort(compareUtf16);
  for (const x of want) if (!p.features.includes(x)) refuse("feature_missing", x);
  for (const x of p.features) if (!want.includes(x)) refuse("feature_unused", x);
}

const NOT_IN_FILE = /[/\\:*?"<>|\u0000-\u001f\u007f-\u009f]/;
const NOT_IN_SHEET = /[[\]:*?/\\\u0000-\u001f\u007f-\u009f]/;
const DEVICE = /^(con|prn|aux|nul|(com|lpt)[0-9]) *$/i;
const writtenParts = (e) => (e.op === "text" ? [e.value] : e.op === "template" ? e.parts : null);
function checkFile(fn, args) {
  const ending = fn === "write_new_csv" ? ".csv" : ".xlsx";
  const parts = writtenParts(args[1]);
  if (parts) {
    const texts = parts.filter((x) => typeof x === "string");
    const [first, last] = [parts[0], parts.at(-1)].map((x) => (typeof x === "string" ? x : null));
    const whole = args[1].op === "text";
    const bad =
      texts.some((x) => NOT_IN_FILE.test(x) || INVISIBLE.test(x)) ||
      /^[ .]/.test(first ?? "") ||
      (last !== null && !last.endsWith(ending) && (whole || !ending.endsWith(last))) ||
      (whole && last === ending) ||
      [...texts.join("")].length > 128 ||
      (first !== null && first.includes(".") && DEVICE.test(first.split(".")[0]));
    if (bad) refuse("file_name", fn);
  }
  if (fn !== "write_new_workbook") return;
  const seen = new Set();
  for (const s of args[2].items) {
    const name = writtenParts(s.args[0]);
    if (!name) continue;
    const texts = name.filter((x) => typeof x === "string");
    const whole = s.args[0].op === "text";
    const all = texts.join("");
    if (texts.some((x) => NOT_IN_SHEET.test(x) || INVISIBLE.test(x)) || all.length > 31) refuse("sheet_name", all);
    if (String(typeof name[0] === "string" ? name[0] : "").startsWith("'") || String(typeof name.at(-1) === "string" ? name.at(-1) : "").endsWith("'")) refuse("sheet_name", all);
    if (!whole) continue;
    const key = all.toLowerCase();
    if (all === "" || key === "history" || seen.has(key)) refuse("sheet_name", all);
    seen.add(key);
  }
}

const setsOf = (e) => (isObject(e) && e.op === "call" && has(FUNCTIONS, e.fn) ? FUNCTIONS[e.fn].sets : undefined);
const children = (x) => (typeof x === "object" && x !== null ? Object.values(x) : []);
function checkSets(b) {
  b.steps.forEach((s, i) => {
    const sets = s.do === "let" && setsOf(s.value);
    if (!sets) return;
    const seen = new Set();
    const walk = (x) => {
      if (isObject(x) && x.op === "field" && isObject(x.of) && x.of.op === "name" && x.of.name === s.name) {
        if (!sets.includes(x.name)) refuse("unknown_set", x.name);
        seen.add(x.name);
      } else if (isObject(x) && x.op === "name" && x.name === s.name) refuse("set_expected", s.name);
      else children(x).forEach(walk);
    };
    walk([b.steps.slice(i + 1), b.result]);
    for (const k of sets) if (!seen.has(k)) refuse("set_unused", `${s.name}.${k}`);
  });
  const direct = (x, named) => {
    if (setsOf(x) && !named) refuse("set_expected", x.fn);
    if (isObject(x) && x.do === "let") return direct(x.value, true);
    children(x).forEach((y) => direct(y, false));
  };
  direct([b.steps, b.result], false);
}

const isBody = (x) => isObject(x) && Array.isArray(x.steps) && has(x, "result");
const isSetLet = (s) => isObject(s) && s.do === "let" && Boolean(setsOf(s.value));
function reads(x, names) {
  if (isObject(x) && x.op === "name" && names.has(x.name)) return true;
  if (isBody(x) && x.steps.some(isSetLet)) return true;
  return children(x).some((y) => reads(y, names));
}
function checkMade(x, outer) {
  if (!isBody(x)) return children(x).forEach((y) => checkMade(y, outer));
  const names = new Set(outer);
  x.steps.forEach((s, i) => {
    checkMade(children(s), names);
    if (s.do !== "let") return;
    if (!isSetLet(s)) {
      if (!reads(s.value, names)) return;
      if (!reads([x.steps.slice(i + 1), x.result], new Set([s.name]))) refuse("set_unused", s.name);
    }
    names.add(s.name);
  });
  checkMade(x.result, names);
}

export function readProgram(bytes) {
  if (bytes.length > LIMIT_BYTES) refuse("size");
  const p = parse(bytes);
  checkProgram(p);
  return p;
}
export const programDigest = (p) => digest(p);
export const definitionDigest = (p, name) => digest({ format: "mandate/definition/1.0", definition: p.defs[name], name });
export { checkDigest, compareUtf16, write };

const ALPHABET = "abcçdefgğhıijklmnoöpqrsştuüvwxyz";
const CAPITALS = "ABCÇDEFGĞHIİJKLMNOÖPQRSŞTUÜVWXYZ";
const HATS = { â: "a0", Â: "a1", î: "i0", Î: "i1", û: "u0", Û: "u1" };
const rank = (c) => {
  if (has(HATS, c)) return [2, [...ALPHABET].indexOf(HATS[c][0]), 2 + Number(HATS[c][1])];
  const small = [...ALPHABET].indexOf(c);
  if (small >= 0) return [2, small, 0];
  const capital = [...CAPITALS].indexOf(c);
  if (capital >= 0) return [2, capital, 1];
  const point = c.codePointAt(0);
  return [point >= 48 && point <= 57 ? 1 : point < 128 ? 0 : 3, point, 0];
};
export function compareText(a, b) {
  const [x, y] = [[...a].map(rank), [...b].map(rank)];
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) {
    const d = x[i][0] - y[i][0] || x[i][1] - y[i][1];
    if (d) return d;
  }
  if (x.length !== y.length) return x.length - y.length;
  for (let i = 0; i < n; i++) if (x[i][2] !== y[i][2]) return x[i][2] - y[i][2];
  return 0;
}
