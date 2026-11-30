import type { Progress, TypeExpr } from "./ir.js";
import type { DataClass, ProfileLevel, StdEffect, StdFn } from "./types.js";

// ── The IR ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * Every language version the reference compiler read. 0.2 adds the agent loop
 * strategy and its progress thresholds (`loop`, `progress`). 0.3 adds the
 * system model (`component`, `interface`, `environment`) and change sets
 * (design doc 9). 0.4 adds roles, the envelope, `map` and `plan`
 * (spec/envelope.md). 0.5 reads `methods` in `net.https` (spec/boundary.md);
 * its IR has no new shape. An older program reads and hashes exactly as before.
 */
export const LANGUAGE_VERSIONS = ["mandate/0.1", "mandate/0.2", "mandate/0.3", "mandate/0.4", "mandate/0.5"] as const;

export const INTERFACE_PROTOCOLS = ["openapi", "mcp_tools", "oauth", "event", "db_schema"] as const;

export const PROGRESS_DEFAULTS: Required<Progress> = { window: 8, repeats: 3, stall: 5 };

/**
 * The dimensions of a budget. Whatever adds budgets up, compares two of them
 * or reserves one walks this list, so a dimension is added in one place.
 */
export const BUDGET_DIMENSIONS = ["tokens", "steps", "time", "spend", "agents"] as const;

// ── Limits ──────────────────────────────────────────────────────────────────────────────────────────────────────────

// Reference-profile resource limits (Doc 4 §3.4), the same in every language
// version from 0.1 to 0.5. These bound what the checker accepts; they are
// not scale claims.
export const LIMITS = {
  /** Source size in bytes (UTF-8). */
  sourceBytes: 1024 * 1024,
  /** JSON nesting depth of the canonical IR. */
  jsonDepth: 64,
  /** Number of top-level definitions in one program. */
  definitions: 64,
  /** Expanded static node count (enforced by the static checks in 0.1 step 2). */
  expandedNodes: 1000,
} as const;

// ── The lock ────────────────────────────────────────────────────────────────────────────────────────────────────────

/**
 * The lock format this compiler writes. It reads 0.2, which has no bindings, 0.3, which has no members or roles,
 * and 0.4, which has no host, isolation or egress.
 */
export const LOCK_FORMAT = "mandate/lock/0.5";

export const LOCK_FORMATS = ["mandate/lock/0.2", "mandate/lock/0.3", "mandate/lock/0.4", "mandate/lock/0.5"] as const;

/** The lock fields of format 0.5 (spec/boundary.md "Lock 0.5"). */
export const LOCK_FIELDS_0_5 = ["host", "isolation", "egress"] as const;

// ── Paths ───────────────────────────────────────────────────────────────────────────────────────────────────────────

const CH = "[^/\\\\:\\x00]";

const FIRST = "[^/\\\\:\\x00.]";

// A segment that is not `.` or `..`, written without lookahead so that a
// model provider's structured output accepts it.
const SEGMENT = `(${FIRST}${CH}*|\\.${FIRST}${CH}*|\\.\\.${CH}+)`;

/** The rule as a JSON Schema `pattern` (ECMA 262). */
export const PATH_PATTERN = `^${SEGMENT}(/${SEGMENT})*$`;

// ── Governance-class files ──────────────────────────────────────────────────────────────────────────────────────────

/** The kinds of governance-class file, in the order views list them. */
export const GOVERNANCE_KINDS = ["ci", "lockfile", "agent_settings", "mandate", "code_owners", "component"] as const;

// ── The standard library ────────────────────────────────────────────────────────────────────────────────────────────

/**
 * A table keyed by names a program writes. It has no prototype, so a name
 * such as `toString` or `constructor` is not an entry of it.
 */
function table<T>(entries: Record<string, T>): Record<string, T> {
  return Object.assign(Object.create(null) as Record<string, T>, entries);
}

export const DATA_CLASSES: DataClass[] = ["public", "internal", "confidential", "restricted"];

const t = (ref: string, ...args: TypeExpr[]): TypeExpr => (args.length ? { ref, args } : { ref });

const UNKNOWN: TypeExpr = { ref: "?" };

