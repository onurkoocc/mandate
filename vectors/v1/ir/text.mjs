import { compareUtf16, has, refuse, write } from "../canonical/reference.mjs";
import { FEATURES, FORMAT, FUNCTIONS, INVISIBLE, KEYWORDS, ROUNDING, checkProgram, isCurrency } from "./reference.mjs";

const WRITES = ["write_new_csv", "write_new_workbook"];
const HOOK_WORDS = {
  agent: "agent", connector: "http_connector", effect: "effect", export: "module_export", pub: "module_export", query: "sql_query",
  rule: "learned_rule", schedule: "schedule", wasm: "wasm_step",
};
const CONTROL = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]|\r(?!\n)/;
const TOKEN = /(?:([0-9]+(?:\.[0-9]+)*[A-Za-z0-9_]*)|([A-Za-z_][A-Za-z0-9_]*)|(\.\.\.|=>|->|==|!=|<=|>=|[-+*<>=(){}[\],.:@]))/y;

export function decodeText(bytes) {
  if (bytes.length > 1048576) refuse("size");
  if (bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf) refuse("byte_order_mark");
  try {
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return refuse("invalid_utf8");
  }
}

function lex(s, start, nested) {
  const out = [];
  let i = start;
  let braces = 0;
  const text = () => {
    const parts = [];
    let t = "";
    i++;
    for (;;) {
      const c = s[i];
      if (c === undefined || c === "\n" || c === "\r") refuse("syntax", "a text ends on its own line");
      if (c === '"') break;
      if (c === "\\") {
        const e = { '"': '"', "\\": "\\", "{": "{", n: "\n" }[s[i + 1]];
        if (e === undefined) refuse("escape", s.slice(i, i + 2));
        t += e;
        i += 2;
      } else if (c === "{") {
        if (t) parts.push(t);
        t = "";
        const inner = lex(s, i + 1, true);
        parts.push(inner.tokens);
        i = inner.at;
      } else {
        t += c;
        i++;
      }
    }
    i++;
    if (t || parts.length === 0) parts.push(t);
    return parts;
  };
  for (;;) {
    const c = s[i];
    if (c === undefined) {
      if (nested) refuse("syntax", "an open {");
      break;
    }
    if (nested && (c === "\n" || c === "\r" || s.startsWith("//", i))) refuse("syntax", "a text ends on its own line");
    if (" \t\r\n".includes(c)) {
      i++;
      continue;
    }
    if (s.startsWith("//", i)) {
      while (i < s.length && s[i] !== "\n") i++;
      continue;
    }
    const line = s.slice(0, i).split("\n").length;
    const push = (k, v) => out.push({ k, v, line });
    if (c === '"') {
      push("text", text());
      continue;
    }
    if (nested && c === "}" && braces === 0) {
      i++;
      break;
    }
    if (c === "{") braces++;
    if (c === "}") braces--;
    TOKEN.lastIndex = i;
    const m = TOKEN.exec(s);
    if (!m) refuse("syntax", `line ${line}: ${c}`);
    i += m[0].length;
    push(m[1] ? "number" : m[2] ? "word" : "sign", m[0]);
  }
  out.push({ k: "end", v: "the end", line: -1 });
  return { tokens: out, at: i };
}

const positive = (t, unit) => {
  const m = new RegExp(`^([1-9][0-9]*)(${unit})$`).exec(t);
  if (!m) refuse("syntax", t);
  return [integer(m[1]), m[2]];
};
const plainNumber = (t) => {
  const m = /^(0|[1-9][0-9]*)(?:\.([0-9]+))?$/.exec(t);
  if (!m) refuse("syntax", t);
  const fraction = (m[2] ?? "").replace(/0+$/, "");
  return { whole: m[2] === undefined, text: fraction ? `${m[1]}.${fraction}` : m[1] };
};
const integer = (t) => {
  const n = plainNumber(t);
  if (!n.whole) refuse("syntax", t);
  if (BigInt(n.text) > 9007199254740991n) refuse("number_range", t);
  return Number(n.text);
};

