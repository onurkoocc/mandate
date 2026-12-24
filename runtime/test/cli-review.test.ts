// `mandate review` (0.6; spec/library.md "The wait and the decision"): a review of a batch decided from a terminal.
// `mandate status` lists the open items by index with what each failed and who may waive it; one signed decision,
// `--waive` and `--decline`, decides every open item; a decision that breaks a rule is refused by name and the run
// stays at its revision; the decision taken is printed by `mandate decision` and checked by `mandate verify-decision`,
// which with `--waive` and `--decline` also checks that it decided those items. Every call is a separate CLI call over
// one PGlite database in a directory, as a person would make it.

import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { itemLabels, main, shownSafe, terminalDocument, terminalText } from "../src/cli.js";
import { openDb } from "../src/db.js";
import { relabel } from "./relabel.js";

const dir = mkdtempSync(join(tmpdir(), "mandate-cli-review-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const PROGRAM = relabel(`mandate @ 0.6

module cli.review @ 0.1

use std.{fs, human}

role accountant   "Accountant"
role finance_lead "Finance lead"

type Item = { key: Text, n: Int }

capability Notes = fs.read("/work/notes")

/// An item has a key, and is small unless a person waives that.
contract Small(i: Item) {
  accept keyed "The item has a key"
    by static len(i.key) >= 1
  accept small "The item is small"
    by static i.n < 10
    waive by accountant, finance_lead
}

/// Checks every item, and asks the accountant once about the large ones.
workflow Check(items: List<Item>) -> Int
  caps   Notes
  budget { time: 1h }
{
  let checked = map it in items max 5 {
    verify it against Small(it)
  }
  let reviewed = human.review(checked, role: accountant, deadline: 1d, escalate_to: finance_lead)
  len(reviewed.accepted)
}

/// Gives back the text it is given.
workflow Echo(t: Text) -> Text
  caps   Notes
  budget { time: 1h }
{
  t
}
`);

const CONFIG = join(dir, "mandate.runtime.json");
const KEYS = join(dir, "decision-keys");
writeFileSync(join(dir, "check.mdt"), PROGRAM);
writeFileSync(CONFIG, JSON.stringify({ database: "pglite:db", decisions: { keys: "decision-keys", mode: "signed" } }));

async function mandate(...args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  try {
    const code = await main([...args, "--config", CONFIG], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.stderr.write = write;
  }
}

const revisionOf = (out: string): string => out.match(/revision (\d+)/)![1]!;

/** A person's key, made by `mandate key new` in a directory of their own. */
async function person(name: string): Promise<{ key: string; id: string; pem: string }> {
  const home = join(dir, "people", name);
  mkdirSync(home, { recursive: true });
  const key = join(home, `${name}.key`);
  const made = await mandate("key", "new", "--out", key);
  expect(made.code, made.err).toBe(0);
  const id = made.out.match(/^key (sha256:[0-9a-f]{64})\n/)![1]!;
  return { key, id, pem: join(home, `${id.slice("sha256:".length)}.pem`) };
}

describe("untrusted text in a terminal", () => {
  it("writes every code point a terminal does not print as itself as a JSON escape, and nothing else", () => {
    const shown = terminalText("a\u202Eb\u0085c\u200Bd\u2028e\u2066f\u007Fg\u0007h\uFEFFi\u{E0001}j\uD800k");
    expect(shown).toBe("a\\u202Eb\\u0085c\\u200Bd\\u2028e\\u2066f\\u007Fg\\u0007h\\uFEFFi\\uDB40\\uDC01j\\uD800k");
    // What a terminal prints as itself stays: accents, other scripts, symbols, a space, an emoji.
    expect(terminalText("é ü 日本 → ✓ 😀")).toBe("é ü 日本 → ✓ 😀");
    // Within a JSON text, the result reads back as the same value.
    const text = JSON.stringify({ key: "x\u202Ey\u2029" });
    expect(JSON.parse(terminalText(text))).toEqual({ key: "x\u202Ey\u2029" });
  });

  it("shows a value with its texts quoted and escaped, inside a variant too; a document keeps its line feeds and tabs", () => {
    // JSON's own quoting already escapes C0 controls (ESC as \u001b, CR as \r); the rest is terminalText's.
    expect(shownSafe("ok\u001b[6A\r\n")).toBe('"ok\\u001b[6A\\r\\n"');
    expect(shownSafe({ $tag: "Rejected", $args: ["no\u202E", { a: "b\u0085" }] })).toBe('Rejected("no\\u202E", {"a":"b\\u0085"})');
    expect(shownSafe(42)).toBe("42");
    expect(terminalDocument("# Title\n\n\tcode \u001b[2J\u202E\r\n")).toBe("# Title\n\n\tcode \\u001B[2J\\u202E\\u000D\n");
  });
});

describe("mandate review", () => {
  it("lists the open items, refuses a decision that breaks a rule, takes one that keeps them, and verifies what it took", async () => {
    const ana = await person("ana");
    const ben = await person("ben");
    mkdirSync(KEYS);
    for (const p of [ana, ben]) copyFileSync(p.pem, join(KEYS, `${p.id.slice("sha256:".length)}.pem`));
    const lock = { lock: "mandate/lock/0.6", modules: {}, members: { ana: { keys: [ana.id] }, ben: { keys: [ben.id] } }, roles: { accountant: ["ana"], finance_lead: ["ben"] } };
    writeFileSync(join(dir, "mandate.lock.json"), JSON.stringify(lock));

    // Item 4's key holds what would move, reorder or hide the lines a reviewer reads in a terminal.
    const items = JSON.stringify({ items: [{ key: "a", n: 1 }, { key: "b", n: 20 }, { key: "", n: 30 }, { key: "d", n: 40 }, { key: "e\u202Ex\u0085\u200B\u2028\u2066", n: 50 }] });
    const started = await mandate("run", join(dir, "check.mdt"), "--workflow", "Check", "--input", items, "--run-id", "r1");
    expect(started.code, started.err).toBe(0);
    expect(started.out).toContain("run r1  Check  waiting");
    expect(started.out).toContain("waiting for: accountant to review 3 items that failed Small only where a person may waive it");
    expect(started.out).toContain('value (model output): {"key":"e\\u202Ex\\u0085\\u200B\\u2028\\u2066","n":50}');
    for (const raw of ["\u202E", "\u0085", "\u200B", "\u2028", "\u2066"]) expect(started.out).not.toContain(raw);
    expect(started.out).toContain("then finance_lead is asked");
    expect(started.out).toContain('item 1: unmet small ("The item is small"; waivable by accountant, finance_lead)');
    expect(started.out).toContain('value (model output): {"key":"b","n":20}');
    expect(started.out).toContain("declined without asking (they failed what no one may waive): 2");
    const r = revisionOf(started.out);
    expect(started.out).toContain(`decide: mandate review r1 --revision ${r} --key <your key file> --waive <indices> --decline <indices> (every open item once: 1,3,4)`);
    // What the reviewer reads with `show` (Markdown, to a terminal) holds the value escaped too; JSON keeps it as it is.
    for (const how of [["--role", "accountant"], []]) {
      const md = await mandate("show", "r1", ...how);
      expect(md.code, md.err).toBe(0);
      expect(md.out).toContain("e\\u202Ex\\u0085\\u200B\\u2028\\u2066");
      for (const raw of ["\u202E", "\u0085", "\u200B", "\u2028", "\u2066"]) expect(md.out).not.toContain(raw);
    }
    const asJson = await mandate("show", "r1", "--role", "accountant", "--format", "json");
    expect(JSON.stringify((JSON.parse(asJson.out) as { waiting: unknown }).waiting)).toContain("e\u202Ex\u0085\u200B\u2028\u2066");

    // Refused by name, each, and the run stays at its revision.
    const notInRole = await mandate("review", "r1", "--revision", r, "--key", ben.key, "--waive", "1,3,4");
    expect([notInRole.code, notInRole.err]).toEqual([1, expect.stringContaining("invalid_decision: not_in_role")]);
    const leftOut = await mandate("review", "r1", "--revision", r, "--key", ana.key, "--waive", "1,4");
    expect([leftOut.code, leftOut.err]).toEqual([1, expect.stringContaining("incomplete_review: It leaves open item 3 undecided")]);
    const declinedAlready = await mandate("review", "r1", "--revision", r, "--key", ana.key, "--waive", "1,2,3,4");
    expect([declinedAlready.code, declinedAlready.err]).toEqual([1, expect.stringContaining("incomplete_review: It names item 2")]);
    const stale = await mandate("review", "r1", "--revision", String(Number(r) - 1), "--key", ana.key, "--waive", "1,3,4");
    expect([stale.code, stale.err]).toEqual([1, expect.stringContaining("stale_revision")]);
    const notIndex = await mandate("review", "r1", "--revision", r, "--key", ana.key, "--waive", "one");
    expect([notIndex.code, notIndex.err]).toEqual([2, expect.stringContaining("--waive takes item indices")]);
    const unsigned = await mandate("review", "r1", "--revision", r, "--waive", "1,3,4");
    expect([unsigned.code, unsigned.err]).toEqual([2, expect.stringContaining("--key FILE is required")]);
    const status = await mandate("status", "r1");
    expect(revisionOf(status.out)).toBe(r);

    // Taken: the waived item is accepted on its waiver, which the status shows as such.
    const done = await mandate("review", "r1", "--revision", r, "--key", ana.key, "--waive", "3", "--decline", "1,4");
    expect(done.code, done.err).toBe(0);
    expect(done.out).toContain("run r1  Check  succeeded");
    expect(done.out).toContain("result: 2");
    expect(done.out).toContain("evidence Small.small: waived (waiver; signed)");
    const line = done.out.split("\n").find((l) => l.startsWith("decision review by ana as accountant: signed ("))!;
    expect(line).toBeDefined();
    const digest = line.match(/\((sha256:[0-9a-f]{64})\)$/)![1]!;

    // The decision, as its signed record, checked by anyone with Ana's public key and the items it decided.
    const record = await mandate("decision", "r1", digest);
    expect(record.code, record.err).toBe(0);
    const file = join(dir, "review-decision.json");
    writeFileSync(file, record.out);
    const verified = await mandate("verify-decision", file, "--key", ana.pem, "--waive", "3", "--decline", "1,4", "--lock", join(dir, "mandate.lock.json"));
    expect(verified.code, verified.out).toBe(0);
    expect(verified.out).toContain("review by ana as accountant");
    expect(verified.out).toContain("it waived 3 and declined 1,4");
    const other = await mandate("verify-decision", file, "--key", ana.pem, "--waive", "1,3");
    expect(other.code).toBe(1);
    expect(other.out).toContain("invalid: the review's decision did not waive 1,3 and decline nothing");

    // Every value status shows of a 0.6 run is quoted and escaped: a result, as an action's receipt or a fault would be.
    const echoed = await mandate("run", join(dir, "check.mdt"), "--workflow", "Echo", "--input", '{"t":"ok\\u001b[6A\\u001b[J\\r  item 1: unmet totals"}', "--run-id", "e1");
    expect(echoed.code, echoed.err).toBe(0);
    expect(echoed.out).toContain('result: "ok\\u001b[6A\\u001b[J\\r  item 1: unmet totals"');
    for (const raw of ["\u001b", "\r"]) expect(echoed.out).not.toContain(raw);

    const shown = await mandate("show", "r1");
    expect(shown.code, shown.err).toBe(0);
    expect(shown.out).toContain("## Review at /defs/Check/body/1/value");
    expect(shown.out).toContain("| Small.small | waiver | waived |");
  });
});

// ── the evidence lines of a report, tied to their items (G5-d) ──────────

/** The same checks over many items: one contract over a fixed limit, whatever item is verified; two contracts with one criterion's name. */
const ITEMS = relabel(`mandate @ 0.6

module cli.items @ 0.1

use std.{fs}

type Item = { key: Text, n: Int }

capability Notes = fs.read("/work/notes")

contract Positive(limit: Int) {
  accept bounded "The limit is positive" by static limit > 0
}

contract Keyed(i: Item) {
  accept ok "The item has a key" by static len(i.key) >= 1
}

contract Sized(i: Item) {
  accept ok "The item is small" by static i.n < 10
}

/// Verifies each item against the same contract arguments.
workflow Many(items: List<Item>) -> Int
  caps   Notes
  budget { time: 1h }
{
  let checked = map it in items max 5 {
    verify it against Positive(10)
  }
  len(checked)
}

/// Two contracts, one criterion name.
workflow Two(i: Item) -> Bool
  caps   Notes
  budget { time: 1h }
{
  let a = verify i against Keyed(i)
  let b = verify i against Sized(i)
  true
}
`);

/** The same loop in a program of 0.5, whose evidence records no value: every check of it has the same arguments. */
const LOOP_05 = `mandate @ 0.5

module cli.again @ 0.1

use std.{fs}

type Item = { key: Text, n: Int }

capability Notes = fs.read("/work/notes")

contract Positive(limit: Int) {
  accept bounded "The limit is positive" by static limit > 0
}

workflow Again(items: List<Item>) -> Int
  caps   Notes
  budget { time: 1h }
{
  let checked = map it in items max 5 {
    verify it against Positive(10)
  }
  len(checked)
}
`;

const evidenceLines = (out: string): string[] => out.split("\n").filter((l) => l.startsWith("evidence "));
const itemOf = (line: string): string | undefined => line.match(/ item ([0-9a-f]+)$/)?.[1];

describe("the evidence lines of a report (G5-d)", () => {
  // These run after `mandate review` above, under its lock and keys: Ana is the accountant.
  it("tie each check of a batch to its item, in the order of the items' digests, the same in two runs", async () => {
    writeFileSync(join(dir, "items.mdt"), ITEMS);
    const items = JSON.stringify({ items: [{ key: "c", n: 3 }, { key: "a", n: 1 }, { key: "b", n: 2 }, { key: "a", n: 1 }] });
    const runs = [];
    for (const id of ["m1", "m2"]) {
      const r = await mandate("run", join(dir, "items.mdt"), "--workflow", "Many", "--input", items, "--run-id", id, "--lock", join(dir, "mandate.lock.json"));
      expect(r.code, r.err).toBe(0);
      runs.push(evidenceLines(r.out));
    }
    const [one, two] = runs as [string[], string[]];
    // A verify of 0.6 records the contract's verdict (criterion `*`) and each criterion's check: four of each.
    expect(one).toHaveLength(8);
    for (const l of one.slice(0, 4)) expect(l).toMatch(/^evidence Positive\.\*: met \(verify; signed\) item [0-9a-f]{8}$/);
    for (const l of one.slice(4)) expect(l).toMatch(/^evidence Positive\.bounded: met \(static; signed\) item [0-9a-f]{8}$/);
    for (const lines of [one.slice(0, 4), one.slice(4)]) {
      // Three items differ; the fourth is the second again, checked with the same arguments and value: the same item.
      expect(new Set(lines.map(itemOf)).size).toBe(3);
      expect(lines.map(itemOf)).toEqual([...lines.map(itemOf)].sort());
    }
    // An item's verdict and its check are of one item.
    expect(one.slice(0, 4).map(itemOf)).toEqual(one.slice(4).map(itemOf));
    expect(two).toEqual(one);
    // status prints the same lines as the run.
    expect(evidenceLines((await mandate("status", "m1")).out)).toEqual(one);
  });

  it("ties a waiver to the item whose failed check it waives", async () => {
    const ana = join(dir, "people", "ana", "ana.key");
    const items = JSON.stringify({ items: [{ key: "a", n: 1 }, { key: "b", n: 20 }, { key: "c", n: 2 }] });
    const started = await mandate("run", join(dir, "check.mdt"), "--workflow", "Check", "--input", items, "--run-id", "w3");
    expect(started.code, started.err).toBe(0);
    const done = await mandate("review", "w3", "--revision", revisionOf(started.out), "--key", ana, "--waive", "1");
    expect(done.code, done.err).toBe(0);
    const small = evidenceLines(done.out).filter((l) => l.startsWith("evidence Small.small:"));
    expect(small).toHaveLength(4);
    const failed = small.find((l) => l.includes(": not met (static;"))!;
    const waived = small.find((l) => l.includes(": waived (waiver;"))!;
    expect(itemOf(failed)).toMatch(/^[0-9a-f]{8}$/);
    expect(itemOf(waived)).toBe(itemOf(failed));
    const met = small.filter((l) => l.includes(": met (static;")).map(itemOf);
    expect(met).toHaveLength(2);
    expect(new Set([...met, itemOf(failed)]).size).toBe(3);
    // Every line of a batch's criterion is tied to its item.
    for (const l of evidenceLines(done.out)) expect(itemOf(l)).toBeDefined();
  });

  it("ties the checks of a loop of 0.5 with the same arguments to one item", async () => {
    mkdirSync(join(dir, "v05"), { recursive: true });
    writeFileSync(join(dir, "v05", "loop.mdt"), LOOP_05);
    const r = await mandate("run", join(dir, "v05", "loop.mdt"), "--workflow", "Again", "--input", JSON.stringify({ items: [{ key: "a", n: 1 }, { key: "b", n: 2 }, { key: "c", n: 3 }] }), "--run-id", "loop1");
    expect(r.code, r.err).toBe(0);
    const lines = evidenceLines(r.out);
    expect(lines).toHaveLength(3);
    expect(new Set(lines.map(itemOf)).size).toBe(1);
    expect(itemOf(lines[0]!)).toMatch(/^[0-9a-f]{8}$/);
  });

  it("leaves the lines of a criterion with one check per method as they were: a check and its waiver, and two contracts with one criterion's name", async () => {
    const ana = join(dir, "people", "ana", "ana.key");
    const started = await mandate("run", join(dir, "check.mdt"), "--workflow", "Check", "--input", JSON.stringify({ items: [{ key: "b", n: 20 }] }), "--run-id", "w1");
    expect(started.code, started.err).toBe(0);
    const done = await mandate("review", "w1", "--revision", revisionOf(started.out), "--key", ana, "--waive", "0");
    expect(done.code, done.err).toBe(0);
    expect(evidenceLines(done.out)).toEqual(["evidence Small.*: not met (verify; signed)", "evidence Small.keyed: met (static; signed)", "evidence Small.small: not met (static; signed)", "evidence Small.small: waived (waiver; signed)"]);
    const two = await mandate("run", join(dir, "items.mdt"), "--workflow", "Two", "--input", JSON.stringify({ i: { key: "a", n: 1 } }), "--run-id", "t1", "--lock", join(dir, "mandate.lock.json"));
    expect(two.code, two.err).toBe(0);
    expect(evidenceLines(two.out).sort()).toEqual(["evidence Keyed.*: met (verify; signed)", "evidence Keyed.ok: met (static; signed)", "evidence Sized.*: met (verify; signed)", "evidence Sized.ok: met (static; signed)"]);
    // --json is as it was: the same members, and each evidence entry the stored row as 1.0.0 printed it, with nothing
    // added, renamed or dropped.
    const shape = (e: Record<string, unknown>) => [e["contract"], e["criterion"], e["method"], e["passed"], e["signature_valid"]];
    const shapes: Record<string, unknown[][]> = {
      w1: [["Small", "*", "verify", false, true], ["Small", "keyed", "static", true, true], ["Small", "small", "static", false, true], ["Small", "small", "waiver", true, true]],
      t1: [["Keyed", "*", "verify", true, true], ["Sized", "*", "verify", true, true], ["Keyed", "ok", "static", true, true], ["Sized", "ok", "static", true, true]],
    };
    const db = await openDb(`pglite:${join(dir, "db")}`);
    try {
      for (const id of ["w1", "t1", "m1"]) {
        const r = await mandate("status", id, "--json");
        expect(r.code, r.err).toBe(0);
        const report = JSON.parse(r.out) as { evidence: Array<Record<string, unknown>> };
        expect(Object.keys(report), id).toEqual(["run", "budget", "evidence", "actions", ...(id === "w1" ? ["decisions"] : [])]);
        const rows = await db.query<Record<string, unknown>>("select * from evidence where run_id = $1 order by criterion, method, evidence_id", [id]);
        expect(rows.length, id).toBeGreaterThan(0);
        expect(report.evidence, id).toEqual(
          rows.map((row) => ({
            evidence_id: row["evidence_id"],
            contract: row["contract"],
            criterion: row["criterion"],
            method: row["method"],
            passed: row["passed"],
            detail: row["detail"] ?? null,
            subject: row["subject"] ?? null,
            record: row["record"] ?? null,
            key_id: row["key_id"] ?? null,
            signature: row["signature"] ?? null,
            signature_valid: true,
          })),
        );
        for (const e of report.evidence) expect(Object.keys(e), id).toEqual(["evidence_id", "contract", "criterion", "method", "passed", "detail", "subject", "record", "key_id", "signature", "signature_valid"]);
        // (Within one criterion and method the order is by evidence id, a digest: the order of Keyed and Sized is not fixed.)
        if (shapes[id]) expect(report.evidence.map(shape).sort(), id).toEqual([...shapes[id]].sort());
      }
    } finally {
      await db.close();
    }
  });
});

describe("the label of an item (G5-d)", () => {
  const k = (prefix: string, rest: string): string => (prefix + rest.repeat(64)).slice(0, 64);
  it("is the first 8 digits of the item's digest, longer for every item of a criterion where two share them", () => {
    const [a, b, c] = [k("1a2b3c4d", "0"), k("1a2b3c4d", "f"), k("99999999", "e")];
    expect(itemLabels([a, c])).toEqual(new Map([[a, "1a2b3c4d"], [c, "99999999"]]));
    const long = itemLabels([a, b, c, a]);
    expect(long.get(a)).toBe("1a2b3c4d0");
    expect(long.get(b)).toBe("1a2b3c4df");
    expect(long.get(c)).toBe("99999999e");
    expect([...long.values()].every((h) => h.length > 8)).toBe(true);
    // Equal digests are one item, not a clash.
    expect(itemLabels([a, a])).toEqual(new Map([[a, "1a2b3c4d"]]));
  });
});