/** Std effects called with `effect name(…)`. Critical ones expand to prepare → authorize → commit. */
export const STD_EFFECTS: Record<string, StdEffect> = table({
  "git.open_pr": { params: [t("Verified", UNKNOWN)], returns: UNKNOWN, critical: true, cap: "git.pr" },
  "git.close_pr": { params: [UNKNOWN], returns: UNKNOWN, critical: true, cap: "git.pr" },
  "git.comment": { params: [UNKNOWN, t("Text")], returns: UNKNOWN, critical: true, cap: "git.pr" },
  "git.merge": { params: [t("Verified", UNKNOWN)], returns: UNKNOWN, critical: true, irreversible: true, cap: "git.pr", compensation: "git.revert" },
  "git.revert": { params: [UNKNOWN], returns: UNKNOWN, critical: true, cap: "git.pr" },
  "money.spend": { params: [t("Money")], returns: t("Receipt", UNKNOWN), critical: true, cap: "money.spend" },
  // A release of a component's verified change into an environment, and a schema migration there (doc 9 §9, L4).
  deploy: { params: [t("Verified", UNKNOWN), UNKNOWN], returns: t("Receipt", UNKNOWN), critical: true, irreversible: true, cap: "env.deploy" },
  migrate: { params: [t("Verified", UNKNOWN), UNKNOWN], returns: t("Receipt", UNKNOWN), critical: true, irreversible: true, cap: "env.migrate" },
});

/** Std functions by dotted path. Reads from the outside world are Untrusted (§5.2, §8.11). */
export const STD_FNS: Record<string, StdFn> = table({
  "fs.read_text": { returns: t("Untrusted", t("Text")), effects: ["Fs.Read"] },
  "fs.list": { returns: t("Untrusted", t("List", t("Path"))), effects: ["Fs.Read"] },
  "fs.write_text": { returns: t("Bool"), effects: ["Fs.Write"] },
  "net.https.get": { returns: t("Untrusted", t("Bytes")), effects: ["Net"] },
  "human.ask": { returns: t("Untrusted", t("Text")), effects: ["Human"] },
  "human.approve": { returns: t("Approval"), effects: ["Human"] },
  "time.now": { returns: t("Time"), effects: ["Time"] },
});

/** std.decision policy functions (§8.10, D2): Inferred<Decision<T>> → DecisionOutcome<T>. */
export const DECISION_POLICIES = new Set(["threshold", "top_margin", "abstain_if"]);

// ── The ACS target ──────────────────────────────────────────────────────────────────────────────────────────────────

export const ACS_TARGET_FORMAT = "mandate/acs-target/0.1";

/** The ACS manifest contract the target writes; the engine AGT 5.0 pins (agent-control-spec 0.4.0-alpha.4) reads it. */
export const ACS_VERSION = "0.4.0-alpha.1";

// ── The Managed Agents binding ──────────────────────────────────────────────────────────────────────────────────────

export const MA_BINDING_FORMAT = "mandate/binding/managed-agents/0.1";

/** The beta the binding was deployed under; a binding for another beta is refused, not translated. */
export const MA_BETA = "managed-agents-2026-04-01";

/**
 * The guarantee profile of a bridge binding, by guarantee. It is written into
 * the binding, so a person approves it with the package, and checked against
 * this table: a binding that claims more than this implementation gives is
 * refused (E0903).
 */
export const MA_BRIDGE_PROFILE: Record<string, ProfileLevel> = {
  "package.identity": "full",
  "static.checks": "full",
  "caps.paths_commands": "full",
  "caps.network": "full",
  "parallel.isolation": "full",
  "model.pinning": "full",
  "model.max_class": "partial",
  "budget.tokens_spend": "full",
  "budget.steps": "full",
  "budget.time": "full",
  "loop.progress": "full",
  "journal.turns": "full",
  "replay.no_adapter": "full",
  "evidence.verifier": "full",
  "effects.prepare_authorize_commit": "full",
  "credentials.control_plane": "full",
  "cancel": "partial",
};

// ── The sandbox ─────────────────────────────────────────────────────────────────────────────────────────────────────

export const SANDBOX_REQUIREMENT_FORMAT = "mandate/sandbox-requirement/0.1";

/** The requirement of a 0.5 program (spec/boundary.md "Sandbox requirement 0.2"). */
export const SANDBOX_REQUIREMENT_FORMAT_0_2 = "mandate/sandbox-requirement/0.2";

/** Isolation levels, weakest first (spec/boundary.md "Isolation level and host fitness"). */
export const ISOLATION_LEVELS = ["process", "user_kernel", "microvm", "dedicated_host"] as const;

export const SANDBOX_DENIALS_FORMAT = "mandate/sandbox-denials/0.1";

// ── Views, diffs and the card ───────────────────────────────────────────────────────────────────────────────────────

export const VIEW_FORMAT = "mandate/view/0.1";
