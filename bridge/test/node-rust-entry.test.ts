import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { buildTree, repoRoot, type Tree } from "./tree.js";

type Part = { line: string } | { text: string } | { hex: string } | { repeat: string; count: number };

/** Both recordings used here store their answers in full. */
function recording(name: string): { args: string[]; input: Buffer; output: string[] } {
  const { args, input, output } = JSON.parse(readFileSync(join(repoRoot, "vectors/mcp", `${name}.json`), "utf8")) as {
    args: string[];
    input: Part[];
    output: string[];
  };
  const bytes = input.map((part) => {
    if ("line" in part) return Buffer.from(`${part.line}\n`);
    if ("hex" in part) return Buffer.from(part.hex, "hex");
    if ("text" in part) return Buffer.from(part.text);
    return Buffer.from(part.repeat.repeat(part.count));
  });
  return { args, input: Buffer.concat(bytes), output };
}

describe("the retired TypeScript compiler", () => {
  it("has no compiler directory or package reference in the build or production sources", () => {
    expect(existsSync(join(repoRoot, "compiler"))).toBe(false);
    // The old name can still appear in historical notes and examples of imports the seam rejects.
    const files = execFileSync("git", ["ls-files", "-z", "--", "bridge/src", "runtime/src", "scripts", ".github/workflows", "docker", ":(glob)**/package.json", "package-lock.json"], { cwd: repoRoot, encoding: "utf8" }).split("\0").filter(Boolean);
    expect(files).toContain("bridge/src/cli.ts");
    expect(files).toContain("runtime/package.json");
    const retired = Buffer.from(["@mandate", "compiler"].join("/"));
    expect(files.filter((file) => readFileSync(join(repoRoot, file)).includes(retired))).toEqual([]);
  });
});

describe("mandate mcp through the Node entry", () => {
  let tree: Tree;
  beforeAll(() => { tree = buildTree(); }, 120_000);
  afterAll(() => tree?.remove());

  it("writes the recorded UTF-8 bytes when an input line contains invalid UTF-8", () => {
    const { args, input, output } = recording("lines");
    const result = spawnSync(process.execPath, [tree.bridgeCli, ...args], { cwd: repoRoot, input, timeout: 30_000 });
    if (result.error) throw result.error;
    expect(result.status, result.stderr.toString()).toBe(0);
    expect(result.stderr).toHaveLength(0);
    const expected = Buffer.from(`${output.join("\n")}\n`);
    expect(expected.includes(Buffer.from("\ufffd"))).toBe(true);
    expect(result.stdout).toEqual(expected);
  }, 40_000);

  it("answers a failed tool request before EOF and accepts a request sent after that answer", async () => {
    const { args, input, output } = recording("door-failures");
    const end = input.indexOf(10);
    expect(end).toBeGreaterThan(0);
    const child = spawn(process.execPath, [tree.bridgeCli, ...args], { cwd: repoRoot, stdio: ["pipe", "pipe", "pipe"], timeout: 30_000 });
    const closed = new Promise<number | null>((resolve) => {
      child.on("error", () => resolve(null));
      child.on("close", resolve);
    });
    const err: Buffer[] = [];
    child.stderr.on("data", (chunk: Buffer) => err.push(chunk));
    child.stdin.on("error", () => {});
    const lines = createInterface({ input: child.stdout, crlfDelay: Infinity });
    const answers = lines[Symbol.asyncIterator]();
    try {
      child.stdin.write(input.subarray(0, end + 1));
      expect(JSON.parse(output[0] ?? "null")).toMatchObject({ id: 1, error: { code: -32603 } });
      expect(await answers.next()).toMatchObject({ done: false, value: output[0] });
      const ping = {
        jsonrpc: "2.0", id: "after-failure", method: "ping",
        params: { _meta: { "io.modelcontextprotocol/protocolVersion": "2026-07-28" } },
      };
      child.stdin.write(`${JSON.stringify(ping)}\n`);
      const after = await answers.next();
      expect(after.done).toBe(false);
      expect(JSON.parse(after.value as string)).toEqual({
        jsonrpc: "2.0", id: ping.id,
        result: { resultType: "complete", _meta: { "io.modelcontextprotocol/serverInfo": { name: "mandate-compiler", version: "0.2.0" } } },
      });
      child.stdin.end();
      expect((await answers.next()).done).toBe(true);
      expect(await closed, Buffer.concat(err).toString()).toBe(0);
      expect(err).toHaveLength(0);
    } finally {
      lines.close();
      child.stdin.destroy();
      child.kill();
      await closed;
    }
  }, 40_000);
});
