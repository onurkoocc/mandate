import { createHash, createHmac, createPrivateKey, createPublicKey, sign } from "node:crypto";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { Refusal, checkValue, commitment, digest, rawDigest, signedBytes, write } from "../../vectors/v1/canonical/reference.mjs";
import { matches } from "../../vectors/v1/canonical/schema.mjs";
import { LIBRARIES, checkProgram, definitionDigest } from "../../vectors/v1/ir/reference.mjs";
import { decodeText, readProgramText } from "../../vectors/v1/ir/text.mjs";
import { verifyExport } from "../../vectors/v1/make-b.mjs";

const here = fileURLToPath(new URL("./", import.meta.url));
const root = fileURLToPath(new URL("../../", import.meta.url));
const read = (p) => readFileSync(p, "utf8");
const json = (p) => JSON.parse(read(p));
const schema = json(`${here}case.schema.json`);
const journalSchema = json(`${root}spec/v1/journal.schema.json`);
const index = json(`${here}rules.json`);

const QUIET = ["lease_acquired", "lease_revoked", "tariff_recorded", "command_dispatched", "command_completed", "map_started", "map_ended", "card_shown"];
const ANCHORED = "run_accepted run_running run_waiting run_attention_required run_succeeded run_failed run_cancelled package_approved egress_approved decision_received action_committed payload_erased".split(" ");
const END = ["run_succeeded", "run_failed", "run_cancelled"];
const UNIT = { ms: 1, s: 1000, m: 60000, h: 3600000, d: 86400000 };
const span = (t) => Number.parseInt(t, 10) * UNIT[t.replace(/^[0-9]+/, "")];
const hex = (...words) => createHash("sha256").update(["made-up", ...words].join(" ")).digest("hex");
const b64 = (b) => Buffer.from(b).toString("base64url");
const key = (name) => {
  const k = createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.from(hex(name), "hex")]), format: "der", type: "pkcs8" });
  const spki = createPublicKey(k).export({ type: "spki", format: "der" });
  return { id: rawDigest(spki), public: b64(spki), sign: (d) => b64(sign(null, signedBytes(d), k)) };
};
const ledgerKey = key("ledger");
const memberKey = key("member");
const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const ordered = (v) => JSON.parse(write(v));

