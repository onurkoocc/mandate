import type { Def, Envelope, LanguageVersion, Program, TypeExpr } from "./ir.js";
import type { ACS_TARGET_FORMAT, ACS_VERSION, GOVERNANCE_KINDS, ISOLATION_LEVELS, LOCK_FORMATS, MA_BINDING_FORMAT, SANDBOX_DENIALS_FORMAT, SANDBOX_REQUIREMENT_FORMAT, SANDBOX_REQUIREMENT_FORMAT_0_2, VIEW_FORMAT } from "./constants.js";

// ── Reading and checking a program, its sub-programs and its amendments ─────────────────────────────────────────────

export type SourceKind = "mdt" | "json";

export interface LoadResult {
  program?: Program;
  /** JSON Pointer into the IR → span in the input. */
  spans: Map<string, Span>;
  diagnostics: Diagnostic[];
}

export interface CheckResult extends LoadResult {
  ok: boolean;
  hashes?: ProgramHashes;
}

export interface CheckOptions {
  /** The lock file (spec/lock.md). With it, tiers are checked against it and W0504 is computed. */
  lock?: Lock;
  /**
   * Imported modules the caller has loaded, by name, e.g. a system model
   * (design doc 9 §2.1). Their definitions are linked in; a module left out
   * stays opaque. Each module should pass `check` on its own.
   */
  modules?: Modules;
  /** For a lead's sub-program: the envelope its workflow stands under and its lead's data class (`checkSubprogram`). */
  claim?: Claim;
}

export interface ModuleSource {
  text: string;
  kind: SourceKind;
  /** Where it was read from, for messages. */
  file: string;
}

/** A patch applied to a program, with the patched program's own checks. */
export interface PatchCheck {
  ok: boolean;
  hash?: string;
  diagnostics: Diagnostic[];
  governance: GovernanceChange[];
  requires_approval: boolean;
  program?: Program;
}

/** A lead's sub-program, as `check_program` and `submit_program` receive it (spec/envelope.md "plan"). */
export interface SubprogramInput {
  /** The program whose `plan` runs the lead, and the modules it imports. */
  parent: Program;
  modules?: Modules;
  /** The workflow of `parent` whose envelope bounds the run. */
  workflow: string;
  /** The sub-program's number under its `plan`, which names the skeleton it is a patch to. */
  number: number;
  /** The hash of that skeleton. */
  base: string;
  ops: PatchOp[];
  /** The data class of what the lead received (`leadClasses`). */
  lead: DataClass;
  /** What is left of the envelope now. */
  room: Room;
}

export interface SubprogramCheck {
  /** The sub-program passed every check and fits what is left of the envelope. */
  ok: boolean;
  diagnostics: Diagnostic[];
  /** When `ok`: the sub-program as the lead wrote it, its hash, and the name of its one workflow. */
  program?: Program;
  hash?: string;
  workflow?: string;
}

/** An amendment of an envelope, as `request_amendment` receives it (spec/envelope.md "Amendments"). */
export interface AmendmentInput {
  /** The run's program as it is now, and the modules it imports. */
  parent: Program;
  modules?: Modules;
  /** The workflow of `parent` whose envelope the amendment replaces. */
  workflow: string;
  /** The new envelope, as IR. It is a lead's writing: it is read as JSON and held to the schema. */
  envelope: unknown;
}

export interface AmendmentCheck {
  /** The program with the new envelope passes every check, and the new envelope takes nothing away. */
  ok: boolean;
  diagnostics: Diagnostic[];
  /** When `ok`: the program with the new envelope, and its hash. */
  program?: Program;
  hash?: string;
}

// ── Capabilities ────────────────────────────────────────────────────────────────────────────────────────────────────

export interface CapVal {
  /** The capability's name when it comes from a `capability` definition. */
  name?: string;
  /** For a capability over components: what it was written as, e.g. `component.read(mcp)`. */
  via?: string;
  /** For a capability over components: their names. */
  components?: string[];
  /** For `component.exec`: the component's root, where its commands run. */
  root?: string;
  /** Constructor, e.g. `fs.write`. */
  ctor: string;
  /** Authorized effect: `Fs.Write`, `Model`, or a namespace such as `git.*`. */
  effect: string;
  write: boolean;
  /** Paths, hosts, commands or repositories; undefined means not statically known (treated as unbounded). */
  scope?: string[];
  /** For model.infer: the highest data class it may receive. */
  maxClass?: DataClass;
  /** For model.infer: the model tier, e.g. `standard`. */
  tier?: string;
  /** For exec: the argument prefixes a command may start with. */
  argsPrefix?: string[][];
  /**
   * For net.https from 0.5: the HTTP methods it allows, sorted, without duplicates. Undefined means any method.
   * Before 0.5 `methods` is not read, and a capability that writes it allows any method, as it always did.
   */
  methods?: string[];
}

