import { readFileSync } from "node:fs";
import { KEYWORDS, NAME, PATH, TYPE_NAME, VALUE_NAME, isCurrency } from "./reference.mjs";

const page = readFileSync(new URL("../../../spec/v1/ir.md", import.meta.url), "utf8").replace(/\r\n/g, "\n");
const block = /### Grammar\n\n```text\n([^]*?)```/.exec(page)[1];
const COUNT = "(?:0|[1-9][0-9]*)";
const number = (form) => (t) => t.k === "number" && new RegExp(`^${form}$`).test(t.v);
const word = (fits) => (t) => t.k === "word" && fits(t.v);
const TOKENS = {
  name: word((v) => NAME.test(v) && !KEYWORDS.includes(v)),
  member: word((v) => NAME.test(v)),
  Name: word((v) => TYPE_NAME.test(v)),
  CONST: word((v) => VALUE_NAME.test(v) && TYPE_NAME.test(v)),
  CUR: word(isCurrency),
  number: number(`${COUNT}(\\.[0-9]+)?`),
  version: number(`${COUNT}(\\.${COUNT}){1,2}`),
  span: number("[1-9][0-9]*[mhd]"),
  amount: number("[1-9][0-9]*k?"),
  text: (t) => t.k === "text",
  template: (t) => t.k === "template" && t.holes.every((h) => accepts(h, "expr")),
};
const LEX = /[ \t\r\n]+|\/\/[^\n]*|([A-Za-z_][A-Za-z0-9_]*)|([0-9]+(?:\.[0-9]+)*[A-Za-z0-9_]*)|(\.\.\.|=>|->|==|!=|<=|>=|[-+*<>=(){}[\],.:@])/y;

function read() {
  const list = block.match(/"[^"]*"|[A-Za-z_]+|[=|()[\]{}]/g);
  let i = 0;
  const choice = () => {
    const all = [sequence()];
    while (list[i] === "|") {
      i++;
      all.push(sequence());
    }
    return { any: all };
  };
  const sequence = () => {
    const all = [];
    while (i < list.length && !["|", ")", "]", "}"].includes(list[i]) && list[i + 1] !== "=") {
      const t = list[i++];
      if ("([{".includes(t)) {
        all.push({ [{ "(": "one", "[": "maybe", "{": "many" }[t]]: choice() });
        i++;
      } else if (t === "list") {
        i++;
        all.push({ list: choice() });
        i++;
      } else all.push(t);
    }
    return all;
  };
  const rules = {};
  while (i < list.length) {
    const name = list[i];
    i += 2;
    rules[name] = choice();
  }
  return rules;
}
const RULES = read();
for (const name of Object.values(RULES).flatMap(function names(x) {
  if (typeof x === "string") return x.startsWith('"') ? [] : [x];
  return Object.values(x).flat().flatMap(names);
})) if (!RULES[name] && !TOKENS[name] && name !== "path") throw new Error(`the grammar of ir.md does not define ${name}`);

const HEADS = ['"if"', '"switch"'];
const OPENS = ['"("', '"["', '"{"'];

export function lex(s) {
  let at = 0;
  const fail = () => {
    throw new SyntaxError(`at ${at}`);
  };
  const literal = () => {
    const holes = [];
    for (at++; s[at] !== '"'; ) {
      if (s[at] === undefined || "\r\n".includes(s[at])) fail();
      if (s[at] === "\\") at += 2;
      else if (s[at] === "{") {
        at++;
        holes.push(tokens(true));
      } else at++;
    }
    at++;
    return holes.length ? { k: "template", holes } : { k: "text" };
  };
  const tokens = (hole) => {
    const out = [];
    let open = 0;
    for (;;) {
      if (at >= s.length) return hole ? fail() : out;
      if (s[at] === '"') {
        out.push(literal());
        continue;
      }
      if (hole && s[at] === "}" && open === 0) {
        at++;
        return out;
      }
      LEX.lastIndex = at;
      const m = LEX.exec(s);
      if (!m) fail();
      at += m[0].length;
      const k = ["word", "number", "sign"].find((_, n) => m[n + 1] !== undefined);
      if (hole && !k && /[\r\n]|^\/\//.test(m[0])) fail();
      if (m[0] === "{") open++;
      if (m[0] === "}") open--;
      if (k) out.push({ k, v: m[0] });
    }
  };
  return tokens(false);
}

export function accepts(tokens, start = "program") {
  const known = new Map();
  const union = (ends, f) => new Set([...ends].flatMap((e) => [...f(e)]));
  const repeat = (at, f) => {
    const all = new Set([at]);
    for (const e of all) for (const next of f(e)) all.add(next);
    return all;
  };
  const path = (at) => {
    const ends = new Set();
    let s = "";
    for (let i = at; tokens[i]?.k === "word"; i += 2) {
      s += (s && ".") + tokens[i].v;
      if (PATH.test(s)) ends.add(i + 1);
      if (tokens[i + 1]?.v !== ".") break;
    }
    return ends;
  };
  const go = (x, at, head = false) => {
    if (Array.isArray(x)) {
      let ends = new Set([at]);
      let inside = head;
      for (const y of x) {
        const now = inside;
        ends = union(ends, (e) => go(y, e, now));
        inside = HEADS.includes(y) || (now && !OPENS.includes(y) && !HEADS.includes(x[x.indexOf(y) - 1]));
      }
      return ends;
    }
    if (typeof x === "string") {
      const t = tokens[at];
      if (x === "path") return path(at);
      if (RULES[x]) {
        const key = `${x} ${at} ${head}`;
        if (!known.has(key)) known.set(key, go(RULES[x], at, head));
        return known.get(key);
      }
      if (!t || (head && x === '"{"') || (x === "CONST" && tokens[at + 1]?.v === "(") || (x === "Name" && ["None", "Some"].includes(t.v) && tokens[at + 1]?.v === "{")) return new Set();
      const fits = x.startsWith('"') ? t.k !== "text" && t.v === x.slice(1, -1) : TOKENS[x](t);
      return new Set(fits ? [at + 1] : []);
    }
    if (x.any) return new Set(x.any.flatMap((y) => [...go(y, at, head)]));
    if (x.one) return go(x.one, at, head);
    if (x.maybe) return new Set([at, ...go(x.maybe, at, head)]);
    if (x.many) return repeat(at, (e) => go(x.many, e, head));
    const comma = (e) => go('","', e);
    const some = union(go(x.list, at, head), (e) => repeat(e, (n) => union(comma(n), (m) => go(x.list, m, head))));
    return new Set([at, ...some, ...union(some, comma)]);
  };
  return go(start, 0).has(tokens.length);
}

export function isProgram(s) {
  try {
    return accepts(lex(s));
  } catch (e) {
    if (e instanceof SyntaxError) return false;
    throw e;
  }
}