class Witness {
  constructor(c, name, program, mode, input) {
    Object.assign(this, { c, name, program, mode, events: [], anchors: [], decisions: [], evidence: [], payloads: new Map(), salts: 0, revision: 0, fence: 0, waits: new Map(), actions: new Map(), claims: new Map(), commands: new Map(), names: new Map(), last: {} });
    this.now = Date.parse(c.clock ?? "2027-01-15T08:00:00.000Z");
    this.ledger = `ldg_${hex("ledger").slice(0, 32)}`;
    this.run = `run_${hex("run", c.id, name).slice(0, 32)}`;
    this.binding = `sha256:${hex("binding", c.id)}`;
    const [workflow, flow] = Object.entries(program.defs).find(([, d]) => d.kind === "workflow");
    Object.assign(this, { workflow, owner: flow.owner });
    const { time_minutes, tokens, asks, spend } = flow.budget;
    this.limits = { seconds: time_minutes * 60, ...(tokens && { tokens }), ...(asks && { asks }), ...(spend && { spend: { [spend.currency]: spend.amount } }) };
    this.assurance = { retest: "stop", sample_rows: 0, supervised_runs: 0, ...c.assurance };
    const pin = (n) => ({ manifest: `sha256:${hex(n)}`, version: "1.0.0" });
    const uses = program.uses.map((u) => u.from);
    this.document = {
      format: "mandate/package/1.0", program: digest(program), assurance: this.assurance, isolation: "defined",
      adapters: Object.fromEntries(uses.filter((u) => u.startsWith("adapters.")).map((u) => [u, pin(u)])),
      libraries: Object.fromEntries(uses.filter((u) => !u.startsWith("adapters.")).map((u) => [u, { digest: `sha256:${hex(u)}`, version: "1.0.0" }])),
    };
    this.package = digest(this.document);
    this.input = input;
    this.member = { key: memberKey.id, member: "member_made_up", roles: Object.keys(program.defs).filter((n) => program.defs[n].kind === "role"), alg: "ed25519", public_key: memberKey.public, protection: "software", rp_id: null, until: null };
  }
  slot(of, value) {
    const salt = hex(this.c.id, this.name, "salt", String(++this.salts));
    const commit = digest(commitment(of, salt, value));
    this.payloads.set(commit, { line: "payload", commit, state: "present", of, salt, value, data: null, enc: null });
    return { commit, of, class: "confidential" };
  }
  command(ref) {
    if (typeof ref !== "string" || !ref.startsWith("$")) throw new Error(`${ref} is no name of a command`);
    if (!this.names.has(ref)) this.names.set(ref, `/${ref.slice(1)}`);
    return this.names.get(ref);
  }
  emit(type, data = {}) {
    this.now += 1000;
    if (type.startsWith("run_")) this.revision += 1;
    const event = { format: "mandate/event/1.0", ledger: this.ledger, run: this.run, seq: this.events.length + 1, revision: this.revision, at: new Date(this.now).toISOString(), prev: this.events.at(-1)?.hash ?? null, type, data };
    const hash = digest(event);
    this.events.push({ line: "event", event, hash });
    if (ANCHORED.includes(type)) {
      const statement = { format: "mandate/anchor/1.0", ledger: this.ledger, run: this.run, seq: event.seq, hash, at: event.at, key: ledgerKey.id };
      this.anchors.push({ line: "anchor", statement, sig: ledgerKey.sign(statement) });
    }
    return { event, hash };
  }
  card() { return { locale: "en-US", template: `sha256:${hex("template")}`, text: this.slot("card", "made-up card"), hidden: 0 }; }
  sign(fields, card) {
    const record = { format: "mandate/decision/1.0", features: [], ledger: this.ledger, package: this.package, binding: this.binding, run: null, revision: null, command: null, terms: null, payload: null, shown: { locale: card.locale, template: card.template, text: card.text.commit }, member: this.member.member, role: this.owner, key: memberKey.id, nonce: hex(this.c.id, this.name, "nonce", String(this.decisions.length)), at: new Date(this.now).toISOString(), expires: null, ...fields };
    const id = digest(record);
    this.decisions.push({ line: "decision", id, envelope: { record, signature: { alg: "ed25519", sig: memberKey.sign(record) } } });
    return id;
  }
  show(command, w) {
    if (w.shown === this.revision) return;
    w.card = this.card();
    w.shown = this.revision;
    this.emit("card_shown", { command, card: w.card });
  }
  open() { return [...this.waits].filter(([, w]) => w.open); }
  slots(type, given) {
    const shapes = journalSchema.$defs[`data_${type}`].properties;
    const out = {};
    for (const [k, v] of Object.entries(given)) {
      const own = shapes[k];
      if (!own) throw new Error(`${type} has no member ${k}`);
      const of = this.purpose(own);
      out[k] = !of || v === null ? v : of.list ? v.map((x) => this.slot(of.of, x)) : this.slot(of.of, v);
    }
    return out;
  }
  purpose(s) {
    if (s.type === "array") { const p = this.purpose(s.items ?? {}); return p && { ...p, list: true }; }
    for (const x of [s, ...(s.allOf ?? []), ...(s.anyOf ?? [])]) {
      const of = x.properties?.of?.const;
      if (of) return { of };
      const deeper = x !== s ? this.purpose(x) : null;
      if (deeper) return deeper;
    }
    return null;
  }
  tell(entry) {
    const { type, later, data: given = {} } = typeof entry === "string" ? { type: entry } : entry;
    if (later) this.now += span(later);
    if (!Object.hasOwn(journalSchema.$defs, `data_${type}`)) throw new Error(`journal.md has no event ${type}`);
    const d = { ...given };
    for (const k of ["command", "action"]) if (typeof d[k] === "string") d[k] = this.command(d[k]);
    if (this[`on_${type}`]) return this[`on_${type}`](d);
    return this.emit(type, this.slots(type, d));
  }
  on_run_accepted(d) {
    const places = Object.keys(this.program.defs).filter((n) => ["input", "output"].includes(this.program.defs[n].kind));
    this.emit("run_accepted", { features: [], package: this.package, binding: this.binding, workflow: this.workflow, owner: this.owner, mode: this.mode, trigger: "manual", assurance: this.assurance, limits: this.limits, retention_days: null, ...d, input: this.slot("input", this.input), manifest: this.slot("manifest", { paths: Object.fromEntries(places.map((n) => [n, `C:/made-up/${n}`])) }) });
  }
  on_package_approved(d) {
    const card = this.card();
    const mode = d.mode ?? (this.c.approved || this.mode);
    const decision = this.sign({ kind: "approve_package", subject: this.package, terms: { mode } }, card);
    this.emit("package_approved", { decision, mode, card, origin: null });
  }
  on_egress_approved(d) {
    const card = this.card();
    const mode = d.mode ?? (this.c.approved || this.mode);
    const decision = this.sign({ kind: "approve_package", subject: this.package, terms: { mode } }, card);
    this.emit("egress_approved", { decision, mode, card, origin: null });
  }
  on_run_running() {
    if (!this.fence) this.on_lease_acquired({ reason: "start" });
    this.emit("run_running");
  }
  on_lease_acquired(d) { this.emit("lease_acquired", { fence: ++this.fence, reason: d.reason ?? "resume" }); }
  on_lease_revoked(d) { this.emit("lease_revoked", { fence: this.fence, reason: d.reason ?? "cancel" }); this.fence += 1; }
  on_run_waiting() {
    this.emit("run_waiting", { waits: this.open().map(([k]) => k) });
    for (const [k, w] of this.open()) this.show(k, w);
  }
  on_run_attention_required(d) {
    this.emit("run_attention_required", { reason: d.reason, actions: [...this.actions].filter(([, a]) => a.open.size).map(([k]) => k), detail: d.detail === undefined || d.detail === null ? null : this.slot("detail", d.detail) });
  }
  on_run_succeeded(d) { this.emit("run_succeeded", { result: this.slot("result", d.result ?? null), outputs: [] }); }
  on_run_failed(d) { this.emit("run_failed", { fault: d.fault, command: d.command ?? null, detail: d.detail === undefined ? null : this.slot("detail", d.detail) }); }
  on_tariff_recorded() { this.priced = true; this.emit("tariff_recorded", { tariff: this.slot("tariff", { format: "mandate/tariff/1.0", provider: "made_up", model: "made-up-small", currency: "USD", source: { kind: "table", ref: "made-up" }, as_of: "2026-01-01T00:00:00.000Z", bands: [{ from: 0, to: 1440, input: "1", output: "1", cache_read: "1", cache_write: "1" }] }) }); }
  on_cancel_requested(d) { this.emit("cancel_requested", { by: d.by ?? "person" }); }
  on_budget_exceeded(d) { this.emit("budget_exceeded", { currency: null, ...d }); }
  on_command_dispatched(d) {
    const c = this.commands.get(d.command) ?? { attempt: 0 };
    c.attempt += 1;
    if (d.attempt && d.attempt !== c.attempt) throw new Error(`attempt ${d.attempt} should be ${c.attempt}`);
    c.kind = d.kind;
    const asks = d.kind === "infer";
    if (asks && !this.priced) this.on_tariff_recorded();
    c.reserved = asks ? { tokens: 1 } : {};
    this.commands.set(d.command, c);
    this.emit("command_dispatched", { command: d.command, attempt: c.attempt, kind: d.kind, request: this.slot("request", asks ? { give: {}, prompt: "made-up", schema: {}, step: "one", provider: "made_up", model: "made-up-small" } : {}), reserved: c.reserved });
  }
  on_command_completed(d) {
    const failed = d.outcome === "failed";
    this.emit("command_completed", { command: d.command, attempt: this.commands.get(d.command).attempt, outcome: d.outcome, fault: failed ? d.fault : null, result: failed ? null : this.slot("result", d.result ?? null), cost: d.cost ?? (this.commands.get(d.command).kind === "infer" ? null : {}) });
  }
  on_command_throttled(d) { this.emit("command_throttled", { command: d.command, attempt: this.commands.get(d.command).attempt }); }
  on_charge_possible(d) { const c = this.commands.get(d.command); this.emit("charge_possible", { command: d.command, attempt: c.attempt, reserved: c.reserved }); }
  on_wait_opened(d) {
    const first = Object.keys(this.program.defs).find((n) => this.program.defs[n].kind === "role");
    const about = d.about ? { command: d.command, contract: d.about.contract, contract_digest: definitionDigest(this.program, d.about.contract), criterion: d.about.criterion, subject: this.slot("subject", d.about.subject ?? null) } : null;
    const deadline = this.c.answer_within ? new Date(this.now + 1000 + span(this.c.answer_within)).toISOString() : null;
    const { hash } = this.emit("wait_opened", { command: d.command, kind: d.kind, role: d.role ?? first, action: d.action ?? null, about, request: this.slot("request", d.request ?? {}), deadline });
    this.waits.set(d.command, { kind: d.kind, role: d.role ?? first, action: d.action ?? null, about, hash, deadline, open: true });
  }
  on_decision_received(d) {
    const w = this.waits.get(d.command);
    if (!w) throw new Error(`no question ${d.command}`);
    this.show(d.command, w);
    const kind = d.kind ?? { approve: "approve", answer: "answer", budget: "raise_limits", reconcile: "reconcile" }[w.kind];
    const payload = kind === "answer" ? this.slot("decision_payload", d.payload) : null;
    const decision = this.sign({ kind, role: w.role, run: this.run, revision: this.revision, command: d.command, subject: w.hash, terms: d.terms ?? null, payload: payload?.commit ?? null, expires: w.deadline }, w.card);
    this.emit("decision_received", { command: d.command, decision, payload, origin: null });
    Object.assign(w, { open: false, decision, decided: kind, terms: d.terms });
    this.last[w.kind] = w;
  }
  on_decision_refused(d) { this.emit("decision_refused", { command: d.command ?? null, reason: d.reason, key: null }); }
  on_wait_expired(d) { this.waits.get(d.command).open = false; this.emit("wait_expired", d); }
  on_wait_closed(d) { this.waits.get(d.command).open = false; this.emit("wait_closed", d); }
  on_limits_raised() {
    const w = this.last.budget;
    this.emit("limits_raised", { decision: w.decision, from: this.limits, to: w.terms.limits });
    this.limits = w.terms.limits;
  }
  on_evidence_recorded(d) {
    const by = this.program.defs[d.contract].accept.find((a) => a.name === d.criterion)?.by;
    if (!by) throw new Error(`no criterion ${d.contract}.${d.criterion}`);
    const w = by.method === "human" ? [...this.waits.values()].findLast((x) => x.about?.contract === d.contract && x.about.criterion === d.criterion && x.decision) : null;
    const subject = w ? w.about.subject : this.slot("subject", d.subject ?? null);
    const record = { format: "mandate/evidence/1.0", features: [], ledger: this.ledger, run: this.run, package: this.package, command: w?.about.command ?? d.command, contract: d.contract, contract_digest: definitionDigest(this.program, d.contract), criterion: d.criterion, method: w ? "human.approve" : "static", passed: d.passed, subject, detail: null, decision: w?.decision ?? null, at: new Date(this.now).toISOString(), key: ledgerKey.id };
    const id = digest(record);
    this.evidence.push({ line: "evidence", id, record, sig: ledgerKey.sign(record) });
    this.emit("evidence_recorded", { evidence: id, command: record.command, contract: d.contract, criterion: d.criterion, method: record.method, passed: d.passed, decision: record.decision });
  }
  claim(d, type, more = {}) {
    const op = d.operation ?? "$op";
    const operation = `hmac-sha256:${createHmac("sha256", "made-up").update(op).digest("hex")}`;
    const owner = { owner_run: `run_${hex("owner").slice(0, 32)}`, owner_event: `sha256:${hex("owner event")}` };
    const own = ["operation_claimed", "operation_taken_over"].includes(type) ? { params: this.slot("params", d.params ?? {}) } : {};
    if (own.params) this.claims.set(d.command, { operation, params: own.params });
    this.emit(type, { command: d.command, operation, ...own, ...(type === "operation_claimed" ? {} : owner), ...more });
  }
  on_operation_claimed(d) { this.claim(d, "operation_claimed"); }
  on_operation_taken_over(d) { this.claim(d, "operation_taken_over", { reason: d.reason }); }
  on_operation_held(d) { this.claim(d, "operation_held", { reason: d.reason }); }
  on_operation_conflict(d) { this.claim(d, "operation_conflict"); }
  on_operation_reconciled(d) { this.claim(d, "operation_reconciled", { answer: d.answer }); }
  on_operation_reused(d) { this.claim(d, "operation_reused", { receipt: this.slot("receipt", d.receipt ?? {}) }); }
  on_action_prepared(d) {
    const claim = this.claims.get(d.command);
    this.actions.set(d.command, { visit: 0, open: new Set() });
    this.emit("action_prepared", { command: d.command, operation: claim?.operation ?? null, effect: d.effect ?? "fs.write_new", adapter: `sha256:${hex("adapter")}`, irreversible: d.irreversible ?? false, retry: d.retry ?? "non_retryable", params: claim?.params ?? this.slot("params", d.params ?? {}), files: [], evidence: [] });
  }
  on_action_authorized(d) {
    const w = d.by === "person" ? [...this.waits.values()].findLast((x) => x.kind === "approve" && x.action === d.command && x.decision) : null;
    this.emit("action_authorized", { command: d.command, by: d.by, decision: w?.decision ?? null, expires: w ? w.deadline : new Date(this.now + 1000 + 15 * UNIT.m).toISOString() });
  }
  on_action_committed(d) {
    const a = this.actions.get(d.command);
    a.visit += 1;
    if (d.visit && d.visit !== a.visit) throw new Error(`visit ${d.visit} should be ${a.visit}`);
    a.open.add(a.visit);
    this.emit("action_committed", { command: d.command, visit: a.visit, fence: this.fence });
  }
  settle(d, type, more, all = true) {
    const a = this.actions.get(d.command);
    const visit = d.visit ?? a.visit;
    if (all) a.open.clear();
    this.emit(type, { command: d.command, visit, ...more });
    return { a, visit };
  }
  on_action_confirmed(d) { this.settle(d, "action_confirmed", { receipt: this.slot("receipt", d.receipt ?? {}) }); }
  on_action_rejected(d) { this.settle(d, "action_rejected", { fault: d.fault, detail: null }); }
  on_action_not_sent(d) { const { a, visit } = this.settle(d, "action_not_sent", {}, false); a.open.delete(visit); }
  on_action_unknown(d) { this.settle(d, "action_unknown", { detail: null }, false); }
  on_action_reconciled(d) {
    const person = d.source === "person";
    if (person || d.answer !== "unknown") this.actions.get(d.command).open.clear();
    this.emit("action_reconciled", { command: d.command, answer: d.answer, source: d.source, decision: person ? this.last.reconcile.decision : null, receipt: !person && d.answer === "applied" ? this.slot("receipt", {}) : null });
  }
  on_payload_erased(d) {
    const of = this.c.steps.find((s) => s.do === "erase" && s.run === this.name)?.what ?? "input";
    const commits = [...this.payloads.values()].filter((p) => p.of === of).map((p) => p.commit).sort();
    const card = this.card();
    const decision = this.sign({ kind: "erase", package: null, binding: null, subject: digest({ format: "mandate/erasure/1.0", commits, ledger: this.ledger }) }, card);
    this.emit("payload_erased", { commits, reason: d.reason ?? "request", decision, card, origin: null });
    for (const k of commits) Object.assign(this.payloads.get(k), { state: "erased", salt: null, value: null });
  }
  bytes() {
    const at = new Date(this.now + 60000).toISOString();
    const payloads = [...this.payloads.values()].sort((a, b) => (a.commit < b.commit ? -1 : 1));
    const header = { line: "header", format: "mandate/export/1.0", features: [], ledger: this.ledger, run: this.run, package: this.package, binding: this.binding, exported_at: at, counts: { events: this.events.length, anchors: this.anchors.length, decisions: this.decisions.length, evidence: this.evidence.length, payloads: payloads.length } };
    const lines = [header, { line: "package", document: this.document, program: this.program }, ...this.events, ...this.anchors, ...this.decisions, ...this.evidence, ...payloads];
    const body = Buffer.from(lines.map((l) => `${write(l)}\n`).join(""));
    const statement = { format: "mandate/seal/1.0", ledger: this.ledger, run: this.run, lines: lines.length, digest: rawDigest(body), at, key: ledgerKey.id };
    return Buffer.concat([body, Buffer.from(`${write({ line: "seal", statement, sig: ledgerKey.sign(statement) })}\n`)]);
  }
  verify() {
    return verifyExport(this.bytes(), { format: "mandate/trust/1.0", ledger: this.ledger, ledger_keys: [{ key: ledgerKey.id, public_key: ledgerKey.public }], member_keys: [this.member] });
  }
}

