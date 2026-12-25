import { readFileSync } from "node:fs";
import * as c from "../canonical/reference.mjs";
import { loadSchema, matches } from "../canonical/schema.mjs";
import { FEATURES, FUNCTIONS, KEYWORDS, TYPES, compareText, definitionDigest, programDigest, readProgram } from "./reference.mjs";
import { apply, textOf } from "./run.mjs";
import { isProgram } from "./grammar.mjs";
import { decodeText, readProgramText } from "./text.mjs";

const schema = loadSchema("ir.schema.json");
const file = (n) => readFileSync(new URL(n, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const SHAPE = new Set([
  "unknown_field", "missing_field", "unknown_kind", "unknown_op", "unknown_step", "unknown_method", "unknown_capability",
  "wrong_shape", "unsupported_format", "negative_literal", "duplicate_item", "wrong_place",
]);
const schemaAgrees = (p, reason, rules = []) => {
  const ok = matches(schema, p);
  if (!reason && !ok) return "the schema refuses a valid program";
  if (reason && SHAPE.has(reason) && ok && !LATER.has(reason) && !rules.includes("IR-20")) return `the schema accepts a program refused as ${reason}`;
  return null;
};
const LATER = new Set(["duplicate_item", "wrong_place"]);
const BY_FORM = new Set([
  "dropped_value", "escape", "invalid_utf8", "byte_order_mark", "missing_field", "size", "text_control", "unknown_capability", "unsupported_feature",
  "unsupported_language", "wrong_shape",
]);
const grammarAgrees = (text, reason) => {
  if (text === undefined || BY_FORM.has(reason)) return null;
  const fits = isProgram(text);
  if (fits && reason === "syntax") return "the grammar of the page takes a text refused as syntax";
  return !fits && reason !== "syntax" ? "the grammar of the page does not take this text" : null;
};

const HEAD = "mandate @ 1.0\nmodule office.small @ 1.0\n";
const SMALL = `${HEAD}use std.table.{unique}
use adapters.csv.{read_csv, write_new_csv}
role clerk "Clerk"
input list: File "List"
output out: Folder "Out"
type Row = { no: Text "No", sum: Money<TRY> }
type Kind = enum { a, b "B" }
const LIMIT: Int = 5
contract Good(r: Row) { accept no "It has a number" by static len(r.no) > 0 }
fn twice(n: Int) -> Int { n * 2 }
workflow Small(day: Date) -> Receipt
  owner clerk
  caps [fs.read(list), fs.write_new(out)]
  budget { time: 5m }
{
  let t = read_csv(list, as: Row)
  let u = unique(t.rows, by: r => r.no)
  ignore(t.rejected, "none expected")
  ignore(u.repeated, "seen before")
  write_new_csv(out, "a-{day}.csv", u.kept)
}
`;
const small = () => readProgramText(SMALL);
const at = (p, path) => path.reduce((o, k) => (o === undefined ? undefined : o[k]), p);
const change = (path, value) => inside(small(), path, value);
const inside = (p, path, value) => {
  const o = at(p, path.slice(0, -1));
  const k = path.at(-1);
  if (value === undefined) Array.isArray(o) ? o.splice(k, 1) : delete o[k];
  else o[k] = value;
  return p;
};
const W = ["defs", "Small"];
const STEPS = [...W, "body", "steps"];
const ROW = ["defs", "Row", "fields"];
const TEST = ["defs", "Good", "accept", 0, "by", "test"];
const int = (value) => ({ op: "int", value });
const name = (n) => ({ op: "name", name: n });
const call = (fn, args, named) => ({ op: "call", fn, args, ...(named ? { named } : {}) });
const text = (value) => ({ op: "text", value });
const result = (e) => ({ steps: [], result: e });
const anyMoney = (over) => Object.entries({ type: { name: "Money" }, currency_label: "Unit", ...over })
  .reduce((p, [k, v]) => inside(p, [...ROW, 1, k], v), small());
const unnamed = () => [
  [["uses"], [{ from: "adapters.csv", names: ["write_new_csv"] }, { from: "adapters.excel", names: ["read_sheet"] }, { from: "std.table", names: ["unique"] }]],
  [[...STEPS, 0, "value", "fn"], "read_sheet"],
].reduce((p, [path, value]) => inside(p, path, value), small());
const inConst = (value) => change(["defs", "LIMIT", "value"], value);
const no = (n, rules, program, refused) => ({ name: n, rules, program, refused });
const type = (t) => change(["defs", "LIMIT", "type"], t);

const nested = (n) => {
  let e = int(1);
  for (let i = 0; i < n; i++) e = { op: "unary", fn: "-", value: e };
  return e;
};
const deepSide = (side, n) => {
  let e = int(1);
  for (let i = 0; i < n; i++) e = { op: "binary", fn: "-", left: int(1), right: int(1), [side]: e };
  return e;
};
const camel = (() => {
  const p = small();
  p.defs.mainBoss = { kind: "role", label: "Chief" };
  p.defs.Good.accept.push({ name: "totalOk", label: "The total is right", by: { method: "human", role: "mainBoss" } });
  p.features = ["approve"];
  return p;
})();
const HOOK = [
  ...[["connector", "http_connector"], ["schedule", "schedule"], ["query", "sql_query"], ["rule", "learned_rule"], ["wasm", "wasm_step"], ["agent", "agent"], ["effect", "effect"]].map(([kind, f]) =>
    no(`the kept definition ${kind}`, ["IR-12"], change(["defs", "later"], { kind }), "unsupported_feature")),
  no("the kept method reread", ["IR-12"], change(["defs", "Good", "accept", 0, "by"], { method: "reread" }), "unsupported_feature"),
  no("the kept role member escalate", ["IR-12"], change(["defs", "clerk", "escalate"], {}), "unsupported_feature"),
  no("the kept budget member parallel", ["IR-12"], change([...W, "budget", "parallel"], 4), "unsupported_feature"),
  no("the kept definition member export", ["IR-12"], change(["defs", "twice", "export"], true), "unsupported_feature"),
];
const NODES = [
  { op: "bool", value: true }, int(1), { op: "dec", value: "0.5" }, { op: "money", amount: "1", currency: "TRY" }, text("a"), { op: "date", value: "2026-12-31" },
  { op: "month", value: "2026-12" }, { op: "currency", code: "TRY" }, { op: "none" }, { op: "some", value: int(1) }, { op: "enum", type: "Kind", value: "a" }, name("LIMIT"),
  { op: "template", parts: [int(1)] }, { op: "list", items: [] }, { op: "record", fields: [{ name: "a", value: int(1) }] }, { op: "field", name: "a", of: int(1) },
  { op: "unary", fn: "-", value: int(1) }, { op: "binary", fn: "+", left: int(1), right: int(1) }, { op: "if", cond: int(1), then: result(int(1)), else: result(int(1)) },
  { op: "switch", on: int(1), arms: [{ case: "a", value: int(1) }] }, { op: "stop", reason: text("x") }, { op: "verify", value: int(1), against: "Good", args: [int(1)] },
  call("abs", [int(1)]),
];
const ARMS = (...arms) => ({ op: "switch", on: int(1), arms });
const FIELDS = (...fields) => ({ op: "record", fields });
const ADDED = [...W, "body", "steps", 4];
const human = (over) => ({ name: "ok", label: "Fine", by: { method: "human", role: "clerk", ...over } });
const more = { note: 1 };
const twice = (() => {
  const p = readProgramText(SMALL.replace("{unique}", "{infer_each, unique}").replace("caps [", "caps [model.infer(max_class: confidential), ").replace("time: 5m", "time: 5m, tokens: 1k, spend: 1 TRY")
    .replace("  ignore(u.rep", '  let i = infer_each(u.kept, as: Row, give: r => r.no, prompt: "a")\n  ignore(i.done, "a")\n  ignore(i.failed, "a")\n  ignore(u.rep'));
  p.defs.Small.caps.push({ cap: "model.infer", max_class: "public" });
  return p;
})();
const shapes = [
  ...NODES.map((e) => [`an unknown member in ${e.op}`, inConst({ ...e, ...more }), "unknown_field"]),
  ...[
    ["let", { do: "let", name: "w", value: int(1) }], ["verify", { do: "verify", value: { op: "verify", value: int(1), against: "Good", args: [int(1)] } }],
    ["ignore", { do: "ignore", reason: "x", value: int(1) }], ["stop_if", { do: "stop_if", cond: int(1), reason: text("x") }],
    ["write", { do: "write", value: small().defs.Small.body.result }],
  ].map(([n, s]) => [`an unknown member in the step ${n}`, change(ADDED, { ...s, ...more }), "unknown_field"]),
  ...[
    ["a use", ["uses", 0]], ["a type", [...ROW, 0, "type"]], ["a parameter", [...W, "params", 0]], ["a field", [...ROW, 0]], ["a value of an enum", ["defs", "Kind", "values", 0]],
    ["a criterion", ["defs", "Good", "accept", 0]], ["a static test", ["defs", "Good", "accept", 0, "by"]], ["a body", [...W, "body"]], ["a capability", [...W, "caps", 0]],
    ["a function value", [...STEPS, 1, "value", "named", "by"]], ["a type given as an argument", [...STEPS, 0, "value", "named", "as"]], ["an input given as an argument", [...STEPS, 0, "value", "args", 0]],
  ].map(([n, path]) => [`an unknown member in ${n}`, change([...path, "note"], 1), "unknown_field"]),
  ["an unknown member in a human criterion", change(["defs", "Good", "accept", 0], human(more)), "unknown_field"],
  ["an unknown member in a model's capability", change([...W, "caps", 2], { cap: "model.infer", max_class: "public", ...more }), "unknown_field"],
  ["an unknown member in a rounding mode", inConst(call("round", [int(1), int(2), { op: "rounding", mode: "down", ...more }])), "unknown_field"],
  ["an unknown member in a field of a record", inConst(FIELDS({ name: "a", value: int(1), ...more })), "unknown_field"],
  ["an unknown member in a spread", inConst(FIELDS({ spread: int(1), ...more })), "unknown_field"],
  ["an unknown member in an arm", inConst(ARMS({ case: "a", value: int(1), ...more })), "unknown_field"],
  ["a program that is a number", 1],
  ["features that are no list", change(["features"], {})],
  ["a module that is no path", change(["module"], "Office")],
  ["a version of one number", change(["version"], "1")],
  ["definitions that are a list", change(["defs"], [])],
  ["uses that are no list", change(["uses"], {})],
  ["a use from something that is no path", change(["uses", 0, "from"], "csv")],
  ["a use of nothing", change(["uses", 0, "names"], [])],
  ["a use of something that is no name", change(["uses", 0, "names"], ["read csv"])],
  ["a type that is a text", type("Int")],
  ["a type whose name is no name", type({ name: "int" })],
  ["arguments of a type that are no list", type({ name: "List", args: {} })],
  ["an expression that is a number", inConst(1)],
  ["an expression without its op", inConst({ value: 1 }), "missing_field"],
  ["a Bool that is a number", inConst({ op: "bool", value: 1 })],
  ["an Int that is a text", inConst(int("1"))],
  ["a text that is a number", inConst(text(1))],
  ["an enum value that is no name", inConst({ op: "enum", type: "Kind", value: "A" })],
  ["an enum value whose type is no name", inConst({ op: "enum", type: "kind", value: "a" })],
  ["a value whose name is no name", inConst(name("a b"))],
  ["a template without parts", inConst({ op: "template", parts: [] })],
  ["a list whose items are no list", inConst({ op: "list", items: {} })],
  ["a record without fields", inConst(FIELDS())],
  ["a record whose type is no name", inConst({ op: "record", type: "row", fields: [{ name: "no", value: int(1) }] })],
  ["a field of a record that is no name", inConst(FIELDS({ name: "A", value: int(1) }))],
  ["a field taken by something that is no name", inConst({ op: "field", name: "A", of: int(1) })],
  ["an unknown sign before a value", inConst({ op: "unary", fn: "+", value: int(1) })],
  ["a switch without arms", inConst(ARMS())],
  ["a case that is no name", inConst(ARMS({ case: "Other", value: int(1) }))],
  ["an unknown rounding mode", inConst(call("round", [int(1), int(2), { op: "rounding", mode: "up" }]))],
  ["a call whose function is no name", inConst(call("Sum", []))],
  ["a call whose arguments are no list", inConst({ op: "call", fn: "abs", args: {} })],
  ["a call with an empty list of named arguments", inConst(call("abs", [int(1)], {}))],
  ["a stop whose reason is a number", change(ADDED, { do: "stop_if", cond: int(1), reason: int(1) })],
  ["a verify against something that is no name", inConst({ op: "verify", value: int(1), against: "good", args: [int(1)] })],
  ["a verify whose arguments are no list", inConst({ op: "verify", value: int(1), against: "Good", args: {} })],
  ["a step verify that holds another expression", change(ADDED, { do: "verify", value: int(1) })],
  ["a step write that holds another expression", change(ADDED, { do: "write", value: int(1) })],
  ["steps that are no list", change([...W, "body", "steps"], {})],
  ["a step that is a number", change(ADDED, 1)],
  ["a step without its name", change(ADDED, { value: int(1) }), "missing_field"],
  ["a test that is a text", change(["defs", "Good", "accept", 0, "by"], "static")],
  ["a capability that is a text", change([...W, "caps", 0], "fs.read")],
  ["a definition that is a number", change(["defs", "x"], 1)],
  ["a definition without its kind", change(["defs", "x"], {}), "missing_field"],
  ["a record type without fields", change(["defs", "Row", "fields"], [])],
  ["a field that is a text", change([...ROW, 0], "no")],
  ["parameters that are no list", change([...W, "params"], {})],
  ["a contract without parameters", change(["defs", "Good", "params"], [])],
  ["a parameter that is a text", change([...W, "params", 0], "day")],
  ["an empty label of a role", change(["defs", "clerk", "label"], "")],
  ["an empty label of a field", change([...ROW, 0, "label"], "")],
  ["an empty label of a criterion", change(["defs", "Good", "accept", 0, "label"], "")],
  ["an empty label of a currency column", (() => {
    const p = change([...ROW, 1, "type"], { name: "Money" });
    p.defs.Row.fields[1].currency_label = "";
    return p;
  })()],
  ["an input that is a table", change(["defs", "list", "type"], "Table")],
  ["an output that is a file", change(["defs", "out", "type"], "File")],
  ["a criterion without its method", change(["defs", "Good", "accept", 0, "by"], {}), "missing_field"],
  ["a criterion of someone who is no name", change(["defs", "Good", "accept", 0], human({ role: "The boss" }))],
  ["an owner who is no name", change([...W, "owner"], "The boss")],
  ["caps that are no list", change([...W, "caps"], {})],
  ["a capability without its name", change([...W, "caps", 0], {}), "missing_field"],
  ["a capability of a place that is no name", change([...W, "caps", 0, "place"], "The list")],
    ["a limit of money with another member", change([...W, "budget", "spend"], { amount: "1", currency: "TRY", ...more }), "unknown_field"],
  ];
const edited = (text, edit) => {
  const p = readProgramText(text);
  edit(p.defs.Small.body);
  return p;
};
const checked = (edit) => edited(
  SMALL.replace("{unique}", "{check, unique}").replace("  ignore(u.rep", '  let k = check(u.kept, Good)\n  ignore(k.accepted, "a")\n  ignore(k.open, "b")\n  ignore(u.rep'),
  (body) => edit(body.steps.find((s) => s.name === "k").value.args));
const book = (edit) => edited(
  SMALL.replace("{read_csv, write_new_csv}", "{read_csv}\nuse adapters.excel.{sheet, write_new_workbook}").replace('write_new_csv(out, "a-{day}.csv", u.kept)', 'write_new_workbook(out, "a.xlsx", [sheet("A", u.kept)])'),
  (body) => edit(body.result.args));
const paired = (edit) => edited(
  SMALL.replace("{unique}", "{match_exact, unique}").replace("  ignore(u.rep", `  let m = match_exact(t.rows, t.rows, left_key: l => l.no, right_key: l => l.no, many: left)
${["matched", "only_left", "only_right", "ambiguous"].map((k) => `  ignore(m.${k}, "a")\n`).join("")}  ignore(u.rep`),
  (body) => edit(body.steps.find((s) => s.name === "m").value.named));
const asked = (edit) => edited(
  SMALL.replace("{unique}", "{ask_each, unique}").replace("time: 5m", "time: 5m, asks: 5")
    .replace("  ignore(u.rep", () => '  let a = ask_each(u.kept, role: clerk, question: r => "?", answer: Kind, max: 5)\n  ignore(a, "a")\n  ignore(u.rep'),
  (body) => edit(body.steps.find((s) => s.name === "a").value.named));
const modelled = (() => {
  const p = change(["uses", 1, "names"], ["infer_each", "unique"]);
  const give = { op: "lambda", params: ["r"], body: text("a") };
  p.defs.twice.body = result(call("infer_each", [{ op: "list", items: [] }], { as: { op: "type", type: { name: "Row" } }, give, prompt: text("a") }));
  return p;
})();
const moved = (() => {
  const p = small();
  p.uses.reverse();
  return p;
})();
const many = (() => {
  const p = small();
  for (let i = 0; i < 250; i++) p.defs[`c${i}`] = { kind: "const", type: { name: "Int" }, value: int(i) };
  return p;
})();
const programs = {
  file: "ir/programs.json",
  about: "IR documents. A valid one has its program digest and the digest of each definition. `padding` is a number of spaces after the document.",
  run: (x) => {
    const p = readProgram(Buffer.from(c.write(x.program) + " ".repeat(x.padding ?? 0), "utf8"));
    return {
      digest: programDigest(p),
      definitions: Object.fromEntries(Object.keys(p.defs).sort(c.compareUtf16).map((n) => [n, definitionDigest(p, n)])),
    };
  },
  also: (x, reason) => schemaAgrees(x.program, reason, x.rules),
  cases: [
    { name: "a small program", rules: ["IR-2", "IR-6", "IR-42", "IR-50"], program: small() },
    no("an unknown member", ["IR-1"], change(["comment"], "x"), "unknown_field"),
    no("an unknown member deep inside", ["IR-1"], change([...STEPS, 0, "value", "retry"], 3), "unknown_field"),
    no("a missing member", ["IR-1"], change(["uses"], undefined), "missing_field"),
    no("an optional member written as null", ["IR-1"], change([...ROW, 1, "label"], null), "wrong_shape"),
    no("a later format", ["IR-11"], change(["format"], "mandate/program/2.0"), "unsupported_format"),
    no("an old program", ["IR-11"], { language: "mandate/0.8", module: "a.b", version: "1.0", defs: {} }, "missing_field"),
    no("an unknown kind", ["IR-1"], change(["defs", "x"], { kind: "component" }), "unknown_kind"),
    no("an unknown expression", ["IR-1"], inConst({ op: "delegate" }), "unknown_op"),
    no("an unknown step", ["IR-1"], change([...STEPS, 0], { do: "loop" }), "unknown_step"),
    no("an unknown method", ["IR-1"], change(["defs", "Good", "accept", 0, "by"], { method: "review" }), "unknown_method"),
    no("an unknown capability", ["IR-1"], change([...W, "caps", 0], { cap: "exec" }), "unknown_capability"),
    no("a division sign", ["IR-1"], inConst({ op: "binary", fn: "/", left: int(1), right: int(2) }), "wrong_shape"),
    ...shapes.map(([n, program, refused = "wrong_shape"]) => no(n, ["IR-1"], program, refused)),
    no("a member written twice in a record", ["IR-40"], inConst(FIELDS({ name: "a", value: int(1) }, { name: "a", value: int(2) })), "duplicate_item"),
    no("two capabilities of a model", ["IR-50"], twice, "duplicate_item"),
    no("a feature that is not named", ["IR-10"], change(["defs", "Good", "accept", 1], human()), "feature_missing"),
    no("a call of something that is no function", ["IR-22"], inConst(call("clerk", [])), "unknown_function"),
    no("an enum value of a record", ["IR-22"], inConst({ op: "enum", type: "Row", value: "a" }), "unknown_type"),
    no("a record value of an enum", ["IR-22"], inConst({ op: "record", type: "Kind", fields: [{ name: "a", value: int(1) }] }), "unknown_type"),
    no("a verify against a type", ["IR-22"], inConst({ op: "verify", value: int(1), against: "Row", args: [int(1)] }), "unresolved_name"),
    no("a verify with one value too many", ["IR-92"], inConst({ op: "verify", value: int(1), against: "Good", args: [int(1), int(2)] }), "contract_parameters"),
    no("a human criterion of something that is no role", ["IR-22"], change(["defs", "Good", "accept", 0], human({ role: "list" })), "unresolved_name"),
    no("a capability to read an output", ["IR-22"], change([...W, "caps", 0, "place"], "out"), "unresolved_name"),
    no("a parameter by the name of a definition", ["IR-21"], change([...W, "params", 0, "name"], "twice"), "name_taken"),
    no("a case that binds a name already taken", ["IR-21"], inConst(ARMS({ case: "Some", bind: "twice", value: int(1) }, { case: "None", value: int(1) })), "name_taken"),
    no("a parameter of an unknown type", ["IR-22"], change([...W, "params", 0, "type"], { name: "Day" }), "unknown_type"),
    no("a fn that returns an unknown type", ["IR-22"], change(["defs", "twice", "returns"], { name: "Day" }), "unknown_type"),
    no("a workflow that returns an unknown type", ["IR-22"], change([...W, "returns"], { name: "Day" }), "unknown_type"),
    no("a file read as rows of an unknown type", ["IR-22"], change([...STEPS, 0, "value", "named", "as", "type"], { name: "Day" }), "unknown_type"),
    no("a record type with an argument", ["IR-30"], type({ name: "Row", args: [{ name: "Int" }] }), "type_arguments"),
    no("an Int with a currency", ["IR-30"], type({ name: "Int", currency: "TRY" }), "type_arguments"),
    no("an amount in a currency that does not exist", ["IR-70"], type({ name: "Money", currency: "ABC" }), "currency"),
    no("a currency that does not exist", ["IR-70"], inConst({ op: "currency", code: "ABC" }), "currency"),
    no("a negative amount", ["IR-70"], inConst({ op: "money", amount: "-1", currency: "TRY" }), "negative_literal"),
    no("a case Some without a name", ["IR-72"], inConst(ARMS({ case: "Some", value: int(1) }, { case: "None", value: int(1) })), "switch_cases"),
    no("a case of an enum with a name", ["IR-72"], inConst(ARMS({ case: "a", bind: "v", value: int(1) })), "switch_cases"),
    no("a template with an empty text", ["IR-71"], inConst({ op: "template", parts: ["", int(1)] }), "template_form"),
    no("a bell in a template", ["IR-5"], inConst({ op: "template", parts: ["a\u0007", int(1)] }), "text_control"),
    no("an unknown named argument of a built-in function", ["IR-90"], inConst(call("abs", [int(1)], { n: int(1) })), "unknown_argument"),
    no("a named argument missing", ["IR-90"], change([...STEPS, 1, "value", "named"], undefined), "argument_count"),
    no("too many arguments of a fn", ["IR-90"], inConst(call("twice", [int(1), int(2)])), "argument_count"),
    no("no argument of a fn", ["IR-90"], inConst(call("twice", [])), "argument_count"),
    no("a value where a function value belongs", ["IR-91"], change([...STEPS, 1, "value", "named", "by"], int(1)), "wrong_argument"),
    no("a function value of two parameters", ["IR-91"], change([...STEPS, 1, "value", "named", "by", "params"], ["r", "s"]), "wrong_argument"),
    no("a text where an input belongs", ["IR-91"], change([...STEPS, 0, "value", "args", 0], text("list")), "wrong_argument"),
    no("a value where a contract belongs", ["IR-91"], checked((x) => (x[1] = int(1))), "wrong_argument"),
    no("an unknown member in a contract given as an argument", ["IR-1"], checked((x) => (x[1].note = 1)), "unknown_field"),
    no("a contract given by something that is no name", ["IR-1"], checked((x) => (x[1].name = "good")), "wrong_shape"),
    no("a type where a contract belongs", ["IR-22"], checked((x) => (x[1].name = "Row")), "unresolved_name"),
    no("a value where the sheets belong", ["IR-91"], book((x) => (x[2] = int(1))), "wrong_argument"),
    no("an unknown member in the list of sheets", ["IR-1"], book((x) => (x[2].note = 1)), "unknown_field"),
    no("a workbook without a sheet", ["IR-91"], book((x) => (x[2].items = [])), "wrong_argument"),
    no("a value among the sheets", ["IR-91"], book((x) => x[2].items.push(int(1))), "wrong_argument"),
    no("a sheet outside a workbook", ["IR-91"], book((x) => (x[1] = x[2].items[0])), "wrong_place"),
    ...[
      ["a value where the side belongs", (x) => (x.many = int(1)), "wrong_argument"], ["an unknown member in the side", (x) => (x.many.note = 1), "unknown_field"],
      ["another side than left", (x) => (x.many.side = "right"), "wrong_shape"],
    ].map(([n, edit, refused]) => no(n, [refused === "wrong_argument" ? "IR-91" : "IR-1"], paired(edit), refused)),
    no("no question asked at all", ["IR-91"], asked((x) => (x.max = int(0))), "wrong_argument"),
    no("a let whose name is no name", ["IR-20"], change([...STEPS, 0, "name"], "The rows"), "wrong_shape"),
    no("a let by the name of a keyword", ["IR-21"], change([...STEPS, 0, "name"], "if"), "name_taken"),
    no("a let by the name of a rounding mode", ["IR-21"], change([...STEPS, 0, "name"], "down"), "name_taken"),
    no("a type named like a place", ["IR-21"], change(["defs", "File"], small().defs.Row), "name_taken"),
    no("a role by the name of a rounding mode", ["IR-21"], change(["defs", "down"], small().defs.clerk), "name_taken"),
    no("a function by the name of a literal", ["IR-21"], change(["defs", "month"], small().defs.twice), "name_taken"),
    { name: "a role by the name of a built-in function", rules: ["IR-21"], program: change(["defs", "sum"], small().defs.clerk) },
    no("parameters of a function value that are no list", ["IR-1"], change([...STEPS, 1, "value", "named", "by", "params"], {}), "wrong_shape"),
    no("a record type with a currency", ["IR-30"], type({ name: "Row", currency: "TRY" }), "type_arguments"),
    no("a limit of money in a currency that does not exist", ["IR-70"], change([...W, "budget", "spend"], { amount: "1", currency: "ABC" }), "currency"),
    no("a limit of money below zero", ["IR-70"], change([...W, "budget", "spend"], { amount: "-1", currency: "TRY" }), "negative_literal"),
    no("another call among the sheets", ["IR-91"], book((x) => x[2].items.push(call("abs", [int(1)]))), "wrong_argument"),
    no("a step write that holds another call", ["IR-1"], change(ADDED, { do: "write", value: call("abs", [int(1)]) }), "wrong_shape"),
    { name: "an amount in one currency as an answer", rules: ["IR-93"], program: asked((x) => (x.answer.type = { name: "Money", currency: "TRY" })) },
    no("an amount in any currency as an answer", ["IR-93"], asked((x) => (x.answer.type = { name: "Money" })), "answer_type"),
    no("a function that reads a file", ["IR-44"], change(["defs", "twice", "body"], result(call("read_csv", [name("list")], { as: { op: "type", type: { name: "Row" } } }))), "not_pure"),
    no("a function that calls a model", ["IR-44"], modelled, "not_pure"),
    no("a limit of no money", ["IR-53"], change([...W, "budget", "spend"], { amount: "0", currency: "TRY" }), "wrong_shape"),
    no("a limit of no minutes", ["IR-53"], change([...W, "budget", "time_minutes"], 0), "wrong_shape"),
    no("a type with an empty list of arguments", ["IR-1"], type({ name: "Int", args: [] }), "wrong_shape"),
    no("a function value without a parameter", ["IR-1"], change([...STEPS, 1, "value", "named", "by", "params"], []), "wrong_shape"),
    no("a verify without a value", ["IR-1"], inConst({ op: "verify", value: int(1), against: "Good", args: [] }), "wrong_shape"),
    no("features out of order", ["IR-3"], change(["features"], ["infer", "ask"]), "not_sorted"),
    no("a feature twice", ["IR-3"], change(["features"], ["ask", "ask"]), "duplicate_item"),
    no("uses out of order", ["IR-3"], moved, "not_sorted"),
    no("names of a use out of order", ["IR-3"], change(["uses", 0, "names"], ["write_new_csv", "read_csv"]), "not_sorted"),
    no("caps out of order", ["IR-3"], change([...W, "caps"], [...small().defs.Small.caps].reverse()), "not_sorted"),
    { name: "a document over 1 MiB", rules: ["IR-4"], program: small(), padding: 1048576, refused: "size" },
    no("257 definitions", ["IR-4"], many, "too_many_definitions"),
    no("a character that turns the direction of writing", ["IR-5"], change(["defs", "clerk", "label"], "Cl\u202eerk"), "text_control"),
    no("a zero-width space", ["IR-5"], inConst(text("a\u200bb")), "text_control"),
    no("a mark that turns the writing", ["IR-5"], inConst(text("a\u200f")), "text_control"),
    no("a line separator", ["IR-5"], inConst(text("a\u2028b")), "text_control"),
    no("a character of the tag block", ["IR-5"], inConst(text("a\u{e0041}")), "text_control"),
    { name: "as deep as a program may be", rules: ["IR-7"], program: inConst(nested(55)) },
    no("one deeper", ["IR-7"], inConst(nested(56)), "depth"),
    { name: "deep on the right side", rules: ["IR-7"], program: inConst(deepSide("right", 55)) },
    { name: "deep on the left side", rules: ["IR-7"], program: inConst(deepSide("left", 55)) },
    { name: "a role and a criterion with a capital inside", rules: ["IR-20"], program: camel },
    no("a bell in a literal", ["IR-5"], inConst(text("a\u0007")), "text_control"),
    no("no workflow", ["IR-6"], change(["defs", "Small"], undefined), "workflow_count"),
    no("two workflows", ["IR-6"], change(["defs", "Other"], small().defs.Small), "workflow_count"),
    no("a feature that is not used", ["IR-10"], change(["features"], ["ask"]), "feature_unused"),
    no("a kept feature", ["IR-11"], change(["features"], ["schedule"]), "unsupported_feature"),
    no("an unknown feature is named before an unknown member", ["IR-11"], { ...change(["features"], ["made_up"]), extra: 1 }, "unsupported_feature"),
    ...HOOK,
    no("a role with a capital", ["IR-20"], change(["defs", "Boss"], { kind: "role", label: "x" }), "wrong_shape"),
    no("a type with a small letter", ["IR-20"], change(["defs", "row"], small().defs.Row), "wrong_shape"),
    no("a name outside ASCII", ["IR-20"], change([...ROW, 0, "name"], "\u00fccret"), "wrong_shape"),
    no("a keyword as a name", ["IR-21"], change(["defs", "stop"], { kind: "role", label: "x" }), "name_taken"),
    no("a let that takes a function's name", ["IR-21"], change([...STEPS, 0, "name"], "twice"), "name_taken"),
    no("a function parameter that hides a let", ["IR-21"], change([...STEPS, 1, "value", "named", "by", "params"], ["t"]), "name_taken"),
    no("a type named like a built-in one", ["IR-21"], change(["defs", "Pair"], small().defs.Row), "name_taken"),
    no("a type named like a currency", ["IR-21"], change(["defs", "USD"], small().defs.Row), "name_taken"),
    no("a function named like a built-in one", ["IR-21"], change(["defs", "sum"], small().defs.twice), "name_taken"),
    no("an unknown value", ["IR-22"], change([...W, "body", "result", "args", 2], name("nothing")), "unresolved_name"),
    no("a let used before it stands", ["IR-22"], change([...STEPS, 0, "value", "args", 1], undefined) && change([...STEPS, 0], { do: "ignore", reason: "x", value: name("u") }), "unresolved_name"),
    no("an unknown type", ["IR-22"], type({ name: "Float" }), "unknown_type"),
    no("a contract as a type", ["IR-22"], type({ name: "Good" }), "unknown_type"),
    no("an unknown enum value", ["IR-22"], inConst({ op: "enum", type: "Kind", value: "c" }), "unknown_enum_value"),
    no("an unknown function", ["IR-22"], inConst(call("now", [])), "unknown_function"),
    no("an unknown field of a typed record", ["IR-22"], inConst({ op: "record", type: "Row", fields: [{ name: "x", value: int(1) }] }), "unknown_record_field"),
    no("a constant made from itself", ["IR-23"], inConst(name("LIMIT")), "cycle"),
    no("a function that calls itself", ["IR-23"], change(["defs", "twice", "body"], result(call("twice", [name("n")]))), "cycle"),
    no("a record inside itself, through a list", ["IR-23"], change([...ROW, 0, "type"], { name: "List", args: [{ name: "Row" }] }), "cycle"),
    no("a library function without its use", ["IR-24"], change(["uses", 1], undefined), "not_imported"),
    no("a use that is not called", ["IR-24"], change(["uses", 1, "names"], ["filter", "unique"]), "unused_import"),
    no("a use of the wrong library", ["IR-24"], change(["uses", 1, "from"], "std.tables"), "unknown_import"),
    no("an Option without its argument", ["IR-30"], type({ name: "Option" }), "type_arguments"),
    no("an Int with an argument", ["IR-30"], type({ name: "Int", args: [{ name: "Int" }] }), "type_arguments"),
    no("a List with a currency", ["IR-30"], type({ name: "List", currency: "TRY" }), "type_arguments"),
    no("an EInvoice without a currency", ["IR-30"], type({ name: "EInvoice" }), "type_arguments"),
    no("a field twice", ["IR-40"], change([...ROW, 1, "name"], "no"), "duplicate_item"),
    no("two columns with one label", ["IR-40"], change([...ROW, 1, "label"], "No"), "duplicate_label"),
    no("two columns whose labels differ in white space", ["IR-40"], change([...ROW, 1, "label"], " No\u00a0"), "duplicate_label"),
    no("two choices whose labels differ in white space", ["IR-40"], change(["defs", "Kind", "values", 0, "label"], "B "), "duplicate_label"),
    no("two criteria with one label", ["IR-40"], change(["defs", "Good", "accept", 1], { ...small().defs.Good.accept[0], name: "again" }), "duplicate_label"),
    no("a role whose label is white space alone", ["IR-40"], change(["defs", "clerk", "label"], " "), "wrong_shape"),
    no("a label of white space alone", ["IR-40"], change([...ROW, 1, "label"], " \u3000"), "wrong_shape"),
    { name: "two columns whose labels differ in capital letters", rules: ["IR-40"], program: change([...ROW, 1, "label"], "NO") },
    no("a label equal to the name", ["IR-40"], change([...ROW, 1, "label"], "sum"), "redundant_label"),
    no("a currency column for one currency", ["IR-41"], change([...ROW, 1, "currency_label"], "Unit"), "currency_label"),
    ...[
      ["one other name", ["Number"]],
      ["two other names", ["Number", "Reference"]],
      ["its own name as another name", ["no"]],
    ].map(([n, value]) => ({ name: `a column with ${n}`, rules: ["IR-120"], program: change([...ROW, 0, "other_labels"], value) })),
    { name: "a column whose first name is that of the field", rules: ["IR-120"], program: change([...ROW, 1, "other_labels"], ["Amount"]) },
    { name: "a currency column with another name", rules: ["IR-120"], program: anyMoney({ other_currency_labels: ["Currency"] }) },
    no("no other name in the list", ["IR-120"], change([...ROW, 0, "other_labels"], []), "wrong_shape"),
    no("other names that are no list", ["IR-120"], change([...ROW, 0, "other_labels"], "Number"), "wrong_shape"),
    no("another name that is empty", ["IR-120"], change([...ROW, 0, "other_labels"], [""]), "wrong_shape"),
    no("another name with a hidden sign", ["IR-120"], change([...ROW, 0, "other_labels"], ["Num\u200bber"]), "text_control"),
    no("another name of white space alone", ["IR-120"], change([...ROW, 0, "other_labels"], [" "]), "wrong_shape"),
    no("another name that differs from the first in white space", ["IR-120"], change([...ROW, 0, "other_labels"], ["No "]), "duplicate_label"),
    no("two other names that differ in white space", ["IR-120"], change([...ROW, 0, "other_labels"], ["Our  number", "Our\tnumber"]), "duplicate_label"),
    no("another name that differs from another column in white space", ["IR-120"], change([...ROW, 0, "other_labels"], ["sum "]), "duplicate_label"),
    no("another name that differs from the currency column in white space", ["IR-120"], anyMoney({ other_labels: [" Unit"] }), "duplicate_label"),
    { name: "another name that differs from the first in capital letters", rules: ["IR-120"], program: change([...ROW, 0, "other_labels"], ["NO"]) },
    no("the first name again", ["IR-120"], change([...ROW, 0, "other_labels"], ["No"]), "duplicate_label"),
    no("the name of the field again", ["IR-120"], change([...ROW, 1, "other_labels"], ["sum"]), "duplicate_label"),
    no("another name twice", ["IR-120"], change([...ROW, 0, "other_labels"], ["Number", "Number"]), "duplicate_label"),
    no("another name that is the name of another column", ["IR-120"], change([...ROW, 0, "other_labels"], ["sum"]), "duplicate_label"),
    no("another name of two columns", ["IR-120"], inside(change([...ROW, 0, "other_labels"], ["Number"]), [...ROW, 1, "other_labels"], ["Number"]), "duplicate_label"),
    no("another name that is the name of the currency column", ["IR-120"], anyMoney({ other_labels: ["Unit"] }), "duplicate_label"),
    no("other names of no currency column", ["IR-120"], anyMoney({ currency_label: undefined, other_currency_labels: ["Currency"] }), "currency_label"),
    no("other names of a currency column for one currency", ["IR-120"], change([...ROW, 1, "other_currency_labels"], ["Currency"]), "currency_label"),
    no("no other name of the currency column in the list", ["IR-120"], anyMoney({ other_currency_labels: [] }), "wrong_shape"),
    no("other names for the values of an enum", ["IR-120"], change(["defs", "Kind"], { kind: "enum", values: [{ name: "one", other_labels: ["One"] }] }), "unknown_field"),
    { name: "a workbook whose sheet is not named", rules: ["IR-90"], program: unnamed() },
    no("a sheet without a name and without a type", ["IR-90"], inside(unnamed(), [...STEPS, 0, "value", "named"], undefined), "argument_count"),
    no("a sheet with two names", ["IR-90"], inside(unnamed(), [...STEPS, 0, "value", "args"], [name("list"), text("A"), text("B")]), "argument_count"),
    no("a field source that is no origin", ["IR-32"], change([...ROW, 0, "name"], "source"), "reserved_field"),
    no("no owner", ["IR-42"], change([...W, "owner"], undefined), "missing_field"),
    no("an owner that is no role", ["IR-42"], change([...W, "owner"], "list"), "unresolved_name"),
    no("an input without its class", ["IR-43"], change(["defs", "list", "class"], undefined), "missing_field"),
    no("an unknown class", ["IR-43"], change(["defs", "list", "class"], "secret"), "wrong_shape"),
    no("a function that asks", ["IR-44"], change(["defs", "twice", "body"], result(call("ask", [], { role: name("clerk"), question: text("?"), answer: { op: "type", type: { name: "Int" } } }))), "not_pure"),
    no("a read without its capability", ["IR-50"], change([...W, "caps", 0], undefined), "capability_missing"),
    no("a capability that nothing uses", ["IR-50"], change([...W, "caps", 2], { cap: "model.infer", max_class: "public" }), "capability_unused"),
    no("a model for restricted data", ["IR-51"], change([...W, "caps", 2], { cap: "model.infer", max_class: "restricted" }), "wrong_shape"),
    no("no time limit", ["IR-53"], change([...W, "budget"], {}), "missing_field"),
    no("tokens without a model", ["IR-53"], change([...W, "budget", "tokens"], 1000), "budget_unused"),
    no("a write inside a let", ["IR-61"], change([...STEPS, 4], { do: "let", name: "w", value: small().defs.Small.body.result }), "wrong_place"),
    no("a set that nothing uses", ["IR-62"], change([...STEPS, 3], undefined), "set_unused"),
    no("a result with sets used whole", ["IR-62"], change([...STEPS, 3, "value"], name("u")), "set_expected"),
    no("a set taken from a call without a name", ["IR-62"], change([...STEPS, 4], { do: "ignore", reason: "x", value: { op: "field", name: "kept", of: call("unique", [{ op: "list", items: [] }], { by: { op: "lambda", params: ["r"], body: name("r") } }) } }), "set_expected"),
    no("an ignore whose reason is white space", ["IR-63"], change([...STEPS, 3, "reason"], " "), "wrong_shape"),
    no("an ignore without a reason", ["IR-63"], change([...STEPS, 3, "reason"], ""), "wrong_shape"),
    no("a stop inside a sum", ["IR-64"], inConst({ op: "binary", fn: "+", left: int(1), right: { op: "stop", reason: text("x") } }), "wrong_place"),
    no("a negative Int", ["IR-70"], inConst(int(-5)), "negative_literal"),
    no("a negative Dec", ["IR-70"], inConst({ op: "dec", value: "-0.5" }), "negative_literal"),
    no("a Dec with a zero at the end", ["IR-70"], inConst({ op: "dec", value: "0.20" }), "decimal_form"),
    no("an amount finer than its currency", ["IR-70"], inConst({ op: "money", amount: "1.005", currency: "TRY" }), "money_scale"),
    no("a day that does not exist", ["IR-70"], inConst({ op: "date", value: "2026-02-30" }), "date"),
    no("a template of one text", ["IR-71"], inConst({ op: "template", parts: ["a"] }), "template_form"),
    no("a template with two texts side by side", ["IR-71"], inConst({ op: "template", parts: ["a", "b", int(1)] }), "template_form"),
    no("Some without None", ["IR-72"], inConst({ op: "switch", on: int(1), arms: [{ case: "Some", bind: "v", value: int(1) }] }), "switch_cases"),
    no("a case twice", ["IR-72"], inConst({ op: "switch", on: int(1), arms: [{ case: "a", value: int(1) }, { case: "a", value: int(2) }] }), "switch_cases"),
    no("None beside an enum value", ["IR-72"], inConst({ op: "switch", on: int(1), arms: [{ case: "None", value: int(1) }, { case: "a", value: int(2) }] }), "switch_cases"),
    no("an argument missing", ["IR-90"], inConst(call("div", [int(1)])), "argument_count"),
    no("an argument too many", ["IR-90"], inConst(call("abs", [int(1), int(2)])), "argument_count"),
    no("a parameter given twice", ["IR-90"], inConst(call("twice", [int(1)], { n: int(2) })), "argument_count"),
    no("a parameter that does not exist", ["IR-90"], inConst(call("twice", [], { m: int(2) })), "unknown_argument"),
    no("a rounding mode missing", ["IR-91"], inConst(call("round", [int(1), int(2), int(3)])), "wrong_argument"),
    no("a function value as a value", ["IR-91"], inConst({ op: "lambda", params: ["x"], body: name("x") }), "wrong_place"),
    no("an output read as an input", ["IR-91"], change([...STEPS, 0, "value", "args", 0], name("out")), "wrong_argument"),
    no("an input as a value", ["IR-91"], change([...STEPS, 2, "value"], name("list")), "wrong_place"),
  ],
};

const V = (n, rules, body, more = {}) => ({ name: n, rules, text: SMALL.replace("  ignore(t.rejected", `${body}\n  ignore(t.rejected`), ...more });
const swap = (n, rules, a, b, more = {}) => {
  if (!SMALL.includes(a)) throw new Error(`${n}: ${a} is not in the text`);
  return { name: n, rules, text: SMALL.replace(a, () => b), ...more };
};
const whole = { op: "binary", fn: "or", left: { op: "binary", fn: ">", left: call("len", [name("no")]), right: int(0) }, right: { op: "bool", value: true } };
const same = { expect: { digest: programDigest(small()) } };
const bytes = (s) => Buffer.from(s, "utf8");
const TWO = "contract Two(a: Row, b: Row) { accept no \"Same\" by static a.no == b.no }\n";
const HUMAN = "contract Seen(r: Row) { accept ok \"Fine\" by human.approve(role: clerk) }\n";
const add = (defs, use = "") => SMALL.replace("const LIMIT", () => `${defs}const LIMIT`).replace("{unique}", `{unique${use}}`);
const ASK = '  let a = ask_each(u.kept, role: clerk, question: r => "{r.no}?", answer: Kind, max: 5)\n  ignore(a, "asked for nothing")';
const asks = (n, limits, extra, refused) => ({
  name: n, rules: refused === "asks_too_low" ? ["IR-54"] : ["IR-53"],
  text: add(HUMAN, ", ask_each").replace("time: 5m", `time: 5m${limits}`).replace("  ignore(u.rep", () => `${ASK}\n${extra}  ignore(u.rep`),
  ...(refused ? { refused } : {}),
});
const verified = (n, step, refused) => ({
  name: n, rules: ["IR-99"], text: add('contract Any(t: Table<Row>, n: Int) { accept n "Some" by static len(t) < n }\n').replace("  ignore(u.rep", `  ${step}\n  ignore(u.rep`),
  ...(refused ? { refused } : {}),
});
const texts = {
  file: "ir/texts.json",
  about: "Program texts and the IR they stand for. `base64` stands in for `text` where the bytes are not text.",
  run: (x) => {
    const p = readProgramText(decodeText(x.base64 ? Buffer.from(x.base64, "base64") : bytes(x.text)));
    return { digest: programDigest(p), ...(x.expect ? {} : { program: p }) };
  },
  also: (x, reason) => {
    const more = grammarAgrees(x.text, reason);
    if (more || reason) return more;
    const p = readProgramText(decodeText(bytes(x.text)));
    if (c.write(readProgram(bytes(c.write(p)))) !== c.write(p)) return "the IR does not read back";
    return schemaAgrees(p, null);
  },
  cases: [
    { name: "the freight program", rules: ["IR-2", "IR-10", "IR-24"], text: file("freight.mdt") },
    { name: "a program with every other construct", rules: ["IR-2", "IR-10", "IR-54", "IR-92", "IR-93", "IR-113"], text: file("tour.mdt") },
    { name: "the small program", rules: ["IR-114"], text: SMALL },
    { name: "CRLF line ends", rules: ["IR-111", "IR-114"], text: SMALL.replaceAll("\n", "\r\n"), ...same },
    { name: "on few lines, with comments", rules: ["IR-114"], text: `// made up\n${SMALL.replace(/\n(?!module)/g, " ")}// end`, ...same },
    swap("definitions in another order", ["IR-114"], 'role clerk "Clerk"\ninput list: File "List"\n', 'input list: File "List" class confidential\nrole clerk "Clerk"\n', same),
    swap("caps in another order, a trailing comma", ["IR-114"], "[fs.read(list), fs.write_new(out)]", "[fs.write_new(out), fs.read(list),]", same),
    swap("a label equal to the name", ["IR-114"], "sum: Money<TRY>", 'sum: Money<TRY> "sum"', same),
    swap("a column with other names", ["IR-120"], 'no: Text "No"', 'no: Text "No" or "Number" or "Reference"', { expect: { digest: programDigest(change([...ROW, 0, "other_labels"], ["Number", "Reference"])) } }),
    swap("a column whose first name is that of the field", ["IR-120"], "sum: Money<TRY>", 'sum: Money<TRY> "sum" or "Amount"', { expect: { digest: programDigest(change([...ROW, 1, "other_labels"], ["Amount"])) } }),
    swap("a currency column with another name and a limit", ["IR-120"], "sum: Money<TRY>", 'sum: Money "Amount" or "Total" currency "Unit" or "Currency" where len(no) > 0 or true', {
      expect: { digest: programDigest(anyMoney({ label: "Amount", other_labels: ["Total"], other_currency_labels: ["Currency"], where: whole })) },
    }),
    swap("another name without a first one", ["IR-120"], 'no: Text "No"', 'no: Text or "No"', { refused: "syntax" }),
    swap("an or without another name", ["IR-120"], 'no: Text "No"', 'no: Text "No" or', { refused: "syntax" }),
    swap("another name that is no text", ["IR-120"], 'no: Text "No"', 'no: Text "No" or Number', { refused: "syntax" }),
    swap("a value of an enum with another name", ["IR-120"], 'b "B"', 'b "B" or "C"', { refused: "syntax" }),
    { name: "a workbook whose sheet is not named", rules: ["IR-90"], text: SMALL.replace("{read_csv, write_new_csv}", "{write_new_csv}\nuse adapters.excel.{read_sheet}").replace("read_csv(list", "read_sheet(list") },
    swap("an hour in minutes", ["IR-114"], "time: 5m", "time: 60m", { expect: { digest: programDigest(change([...W, "budget", "time_minutes"], 60)) } }),
    swap("the same hour", ["IR-114"], "time: 5m", "time: 1h", { expect: { digest: programDigest(change([...W, "budget", "time_minutes"], 60)) } }),
    swap("a use that is never called", ["IR-115"], "{unique}", "{unique, filter}", same),
    { name: "a use of a library that is never called", rules: ["IR-115"], text: SMALL.replace("role", "use adapters.excel.{sheet}\nrole"), ...same },
    V("zeros at the end of a fraction", ["IR-114"], "  let x = 1.50 + 2.0"),
    V("else if and else with an if", ["IR-114"], "  let x = if LIMIT == 1 { 1 } else if LIMIT == 2 { 2 } else { if LIMIT == 3 { 3 } else { 4 } }"),
    V("escapes", ["IR-112"], '  let x = "\\"\\\\\\{\\n}"'),
    V("quotes inside an expression inside a text", ["IR-113"], '  let x = "<{join(["a", "{LIMIT}"], ", ")}>"'),
    V("a call goes on over a new line", ["IR-117"], "  let x = 1\n  - 2"),
    V("arguments of a fn by name", ["IR-90"], "  let x = twice(n: 2)"),
    V("ignore of a table made from a set", ["IR-63"], '  let k = u.kept\n  ignore(k + u.repeated, "a table, not a set")'),
    V("words that are names", ["IR-21"], "  let owner = 1\n  let by = owner + 1\n  let max = by"),
    { name: "no first line", rules: ["IR-110"], text: SMALL.slice(14), refused: "unsupported_language" },
    swap("version 0.8", ["IR-110"], "@ 1.0", "@ 0.8", { refused: "unsupported_language" }),
    swap("no sign before the version of the language", ["IR-110"], "mandate @ 1.0", "mandate 1.0", { refused: "unsupported_language" }),
    swap("version 1.1", ["IR-110"], "@ 1.0", "@ 1.1", { refused: "unsupported_language" }),
    { name: "invalid UTF-8", rules: ["IR-111"], base64: Buffer.concat([bytes(SMALL), Buffer.from([0x2f, 0x2f, 0xff])]).toString("base64"), refused: "invalid_utf8" },
    { name: "a byte order mark", rules: ["IR-111"], base64: Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), bytes(SMALL)]).toString("base64"), refused: "byte_order_mark" },
    { name: "a turned comment", rules: ["IR-111", "IR-5"], text: `${SMALL}// \u202e made up`, refused: "text_control" },
    { name: "a text over 1 MiB", rules: ["IR-4"], padding: 1048577, refused: "size" },
    V("a text over two lines", ["IR-112"], '  let x = "a\n  b"', { refused: "syntax" }),
    V("an unknown escape", ["IR-112"], '  let x = "\\t"', { refused: "escape" }),
    V("two expressions in one pair of braces", ["IR-113"], '  let x = "{1 2}"', { refused: "syntax" }),
    { name: "a field source that holds the origin", rules: ["IR-32"], text: SMALL.replace("type Kind", "type From = { source: SourceRef }\ntype Kind") },
    ...[
      ["an ask", 'ask(role: clerk, question: "?", answer: Bool)', ""],
      ["an ask_each", 'len(ask_each(u.kept, role: clerk, question: x => "?", answer: Bool, max: 1))', ", ask_each"],
      ["a human criterion", "verify r against Seen(r)", ""],
    ].map(([n, e, use]) => ({
      name: `${n} inside a function value`, rules: ["IR-44"], refused: "not_pure",
      text: add(HUMAN, `, select${use}`).replace("time: 5m", "time: 5m, asks: 1").replace("  ignore(u.rep", () => `  let k = select(u.kept, r => { a: ${e} })\n  ignore(u.rep`),
    })),
    verified("the verified value is an argument", "verify u.kept against Any(u.kept, 1)"),
    verified("the verified value is the second argument", "verify 1 against Any(u.kept, 1)"),
    verified("a value that the contract never sees", "verify u.kept against Any([], 1)", "verify_value"),
    verified("an equal value that is written in another way", "verify 1 + 1 against Any(u.kept, 2)", "verify_value"),
    V("a set under another name that nothing reads", ["IR-62"], "  let k = u.kept", { refused: "set_unused" }),
    V("a value made from a set that nothing reads", ["IR-62"], "  let k = len(u.kept)\n  let n = k + 1", { refused: "set_unused" }),
    V("a value made from a set that is ignored", ["IR-62"], '  let k = len(u.kept)\n  ignore(k, "counted for nothing")'),
    ...[
      ["a path to the folder above", "../a.csv"], ["a path from a drive", "C:/a.csv"], ["a path with a backslash", "b\\\\a.csv"],
      ["no name", ""], ["an ending alone", ".csv"], ["another ending", "a.exe"], ["the ending in capitals", "a.CSV"], ["a space at the start", " a.csv"],
      ["a device of Windows", "Nul.csv"], ["a device of Windows and a space", "con .csv"], ["a port of Windows and spaces", "COM1  .v1.csv"], ["129 characters", `${"a".repeat(125)}.csv`],
      ["a path before a value", "../{day}.csv"], ["another ending after a value", "{day}.exe"],
    ].map(([n, to]) => swap(`a file name: ${n}`, ["IR-66"], '"a-{day}.csv"', `"${to}"`, { refused: "file_name" })),
    ...[
      ["128 characters", `${"a".repeat(124)}.csv`], ["a value alone", "{day}"], ["an ending made in part", "{day}sv"], ["words and points", "a b.v1.csv"], ["a device of Windows before a value", "con{day}.csv"],
    ].map(([n, to]) => swap(`a file name: ${n}`, ["IR-66"], '"a-{day}.csv"', `"${to}"`)),
    ...[
      ["one name in two cases", ["Rows", "ROWS"], "sheet_name"], ["32 characters", ["a".repeat(32)], "sheet_name"], ["no name", [""], "sheet_name"],
      ["a bracket", ["a[1]"], "sheet_name"], ["a quote at the end", ["a'"], "sheet_name"], ["a quote at the start", ["'a"], "sheet_name"], ["the name Excel keeps", ["history"], "sheet_name"],
      ["31 characters and another", ["a".repeat(31), "it's"], null],
    ].map(([n, all, refused]) => ({
      name: `a sheet name: ${n}`, rules: ["IR-67"], ...(refused ? { refused } : {}),
      text: SMALL.replace("adapters.csv.{read_csv, write_new_csv}", "adapters.csv.{read_csv}\nuse adapters.excel.{sheet, write_new_workbook}")
        .replace('write_new_csv(out, "a-{day}.csv", u.kept)', () => `write_new_workbook(out, "a.xlsx", [${all.map((x) => `sheet("${x}", u.kept)`).join(", ")}])`),
    })),
    ...[
      ["that tests nothing, in check", "contract Free(r: Row) { accept a \"A thing\" by static true }\n", "check", "untested_value"],
      ["that tests nothing, in verify", "contract Free(r: Row) { accept a \"A thing\" by static LIMIT > 1 }\n", "verify", "untested_value"],
      ["that tests another parameter", "contract Free(r: Row, n: Int) { accept a \"A thing\" by static n > 1 }\n", "both", "untested_value"],
      ["that a person tests", "contract Free(r: Row) { accept a \"A thing\" by human.approve(role: clerk) }\n", "asks", null],
    ].map(([n, c0, how, refused]) => ({
      name: `a contract ${n}`, rules: ["IR-107"], ...(refused ? { refused } : {}),
      text: add(c0, how === "check" ? ", check" : ", first")
        .replace("time: 5m", how === "asks" ? "time: 5m, asks: 1" : "time: 5m")
        .replace("  ignore(u.rep", how === "check"
          ? '  let k = check(u.kept, Free)\n  ignore(k.accepted + select(k.open, o => o.row), "a")\n  ignore(u.rep'
          : `  let e = must(first(u.kept), "none")\n  verify e against Free(e${how === "both" ? ", 2" : ""})\n  ignore(u.rep`)
        .replace(", check}", ", check, select}"),
    })),
    V("a constant by the name of a field called const", ["IR-117"], "  let w = { const: 1 }\n  let x = w.const\n  let y = Kind.a"),
    V("a value that is dropped", ["IR-60"], "  twice(2)", { refused: "dropped_value" }),
    V("an if without else that does not stop", ["IR-117"], "  if LIMIT == 1 { 2 }", { refused: "syntax" }),
    ...[
      ["the word module", "module office", "office"], ["the sign before the version", "small @ 1.0", "small 1.0"],
      ["the point before the names of a use", "std.table.{", "std.table{"], ["the colon of an input", "list: File", "list File"], ["the sign of a type", "type Row =", "type Row"],
      ["the colon of a constant", "LIMIT: Int", "LIMIT Int"], ["the sign of a constant", "Int = 5", "Int 5"], ["the opening brace of a contract", "Good(r: Row) {", "Good(r: Row)"],
      ["the arrow of a fn", "-> Int {", "Int {"], ["the opening bracket of the parameters", "twice(n", "twice n"], ["the colon of a parameter", "(n: Int)", "(n Int)"],
      ["the closing sign of a currency", "Money<TRY>", "Money<TRY"], ["the opening brace of an enum", "enum {", "enum"], ["the opening brace of a record", "= { no", "= no"],
      ["the colon of a field", "sum: Money", "sum Money"], ["the word accept", "accept no", "no"], ["the word by", "number\" by", "number\""],
      ["the arrow of the workflow", "-> Receipt", "Receipt"], ["the word caps", "caps [", "["], ["the opening bracket of the caps", "caps [", "caps "],
      ["the opening bracket of a capability", "fs.read(list)", "fs.read list)"], ["the closing bracket of a capability", "fs.read(list)", "fs.read(list"], ["the word budget", "budget {", "{"],
      ["the opening brace of the budget", "budget {", "budget"], ["the colon of a limit", "time: 5m", "time 5m"], ["the opening brace of a body", "Int { n * 2 }", "Int n * 2 }"],
      ["the sign of a let", "let t =", "let t"], ["the opening bracket of an ignore", "ignore(t", "ignore t"], ["the comma of an ignore", "t.rejected,", "t.rejected"],
      ["the closing bracket of an ignore", 'expected")', 'expected"'], ["a comma between names", "read_csv, write", "read_csv write"], ["the result", "{ n * 2 }", "{ }"],
    ].map(([n, a, b]) => swap(`without ${n}`, ["IR-117"], a, b, { refused: "syntax" })),
    ...[
      ["the opening bracket of a criterion that a person meets", "human.approve role: clerk)"], ["the closing bracket of a criterion that a person meets", "human.approve(role: clerk"],
      ["the point after human", "human approve(role: clerk)"],
    ].map(([n, by]) => swap(`without ${n}`, ["IR-117"], "static len(r.no) > 0", by, { refused: "syntax" })),
    ...[
      ["the word max_class", "model.infer(: public)"], ["the colon after max_class", "model.infer(max_class public)"],
    ].map(([n, cap]) => swap(`without ${n}`, ["IR-117"], "[fs.read", `[${cap}, fs.read`, { refused: "syntax" })),
    ...[
      ["a number that starts with a zero", "01"], ["a number with two points", "1.2.3"], ["a number that ends in a letter", "5x"], ["a record without a colon", "{ a 1 }"],
      ["a bracket that stays open", "(1 + 2"], ["an if without else as a value", "if LIMIT == 1 { 2 }"], ["a switch without its opening brace", "switch LIMIT a => 2 }"],
      ["a case whose name stays open", "switch LIMIT { Some(v => 1, None => 2 }"], ["a case without its arrow", "switch LIMIT { Some(v) 1, None => 2 }"], ["a verify without against", "verify 1 Good(1)"],
      ["a verify without its opening bracket", "verify 1 against Good 1)"], ["a date that stays open", 'date("2026-12-31"'], ["Some without its opening bracket", "Some 1)"], ["Some that stays open", "Some(1"],
    ].map(([n, e]) => V(n, ["IR-117"], `  let x = ${e}`, { refused: "syntax" })),
    V("an if without else that does more than stop", ["IR-117"], '  if LIMIT == 1 { let y = 1 stop "one" }', { refused: "syntax" }),
    { name: "a positional argument that a name gives again", rules: ["IR-90"], text: add("fn plus(a: Int, b: Int) -> Int { a + b }\n").replace("  ignore(u.rep", "  let x = plus(1, a: 2)\n  ignore(u.rep"), refused: "argument_count" },
    { name: "a function that verifies against a static contract", rules: ["IR-44"], text: add("fn good(r: Row) -> Row { verify r against Good(r) }\n") },
    V("a keyword as the name of a let", ["IR-117"], "  let in = 1", { refused: "syntax" }),
    V("a number as the name of a field", ["IR-117"], "  let x = { 1: 2 }", { refused: "syntax" }),
    swap("an if without else as the result", ["IR-117"], "{ n * 2 }", '{ if n == 1 { stop "one" } }', { refused: "syntax" }),
    { name: "a word that starts no definition", rules: ["IR-117"], text: `${SMALL}later`, refused: "syntax" },
    { name: "a brace in a text that stays open to the end", rules: ["IR-113"], text: `${SMALL}role chief "{1`, refused: "syntax" },
    ...[["time: 5s"], ["time: 0m"], ["time: 5m, tokens: 5m"], ["time: 5m, asks: 1.5"]].map(([to]) => swap(`the limits ${to}`, ["IR-117"], "time: 5m", to, { refused: "syntax" })),
    swap("an unknown limit", ["IR-117"], "time: 5m", "time: 5m, rows: 5", { refused: "syntax" }),
    swap("the kept limit parallel", ["IR-119"], "time: 5m", "time: 5m, parallel: 5", { refused: "unsupported_feature" }),
    swap("the kept method reread in the text", ["IR-119"], "static len(r.no) > 0", "reread", { refused: "unsupported_feature" }),
    swap("the kept word escalate", ["IR-119"], 'role clerk "Clerk"', 'role clerk "Clerk" escalate', { refused: "unsupported_feature" }),
    swap("the kept word pub", ["IR-119"], "fn twice", "pub fn twice", { refused: "unsupported_feature" }),
    swap("the kept word export", ["IR-119"], "fn twice", "export fn twice", { refused: "unsupported_feature" }),
    V("a number above the greatest Int", ["IR-117"], "  let x = 9007199254740992", { refused: "number_range" }),
    swap("more minutes than a number holds", ["IR-117"], "time: 5m", "time: 9007199254740992m", { refused: "number_range" }),
    swap("more tokens than a number holds", ["IR-117"], "time: 5m", "time: 5m, tokens: 9007199254740992", { refused: "number_range" }),
    swap("a definition twice", ["IR-117"], 'role clerk "Clerk"', 'role clerk "Clerk"\nrole clerk "Chief"', { refused: "duplicate_name" }),
    swap("a name twice in the use lists", ["IR-117"], "{unique}", "{unique, unique}", { refused: "duplicate_name" }),
    swap("a limit twice", ["IR-117"], "time: 5m", "time: 5m, time: 6m", { refused: "duplicate_name" }),
    V("a named argument twice", ["IR-117"], "  let x = twice(n: 1, n: 2)", { refused: "duplicate_name" }),
    swap("a use of a function that does not exist", ["IR-24"], "{unique}", "{unique, nothing}", { refused: "unknown_import" }),
    V("a set that does not exist", ["IR-22"], "  let x = u.lost", { refused: "unknown_set" }),
    V("a division", ["IR-117"], "  let x = 4 / 2", { refused: "syntax" }),
    { name: "a comma after the last item", rules: ["IR-114", "IR-117"], ...same, text: [["(day: Date)", "(day: Date,)"], ["fs.read(list)", "fs.read(list,)"], ["time: 5m", "time: 5m,"], ['expected")', 'expected",)'], ['"B" }', '"B", }'], ["(r: Row)", "(r: Row,)"]].reduce((s, [a, b]) => s.replace(a, b), SMALL) },
    swap("a type with a comma after its argument", ["IR-117"], "fn twice", "fn none(t: Table<Row,>) -> Int { len(t) }\nfn twice"),
    swap("a sign on a new line after an if that stops", ["IR-117"], "{ n * 2 }", '{\n  if n == 1 { stop "one" }\n  - n\n}'),
    swap("a stop in parentheses", ["IR-117"], "{ n * 2 }", '{ if n == 1 { (stop "one") } n }'),
    swap("an if with else that goes on", ["IR-117"], "{ n * 2 }", "{ if n == 1 { 1 } else { 2 }\n  - n }"),
    V("60 parentheses", ["IR-117"], `  let x = ${"(".repeat(60)}1${")".repeat(60)}`),
    V("61 parentheses", ["IR-117"], `  let x = ${"(".repeat(61)}1${")".repeat(61)}`, { refused: "depth" }),
    V("parentheses in a text in parentheses", ["IR-117"], `  let x = ${"(".repeat(30)}"{${"(".repeat(31)}1${")".repeat(31)}}"${")".repeat(30)}`, { refused: "depth" }),
    V("a bracket on a new line after a constant", ["IR-117"], "  let x = LIMIT\n  (1 + 2)", { refused: "syntax" }),
    V("a record in the head of an if", ["IR-117"], "  let x = if { a: 1 }.a == 1 { 1 } else { 2 }", { refused: "syntax" }),
    V("a record in parentheses in the head of an if", ["IR-117"], "  let x = if ({ a: 1 }).a == 1 { 1 } else { 2 }"),
    V("a record of None", ["IR-117"], "  let x = [None { a: 1 }]", { refused: "syntax" }),
    V("a stop whose reason is a name", ["IR-117"], "  let x = if LIMIT == 1 { 1 } else { stop day }", { refused: "syntax" }),
    V("an expression in a text over two lines", ["IR-112"], '  let x = "{1 +\n 2}"', { refused: "syntax" }),
    V("a comment in a text", ["IR-117"], '  let x = "{1 // one}"', { refused: "syntax" }),
    V("a comment between two signs", ["IR-117"], "  let x = 1 /* one */", { refused: "syntax" }),
    V("a letter that is not ASCII outside a text", ["IR-117"], "  let \u00e7 = 1", { refused: "syntax" }),
    V("a name of 101 letters", ["IR-117", "IR-20"], `  let ${"a".repeat(101)} = 1`, { refused: "wrong_shape" }),
    V("a line end that is half of one", ["IR-111", "IR-5"], "  let x = 1\r  let y = 2", { refused: "text_control" }),
    ...[
      ["a module of one part", "office.small", "small", "wrong_shape"], ["a version of one number in the text", "small @ 1.0", "small @ 1", "wrong_shape"], ["a version in quotes", "small @ 1.0", 'small @ "1.0"', "syntax"],
      ["a class that does not exist", 'File "List"', 'File "List" class secret', "wrong_shape"], ["an input that is a sheet", "list: File", "list: Sheet", "wrong_shape"],
      ["a contract that asks for nothing", 'accept no "It has a number" by static len(r.no) > 0', "", "wrong_shape"], ["a type without fields", '{ no: Text "No", sum: Money<TRY> }', "{ }", "wrong_shape"],
      ["a capability that does not exist", "caps [", "caps [exec(list), ", "unknown_capability"], ["a space before the unit of a limit", "time: 5m", "time: 5 m", "syntax"],
      ["no question allowed", "time: 5m", "time: 5m, asks: 0", "syntax"], ["a limit in quotes", "time: 5m", 'time: "5m"', "syntax"], ["no money allowed", "time: 5m", "time: 5m, spend: 0.00 TRY", "wrong_shape"],
    ].map(([n, a, b, refused]) => swap(n, [n.includes("money") ? "IR-53" : "IR-117"], a, b, { refused })),
    V("a chain of comparisons", ["IR-117"], "  let x = 1 < 2 < 3", { refused: "syntax" }),
    V("a loop", ["IR-60"], "  for r in t.rows { r }", { refused: "dropped_value" }),
    V("a positional argument after a named one", ["IR-117"], "  let x = twice(n: 1, 2)", { refused: "syntax" }),
    V("a function that is not listed", ["IR-115"], "  let x = first(u.kept)", { refused: "not_imported" }),
    V("an ignore whose reason is computed", ["IR-63"], '  ignore(1, "{LIMIT}")', { refused: "syntax" }),
    swap("no owner", ["IR-42"], "  owner clerk\n", "", { refused: "missing_field" }),
    { name: "a kept definition", rules: ["IR-119"], text: `${SMALL}schedule Monthly { }`, refused: "unsupported_feature" },
    { name: "a contract of two in check", rules: ["IR-92"], text: add(TWO, ", check").replace("  ignore(u.rep", "  let k = check(u.kept, Two)\n  ignore(u.rep"), refused: "contract_parameters" },
    { name: "a human criterion in check", rules: ["IR-92"], text: add(HUMAN, ", check").replace("  ignore(u.rep", "  let k = check(u.kept, Seen)\n  ignore(u.rep"), refused: "human_criterion" },
    { name: "a record as an answer", rules: ["IR-93"], text: add("", ", ask_each").replace("time: 5m", "time: 5m, asks: 5").replace("  ignore(u.rep", () => `${ASK.replace("Kind", "Row")}\n  ignore(u.rep`), refused: "answer_type" },
    asks("five questions", ", asks: 5", "", null),
    asks("questions without a limit", "", "", "budget_missing"),
    asks("a limit below the questions", ", asks: 4", "", "asks_too_low"),
    asks("a criterion that asks counts too", ", asks: 5", '  verify Row { no: "1", sum: 0 TRY } against Seen(Row { no: "1", sum: 0 TRY })\n', "asks_too_low"),
  ],
};
const runText = texts.run;
texts.run = (x) => (x.padding ? decodeText(bytes(" ".repeat(x.padding))) : runText(x));