class Parser {
  constructor(tokens, open = 0) {
    this.t = tokens;
    this.p = 0;
    this.records = true;
    this.open = open;
  }
  get c() {
    return this.t[this.p];
  }
  peek(n = 1) {
    return this.t[this.p + n] ?? this.t.at(-1);
  }
  fail(want) {
    refuse("syntax", `line ${this.c.line}: ${want} expected, found ${this.c.k === "text" ? "a text" : this.c.v}`);
  }
  is(v) {
    return this.c.k !== "text" && this.c.v === v;
  }
  eat(v) {
    if (!this.is(v)) return false;
    this.p++;
    return true;
  }
  need(v) {
    if (!this.eat(v)) this.fail(v);
  }
  end() {
    if (this.c.k !== "end") this.fail("the end");
  }
  word() {
    if (this.c.k !== "word" || KEYWORDS.includes(this.c.v)) this.fail("a name");
    return this.t[this.p++].v;
  }
  field() {
    if (this.c.k !== "word") this.fail("a name");
    return this.t[this.p++].v;
  }
  number() {
    if (this.c.k !== "number") this.fail("a number");
    return this.t[this.p++].v;
  }
  constant() {
    if (this.c.k !== "text" || this.c.v.length !== 1 || typeof this.c.v[0] !== "string") this.fail("a constant text");
    return this.t[this.p++].v[0];
  }
  list(end, read) {
    const out = [];
    while (!this.eat(end)) {
      out.push(read());
      if (!this.eat(",")) {
        this.need(end);
        break;
      }
    }
    return out;
  }
  path() {
    let s = this.field();
    while (this.is(".") && this.peek().v !== "{") {
      this.p++;
      s += `.${this.field()}`;
    }
    return s;
  }
  within(records, read) {
    const old = this.records;
    this.records = records;
    const out = read();
    this.records = old;
    return out;
  }

