// The bridge's MCP server (bridge/src/mcp.ts) gives what the TypeScript reference compiler's server gave (compiler/
// src/mcp/server.ts, retired at the tag `ts-reference-final`) to the messages of test/mcp-messages.ts: the tools, the
// two protocol eras, the limits on a line, and the lines it reads. What the reference's gave is recorded here: its
// constants as they were, and the SHA-256 of what it answered to each set of messages (of the answers made JSON, or
// of the bytes written on stdio). test/mcp-replay.test.ts replays the conversations of vectors/mcp/, byte for byte.

import { createHash } from "node:crypto";
import { PassThrough, Readable } from "node:stream";
import { describe, expect, it } from "vitest";
import * as bridge from "../src/mcp.js";
import { CHUNKS, LIMITS_SCRIPT, MODULE_MESSAGES, modules, SCRIPTS, SESSIONS, SINGLE, SPEC_FOUND, tool, WITH_MODULES } from "./mcp-messages.js";

const same = (v: unknown): unknown => JSON.parse(JSON.stringify(v ?? null));
const sha = (text: string): string => `sha256:${createHash("sha256").update(text, "utf8").digest("hex")}`;

/** What the reference's server gave, recorded. */
const RECORDED = {
  keys: ["LEGACY_VERSIONS", "MESSAGE_LIMITS", "MODERN_VERSIONS", "McpServer", "TOOLS", "callTool", "readLines", "serveStdio"],
  tools: "sha256:134e0df769f867a8c992776aa1910dbf7d60dc1198a024dfde93a7dc8a2383f6",
  modern: ["2026-07-28"],
  legacy: ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"],
  limits: { bytes: 1048576, arrayItems: 10000, depth: 72 },
  single: "sha256:2a68db254e37fe0b6499f564d0c5e4e0258a60d73d4509cfcde1da7a38dfd430",
  modules: "sha256:fc89e5113a11d5eb09be660c3610dbf72d5a4d3dcf8f0399efe402a87b30a614",
  sessions: "sha256:f20bf74f789592d5c9b156d77c58de38d00c86b760dc9ebaf52aadbff4a384e2",
  spec: "sha256:338bb691e6e0b182a9ef012ee7ba18caba614ce1a460170be0e795e94a4d8e1a",
  calls: "sha256:91dc75a7600703b7add5d6a5be73debc7642f1df2acda00e2701ad79d4a09fba",
  scripts: [
    "sha256:71bbdbdf5f51bcdebd4b05c9152d02b8beec3f0c4f99452c08478294b77514f5",
    "sha256:3f5bb40ff36684c668b2861cf6a94225cdf696f94ecfa0954e949cd36ba8ff45",
    "sha256:72a342b9ebd1d8c8fbab90966bd66c89ba3d9986ffd822c5bf2f0605859ea9f4",
    "sha256:5d08c7d3eea0bb9d92e8d30b92b09b3d9a06131cb9adf25da2077bbaa4284649",
    "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "sha256:e18902fc32aa257719de8c7131fbf636afc40d29554cebf618e401c51653d80b",
  ],
  withModules: "sha256:14cd784e46a38ee6df4ea245c1b051c8753e2f582950b051908500935ee32aba",
  limitsScript: "sha256:92ec58d28ddf8cb4d67cc870c868c318a9259c4057e7ed4e11a33a06928da838",
  lines3: ["one", "two", { tooLarge: 5 }, "", { tooLarge: 6 }, "", { tooLarge: 4 }],
  lines1024: ["one", "two", "three", "", "fğour", "", "five"],
};

/** Everything the server writes for these input chunks, as text. */
async function serve(chunks: Array<string | Buffer>, m?: Parameters<typeof bridge.serveStdio>[2]): Promise<string> {
  const output = new PassThrough();
  const out: Buffer[] = [];
  output.on("data", (c: Buffer) => out.push(c));
  await bridge.serveStdio(Readable.from(chunks), output, m);
  return Buffer.concat(out).toString("utf8");
}