const order = {
  file: "ir/order.json",
  about: "Lists of texts, sorted by the Turkish alphabet.",
  run: (x) => ({ sorted: [...x.list].sort(compareText) }),
  also: (x) => (c.write([...x.list].reverse().sort(compareText)) === c.write([...x.list].sort(compareText)) ? null : "the order depends on the input"),
  cases: [
    { name: "letters", rules: ["IR-96"], list: ["z", "\u015feker", "sepet", "\u00e7ay", "cam", "\u0131rmak", "ilk", "i\u011fne", "\u00f6n", "on", "\u00fcz\u00fcm", "un", "dal", "h\u0131z"] },
    { name: "small, capital and hats", rules: ["IR-96"], list: ["Kar", "kar", "k\u00e2r", "K\u00c2R", "KAR", "kara", "\u0130lk", "ilk", "Il\u0131k", "\u0131l\u0131k"] },
    { name: "signs, digits, letters, the rest", rules: ["IR-96"], list: ["\u00df", "a", "9", "10", "-1", " a", "", "\u0416", "a-1", "a1", "aa"] },
  ],
};
const sorted = ["\u00e7ay"];
if (compareText("cam", sorted[0]) >= 0 || compareText("\u0131", "i") >= 0 || compareText("k\u00e2r", "kara") >= 0) throw new Error("the text order is wrong");

