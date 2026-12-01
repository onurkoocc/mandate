// The recorded conversations of vectors/mcp/ replayed through `mandate mcp` as Node runs it (src/cli.ts, the Rust
// server in the compiler's module), every answer byte for byte, compared as crates/mandate-cli/tests/transcripts/mod.rs
// compares what the native executable writes (`compare`; tests/mcp_process.rs runs the executable so):
//
//   - a conversation of 0.7 (its file says `language: "mandate/0.7"`) is compared line for line as it is;
//   - a conversation of 0.1 to 0.6 (no `language`) was recorded from a server that served the frozen tool list, which
//     the server, serving 0.7 alone, does not: on the lines that answer `tools/list` (the file's `tools_list`) the
//     answer is the recorded line with the list of 0.7 in the place of the frozen list, both as the door `mcp_tools`
//     writes them. Every other answer is the same in both languages.
//
// Each conversation runs in a child process started in the repository root, as the native test starts the executable;
// it ends with status 0 and nothing on standard error.

import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { rustCall } from "../src/wasm/call.js";
import { buildTree, repoRoot, type Tree } from "./tree.js";

const dir = `${repoRoot}vectors/mcp/`;

type Part = { line?: string; text?: string; hex?: string; repeat?: string; count?: number };
type Answer = string | { sha256: string; bytes: number };
interface Conversation {
  format: string;
  name: string;
  language?: string;
  args: string[];
  input: Part[];
  output: Answer[];
  tools_list: number[];
}

const conversations: Conversation[] = readdirSync(dir)
  .filter((f) => f.endsWith(".json"))
  .sort()
  .map((f) => JSON.parse(readFileSync(dir + f, "utf8")) as Conversation);

function bytesOf(parts: Part[]): Buffer {
  return Buffer.concat(
    parts.map((p) => {
      if (p.line !== undefined) return Buffer.from(`${p.line}\n`, "utf8");
      if (p.text !== undefined) return Buffer.from(p.text, "utf8");
      if (p.hex !== undefined) return Buffer.from(p.hex, "hex");
      return Buffer.from(p.repeat!.repeat(p.count!), "utf8");
    }),
  );
}

/** `tools_text` of transcripts/mod.rs: the `tools` member of the door mcp_tools's answer for `language`, as JSON text. */
const toolsText = (language: string): string => JSON.stringify((rustCall("mcp_tools", { language }) as { tools: unknown }).tools);

let tree: Tree;
beforeAll(() => {
  tree = buildTree();
}, 120_000);
afterAll(() => tree?.remove());

interface Served {
  code: number | null;
  out: string;
  err: string;
}

const LANES = Math.max(2, Math.min(8, availableParallelism()));
let running = 0;
const waiting: Array<() => void> = [];

/** `mandate <args>` in the repository root, given `input`, written while its answers are read. */
async function serve(args: string[], input: Buffer): Promise<Served> {
  if (running >= LANES) await new Promise<void>((r) => waiting.push(r));
  running++;
  try {
    return await new Promise((resolve, reject) => {
      const child = spawn(process.execPath, [tree.bridgeCli, ...args], { cwd: repoRoot, stdio: ["pipe", "pipe", "pipe"] });
      const out: Buffer[] = [];
      const err: Buffer[] = [];
      child.stdout.on("data", (c: Buffer) => out.push(c));
      child.stderr.on("data", (c: Buffer) => err.push(c));
      child.on("error", reject);
      child.on("close", (code) => resolve({ code, out: Buffer.concat(out).toString("utf8"), err: Buffer.concat(err).toString("utf8") }));
      // A server that stops before the end (a module that does not load) takes no more; what it wrote says so.
      child.stdin.on("error", () => {});
      child.stdin.end(input);
    });
  } finally {
    running--;
    waiting.shift()?.();
  }
}

/** `compare` of transcripts/mod.rs: where `written` is not what the conversation recorded, or nothing. */
function compare(c: Conversation, written: string, frozen: string, of07: string): string | undefined {
  if (written !== "" && !written.endsWith("\n")) return `${c.name}: the output does not end with a line feed`;
  const lines = written === "" ? [] : written.slice(0, -1).split("\n");
  for (let i = 0; i < c.output.length; i++) {
    const got = lines[i];
    if (got === undefined) return `${c.name}: ${lines.length} lines, not ${c.output.length}`;
    let want = c.output[i]!;
    if (typeof want === "string") {
      if (c.tools_list.includes(i) && c.language === undefined) {
        if (!want.includes(frozen)) return `${c.name}: line ${i} does not hold the frozen list`;
        // Recorded from the server of 0.1 to 0.6: the list of 0.7 in its place.
        want = want.replace(frozen, () => of07);
      } else if (c.tools_list.includes(i)) {
        if (c.language !== "mandate/0.7") return `${c.name}: the language the server serves is not ${c.language}`;
        if (!want.includes(of07)) return `${c.name}: line ${i} does not hold the list of 0.7`;
      }
      if (got !== want) {
        let at = 0;
        while (at < want.length && want[at] === got[at]) at++;
        return `${c.name}: answer ${i} differs at ${at}: ${JSON.stringify(got.slice(Math.max(0, at - 40), at + 120))}, not ${JSON.stringify(want.slice(Math.max(0, at - 40), at + 120))}`;
      }
    } else {
      const digest = `sha256:${createHash("sha256").update(got, "utf8").digest("hex")}`;
      if (digest !== want.sha256 || Buffer.byteLength(got, "utf8") !== want.bytes) return `${c.name}: answer ${i}: ${Buffer.byteLength(got, "utf8")} bytes, ${digest}; not the ${want.bytes} bytes ${want.sha256}; it begins ${got.slice(0, 300)}`;
    }
  }
  if (lines.length !== c.output.length) return `${c.name}: ${lines.length} lines, not ${c.output.length}`;
  return undefined;
}