/**
 * How a capability expression is read. What it means can depend on the language of the program it is read in, as
 * a definition imported from a module is read in the program that imports it. Without a language it is read as
 * in 0.1 to 0.4.
 */
export interface CapOptions {
  /** The language of the program the capability is read in. */
  language?: LanguageVersion;
}

// ── Sub-programs and leads ──────────────────────────────────────────────────────────────────────────────────────────

/**
 * Where a sub-program stands in its parent's run (spec/envelope.md "The sub-program"). Its workflow is
 * checked as a body under the parent's envelope, and what it sends on has at least the class of what
 * its lead received.
 */
export interface Claim {
  /** The envelope of the workflow whose `plan` runs the lead. */
  envelope: Envelope;
  /** The data class of what the lead received. The sub-program is the lead's output, so all of it has that class (§5.5). */
  lead: DataClass;
}

/** What is left of an envelope when a sub-program asks for a part of it. The runtime reads it from the run's ledger. */
export interface Room {
  /**
   * What the run has left in each ledger dimension it is limited in: `limit −
   * settled − active reservations`. The dimensions are `tokens`, `steps`,
   * `agents` and `spend:<currency>` in micro-units.
   */
  left: Record<string, number>;
  /** Milliseconds to the run's deadline, its start plus the envelope's `time`. Absent when the envelope names no time. */
  time_left_ms?: number;
  /** The write capabilities that sub-programs and map items still in flight hold. */
  writes: CapVal[];
}

// ── Diagnostics ─────────────────────────────────────────────────────────────────────────────────────────────────────

export type Severity = "error" | "warning";

/** [startLine, startCol, endLine, endCol], 1-based, end exclusive. */
export type Span = [number, number, number, number];

export interface Location {
  /** Definition the diagnostic belongs to, when known. */
  def?: string;
  /** RFC 6901 JSON Pointer into the canonical IR. */
  path?: string;
  /** Source span in the file that was read (text or JSON). */
  span?: Span;
}

export interface RepairOp {
  op: "add" | "remove" | "replace";
  path: string;
  value?: unknown;
}

export interface Repair {
  id: string;
  summary: string;
  patch: RepairOp[];
  risk: "low" | "medium" | "high";
  requires_approval?: boolean;
}

export interface Diagnostic {
  code: string;
  severity: Severity;
  message: string;
  at: Location;
  facts?: Record<string, unknown>;
  repair?: Repair[];
  docs: string;
}

/** The table of codes, by code: each one's title and explanation, as `mandate explain` prints them (CODES). */
export type CodeTable = Record<string, { title: string; explain: string }>;

// ── Hashes ──────────────────────────────────────────────────────────────────────────────────────────────────────────

export type HashDomain = "program" | "def" | "package" | "run" | "action" | "operation" | "request" | "binding" | "decision" | "event";

export interface ProgramHashes {
  program: string;
  defs: Record<string, string>;
}

// ── JSON ────────────────────────────────────────────────────────────────────────────────────────────────────────────

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export interface ParsedJson {
  value: Json;
  spans: Map<string, Span>;
}

// ── The lock ────────────────────────────────────────────────────────────────────────────────────────────────────────

export interface ModelLock {
  provider: "anthropic";
  model: string;
  effort: "low" | "medium" | "high" | "xhigh" | "max";
  max_input_tokens: number;
  max_output_tokens: number;
}

export interface Tariff {
  currency: string;
  /** The day the prices were read, YYYY-MM-DD. */
  as_of: string;
  /** Price per million tokens in micro-units of `currency`. */
  micros_per_mtok: { input: number; output: number; cache_read: number; cache_write: number };
}