const TRY = (n) => ({ $currency: "TRY", $money: n });
const DEC = (n) => ({ $dec: n });
const DATE = (d) => ({ $date: d });
const origin = [{ input: "list", name: "list.xlsx", row: 2 }];
const T = (name, value, text, labels) => ({ name, rules: ["IR-77"], value, ...(labels ? { labels } : {}), expect: { text } });
const noText = (name, value, refused = "type_error") => ({ name, rules: ["IR-77"], value, refused });
const templates = {
  file: "ir/templates.json",
  about: "How one value looks inside a template. `labels` are the labels of the enum's values.",
  run: (x) => ({ text: textOf(x.value, x.labels) }),
  cases: [
    T("a text", "A-1", "A-1"),
    T("a text keeps its spaces, quotes and line ends", ' "a"\n{b} ', ' "a"\n{b} '),
    T("an empty text", "", ""),
    T("a letter with a mark stays as it is", "s\u0327", "s\u0327"),
    T("a whole number", 1250, "1250"),
    T("a negative number", -1250000, "-1250000"),
    T("the greatest Int", 9007199254740991, "9007199254740991"),
    T("a Dec", DEC("0.5"), "0.5"),
    T("a Dec that is whole", DEC("1250"), "1250"),
    T("a negative Dec", DEC("-1234567.125"), "-1234567.125"),
    T("a Dec with eighteen digits", DEC("0.000000000000000001"), "0.000000000000000001"),
    T("an amount", TRY("1250.75"), "1250.75 TRY"),
    T("an amount is not filled up with zeros", TRY("1250.5"), "1250.5 TRY"),
    T("a whole amount", TRY("1250"), "1250 TRY"),
    T("a negative amount", TRY("-0.05"), "-0.05 TRY"),
    T("an amount with three digits", { $currency: "KWD", $money: "1.125" }, "1.125 KWD"),
    T("an amount without a smaller unit", { $currency: "JPY", $money: "1200" }, "1200 JPY"),
    T("a currency", { $currency: "TRY" }, "TRY"),
    T("a date", DATE("2026-12-31"), "2026-12-31"),
    T("a date with zeros", DATE("0001-02-03"), "0001-02-03"),
    T("a month", { $month: "2026-02" }, "2026-02"),
    T("true", true, "true"),
    T("false", false, "false"),
    T("an enum value with a label", { $enum: "Choice.pay" }, "\u00d6denecek", { "Choice.pay": "\u00d6denecek" }),
    T("an enum value without a label", { $enum: "Choice.wait" }, "wait", { "Choice.pay": "\u00d6denecek" }),
    noText("None", null),
    noText("an Option with a value", { $some: "A-1" }),
    noText("a list", ["A-1", "A-2"]),
    noText("an empty list", []),
    noText("a record", { no: "A-1" }),
    noText("a row", { $row: { no: "A-1" }, $source: origin }),
    noText("an origin", { $source: origin }),
    noText("a written file", { $receipt: { bytes: 1, digest: `sha256:${"0".repeat(64)}`, file: "a.csv", output: "out" } }),
    noText("a text that nobody has accepted", { $inferred: "A-1" }, "not_accepted"),
    noText("a number that nobody has accepted", { $inferred: 5 }, "not_accepted"),
  ],
};

