// PostgreSQL access. The journal, budget ledger, actions and
// authorizations live in PostgreSQL, which is the authority for them: every
// decision that must be atomic (reserve + dispatch record, consume an
// authorization, cancel vs dispatch) is one transaction that first locks the
// run's row, so writers of the same run are serialized.
//
// Two drivers share one interface: node-postgres for a server (production,
// and CI against a real PostgreSQL), and PGlite, PostgreSQL compiled to
// WebAssembly, for in-process tests and local runs without a server.

import { mkdirSync } from "node:fs";
import { PGlite } from "@electric-sql/pglite";
import pg from "pg";

export type Row = Record<string, unknown>;

export interface Tx {
  query<T extends Row = Row>(sql: string, params?: unknown[]): Promise<T[]>;
}

export interface Db extends Tx {
  /** Runs `fn` in one transaction; any throw rolls it back. */
  tx<T>(fn: (tx: Tx) => Promise<T>): Promise<T>;
  close(): Promise<void>;
}

export const SCHEMA = `
create table if not exists packages (
  package_hash text primary key,
  program jsonb not null,
  lock jsonb not null
);
create table if not exists runs (
  run_id text primary key,
  tenant text not null,
  package_hash text not null references packages(package_hash),
  workflow text not null,
  input jsonb not null,
  policy jsonb not null,
  state text not null,
  revision integer not null default 0,
  fence integer not null default 0,
  cancel_requested boolean not null default false,
  waiting jsonb,
  attention jsonb,
  result jsonb,
  error jsonb,
  summary jsonb,
  created_at bigint not null,
  updated_at bigint not null
);
create table if not exists events (
  run_id text not null references runs(run_id),
  seq integer not null,
  type text not null,
  data jsonb not null,
  at bigint not null,
  primary key (run_id, seq)
);
create table if not exists commands (
  run_id text not null references runs(run_id),
  command_id text not null,
  kind text not null,
  state text not null,
  fence integer not null,
  request_digest text not null,
  label text,
  result jsonb,
  error jsonb,
  cost jsonb,
  payload_purged boolean not null default false,
  primary key (run_id, command_id)
);
create table if not exists budgets (
  run_id text not null references runs(run_id),
  dimension text not null,
  limit_value bigint not null,
  settled bigint not null default 0,
  primary key (run_id, dimension)
);
create table if not exists reservations (
  run_id text not null,
  command_id text not null,
  dimension text not null,
  amount bigint not null,
  state text not null,
  primary key (run_id, command_id, dimension)
);
create table if not exists actions (
  operation_key text primary key,
  run_id text not null references runs(run_id),
  command_id text not null,
  effect text not null,
  action_digest text not null,
  params jsonb not null,
  retry_class text not null,
  state text not null,
  receipt jsonb,
  detail jsonb
);
create table if not exists authorizations (
  authorization_id text primary key,
  run_id text not null references runs(run_id),
  action_digest text not null,
  decided_by text not null,
  expires_at bigint,
  consumed_by text unique
);
create table if not exists evidence (
  evidence_id text primary key,
  run_id text not null references runs(run_id),
  contract text not null,
  criterion text not null,
  method text not null,
  passed boolean not null,
  detail jsonb
);
create table if not exists inbox (
  tenant text not null,
  sender text not null,
  message_id text not null,
  payload_digest text not null,
  received_at bigint not null,
  primary key (tenant, sender, message_id)
);
create table if not exists outbox (
  operation_key text primary key references actions(operation_key),
  run_id text not null,
  state text not null,
  attempts integer not null default 0
);
create table if not exists artifacts (
  tenant text not null,
  run_id text not null,
  digest text not null,
  size bigint not null,
  media_type text not null,
  created_at bigint not null,
  primary key (tenant, run_id, digest)
);
create table if not exists rate_buckets (
  key text primary key,
  tokens double precision not null,
  updated_at bigint not null
);
alter table commands add column if not exists throttled integer not null default 0;
alter table commands add column if not exists inside text;
alter table commands add column if not exists package text;
alter table actions add column if not exists artifacts jsonb;
alter table evidence add column if not exists subject jsonb;
alter table evidence add column if not exists record jsonb;
alter table evidence add column if not exists key_id text;
alter table evidence add column if not exists signature text;
alter table packages add column if not exists modules jsonb;
alter table packages add column if not exists libraries jsonb;
alter table runs add column if not exists manifest jsonb;
alter table runs add column if not exists manifest_hash text;
create table if not exists changesets (
  set_key text primary key,
  run_id text not null references runs(run_id),
  command_id text not null,
  set_digest text not null,
  members jsonb not null,
  state text not null,
  detail jsonb
);
alter table changesets add column if not exists summary jsonb;
create table if not exists workspace_claims (
  root text primary key,
  run_id text not null,
  claimed_at bigint not null
);
create table if not exists decisions (
  decision_id text primary key,
  package_hash text not null,
  run_id text,
  command_id text,
  kind text not null,
  member text not null,
  role text,
  key_id text not null,
  record jsonb not null,
  signature text not null,
  accepted_at bigint not null
);
alter table events add column if not exists hash text;
create table if not exists journal_anchors (
  run_id text not null references runs(run_id),
  seq integer not null,
  hash text not null,
  at bigint not null,
  key_id text not null,
  signature text not null,
  primary key (run_id, seq)
);
create table if not exists halts (
  halt_id text primary key,
  tenant text,
  reason text,
  halted_by text,
  halted_at bigint not null,
  lifted_by text,
  lifted_at bigint
);
create table if not exists otel_cursors (
  endpoint text not null,
  run_id text not null,
  seq integer not null,
  at bigint not null,
  primary key (endpoint, run_id)
);
create table if not exists notify_cursors (
  channel text not null,
  run_id text not null,
  seq integer not null,
  at bigint not null,
  start_seq integer not null default 0,
  pending integer,
  attempts integer not null default 0,
  retry_at bigint,
  primary key (channel, run_id)
);
alter table notify_cursors add column if not exists claim text;
alter table packages add column if not exists is_07 boolean;
create table if not exists notify_channels (
  channel text primary key,
  at bigint not null
);
create table if not exists notify_dead (
  channel text not null,
  run_id text not null,
  seq integer not null,
  attempts integer not null,
  reason text not null,
  at bigint not null,
  primary key (channel, run_id, seq)
);
alter table runs add column if not exists operation_scheme text;
create table if not exists operations (
  claim_key text primary key,
  tenant text not null,
  destination text not null,
  params_digest text not null,
  effect text not null,
  owner_run text not null,
  owner_operation text not null unique,
  state text not null check (state in ('claimed', 'confirmed')),
  receipt jsonb,
  receipt_digest text,
  confirmed_run text,
  confirmed_seq integer,
  confirmed_hash text,
  check (
    (state = 'claimed' and receipt is null and receipt_digest is null and confirmed_run is null and confirmed_seq is null and confirmed_hash is null)
    or (state = 'confirmed' and receipt is not null and receipt_digest is not null and confirmed_run is not null and confirmed_seq is not null and confirmed_hash is not null)
  )
);
create index if not exists runs_tenant_state on runs (tenant, state);
-- 0.7: ListWaits reads the waits that are open across all runs (spec/attention.md "ListWaits").
create index if not exists commands_waiting on commands (run_id) where state = 'waiting';
`;