export interface Lock {
  lock?: (typeof LOCK_FORMATS)[number];
  modules: Record<string, string>;
  models?: Record<string, ModelLock>;
  tariffs?: Record<string, Tariff>;
  bindings?: { "managed-agents"?: ManagedAgentsBinding };
  /** Each member's key ids, `sha256:<hex>` of an ed25519 public key. */
  members?: Record<string, { keys: string[] }>;
  /** Each role's members. */
  roles?: Record<string, string[]>;
  /** 0.5: the least versions of the tools the runtime's host runs (spec/boundary.md "Lock 0.5"). */
  host?: { node?: string; bwrap?: string };
  /** 0.5: isolation floors by data class and for an untrusted network, and where a sandbox may not share its host. */
  isolation?: {
    floor?: Partial<Record<DataClass, IsolationLevel>>;
    untrusted_network?: IsolationLevel;
    co_tenancy?: Partial<Record<DataClass, CoTenancy>>;
  };
  /** 0.5: per agent, the credential each host's requests carry, by name. Never a secret. */
  egress?: Record<string, Record<string, string>>;
}

// ── Modules ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/** Loaded modules by name. */
export type Modules = Record<string, Program>;

export interface Linked {
  /** Every definition visible to the checks: local, imported, and what imports refer to. */
  defs: Record<string, Def>;
  /** The module an imported definition comes from. */
  origin: Record<string, string>;
  diagnostics: Diagnostic[];
}

// ── Patches ─────────────────────────────────────────────────────────────────────────────────────────────────────────

export interface PatchOp {
  op: "add" | "remove" | "replace";
  path: string;
  value?: unknown;
}

/** `detail` is the change as the semantic diff shows it. */
export interface GovernanceChange {
  kind: GovernanceChangeKind;
  path: string;
  detail: string;
}

export interface PatchResult {
  ok: boolean;
  program?: Program;
  hash?: string;
  diagnostics: Diagnostic[];
  governance: GovernanceChange[];
}

// ── Governance-class files ──────────────────────────────────────────────────────────────────────────────────────────

export type GovernanceKind = (typeof GOVERNANCE_KINDS)[number];

// ── The standard library ────────────────────────────────────────────────────────────────────────────────────────────

export type DataClass = "public" | "internal" | "confidential" | "restricted";

export interface StdEffect {
  params: TypeExpr[];
  returns: TypeExpr;
  critical?: true;
  irreversible?: true;
  /** Capability constructor that authorizes it. */
  cap: string;
  /** The effect that undoes it, offered to a person after a partial failure (§8.5); never run automatically. */
  compensation?: string;
}

export interface StdFn {
  params?: TypeExpr[];
  returns: TypeExpr;
  effects: string[];
}

// ── The ACS target ──────────────────────────────────────────────────────────────────────────────────────────────────

export interface AcsAgent {
  /** The ACS manifest (JSON, which is YAML too). */
  manifest: Json;
  /** The Rego module of the agent's policy bundle. */
  rego: string;
  /** The agent's sandbox requirement, for the host's sandbox: ACS does not enforce one. */
  requirement: SandboxRequirement;
}

export interface AcsTarget {
  format: typeof ACS_TARGET_FORMAT;
  acs_version: typeof ACS_VERSION;
  program: string;
  /** What a host presents as `envelope.agent.version`: the package hash with a lock, else the program hash. */
  binding: string;
  agents: Record<string, AcsAgent>;
  profile: Record<string, { level: ProfileLevel; note: string }>;
  diagnostics: Diagnostic[];
}

// ── The Managed Agents binding ──────────────────────────────────────────────────────────────────────────────────────

/** How a guarantee holds on an executor (design doc 10 §4). */
export type ProfileLevel = "full" | "partial" | "none";

export interface ManagedAgentsAgentBinding {
  /** The Managed Agents agent and the version the run pins its sessions to. */
  id: string;
  version: number;
  tier: string;
  /** The model and effort the agent was deployed with: the lock's, for its tier, at deploy time. */
  model: string;
  effort: "low" | "medium" | "high" | "xhigh" | "max";
  /** The model's output ceiling on Managed Agents, which cannot cap a request's output (K80). */
  max_output_tokens: number;
  /** Digest of the agent configuration the service reported at deploy. */
  config: string;
}

export interface ManagedAgentsBinding {
  format: typeof MA_BINDING_FORMAT;
  beta: string;
  tools: "bridge";
  environment: { id: string; config: string };
  /** The price of a session's running time (design doc 10 §1), in micro-units per hour. */
  session_fee: { currency: string; micros_per_hour: number };
  /** Input tokens the service adds to every model request beyond the conversation the runtime sees. */
  harness_tokens: number;
  agents: Record<string, ManagedAgentsAgentBinding>;
  profile: Record<string, ProfileLevel>;
}

// ── The sandbox ─────────────────────────────────────────────────────────────────────────────────────────────────────

export type IsolationLevel = (typeof ISOLATION_LEVELS)[number];