const F = (rule, name, fn, args, value) => ({ name, rules: [rule], fn, args, expect: { canonical: c.write(value) } });
const stops = (rule, name, fn, args, refused) => ({ name, rules: [rule], fn, args, refused });
const M = (rule, text, value, is) => F(rule, `${c.write(value)} ${is ? "in" : "not in"} ${JSON.stringify(text)}`, "mentions", [text, value], is);
const [ENDS, FORMS] = ["IR-105", "IR-106"];
const functions = {
  file: "ir/functions.json",
  about: "A function, its arguments, and the canonical text of its value or the name under which it stops the run. A rounding mode is written as its name.",
  run: (x) => ({ canonical: c.write(apply(x.fn, x.args)) }),
  cases: [
    ...[["2.5", "2", "2", "3"], ["-2.5", "-2", "-2", "-3"], ["3.5", "3", "4", "4"], ["-1.5", "-1", "-2", "-2"], ["-1.4", "-1", "-1", "-1"], ["-1.6", "-1", "-2", "-2"], ["-0.4", "0", "0", "0"]].flatMap(([d, ...all]) =>
      ["down", "half_even", "half_up"].map((mode, i) => F("IR-109", `${d} to no digit, ${mode}`, "round", [DEC(d), 0, mode], DEC(all[i])))),
    ...[["down", "-0.02"], ["half_even", "-0.02"], ["half_up", "-0.03"]].flatMap(([mode, half]) => [
      F("IR-109", `half of a refund, ${mode}`, "portion", [TRY("-0.05"), 1, 2, mode], TRY(half)),
      F("IR-109", `a refund in another currency, ${mode}`, "convert", [TRY("-0.25"), DEC("0.1"), { $currency: "USD" }, mode], { $currency: "USD", $money: half }),
      F("IR-109", `a ratio below zero, ${mode}`, "ratio", [DEC("-1"), DEC("40"), 2, mode], DEC(half)),
    ]),
    F("IR-109", "once from the exact result", "portion", [TRY("0.01"), 149, 300, "half_up"], TRY("0")),
    F("IR-109", "a division goes down, not to zero", "div", [-7, 2], -4),
    F("IR-109", "and leaves what the divisor has the sign of", "mod", [-7, 2], 1),
    F("IR-109", "a division by a number below zero", "div", [7, -2], -4),
    F("IR-109", "and what it leaves", "mod", [7, -2], -1),
    F("IR-85", "no digit", "round", [DEC("2.5"), 0, "half_even"], DEC("2")),
    F("IR-85", "eighteen digits", "ratio", [DEC("1"), DEC("3"), 18, "down"], DEC("0.333333333333333333")),
    stops("IR-85", "round to fewer than no digits", "round", [DEC("1250"), -1, "down"], "decimal_scale"),
    stops("IR-85", "round to nineteen digits", "round", [DEC("0.5"), 19, "down"], "decimal_scale"),
    stops("IR-85", "a ratio with fewer than no digits", "ratio", [DEC("1"), DEC("3"), -1, "down"], "decimal_scale"),
    stops("IR-85", "a ratio with nineteen digits", "ratio", [DEC("1"), DEC("3"), 19, "down"], "decimal_scale"),
    F("IR-86", "the last day", "add_days", [DATE("9999-12-30"), 1], DATE("9999-12-31")),
    stops("IR-86", "a day after the last one", "add_days", [DATE("9999-12-31"), 1], "date_range"),
    F("IR-86", "the first day", "add_days", [DATE("0001-01-02"), -1], DATE("0001-01-01")),
    stops("IR-86", "a day before the first one", "add_days", [DATE("0001-01-01"), -1], "date_range"),
    F("IR-86", "the last month", "add_months", [DATE("9999-10-31"), 2], DATE("9999-12-31")),
    stops("IR-86", "a month after the last one", "add_months", [DATE("9999-12-01"), 1], "date_range"),
    stops("IR-86", "a month before the first one", "add_months", [DATE("0001-01-31"), -1], "date_range"),
    F("IR-87", "a part", "slice", ["abcde", 1, 3], "bc"),
    F("IR-87", "characters are counted, not bytes", "slice", ["\u0130\ud83d\ude00\u015f", 1, 2], "\ud83d\ude00"),
    F("IR-87", "equal bounds", "slice", ["abc", 2, 2], ""),
    F("IR-87", "an end past the text", "slice", ["abc", 1, 99], "bc"),
    F("IR-87", "a start past the text", "slice", ["abc", 7, 99], ""),
    F("IR-87", "an empty text", "slice", ["", 0, 1], ""),
    stops("IR-87", "a negative start", "slice", ["abc", -1, 2], "slice_range"),
    stops("IR-87", "a negative end", "slice", ["abc", 0, -1], "slice_range"),
    stops("IR-87", "a start after the end", "slice", ["abc", 2, 1], "slice_range"),
    stops("IR-87", "a start after the end, both past the text", "slice", ["abc", 9, 8], "slice_range"),
    F("IR-88", "a week", "workdays", [DATE("2026-12-21"), DATE("2026-12-27"), []], 5),
    F("IR-88", "one day", "workdays", [DATE("2026-12-25"), DATE("2026-12-25"), []], 1),
    F("IR-88", "a weekend", "workdays", [DATE("2026-12-26"), DATE("2026-12-27"), []], 0),
    F("IR-88", "an end before the start", "workdays", [DATE("2026-12-25"), DATE("2026-12-21"), []], 0),
    F("IR-88", "a holiday listed twice", "workdays", [DATE("2026-12-21"), DATE("2026-12-27"), [DATE("2026-12-25"), DATE("2026-12-25")]], 4),
    F("IR-88", "a holiday on a Saturday", "workdays", [DATE("2026-12-21"), DATE("2026-12-27"), [DATE("2026-12-26")]], 5),
    F("IR-88", "a holiday outside the days", "workdays", [DATE("2026-12-21"), DATE("2026-12-27"), [DATE("2026-12-28")]], 5),
    M(ENDS, "No: F-1", "F-1", true),
    M(ENDS, "No: F-12", "F-1", false),
    M(ENDS, "No: AF-1", "F-1", false),
    M(ENDS, "F-1_2", "F-1", false),
    M(ENDS, "Bas\u0327 geldi", "Bas", false),
    M(ENDS, "Bas\u0327 geldi", "Bas\u0327", true),
    M(ENDS, "Ba\u015f geldi", "Bas\u0327", false),
    M(ENDS, "s\u0327F-1", "F-1", false),
    M(ENDS, "12\u20e3", 12, false),
    M(ENDS, "X-F-1", "F-1", false),
    M(ENDS, "F-1-A", "F-1", false),
    M(ENDS, "F-1 - paid", "F-1", true),
    M(ENDS, "F-1-", "F-1", true),
    M(ENDS, "5-10", 10, false),
    M(ENDS, "-5", 5, false),
    M(ENDS, "\u22125", 5, false),
    M(ENDS, "- 5", 5, true),
    M(ENDS, "12,5", 12, false),
    M(ENDS, "12.5", 5, false),
    M(ENDS, "12.", 12, true),
    M(ENDS, "F-2,F-1", "F-1", true),
    M(ENDS, "f-1", "F-1", false),
    M(ENDS, "a b", " ", false),
    M(ENDS, "2026-12-311", DATE("2026-12-31"), false),
    M(FORMS, "1250", TRY("1250"), true),
    M(FORMS, "1.250", TRY("1250"), true),
    M(FORMS, "1250,00", TRY("1250"), true),
    M(FORMS, "1250.00", TRY("1250"), true),
    M(FORMS, "1.250,00", TRY("1250"), true),
    M(FORMS, "1,250.00", TRY("1250"), false),
    M(FORMS, "1.250.00", TRY("1250"), false),
    M(FORMS, "1250,0", TRY("1250"), false),
    M(FORMS, "750,5", TRY("750.5"), true),
    M(FORMS, "750.50", TRY("750.5"), true),
    M(FORMS, "750,500", TRY("750.5"), false),
    M(FORMS, "0,20", DEC("0.2"), true),
    M(FORMS, "12,00", 12, true),
    M(FORMS, "1.234", DEC("1.234"), false),
    M(FORMS, "1.234", 1234, true),
    M(FORMS, "1,234", DEC("1.234"), true),
    M(FORMS, "0.125", DEC("0.125"), true),
    M(FORMS, "1234.567", DEC("1234.567"), true),
    M(FORMS, "1.125", { $currency: "KWD", $money: "1.125" }, false),
    M(FORMS, "1,125", { $currency: "KWD", $money: "1.125" }, true),
    M(FORMS, "1.200", { $currency: "JPY", $money: "1200" }, true),
    M(FORMS, "-5,00", TRY("-5"), true),
    M(FORMS, "5,00", TRY("-5"), false),
    M(FORMS, "\u22125,00", TRY("-5"), false),
    M(FORMS, "- 5,00", TRY("-5"), false),
  ],
};
const found = { op: new Set(), do: new Set(), kind: new Set(), fn: new Set(), type: new Set(), feature: new Set() };
const collect = (x) => {
  if (typeof x !== "object" || x === null) return;
  if (typeof x.op === "string") found.op.add(x.op);
  if (typeof x.do === "string") found.do.add(x.do);
  if (typeof x.kind === "string") found.kind.add(x.kind);
  if (x.op === "call") found.fn.add(x.fn);
  if (typeof x.name === "string" && c.has(TYPES, x.name)) found.type.add(x.name);
  Object.values(x).forEach(collect);
};
const all = new Set(texts.cases.filter((x) => x.text && !x.refused).map((x) => x.text));
for (const t of all) {
  const p = readProgramText(t);
  p.features.forEach((f) => found.feature.add(f));
  collect(p);
}
const consts = (key) => {
  const out = new Set();
  const walk = (x) => {
    if (typeof x !== "object" || x === null) return;
    const v = x.properties?.[key]?.const;
    if (v) out.add(v);
    Object.values(x).forEach(walk);
  };
  walk(schema.$defs);
  return out;
};
const want = { op: consts("op"), do: consts("do"), kind: consts("kind"), fn: Object.keys(FUNCTIONS), type: ["Bool", "Int", "Dec", "Text", "Date", "Month", "Currency", "Money", "Option", "List", "Table", "SourceRef", "Receipt", "Reading", "Document", "InvoiceKind"], feature: FEATURES };
for (const [k, list] of Object.entries(want)) for (const n of list) if (!found[k].has(n)) throw new Error(`no text uses the ${k} ${n}`);
if (KEYWORDS.length !== 14) throw new Error("the page lists 14 keywords");

export const page = "ir.md";
export const schemas = ["ir.schema.json"];
export const groups = [programs, texts, order, templates, functions];