  program() {
    if (!this.eat("mandate")) refuse("unsupported_language", "no header");
    if (!this.eat("@") || !this.is("1.0")) refuse("unsupported_language", String(this.c.v));
    this.p++;
    this.need("module");
    const module = this.path();
    this.need("@");
    const version = this.number();
    const uses = new Map();
    const defs = Object.create(null);
    const add = (n, d) => {
      if (has(defs, n)) refuse("duplicate_name", n);
      defs[n] = d;
    };
    while (this.c.k !== "end") {
      if (this.c.k === "word" && has(HOOK_WORDS, this.c.v)) refuse("unsupported_feature", HOOK_WORDS[this.c.v]);
      if (this.eat("use")) {
        const from = this.path();
        this.need(".");
        this.need("{");
        const names = uses.get(from) ?? uses.set(from, new Set()).get(from);
        for (const n of this.list("}", () => this.field())) {
          if (names.has(n)) refuse("duplicate_name", n);
          names.add(n);
        }
      } else if (this.eat("role")) {
        add(this.word(), { kind: "role", label: this.constant() });
        if (this.is("escalate")) refuse("unsupported_feature", "role_escalation");
      }
      else if (this.is("input") || this.is("output")) {
        const kind = this.field();
        const n = this.word();
        this.need(":");
        const d = { kind, type: this.field(), label: this.constant() };
        if (kind === "input") d.class = this.eat("class") ? this.field() : "confidential";
        add(n, d);
      } else if (this.eat("type")) {
        const n = this.word();
        this.need("=");
        add(n, this.definition());
      } else if (this.eat("const")) {
        const n = this.word();
        this.need(":");
        const type = this.type();
        this.need("=");
        add(n, { kind: "const", type, value: this.expr() });
      } else if (this.eat("contract")) {
        const n = this.word();
        const params = this.params();
        this.need("{");
        const accept = [];
        while (!this.eat("}")) accept.push(this.criterion());
        add(n, { kind: "contract", params, accept });
      } else if (this.eat("fn")) {
        const n = this.word();
        const params = this.params();
        this.need("->");
        add(n, { kind: "fn", params, returns: this.type(), body: this.body() });
      } else if (this.eat("workflow")) add(this.word(), this.workflow());
      else this.fail("a definition");
    }
    const called = new Set();
    const walk = (x) => {
      if (typeof x !== "object" || x === null) return;
      if (x.op === "call") called.add(x.fn);
      if (x.op === "enum" && has(defs, x.type) && defs[x.type].kind === "const") {
        x.op = "field";
        x.of = { op: "name", name: x.type };
        x.name = x.value;
        delete x.type;
        delete x.value;
      }
      Object.values(x).forEach(walk);
    };
    walk(defs);
    for (const names of uses.values()) for (const n of names) if (!has(FUNCTIONS, n)) refuse("unknown_import", n);
    const features = FEATURES.filter((x) => {
      if (x === "infer") return called.has("infer_each");
      if (x === "ask") return called.has("ask") || called.has("ask_each");
      return Object.values(defs).some((d) => d.kind === "contract" && d.accept.some((a) => a.by.method === "human"));
    });
    return {
      format: FORMAT, module, version, features, defs,
      uses: [...uses]
        .map(([from, names]) => ({ from, names: [...names].filter((n) => called.has(n)).sort(compareUtf16) }))
        .filter((u) => u.names.length > 0)
        .sort((a, b) => compareUtf16(a.from, b.from)),
    };
  }
  params() {
    this.need("(");
    return this.list(")", () => {
      const name = this.word();
      this.need(":");
      return { name, type: this.type() };
    });
  }
  type() {
    const t = { name: this.word() };
    if (this.eat("<")) {
      if (this.c.k === "word" && isCurrency(this.c.v)) t.currency = this.word();
      else {
        t.args = this.list(">", () => this.type());
        return t;
      }
      this.need(">");
    }
    return t;
  }
  label(name, out) {
    if (this.c.k !== "text") return;
    const l = this.constant();
    if (l !== name) out.label = l;
  }
  definition() {
    if (this.eat("enum")) {
      this.need("{");
      return {
        kind: "enum",
        values: this.list("}", () => {
          const v = { name: this.field() };
          this.label(v.name, v);
          return v;
        }),
      };
    }
    this.need("{");
    return {
      kind: "record",
      fields: this.list("}", () => {
        const x = { name: this.field() };
        this.need(":");
        x.type = this.type();
        const others = (key) => {
          while (this.eat("or")) (x[key] ??= []).push(this.constant());
        };
        if (this.c.k === "text") {
          this.label(x.name, x);
          others("other_labels");
        }
        if (this.eat("currency")) {
          x.currency_label = this.constant();
          others("other_currency_labels");
        }
        if (this.eat("where")) x.where = this.expr();
        return x;
      }),
    };
  }
  criterion() {
    this.need("accept");
    const name = this.field();
    const label = this.constant();
    this.need("by");
    if (this.eat("static")) return { name, label, by: { method: "static", test: this.expr() } };
    if (this.is("reread")) refuse("unsupported_feature", "blind_reread");
    for (const v of ["human", ".", "approve", "(", "role", ":"]) this.need(v);
    const role = this.word();
    this.eat(",");
    this.need(")");
    return { name, label, by: { method: "human", role } };
  }
  workflow() {
    const w = { kind: "workflow", params: this.params() };
    this.need("->");
    w.returns = this.type();
    if (!this.eat("owner")) refuse("missing_field", "owner");
    w.owner = this.word();
    this.need("caps");
    this.need("[");
    w.caps = this.list("]", () => {
      const cap = this.path();
      this.need("(");
      const out = { cap };
      if (cap === "model.infer") {
        this.need("max_class");
        this.need(":");
        out.max_class = this.field();
      } else out.place = this.word();
      this.eat(",");
      this.need(")");
      return out;
    }).sort((a, b) => compareUtf16(write(a), write(b)));
    this.need("budget");
    this.need("{");
    const budget = {};
    this.list("}", () => {
      const k = this.field();
      this.need(":");
      if (k === "parallel") refuse("unsupported_feature", "parallel");
      if (!["time", "tokens", "spend", "asks"].includes(k)) refuse("syntax", `the limit ${k}`);
      const t = this.number();
      if (has(budget, k === "time" ? "time_minutes" : k)) refuse("duplicate_name", k);
      const scaled = (unit, by) => {
        const [n, u] = positive(t, unit);
        return n * by[u] <= Number.MAX_SAFE_INTEGER ? n * by[u] : refuse("number_range", t);
      };
      if (k === "time") budget.time_minutes = scaled("[mhd]", { m: 1, h: 60, d: 1440 });
      else if (k === "tokens") budget.tokens = scaled("k?", { "": 1, k: 1000 });
      else if (k === "asks") budget.asks = scaled("", { "": 1 });
      else budget.spend = { amount: plainNumber(t).text, currency: this.word() };
    });
    w.budget = budget;
    w.body = this.body();
    return w;
  }

