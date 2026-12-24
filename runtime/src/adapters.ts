// What the runtime asks of the outside world. Every
// nondeterministic step goes through one of these, and its result is journaled
// before the program sees it, so replay never calls them again (INV-09).

import type { Budget, Command, DataClass, RetryClass, SandboxRequirement, TypeExpr } from "@mandate/bridge";
import type { ConnectorGateway } from "./gateway.js";
import type { MxcAdapter } from "./sandbox.js";
import type { WorkspaceAdapter } from "./workspace.js";
import type { Value } from "./values.js";

export interface Cost {
  tokens?: number;
  steps?: number;
  spend?: { micros: number; currency: string };
}

export interface FaultValue {
  tag: string;
  args?: Value[];
}

/**
 * Result of a call that may cost money. `cost: "unknown"` means the provider
 * has not reported a charge yet (a timeout or cancellation): the reservation
 * then stays in place until the charge is settled (R16).
 */
export type Outcome = ({ ok: Value; cost?: Cost } | { error: FaultValue; cost?: Cost | "unknown" }) & {
  /** What produced the result, e.g. the model snapshot that answered (§5.2); journaled with the result. */
  meta?: Value;
};

/** A capability as handed to a delegate: constructor and scope. */
export interface CapGrant {
  ctor: string;
  scope?: string[];
}

export interface DelegateRequest {
  agent: string;
  skill: string;
  args: Value[];
  caps: CapGrant[];
  budget?: Budget;
  isolated: boolean;
  /** 0 for the first try; restarts reuse the operation and raise the attempt (§8.7). */
  attempt: number;
  /** With `delegate … timeout d`: when the attempt must have finished (epoch ms). A later result is discarded. */
  deadline?: number;
  commandId: string;
  /**
   * What the agent's sandbox must enforce, built from this delegation's grant
   * and time budget (§7.3, §7.5). Absent for remote agents, which run elsewhere.
   */
  sandbox?: SandboxRequirement;
}

export interface AgentAdapter {
  run(req: DelegateRequest): Promise<Outcome>;
  /**
   * What delivery a remote agent's server guarantees (§9.6, G12). A2A does
   * not require a server to deduplicate messages by id; unless the adapter
   * says its server does, a task sent twice may run twice. Absent: no such
   * guarantee.
   */
  remoteProfile?(agent: string): { idempotentMessages: boolean };
}

export interface InferRequest {
  type: TypeExpr;
  input: Value;
  using?: Value;
  /** The model tier of the capability the call runs under; the lock file maps it to a model. */
  tier?: string;
  commandId: string;
  /**
   * 0.6 (spec/library.md "What reaches a model", B28): the input is quoted for the model with `<` and `>` escaped,
   * so that no text in it closes the region it is quoted in. Absent for a package of 0.1 to 0.5, whose request is
   * the bytes it was.
   */
  escape?: boolean;
}

export interface ModelAdapter {
  infer(req: InferRequest): Promise<Outcome>;
  /** Upper-bound cost reserved before the call (§8.6: never the average). */
  upperBound(req: InferRequest): Cost | Promise<Cost>;
}

/** A tool an agent may call, as the model sees it (K8). */
export interface ToolSpec {
  name: string;
  description: string;
  input_schema: Value;
}

/**
 * One turn of an agent loop (§8.2, K7): the conversation so far, which only
 * ever grows, and the tools. The result is the model's message:
 * `{ content: [ … blocks ], stop_reason }`.
 */
export interface TurnRequest {
  tier: string;
  system: string;
  tools: ToolSpec[];
  messages: Value[];
  commandId: string;
  /** The agent whose loop it is. */
  agent?: string;
  /** What the chat's `open` returned for this delegation, when it keeps a conversation of its own (an executor session). */
  session?: Value;
  /** Whether the run was cancelled: a chat that waits on a remote turn asks it, to stop the turn (§16.1 Stop). */
  cancelled?: () => Promise<boolean>;
}

/** What a chat with sessions of its own opens for one delegation (K45): the first turn's system prompt and tools. */
export interface OpenRequest {
  agent: string;
  skill: string;
  tier: string;
  system: string;
  tools: ToolSpec[];
  /** The delegation's spend budget, which the session may also be capped at. */
  spend?: { micros: number; currency: string };
  commandId: string;
}

export interface TurnBound {
  /** What the turn reserves: its counted input and the output limit, priced with no cache hit. */
  cost: Cost;
  inputTokens: number;
  maxInputTokens: number;
}

/**
 * The model side of an agent loop. Its calls are made from the runtime
 * process, never from a sandbox (K7). A chat that keeps the conversation
 * elsewhere, such as a Managed Agents session (K45), opens it once per
 * delegation and closes it when the loop ends; both are journaled steps of
 * the delegation, so replay opens nothing (INV-09).
 */
export interface ChatModel {
  turnBound(req: TurnRequest): Promise<TurnBound>;
  turn(req: TurnRequest): Promise<Outcome>;
  open?(req: OpenRequest): Promise<Outcome>;
  close?(session: Value, commandId: string): Promise<Outcome>;
}