describe("the bridge's MCP server gives what the reference's gave", () => {
  it("has the same tools, versions, limits and exports", () => {
    expect(Object.keys(bridge).sort()).toEqual(RECORDED.keys);
    expect(sha(JSON.stringify(same(bridge.TOOLS)))).toBe(RECORDED.tools);
    expect(bridge.MODERN_VERSIONS).toEqual(RECORDED.modern);
    expect(bridge.LEGACY_VERSIONS).toEqual(RECORDED.legacy);
    expect(bridge.MESSAGE_LIMITS).toEqual(RECORDED.limits);
  });

  it(`answers ${SINGLE.length} single messages as the reference's did`, () => {
    expect(sha(JSON.stringify(SINGLE.map((m) => same(new bridge.McpServer().handle(m)))))).toBe(RECORDED.single);
  });

  it("answers the same with the server's own modules (mandate mcp --module)", () => {
    const answers = MODULE_MESSAGES.map((m) => new bridge.McpServer(modules()).handle(m));
    for (const b of answers) expect((b as { result: { isError: boolean } }).result.isError).toBe(false);
    expect(sha(JSON.stringify(answers.map(same)))).toBe(RECORDED.modules);
  });

  it(`answers ${SESSIONS.length} sessions (the legacy handshake in each version, then calls) as the reference's did`, () => {
    const answers = SESSIONS.map((messages) => {
      const s = new bridge.McpServer();
      return messages.map((m) => same(s.handle(m)));
    });
    expect(sha(JSON.stringify(answers))).toBe(RECORDED.sessions);
  });

  it("finds a section of the specification by its text, where the reference's server read it as a regular expression", () => {
    // The one place the two servers parted (vectors/README.md, "mcp/"): the reference compiler's server, frozen,
    // escaped only `.`, so that `(` was an Internal error there and `\d` or `4+` another section.
    // And a section of any length: the reference's expression was too large past 32 765 characters.
    const long = ["a".repeat(32_765), "a".repeat(32_766), "😀".repeat(16_383), `4${" ".repeat(40_000)}x`, `4${"(".repeat(1_000_000)}`];
    for (const section of ["(", "\\d", "1|x", "4+", "[4]", "4\\b", "4.*", "^4", "$", ...long]) {
      const b = new bridge.McpServer().handle(tool(1, "mandate.spec", { section })) as { result: { isError: boolean; content: Array<{ text: string }> } };
      expect(b.result.isError, section.slice(0, 20)).toBe(true);
      expect(b.result.content[0]!.text).toBe(`no section ${section} in the core specification`);
    }
    const found = SPEC_FOUND.map((section) => new bridge.McpServer().handle(tool(2, "mandate.spec", { section })) as { result: { isError: boolean } });
    for (const b of found) expect(b.result.isError).toBe(false);
    expect(sha(JSON.stringify(found.map(same)))).toBe(RECORDED.spec);
  });

  it("calls the tools directly as the reference's did, and refuses the same arguments", () => {
    const calls: unknown[] = [];
    for (const msg of SINGLE) {
      const params = (msg as { params?: { name?: unknown; arguments?: unknown } } | null)?.params;
      if (typeof params?.name !== "string" || !params.arguments || typeof params.arguments !== "object") continue;
      try {
        calls.push({ ok: same(bridge.callTool(params.name, params.arguments as Record<string, unknown>)) });
      } catch (e) {
        calls.push({ threw: (e as Error).constructor.name + ": " + (e as Error).message });
      }
    }
    expect(sha(JSON.stringify(calls))).toBe(RECORDED.calls);
  });

  it("speaks the same lines on stdio: bad JSON, blank lines, CRLF, lone CR, a last line without a break, split characters", async () => {
    const written: string[] = [];
    for (const script of SCRIPTS) written.push(sha(await serve(script)));
    expect(written).toEqual(RECORDED.scripts);
    // And the server's modules are the ones every call is checked against.
    const bytes = await serve(WITH_MODULES, modules());
    expect(sha(bytes)).toBe(RECORDED.withModules);
    expect(JSON.parse(bytes)).toMatchObject({ result: { isError: false, structuredContent: { ok: true } } });
  });

  it("refuses the same oversized lines, arrays and nestings, and goes on to the next line", async () => {
    const b = await serve(LIMITS_SCRIPT());
    expect(sha(b)).toBe(RECORDED.limitsScript);
    const replies = b.trim().split("\n").map((l) => JSON.parse(l) as { id: unknown; error?: { code: number; data?: { reason?: string } } });
    expect(replies.map((r) => [r.id, r.error?.code ?? "ok", r.error?.data?.reason ?? null])).toEqual([
      [null, -32600, "E_INPUT_TOO_LARGE"],
      [null, -32600, "E_INPUT_TOO_LARGE"],
      [3, -32600, "E_ARRAY_TOO_LONG"],
      [4, -32600, "E_INPUT_TOO_DEEP"],
      [5, "ok", null],
      [6, "ok", null],
      [null, -32600, "E_INPUT_TOO_LARGE"],
      [8, "ok", null],
    ]);
  }, 60_000);

  it("splits lines as the reference's reader did", async () => {
    const lines = async (max: number) => {
      const out: Array<string | object> = [];
      for await (const l of bridge.readLines(Readable.from(CHUNKS()), max)) out.push(l);
      return same(out);
    };
    expect(await lines(1024)).toEqual(RECORDED.lines1024);
    expect(await lines(3)).toEqual(RECORDED.lines3);
    expect(await lines(1024)).toEqual(["one", "two", "three", "", "fğour", "", "five"]);
  });
});