  body() {
    this.need("{");
    const steps = [];
    let result = null;
    const inner = () => {
      while (!this.is("}")) {
        if (result) refuse("dropped_value", `line ${this.c.line}`);
        if (this.eat("let")) {
          const name = this.word();
          this.need("=");
          steps.push({ do: "let", name, value: this.expr() });
        } else if (this.is("ignore")) {
          this.p++;
          this.need("(");
          const value = this.expr();
          this.need(",");
          const reason = this.constant();
          this.eat(",");
          this.need(")");
          steps.push({ do: "ignore", value, reason });
        } else {
          const first = this.is("if") ? this.choice(true) : null;
          if (first && !has(first, "else")) {
            const { steps: s, result: r } = first.then;
            if (s.length || r.op !== "stop") refuse("syntax", "an if without else holds only a stop");
            steps.push({ do: "stop_if", cond: first.cond, reason: r.reason });
            continue;
          }
          const e = first ? this.or(first) : this.expr();
          if (this.is("}")) result = e;
          else if (e.op === "verify") steps.push({ do: "verify", value: e });
          else if (e.op === "call" && WRITES.includes(e.fn)) steps.push({ do: "write", value: e });
          else result = e;
        }
      }
    };
    this.within(true, inner);
    if (!result) this.fail("a result");
    this.need("}");
    return { steps, result };
  }