describe("the recorded conversations of vectors/mcp/ through mandate mcp", () => {
  it("are the conversations of 0.7 and of 0.1 to 0.6, in their format", () => {
    expect(conversations.length).toBeGreaterThanOrEqual(15);
    expect(conversations.filter((c) => c.language === "mandate/0.7").length).toBeGreaterThanOrEqual(9);
    for (const c of conversations) {
      expect(c.format, c.name).toBe("mandate/vectors/mcp/0.1");
      expect(c.language === undefined || c.language === "mandate/0.7", c.name).toBe(true);
    }
  });

  it("each gets the recorded bytes, status 0 and nothing on standard error", async () => {
    const frozen = toolsText("mandate/0.6");
    const of07 = toolsText("mandate/0.7");
    expect(frozen).not.toBe(of07);
    const problems = (
      await Promise.all(
        conversations.map(async (c) => {
          const r = await serve(c.args, bytesOf(c.input));
          if (r.code !== 0 || r.err !== "") return `${c.name}: status ${r.code}, standard error ${JSON.stringify(r.err.slice(0, 500))}`;
          return compare(c, r.out, frozen, of07);
        }),
      )
    ).filter((p) => p !== undefined);
    expect(problems.join("\n\n")).toBe("");
    expect(conversations.reduce((n, c) => n + c.output.length, 0)).toBeGreaterThanOrEqual(200);
  }, 600_000);

  it("is a test that can fail: a conversation of 0.6 that lists the tools is not answered with the frozen list", async () => {
    const c = conversations.find((x) => x.language === undefined && x.tools_list.length > 0)!;
    const r = await serve(c.args, bytesOf(c.input));
    const frozen = toolsText("mandate/0.6");
    // Compared as it was recorded, with the frozen list for itself.
    expect(compare(c, r.out, frozen, frozen)).toMatch(/answer \d+ differs/);
  }, 120_000);

  it("serves the tool list of 0.7 the door gives, in both eras", async () => {
    const V = { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { name: "test", version: "1" }, "io.modelcontextprotocol/clientCapabilities": {} };
    const messages = [
      { jsonrpc: "2.0", id: 1, method: "tools/list", params: { _meta: V } },
      { jsonrpc: "2.0", id: 2, method: "initialize", params: { protocolVersion: "2025-06-18" } },
      { jsonrpc: "2.0", id: 3, method: "tools/list" },
    ];
    const r = await serve(["mcp"], Buffer.from(messages.map((m) => JSON.stringify(m) + "\n").join("")));
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    const answers = r.out.trimEnd().split("\n").map((l) => JSON.parse(l) as { result: { tools?: unknown[]; ttlMs?: number } });
    const door = rustCall("mcp_tools", { language: "mandate/0.7" }) as { tools: unknown[]; modern: { ttlMs: number } };
    expect(JSON.stringify(answers[0]!.result.tools)).toBe(JSON.stringify(door.tools));
    expect(answers[0]!.result.ttlMs).toBe(door.modern.ttlMs);
    expect(JSON.stringify(answers[2]!.result.tools)).toBe(JSON.stringify(door.tools));
  }, 120_000);
});

// What crates/mandate-cli/tests/mcp_process.rs holds the native server to outside the recordings, through the Node entry.
describe("mandate mcp as a process, through the Node entry", () => {
  const ping = (id: number): string => `${JSON.stringify({ jsonrpc: "2.0", id, method: "ping" })}\n`;

  it("stops with status 1 when no one reads its answers, and says why on standard error", async () => {
    const r = await new Promise<Served>((resolve, reject) => {
      const child = spawn(process.execPath, [tree.bridgeCli, "mcp"], { cwd: repoRoot, stdio: ["pipe", "pipe", "pipe"] });
      // No one reads the answers.
      child.stdout.destroy();
      const err: Buffer[] = [];
      child.stderr.on("data", (c: Buffer) => err.push(c));
      child.on("error", reject);
      child.on("close", (code) => resolve({ code, out: "", err: Buffer.concat(err).toString("utf8") }));
      // The server may be gone before all is written.
      child.stdin.on("error", () => {});
      child.stdin.end(Array.from({ length: 1000 }, (_, id) => ping(id)).join(""));
    });
    expect(r.code, r.err).toBe(1);
    expect(r.err).toMatch(/^mandate: cannot write standard output: .+\n$/);
  }, 120_000);

  it("refuses a module it cannot read with status 2, and one that is not a module with status 1, serving nothing", async () => {
    const missing = await serve(["mcp", "--module", "no-such-module.mdt"], Buffer.from(ping(1)));
    expect(missing.code).toBe(2);
    expect(missing.out).toBe("");
    expect(missing.err.startsWith("mandate: cannot read no-such-module.mdt: "), missing.err).toBe(true);
    const bad = join(tree.dir, "mcp-bad-module.mdt");
    writeFileSync(bad, "not a module\n");
    const refused = await serve(["mcp", "--module", bad], Buffer.from(ping(1)));
    expect(refused.code, refused.err).toBe(1);
    expect(refused.out).toBe("");
    expect(refused.err).toContain(": error MDT-E");
  }, 120_000);
});