export type CoTenancy = "allowed" | "forbidden";

export interface SandboxRequirement {
  format: typeof SANDBOX_REQUIREMENT_FORMAT | typeof SANDBOX_REQUIREMENT_FORMAT_0_2;
  /** The agent that runs inside, and the hash of its definition. */
  subject: { agent: string; def: string };
  /** Absolute paths, normalized by segment. A write path may also be read. */
  filesystem: { read: string[]; write: string[] };
  /** Commands the agent may start, each optionally limited to argument prefixes. */
  exec: Array<{ command: string; args_prefix?: string[][] }>;
  /**
   * Hosts reachable over HTTPS. Model endpoints are not listed: the adapter maps `models` to them. In 0.2,
   * `methods` lists each host that only some methods are allowed for, with them; a host it does not list
   * allows any method.
   */
  network: { hosts: string[]; methods?: Record<string, string[]> };
  models: Array<{ tier: string | null; max_class: DataClass }>;
  /** 0.1 agents never get the desktop or the clipboard. */
  ui: { desktop: false; clipboard: false };
  /** Wall-clock limit from the agent's `time` budget; null when it has none. */
  limits: { timeout_ms: number | null };
  /**
   * Capabilities whose scope is not statically known. They are listed, never
   * dropped or widened: an adapter must refuse a requirement that has any.
   */
  unbounded: string[];
  /**
   * 0.2: the least isolation the sandbox needs (the lock's floor for `data_class` and, when it reaches a host,
   * the lock's floor for an untrusted network), whether it may share its host with other tenants, the highest
   * data class its models may receive, and whether it reaches any host.
   */
  isolation?: { min: IsolationLevel; co_tenancy: CoTenancy; data_class: DataClass; untrusted_network: boolean };
  /** 0.2: the credential each host's requests carry, by the name the lock binds; never a secret. */
  egress?: { credentials: Record<string, string> };
}

/** What a requirement is read with: the language of the program it is for, and the lock it is packaged with. */
export interface RequirementOptions {
  language?: LanguageVersion;
  lock?: Lock;
}

/** What sandboxes in learning mode denied during a run, as `mandate denials <run>` exports it. */
export interface DenialReport {
  format: typeof SANDBOX_DENIALS_FORMAT;
  /** The program the run ran. */
  program: string;
  denials: Array<{ agent: string; resource: string; access: string }>;
}

// ── Documents ───────────────────────────────────────────────────────────────────────────────────────────────────────

/** A table cell: plain text, or text marked as coming from outside the program. */
export type Cell = string | { text: string; untrusted?: boolean; mono?: boolean };

export type Block =
  | { h: string }
  | { p: string }
  | { note: string }
  | { list: Cell[] }
  | { table: { head: string[]; rows: Cell[][] } }
  | { code: string; lang?: string; untrusted?: boolean };

export interface Doc {
  title: string;
  /** What the document shows, e.g. the program hash, the run, its revision and last event (INV-10, G10). */
  meta: Array<[string, string]>;
  blocks: Block[];
}

// ── Views, diffs and the card ───────────────────────────────────────────────────────────────────────────────────────

export interface ProgramRef {
  module: string;
  version: string;
  language: string;
  hash: string;
}

export interface Authority {
  read: string[];
  write: string[];
  network: string[];
  model: string[];
  exec: string[];
  repos: string[];
  money: string[];
  /** Capabilities whose scope is not statically known. */
  unbounded: string[];
}

export interface ArchNode {
  id: string;
  kind: "delegate" | "verify" | "effect" | "changeset" | "human" | "infer" | "read" | "map";
  label: string;
  detail: string[];
}

export interface ArchEdge {
  from: string;
  to: string;
  label?: string;
}

export interface WorkflowArchitecture {
  workflow: string;
  budget: string;
  nodes: ArchNode[];
  edges: ArchEdge[];
  mermaid: string;
}

export interface ArchitectureView {
  format: typeof VIEW_FORMAT;
  kind: "architecture";
  program: ProgramRef;
  workflows: WorkflowArchitecture[];
}

export interface AuthorityRow extends Authority {
  who: string;
  kind: "agent" | "workflow" | "delegation";
  /** For a workflow: the external effects its body commits, and how each is authorized by default. */
  effects: string[];
}

export interface AuthorityView {
  format: typeof VIEW_FORMAT;
  kind: "authority";
  program: ProgramRef;
  rows: AuthorityRow[];
}

