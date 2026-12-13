// What the upgrade check of language 0.8 (test/upgrade-0_8.test.ts) and the script that records its fixture
// (test/upgrade-record.test.ts) share: the two programs, the lock they run under, what is observed of them, and how a
// database's rows are written out and read back. Nothing here is specific to 0.8: the fixture is recorded by the
// release 1.0.0 (commit 3c4a87d), which has none of 0.8, and read by the code under test.

import { card, cardDoc, check, hashProgram, toHtml, toMarkdown, type Json, type Lock, type Program } from "@mandate/bridge";
import type { BlobBackend } from "../src/artifacts.js";
import type { Db } from "../src/db.js";
import { buildPackage } from "../src/runtime.js";

/** The workflow both programs hold: it asks one person one question, and ends with the answer. */
export const WORKFLOW = "Ask";

/** A program of 0.7 whose workflow has an owner: its card is approved by the accountant, and a run waits on a question. */
export const SOURCE_07 = `mandate @ 0.7

module test.upgrade @ 0.1

use std.{human, model}

role accountant "Accountant"

capability ModelStd = model.infer(tier: standard, max_class: internal)

workflow Ask(note: Text) -> Untrusted<Text>
  owner   accountant
  caps    ModelStd
  budget  { time: 5m, steps: 4, asks: 1 }
{
  stage ask "Ask the accountant"
  human.ask("Go on with {note}?", role: accountant)
}
`;

/** The same question in a program of 0.6, which has no owner and no card. */
export const SOURCE_06 = `mandate @ 0.6

module test.upgrade @ 0.1

use std.{human, model}

role accountant "Accountant"

capability ModelStd = model.infer(tier: standard, max_class: internal)

workflow Ask(note: Text) -> Untrusted<Text>
  caps    ModelStd
  budget  { time: 5m, steps: 4 }
{
  human.ask("Go on with {note}?", role: accountant)
}
`;

/** The lock of both programs: one member, the accountant. `keyId` is the id of the member's public key. */
export function lockOf(keyId: string): Lock {
  const models = { standard: { provider: "anthropic", model: "claude-opus-5-5", effort: "high", max_input_tokens: 8000, max_output_tokens: 1500 } };
  const tariffs = { "claude-opus-5-5": { currency: "USD", as_of: "2026-10-09", micros_per_mtok: { input: 4000000, output: 20000000, cache_read: 200000, cache_write: 5000000 } } };
  return { modules: {}, models, tariffs, members: { ana: { keys: [keyId] } }, roles: { accountant: ["ana"] } } as unknown as Lock;
}

/** What is observed of a program under a lock, as text, so that two runs of the code compare byte for byte. */
export interface Observed {
  /** The compiler's answer to a check of the text under the lock: `ok`, the diagnostics whole, and the program's hash. */
  check: string;
  /** The hash of the program (its IR), and of the package built from it and the lock. */
  program: string;
  package: string;
  /** The card of the workflow in Markdown and in HTML, for a program that has one (0.7); null otherwise. */
  card: string | null;
  cardHtml: string | null;
  /** The card's data as the compiler gives it, as JSON text; null without a card. */
  cardJson: string | null;
}

export function observed(source: string, lock: Lock): Observed {
  const language = /^mandate @ (\d+\.\d+)/.exec(source)![1]!;
  // The check and the card are given the lock as `mandate check --lock` and `mandate view --card --lock` are: with its format named,
  // the one of the program's language (0.6 and 0.7 each have a lock format; 0.8 has none of its own).
  const options = { lock: { lock: `mandate/lock/${language}`, ...lock } as unknown as Lock };
  const r = check(source, "mdt", options);
  if (!r.program) throw new Error(`the program does not read: ${JSON.stringify(r.diagnostics)}`);
  const program = r.program as Program;
  const withCard = String(program.language) === "mandate/0.7";
  return {
    check: JSON.stringify({ ok: r.ok, diagnostics: r.diagnostics, hash: hashProgram(program as unknown as Json).program }),
    program: hashProgram(program as unknown as Json).program,
    package: buildPackage(program, lock).hash,
    card: withCard ? toMarkdown(cardDoc(program, WORKFLOW, options)!) : null,
    cardHtml: withCard ? toHtml(cardDoc(program, WORKFLOW, options)!) : null,
    cardJson: withCard ? JSON.stringify(card(program, WORKFLOW, options)) : null,
  };
}

/** The tables of the store, parents first: the order a set of rows is written back in. */
export const TABLES_PARENTS_FIRST = ["packages", "decisions", "runs", "events", "commands", "budgets", "reservations", "actions", "authorizations", "evidence", "inbox", "outbox", "artifacts", "journal_anchors", "changesets", "workspace_claims", "rate_buckets", "halts", "notify_channels", "notify_cursors", "notify_dead", "otel_cursors"];

/** Every row of every table, by table: what the store holds, as JSON a later database can be given back. */
export async function dumpRows(db: Db): Promise<Record<string, unknown[]>> {
  const out: Record<string, unknown[]> = {};
  for (const table of TABLES_PARENTS_FIRST) {
    const rows = await db.query<{ rows: unknown[] }>(`select coalesce(jsonb_agg(to_jsonb(t)), '[]'::jsonb) as rows from ${table} t`);
    const list = rows[0]?.rows ?? [];
    if (list.length) out[table] = list;
  }
  return out;
}

/** Writes rows of `dumpRows` into an empty store, each table in its place. */
export async function restoreRows(db: Db, rows: Record<string, unknown[]>): Promise<void> {
  for (const table of TABLES_PARENTS_FIRST) {
    const list = rows[table];
    if (list) await db.query(`insert into ${table} select * from jsonb_populate_recordset(null::${table}, $1::jsonb)`, [JSON.stringify(list)]);
  }
}

/** The bytes of the artifacts the rows name (a run's stored facts, for one), by digest, in base64: they live outside the tables. */
export async function dumpBlobs(blobs: BlobBackend, rows: Record<string, unknown[]>): Promise<Record<string, string>> {
  const out: Record<string, string> = {};
  for (const row of (rows["artifacts"] ?? []) as Array<{ digest: string }>) {
    const bytes = await blobs.get(row.digest);
    if (!bytes) throw new Error(`no bytes stored for ${row.digest}`);
    out[row.digest] = Buffer.from(bytes).toString("base64");
  }
  return out;
}

/** Puts the bytes of `dumpBlobs` into a backend. */
export async function restoreBlobs(blobs: BlobBackend, stored: Record<string, string>): Promise<void> {
  for (const [digest, b64] of Object.entries(stored)) await blobs.put(digest, new Uint8Array(Buffer.from(b64, "base64")));
}