const allSteps = (c) => [...c.steps, ...[...(c.script ?? []), ...(c.model ?? []), ...(c.interrupt ?? []), ...c.steps].flatMap((b) => b.meanwhile ?? [])];
const OF_VALUE = new Set(["result", "payload", "receipt", "request", "params", "subject"]);

function programs(c, dir, say) {
  const out = {};
  const steps = allSteps(c);
  for (const [name, file] of [["main", "program.mdt"], ["other", "other.mdt"], ["ir", "program.ir.json"]]) {
    const used = steps.some((s) => (s.program ?? (["check", "print", "start", "approve_package"].includes(s.do) ? "main" : null)) === name);
    if (existsSync(dir + file) !== used && name !== "main") { say(`${file} is ${used ? "missing" : "used by no step"}`); continue; }
    if (!existsSync(dir + file)) { if (name === "main") say(`${file} is missing`); continue; }
    let reason = null;
    try {
      if (name === "ir") { const p = json(dir + file); checkProgram(p); out[name] = p; } else out[name] = readProgramText(decodeText(readFileSync(dir + file)));
    } catch (e) {
      if (!(e instanceof Refusal)) throw e;
      reason = e.reason;
    }
    const refusals = allSteps(c).filter((s) => (s.program ?? "main") === name && s.expect?.refused && ["check", "start"].includes(s.do)).map((s) => s.expect.refused);
    if (reason && !refusals.includes(reason)) say(`${file} is refused as ${reason}, which no step expects`);
    if (reason && reason !== "syntax" && name === "main" && !existsSync(`${dir}program.ir.json`)) say(`${file} is refused as ${reason} and has no twin in IR`);
  }
  return out;
}