export interface CostRow {
  call: string;
  /** How many times it may run: par branches once each, loops max_iter times, a restart's attempts, a fallback once. */
  times: number;
  budget: string;
  from: "call" | "skill" | "agent" | "none";
  /** With a lock: the per-call upper bound of a model turn, and steps × that bound (W0504). */
  per_call?: string;
  steps_bound?: string;
}

export interface WorkflowCost {
  workflow: string;
  limit: string;
  rows: CostRow[];
  /** The static upper bound of what the workflow hands out: sequences and par add up, if takes the larger branch. */
  total: string;
}

export interface CostView {
  format: typeof VIEW_FORMAT;
  kind: "cost";
  program: ProgramRef;
  workflows: WorkflowCost[];
}

export interface Change {
  path: string;
  text: string;
}

export interface DiffView {
  format: typeof VIEW_FORMAT;
  kind: "diff";
  from: ProgramRef;
  to: ProgramRef;
  /** Changes a person must approve (§13.2): authority widened, budgets raised, criteria removed or changed, irreversible effects. */
  governance: Change[];
  behavior: Change[];
  unchanged: string[];
}

/**
 * What a governance change (§13.2) is, as a machine reads it. The diff shows only each change's text;
 * `mandate.apply_patch` and `mandate patch` report the kind with it (governanceChanges).
 */
export type GovernanceChangeKind =
  /** Authority widened: a capability added or widened, or one more held by an agent or a workflow. */
  | "capability_added"
  | "budget_increased"
  /** A criterion removed, or a whole contract with its criteria. */
  | "criterion_removed"
  /** A criterion checked by another method. */
  | "criterion_changed"
  | "require_changed"
  | "irreversible_added"
  | "system_model_changed"
  | "envelope_changed"
  | "remote_agent_added"
  | "remote_binding_changed"
  /** A definition replaced by one of another kind under the same name. */
  | "kind_changed";

/** A governance change with its kind. */
export interface KindedChange extends Change {
  kind: GovernanceChangeKind;
}

/** What a map runs: its bounds, the delegations of its body, and what it hands each item. */
export interface CardMap {
  bind: string;
  over: string;
  /** The most items; null when the map has no `max` and the envelope's `agents` bounds it at run time. */
  max: number | null;
  par: number;
  delegates: string[];
  /** Each capability of its `with caps`: what it is written as, its kinds, a static scope, and whether the item narrows it. */
  handed: Array<{ cap: string; kinds: string[]; scope: string[] | null; by_item: boolean }>;
}

/** A `plan`: its lead and the budget the lead's own delegation reserves. */
export interface CardPlan {
  lead: string;
  budget: string;
  from: "call" | "skill" | "agent" | "none";
  numbers: { spend: { micros: number; currency: string } | null; tokens: number | null; time_ms: number | null; steps: number | null; agents: number | null };
}

/** One dimension of the envelope's budget, beside the static part's upper bound. */
export interface CardBudgetRow {
  dimension: "spend" | "tokens" | "time" | "steps" | "agents";
  /** For spend, the currency; amounts are then in micro-units. */
  currency: string | null;
  unit: "micros" | "tokens" | "ms" | "steps" | "agents";
  /** null when the envelope does not bound this dimension. */
  envelope: number | null;
  static: number;
  /** What sub-programs may claim: the envelope less the static part; null without a limit. */
  left: number | null;
  text: { envelope: string; static: string; left: string };
}

export interface CardMember {
  member: string;
  keys: number;
}

export interface CardWait {
  role: string;
  /** How it waits: human.approve, human.ask, escalate human(…), supervise escalate(…), a change set's approval. */
  kind: string;
  /** The definition it is in: the workflow, a function it calls, a contract it verifies against. */
  def: string;
  in: string;
  path: string;
  members: string[];
}

export interface CardView {
  format: typeof VIEW_FORMAT;
  kind: "card";
  program: ProgramRef;
  workflow: string;
  /** The package hash an approval of this envelope is signed for (hash.ts packageHash). */
  package: string;
  /** What it does. */
  does: { steps: string[]; maps: CardMap[]; plans: CardPlan[] };
  /** What it can touch: the envelope's capabilities, opened. */
  touches: Authority & { caps: string[]; max_class: string; max_concurrent: number | null };
  /** The most it spends, per dimension. */
  spends: CardBudgetRow[];
  /** When it asks whom. */
  asks: { waits: CardWait[]; approvals: Array<{ effect: string; role: string; members: string[] }> };
  /** Who approves it, and who may amend it. */
  approves: { role: string | null; description: string | null; lock: boolean; members: CardMember[]; bound: boolean; text: string };
}

