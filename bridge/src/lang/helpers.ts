import type { Budget, BudgetDimension, Expr, LanguageVersion } from "./ir.js";
import type { DataClass, Diagnostic, Location, Repair, Severity, SourceKind } from "./types.js";
import { DATA_CLASSES, LANGUAGE_VERSIONS, PATH_PATTERN } from "./constants.js";

// ── Reading and checking a program, its sub-programs and its amendments ─────────────────────────────────────────────

export function kindOf(file: string): SourceKind {
  return file.endsWith(".json") ? "json" : "mdt";
}

// ── Capabilities ────────────────────────────────────────────────────────────────────────────────────────────────────

/** Dotted path of a callee such as `fs.read` or `git.pr`, if it is one. */
export function calleePath(e: Expr): string | undefined {
  if (e.op === "var") return e.name;
  if (e.op === "field") {
    const base = calleePath(e.of);
    return base === undefined ? undefined : `${base}.${e.name}`;
  }
  return undefined;
}

// ── Diagnostics ─────────────────────────────────────────────────────────────────────────────────────────────────────

export function diag(
  code: string,
  message: string,
  at: Location = {},
  extra: { facts?: Record<string, unknown>; repair?: Repair[] } = {},
): Diagnostic {
  const severity: Severity = code.startsWith("W") ? "warning" : "error";
  const full = `MDT-${code}`;
  const d: Diagnostic = { code: full, severity, message, at, docs: `mandate explain ${full}` };
  if (extra.facts) d.facts = extra.facts;
  if (extra.repair) d.repair = extra.repair;
  return d;
}

export function hasErrors(diags: readonly Diagnostic[]): boolean {
  return diags.some((d) => d.severity === "error");
}

export function formatDiagnostic(d: Diagnostic, file?: string): string {
  const where = d.at.span ? `${file ?? "<input>"}:${d.at.span[0]}:${d.at.span[1]}` : (file ?? "<input>");
  const path = d.at.path !== undefined ? ` [${d.at.path}]` : "";
  return `${where}: ${d.severity} ${d.code}: ${d.message}${path}`;
}

// ── The IR ──────────────────────────────────────────────────────────────────────────────────────────────────────────

export function isLanguageVersion(v: unknown): v is LanguageVersion {
  return (LANGUAGE_VERSIONS as readonly unknown[]).includes(v);
}

/**
 * What a budget gives one dimension, as a number: tokens, steps and agents
 * as counts, time in milliseconds, spend in micro-units of its currency.
 */
export function budgetAmount(b: Budget | undefined, dim: BudgetDimension): number | undefined {
  switch (dim) {
    case "tokens":
      return b?.tokens;
    case "steps":
      return b?.steps;
    case "time":
      return b?.time?.ms;
    case "spend":
      return b?.spend?.micros;
    case "agents":
      return b?.agents;
  }
}

// ── Paths ───────────────────────────────────────────────────────────────────────────────────────────────────────────

const RE = new RegExp(PATH_PATTERN, "u");

/** Why `s` is not a Path, or undefined when it is one. */
export function pathProblem(s: string): string | undefined {
  if (RE.test(s)) return undefined;
  if (s === "") return "it is empty";
  if (s.includes("\0")) return "it contains NUL";
  if (s.includes("\\")) return "it contains `\\`; use `/`";
  if (s.includes(":")) return "it contains `:` (a drive or a stream)";
  if (s.startsWith("/")) return "it is absolute";
  if (s.endsWith("/") || s.includes("//")) return "it has an empty segment";
  return "it has a `.` or `..` segment";
}

export function isPath(s: unknown): s is string {
  return typeof s === "string" && RE.test(s);
}

// ── Governance-class files ──────────────────────────────────────────────────────────────────────────────────────────

/** A glob over `/`-separated paths: `**` any number of segments, `*` within a segment, `?` one character. */
export function globRegExp(glob: string): RegExp {
  let re = "";
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i]!;
    if (c === "*" && glob[i + 1] === "*") {
      const slash = glob[i + 2] === "/";
      re += slash ? "(?:[^/]+/)*" : ".*";
      i += slash ? 2 : 1;
    } else if (c === "*") re += "[^/]*";
    else if (c === "?") re += "[^/]";
    else re += c.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${re}$`);
}

// ── The standard library ────────────────────────────────────────────────────────────────────────────────────────────

export function classRank(c: DataClass): number {
  return DATA_CLASSES.indexOf(c);
}

// ── Documents ───────────────────────────────────────────────────────────────────────────────────────────────────────

/** Markdown inline text with its markup characters escaped. */
export function mdEscape(s: string): string {
  // Enough that nothing becomes emphasis, a link, an image, raw HTML or a table cell break.
  return s.replace(/[\\`*_[\]<>|~]/g, (m) => `\\${m}`).replace(/\r?\n/g, " ");
}

export function htmlEscape(s: string): string {
  return s.replace(/[&<>"']/g, (m) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[m]!);
}