function checkCase(id) {
  const problems = [];
  const say = (p) => problems.push(`${id}: ${p}`);
  const dir = `${here}${id}/`;
  const c = json(`${dir}case.json`);
  if (!matches(schema, c)) { say("does not fit case.schema.json"); return { c, problems, runs: 0 }; }
  if (c.id !== id) say("the id is not the name of the directory");
  if (/^D[0-9]/.test(id) !== Boolean(c.defects)) say("a D case names its defect and no other case does");
  if (Boolean(c.old) !== Boolean(c.defects)) say("a defect case says how the old behaviour is red and no other case does");
  for (const o of c.old ?? []) {
    if (o.trace && !existsSync(`${root}vectors/run-traces/${o.trace}.json`)) say(`no trace ${o.trace}`);
  }
  for (const r of c.rules) if (!Object.hasOwn(MARK, r)) say(`no rule ${r}`);
  for (const f of readdirSync(dir)) if (!["case.json", "program.mdt", "other.mdt", "program.ir.json"].includes(f)) say(`${f} is a file no case has`);
  for (const e of [...(c.crash ?? []).map((x) => x.event), ...(c.interrupt ?? []).map((x) => x.after_commit)]) if (e && !Object.hasOwn(journalSchema.$defs, `data_${e}`)) say(`journal.md has no event ${e}`);
  const names = allSteps(c).map((s) => s.expect?.refused);
  for (const r of Object.values(c.expect.runs ?? {})) for (const e of r.journal) names.push(e.data?.reason, e.data?.fault);
  const own = (c.script ?? []).map((s) => s.fault);
  for (const n of new Set(names)) if (n && !own.includes(n) && !NAMES.has(n)) say(`neither spec/v1/ nor README.md names ${n}`);
  const p = programs(c, dir, say);
  const starts = new Map(allSteps(c).filter((s) => s.do === "start" && (!s.expect?.refused || Object.hasOwn(c.expect.runs ?? {}, s.run))).map((s) => [s.run, s]));
  const ran = Object.entries(c.expect.runs ?? {});
  for (const run of starts.keys()) if (!Object.hasOwn(c.expect.runs ?? {}, run)) say(`run ${run} starts and nothing is expected of it`);
  for (const op of [...Object.keys(c.adapters ?? {}), ...(c.script ?? []).map((s) => s.on), ...Object.keys(c.expect.world ?? {})]) {
    const [lib, fn] = [op.slice(0, op.lastIndexOf(".")), op.slice(op.lastIndexOf(".") + 1)];
    if (!Object.hasOwn(LIBRARIES[lib] ?? {}, fn) && !Object.keys(c.adapters ?? {}).includes(op)) say(`no operation ${op}`);
  }
  for (const [name, r] of ran) {
    const s = starts.get(name);
    const program = p[s?.program ?? "main"];
    if (!s || !program) { say(`run ${name} is never started`); continue; }
    try {
      const v = (x) => checkValue(ordered(x));
      if (s.input) v(s.input);
      if ("result" in r) v(r.result);
      for (const e of r.journal) for (const [k, x] of Object.entries(e.data ?? {})) if (OF_VALUE.has(k)) v(x);
      const w = new Witness(c, name, program, s.mode ?? "live", s.input ?? {});
      for (const e of r.journal) w.tell(e);
      const report = w.verify();
      if (report.result !== "verified") { const at = w.events[report.seq - 1]?.event; say(`run ${name}: a journal like this is ${report.result}: ${report.reason} at ${report.seq} ${at?.type ?? ""}`); }
      for (const s of c.steps) if (s.do === "verify" && s.run === name && s.expect.protection) {
        const told = Object.values(s.expect.protection).reduce((a, b) => a + b, 0);
        if (told !== w.decisions.length) say(`run ${name}: ${told} decisions are reported and ${w.decisions.length} are made`);
      }
      if (report.result === "verified" && report.state !== r.state) say(`run ${name}: the journal ends in ${report.state}, not ${r.state}`);
      if (process.argv.includes("--write-sample") && id === "D01" && name === "above") writeFileSync(`${root}crates/mandate-conformance/tests/data/above.ndjson`, w.bytes());
      const end = r.journal.map((e) => e.type ?? e).find((t) => END.includes(t));
      if (r.state === "succeeded" && !("result" in r)) say(`run ${name} succeeds with no expected result`);
      const told = r.journal.find((e) => e.type === "run_succeeded")?.data?.result;
      if (end === "run_succeeded" && told !== undefined && write(told) !== write(r.result)) say(`run ${name}: two results`);
    } catch (e) { say(`run ${name}: ${e.reason ?? ""} ${e.message}`); }
  }
  return { c, problems, runs: ran.length };
}