/**
 * An executor the lock binds agents to (K45), such as Claude Managed Agents:
 * the agents it runs, each through a chat of its own, and its
 * ValidateBinding (§16.1), asked before every run.
 */
export interface Executor {
  name: string;
  chats: Record<string, ChatModel>;
  validateBinding(): Promise<{ supported: true } | { unsupported: string }>;
}

export interface VerifyRequest {
  method: string;
  args: Value[];
  named: Record<string, Value>;
  contract: string;
  criterion: string;
  /**
   * The system the run works on: its components, with
   * the commit the run started from, and its interfaces. Boundary checks
   * (test.suite_each, test.contract, test.integration, test.ci) read it.
   */
  system?: SystemFacts;
  /**
   * 0.6 (spec/library.md "What reaches a model", B28): what the check quotes for a model (a review's diff) is quoted
   * with `<` and `>` escaped, so that no file's text closes the region it is quoted in. Absent for a package of 0.1
   * to 0.5, whose request, to a verifier in this process or another, is the bytes it was.
   */
  escape?: true;
}

export interface SystemFacts {
  components: Record<string, { repo: string; root: string; base: string | null; lang: string; build: Command[]; test: Command[]; provides: string[]; consumes: string[] }>;
  interfaces: Record<string, { protocol: string; spec: string; provider: string | null }>;
}

/** A run's components by name: repository, working copy root, and the base commit the run started from. */
export type RunComponents = Record<string, { repo: string; root: string; base: string }>;

/**
 * What a check ran against (§10.3 `subject`): the files of the working copy
 * by path and content digest. Evidence is bound to it: an action that would
 * apply a file with other bytes than the ones tested is refused (G01).
 */
export interface CheckSubject {
  files: Record<string, string>;
}

/** An output of a check, kept as an artifact of the run and listed in its evidence (§10.3). */
export interface CheckLog {
  /** e.g. `test_log`, `review`, `diff`. */
  kind: string;
  /** e.g. `before` / `after` for red-then-green, a suite's name for a suite. */
  phase?: string;
  /** e.g. `pass` / `fail`. */
  result?: string;
  content: string;
  mediaType?: string;
}

export interface CheckResult {
  passed: boolean;
  detail?: Value;
  cost?: Cost;
  subject?: CheckSubject;
  /** Who checked and where, e.g. `{ kind: "runtime", handler: "…@0.2", sandbox: "mxc:process" }`. */
  producer?: Value;
  logs?: CheckLog[];
}

/**
 * Where a check belongs, beside its request: the run, and the part of the criterion it checks (the part's path in
 * the program, which names its evidence record with the run, the method and the result). A verifier that attests
 * its checks names both in what it signs (attestation.ts); one that does not ignores them. It is not part of the
 * request, whose digest is the check's identity in the journal.
 */
export interface CheckBinding {
  run: string;
  part: string;
}

export interface VerifierAdapter {
  /** A check that costs something (a model review) is reserved first, like any model call (§8.6). */
  upperBound?(req: VerifyRequest): Promise<Cost | undefined>;
  check(req: VerifyRequest, binding?: CheckBinding): Promise<CheckResult>;
}

/** How a run touches the outside world: recorded in its manifest. */
export type RunMode = "design" | "read_only" | "live";

/** One declared read: the query and the row's fields with their classes come from the program. */
export interface ReadRequest {
  environment: string;
  read: string;
  /** The component whose data it reads. */
  from: string;
  query: { sql: string } | { logs: Value };
  params: Record<string, Value>;
  maxRows: number;
  /** Every field of the row type and its data class. */
  fields: Record<string, DataClass>;
  /** The highest class the caller may receive; fields above it come back masked. */
  maxClass: DataClass;
  commandId: string;
}

/**
 * The read broker. Its result is
 * `{ rows, masked, as_of, truncated, row_count }`; rows hold only the
 * declared fields, masked ones as `{ $masked: class }`.
 */
export interface ReadBroker {
  describe(): { id: string; digest: string };
  query(req: ReadRequest): Promise<Outcome>;
  /**
   * For sample reads (0.6, spec/library.md "Run modes and samples"): the sample result of a connector's read tool,
   * by `<module>.<connector>.<tool>`, as `structuredContent` would carry it; undefined when there is none.
   */
  tool?(name: string): Value | undefined;
}

/** Read-only std calls (fs.read_text, net.https.get, …). */
export interface ReadAdapter {
  call(name: string, args: Value[], named: Record<string, Value>): Promise<Outcome>;
}

export interface ToolContract {
  id: string;
  /** Digest of the adapter's immutable contract; part of every action digest. */
  digest: string;
  retryClass: RetryClass;
}

/** A file an action will apply, as its adapter's `prepare` read it. */
export interface PreparedFile {
  path: string;
  content: string;
  mediaType?: string;
}

/** A frozen file of a prepared action: stored at prepare, sent from the store at execute (§8.8). */
export interface ActionArtifact {
  path: string;
  ref: string;
  digest: string;
  content: Uint8Array;
}