/** Opens PostgreSQL at `url`, or an in-process PGlite database when `url` is absent. */
/**
 * A database: PostgreSQL for a `postgresql://` URL, PGlite in a directory for
 * `pglite:<dir>` (it outlives the process, so the control CLI can keep a run
 * between calls), and in-process PGlite without a URL.
 */
export async function openDb(url?: string, schema?: string): Promise<Db> {
  const db = url?.startsWith("pglite:") ? pgliteDb(url.slice("pglite:".length)) : url ? pgDb(url, schema) : pgliteDb();
  if (schema && url) await db.query(`create schema if not exists ${ident(schema)}`);
  for (const stmt of SCHEMA.split(";").map((s) => s.trim()).filter(Boolean)) await db.query(stmt);
  return db;
}

function ident(s: string): string {
  if (!/^[a-z_][a-z0-9_]*$/.test(s)) throw new Error(`Invalid schema name '${s}'.`);
  return s;
}

function pgliteDb(dataDir?: string): Db {
  if (dataDir) mkdirSync(dataDir, { recursive: true });
  const lite = dataDir ? new PGlite(dataDir) : new PGlite();
  const wrap = (q: Pick<PGlite, "query">): Tx => ({
    async query<T extends Row>(sql: string, params: unknown[] = []): Promise<T[]> {
      return (await q.query<T>(sql, params)).rows;
    },
  });
  return {
    ...wrap(lite),
    tx: (fn) => lite.transaction((t) => fn(wrap(t))),
    close: () => lite.close(),
  };
}

function pgDb(url: string, schema?: string): Db {
  const pool = new pg.Pool({ connectionString: url, ...(schema ? { options: `-c search_path=${ident(schema)}` } : {}) });
  const wrap = (c: pg.Pool | pg.PoolClient): Tx => ({
    async query<T extends Row>(sql: string, params: unknown[] = []): Promise<T[]> {
      return (await c.query(sql, params)).rows as T[];
    },
  });
  return {
    ...wrap(pool),
    async tx(fn) {
      const client = await pool.connect();
      try {
        await client.query("begin");
        const out = await fn(wrap(client));
        await client.query("commit");
        return out;
      } catch (e) {
        await client.query("rollback").catch(() => undefined);
        throw e;
      } finally {
        client.release();
      }
    },
    close: () => pool.end(),
  };
}

/** PostgreSQL returns bigint as a string (node-postgres) or a bigint (PGlite). */
export function num(v: unknown): number {
  return v === null || v === undefined ? 0 : Number(v);
}