const NAMES = new Set();
for (const page of ["spec/v1/canonical.md", "spec/v1/decision.md", "spec/v1/ir.md", "spec/v1/journal.md", "spec/v1/lock.md", "conformance/run/README.md"]) for (const m of read(root + page).matchAll(/`([a-z_]+)`/g)) NAMES.add(m[1]);

const MARK = {};
for (const page of ["canonical", "decision", "ir", "journal", "lock"]) for (const m of read(`${root}spec/v1/${page}.md`).matchAll(/\*\*([A-Z]+-[0-9]+)\*\*(?: \((vector|case)\))?/g)) MARK[m[1]] ??= m[2] ?? "vector";

const ids = readdirSync(here, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name).sort();
const results = ids.map(checkCase);
const problems = results.flatMap((r) => r.problems);
const covered = new Set(results.flatMap((r) => r.c.rules ?? []));
const defects = new Set(results.flatMap((r) => r.c.defects ?? []));
for (let d = 1; d <= 25; d += 1) if (!defects.has(d)) problems.push(`defect ${d} has no case`);
for (const [r, mark] of Object.entries(MARK)) {
  const elsewhere = Object.hasOwn(index.elsewhere, r);
  if (mark === "case" && covered.has(r) === elsewhere) problems.push(`${r} is ${elsewhere ? "both in a case and named as proved elsewhere" : "in no case"}`);
}
for (const r of Object.keys(index.elsewhere)) if (MARK[r] !== "case") problems.push(`rules.json names ${r}, which is no case rule`);
if (QUIET.join(" ") !== index.quiet.join(" ")) problems.push("rules.json has another list of quiet events");

for (const p of problems) console.error(p);
console.log(`${ids.length} cases, ${results.reduce((n, r) => n + r.runs, 0)} expected journals, ${Object.values(MARK).filter((m) => m === "case").length} case rules, ${problems.length} problems`);
process.exitCode = problems.length ? 1 : 0;