export interface PreparedAction {
  effect: string;
  params: Value;
  actionDigest: string;
  operationKey: string;
  /** The files the action applies, exactly as they were frozen at prepare. */
  artifacts?: ActionArtifact[];
}

export interface AuthorizationContext {
  authorizationId: string;
  decidedBy: string;
}

/** What a program binds an effect to: for `git.*`, the repositories of its `git.pr(…)` capabilities. */
export interface Binding {
  repos: string[];
}

/** Tool adapter contract (§16.1). Silence, a timeout or an HTTP 500 is `unknown`, never `notApplied`. */
export interface ToolAdapter {
  describe(): ToolContract;
  /** Whether this adapter can serve the program's binding; asked before a run starts. */
  validateBinding?(binding: Binding): Promise<{ supported: true } | { unsupported: string }>;
  /**
   * Checks the parameters and reads what the action will apply. Files it
   * returns are frozen into the artifact store and the action digest (§8.8),
   * so `execute` sends those bytes, whatever happens to the working copy.
   */
  prepare(params: Value): Promise<{ prepared: true; artifacts?: PreparedFile[] } | { rejected: string }>;
  /**
   * `sent.before` says whether this operation was sent before (a resend after a crash, or after a reconciliation):
   * an adapter that could prove a first request did nothing cannot prove it of the operation then. It is given to a
   * connector's adapter, and in a run of a package of 0.8 to every adapter; an adapter that wraps another passes it on,
   * for without it the GitHub adapters answer as in a run of 0.1 to 0.7. `denied`, beside
   * `unknown`, is the egress proxy's reason when it denied the request (a connector's adapter, spec/library.md "Egress").
   */
  execute(action: PreparedAction, auth: AuthorizationContext, operationKey: string, sent?: { before: boolean }): Promise<{ confirmed: Value } | { rejected: string } | { unknown: string; denied?: string }>;
  reconcile(operationKey: string): Promise<{ applied: Value } | { notApplied: string } | { unknown: string; denied?: string }>;
  /** Stops an operation if it has not taken effect: Cancelled with proof, or TooLate with its receipt. */
  cancel?(operationKey: string): Promise<{ cancelled: string } | { tooLate: Value } | { unknown: string }>;
}

export interface Clock {
  now(): number;
  sleep(ms: number): Promise<void>;
}

/**
 * Agent loops (§8.2, K7). When present, a bodiless skill of a local agent runs
 * as a loop in the runtime process: the model through `chat`, each tool call
 * in a sandbox from `sandbox`. Without it, `agents` answers a delegation in one
 * call (the simulation).
 */
export interface LoopAdapters {
  chat: ChatModel;
  sandbox: MxcAdapter;
  /** How often a running tool call checks whether its run was cancelled, to stop the sandbox (§16.1 Stop). Default 1000 ms. */
  stopPollMs?: number;
  /** The executor the lock binds some agents to; their loops talk to its chats, and their tools still run in `sandbox`. */
  executor?: Executor;
}

export interface Adapters {
  agents: AgentAdapter;
  loop?: LoopAdapters;
  model: ModelAdapter;
  verifier: VerifierAdapter;
  reads: ReadAdapter;
  /** External effects by name, e.g. `git.open_pr`. */
  tools: Record<string, ToolAdapter>;
  /** Working copies of a system model's components (B3); needed by a run that works on components. */
  workspace?: WorkspaceAdapter;
  /** Declared reads of an environment (B6), for `read_only` and `live` runs. */
  broker?: ReadBroker;
  /** Sample rows answering declared reads in `design` runs (B6). */
  samples?: ReadBroker;
  clock: Clock;
  random(): number;
  /** Cuts what this runtime holds open outside itself for a run, a tenant or everything: sessions, sandboxes. */
  revoke?(scope: { run: string } | { tenant: string } | { all: true }): Promise<void>;
  /**
   * The egress proxy the control plane's gateways and the sandboxes go through (spec/boundary.md "The egress proxy"):
   * `ready` refuses a start when the proxy does not answer, or lacks a gateway's credential or one the package's lock
   * binds (`egress_unavailable`); it asks the proxy only when a gateway is on or the package needs it. `close` closes
   * the sessions this runtime opened and its admin connection.
   */
  egress?: { ready(need?: EgressNeed): Promise<void>; close(): Promise<void> };
  /**
   * How a connector's requests leave (0.6, spec/library.md "Egress"): a `fetch` for the connector's gateway. The
   * CLI's sends through the egress proxy, in a gateway session of the connector's own; a runtime built in code may
   * give one of its own, as tests do. Without it a package that can call a connector does not start
   * (`no_egress_for_connector`).
   */
  connectors?: { fetch(gateway: ConnectorGateway): (url: string, init: RequestInit) => Promise<Response> };
}

/**
 * What a package needs of the egress proxy: whether a local agent's sandbox reaches a host, and each credential its
 * lock binds to an agent's requests to a host.
 */
export interface EgressNeed {
  hosts: boolean;
  credentials: Array<{ agent: string; host: string; credential: string }>;
  /** 0.6: the credential the lock binds to each connector the package can call; absent when it has none. */
  connectors?: Array<{ connector: string; host: string; credential: string }>;
}