// ── The run-time authority decisions ────────────────────────────────────────────────────────────────────────────────

/**
 * A refusal: the fault the interpreter raises, `Fault(tag, args)`, whose message is made from the tag and the
 * arguments alone. The arguments are plain JSON.
 */
export interface Refusal {
  tag: string;
  args: Json[];
}

/**
 * Where a command stands, as far as authority goes.
 *
 * - `bounds`: what the workflow whose body is running holds, in the order it writes them: its envelope's `caps`
 *   (the envelope the command stands under, for a delegation) or its own, each as the capability values it stands
 *   for. The interpreter reads them from the program and the run's epoch; no coverage is decided in reading them.
 * - `given`: inside a map's body, each map around the item's `with caps`, outermost first, as `mapScopes` gave
 *   them; empty outside a map.
 * - `handed`: inside a map's body, what the maps around it hand each delegation of the body, as `mapScopes` gave
 *   it; empty outside a map.
 */
export interface AuthorityContext {
  bounds: CapVal[];
  given: CapVal[][];
  handed: CapVal[];
}

export interface GrantInput {
  context: AuthorityContext;
  /**
   * The delegation to decide, or null to ask only what is available in the context. A `delegation` that is absent
   * is read as null.
   *
   * - `agent`: the agent's name, named in a refusal.
   * - `held`: what the agent declares it holds (its `caps`), as capability values, in its order.
   * - `remote`: whether the agent is remote: a remote agent is handed a map's `with caps` whatever it holds (step
   *   3). Nothing else differs: its `own` and its `held` are held to the context as any agent's are.
   * - `own`: the delegation's own `with caps`, evaluated (a narrowing at run time as `narrow` gave it), in order.
   */
  delegation: { agent: string; held: CapVal[]; remote: boolean; own: CapVal[] } | null;
}

/** A delegation `grant` decides. */
export type GrantDelegation = NonNullable<GrantInput["delegation"]>;

export type GrantOutput = { available: CapVal[] } | { granted: CapVal[] } | { refused: Refusal };

export interface NarrowInput {
  /** The one capability `c` of `c.narrow(…)`. */
  base: CapVal;
  /**
   * The values of the narrowing's arguments, in order, each as the interpreter evaluated it: a string, a list (whose
   * members are read one by one), or any other JSON value. While `complete` is false, the first ones only.
   */
  args: Json[];
  /**
   * Whether `args` holds every argument. The interpreter evaluates the arguments one at a time and asks after each
   * one with `complete: false`, so a refused value stops the evaluation where it stopped before; then once more,
   * with every argument and `complete: true`.
   */
  complete: boolean;
}

export type NarrowOutput = { caps: CapVal[] } | { partial: true } | { notText: number } | { refused: Refusal };

export interface MapScopesInput {
  /** The map's path, named in a refusal. */
  map: string;
  /** How many items run side by side: compared `> 1`, so that 1, 0 and any negative number mean "not side by side". */
  par: number;
  /** The context the map stands in. */
  context: AuthorityContext;
  /**
   * Each item's `with caps`, evaluated (a narrowing at run time as `narrow` gave it), in the order of the map's list;
   * an empty list for an item, or every item, of a map without `with caps`. While `complete` is false, the first
   * items only.
   */
  items: CapVal[][];
  /**
   * Whether `items` holds every item. The interpreter evaluates the items' `with caps` one item at a time and asks
   * after each with `complete: false`, so an item outside the context stops the evaluation where it stopped before;
   * then once more, with every item and `complete: true`.
   */
  complete: boolean;
}

/** What one item of a map stands in: its context's `given` and `handed`, or null when it is the map's own. */
export type ItemScopes = { given: CapVal[][]; handed: CapVal[] } | null;

export type MapScopesOutput = { items: ItemScopes[]; writes: CapVal[][] } | { partial: true } | { refused: Refusal };

export interface InFlightOverlapInput {
  /** The map's path, named in the refusal and compared with each sub-program's command. */
  map: string;
  /** Each item's writes, as `mapScopes` gave them, in the order of the map's list. */
  writes: CapVal[][];
  /**
   * The sub-programs in flight, in the order the run's journal lists them: each by the command it was admitted as,
   * with what its workflow may write (its write capabilities, in order).
   */
  programs: Array<{ command: string; writes: CapVal[] }>;
}

export type InFlightOverlapOutput = { overlap: Refusal | null };