  expr() {
    if (this.c.k === "word" && this.peek().v === "=>") return this.lambda([this.word()]);
    if (this.is("(")) {
      let j = 1;
      while (this.peek(j).k === "word" || this.peek(j).v === ",") j++;
      if (this.peek(j).v === ")" && this.peek(j + 1).v === "=>") {
        this.p++;
        return this.lambda(this.list(")", () => this.word()));
      }
    }
    return this.or();
  }
  lambda(params) {
    this.need("=>");
    return { op: "lambda", params, body: this.expr() };
  }
  chain(ops, next, first) {
    let left = next(first);
    while (this.c.k !== "text" && ops.includes(this.c.v)) {
      const fn = this.t[this.p++].v;
      left = { op: "binary", fn, left, right: next() };
    }
    return left;
  }
  or(first) {
    return this.chain(["or"], (x) => this.chain(["and"], (y) => this.not(y), x), first);
  }
  not(first) {
    return !first && this.eat("not") ? { op: "unary", fn: "not", value: this.not() } : this.compare(first);
  }
  compare(first) {
    const sum = (x) => this.chain(["+", "-"], (y) => this.chain(["*"], (z) => this.minus(z), y), x);
    const left = sum(first);
    if (this.c.k === "text" || !["==", "!=", "<", "<=", ">", ">=", "in"].includes(this.c.v)) return left;
    const fn = this.t[this.p++].v;
    return { op: "binary", fn, left, right: sum() };
  }
  minus(first) {
    return !first && this.eat("-") ? { op: "unary", fn: "-", value: this.minus() } : this.postfix(first);
  }
  postfix(first) {
    let e = first ?? this.primary();
    while (this.eat(".")) e = { op: "field", of: e, name: this.field() };
    return e;
  }
  call(fn) {
    this.need("(");
    const args = [];
    const named = {};
    this.within(true, () =>
      this.list(")", () => {
        if (this.c.k === "word" && this.peek().v === ":") {
          const n = this.field();
          this.p++;
          if (has(named, n)) refuse("duplicate_name", n);
          named[n] = this.argument(fn, n);
        } else {
          if (Object.keys(named).length) refuse("syntax", "a positional argument after a named one");
          args.push(this.argument(fn, args.length));
        }
      }),
    );
    return { op: "call", fn, args, ...(Object.keys(named).length ? { named } : {}) };
  }
  argument(fn, name) {
    const want = has(FUNCTIONS, fn) ? (FUNCTIONS[fn].named[name] ?? FUNCTIONS[fn].optional[name] ?? FUNCTIONS[fn].args[name]) : null;
    if (["answer", "type"].includes(want)) return { op: "type", type: this.type() };
    if (["contract1", "contract2"].includes(want)) return { op: "contract", name: this.word() };
    if (want === "side") {
      this.need("left");
      return { op: "side", side: "left" };
    }
    return this.expr();
  }
  fields() {
    return this.within(true, () =>
      this.list("}", () => {
        if (this.eat("...")) return { spread: this.expr() };
        const name = this.field();
        this.need(":");
        return { name, value: this.expr() };
      }),
    );
  }
  choice(step) {
    this.need("if");
    const cond = this.within(false, () => this.expr());
    const then = this.body();
    if (!this.eat("else")) {
      if (!step) this.fail("else");
      return { op: "if", cond, then };
    }
    return { op: "if", cond, then, else: this.is("if") ? { steps: [], result: this.choice(false) } : this.body() };
  }
  primary() {
    const t = this.c;
    if (t.k === "text") {
      this.p++;
      if (t.v.length === 1 && typeof t.v[0] === "string") return { op: "text", value: t.v[0] };
      const hole = (tokens) => {
        const p = new Parser(tokens, this.open);
        const e = p.expr();
        p.end();
        return e;
      };
      return { op: "template", parts: t.v.map((x) => (typeof x === "string" ? x : hole(x))) };
    }
    if (t.k === "number") {
      this.p++;
      const n = plainNumber(t.v);
      if (this.c.k === "word" && isCurrency(this.c.v)) return { op: "money", amount: n.text, currency: this.word() };
      return n.whole ? { op: "int", value: integer(t.v) } : { op: "dec", value: n.text };
    }
    if (this.eat("(")) {
      if (++this.open > 60) refuse("depth");
      const e = this.within(true, () => this.expr());
      this.need(")");
      this.open--;
      return e;
    }
    if (this.eat("[")) return { op: "list", items: this.within(true, () => this.list("]", () => this.expr())) };
    if (this.records && this.eat("{")) return { op: "record", fields: this.fields() };
    if (this.eat("true")) return { op: "bool", value: true };
    if (this.eat("false")) return { op: "bool", value: false };
    if (this.is("if")) return this.choice(false);
    if (this.eat("switch")) {
      const on = this.within(false, () => this.expr());
      this.need("{");
      const arms = this.within(true, () =>
        this.list("}", () => {
          const a = { case: this.field() };
          if (this.eat("(")) {
            a.bind = this.word();
            this.need(")");
          }
          this.need("=>");
          a.value = this.expr();
          return a;
        }),
      );
      return { op: "switch", on, arms };
    }
    if (this.eat("stop")) {
      if (this.c.k !== "text") this.fail("a text");
      return { op: "stop", reason: this.primary() };
    }
    if (this.eat("verify")) {
      const value = this.expr();
      this.need("against");
      const against = this.word();
      this.need("(");
      return { op: "verify", value, against, args: this.within(true, () => this.list(")", () => this.expr())) };
    }
    if (t.k !== "word" || KEYWORDS.includes(t.v)) this.fail("an expression");
    this.p++;
    if (t.v === "date" || t.v === "month") {
      if (this.is("(")) {
        this.p++;
        const value = this.constant();
        this.need(")");
        return { op: t.v, value };
      }
    }
    if (/^[a-z]/.test(t.v)) {
      if (ROUNDING.includes(t.v)) return { op: "rounding", mode: t.v };
      return this.is("(") ? this.call(t.v) : { op: "name", name: t.v };
    }
    if (t.v === "None") return { op: "none" };
    if (t.v === "Some") {
      this.need("(");
      const value = this.within(true, () => this.expr());
      this.need(")");
      return { op: "some", value };
    }
    if (isCurrency(t.v)) return { op: "currency", code: t.v };
    if (this.records && this.is("{")) {
      this.p++;
      return { op: "record", type: t.v, fields: this.fields() };
    }
    if (this.eat(".")) return { op: "enum", type: t.v, value: this.field() };
    if (this.is("(")) this.fail("a function, which starts with a small letter,");
    return { op: "name", name: t.v };
  }
}

export function readProgramText(s) {
  if (CONTROL.test(s) || INVISIBLE.test(s)) refuse("text_control");
  const p = new Parser(lex(s, 0, false).tokens).program();
  const plain = JSON.parse(write(p));
  checkProgram(plain);
  return plain;
}
