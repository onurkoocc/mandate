// The host of a session (src/wasm/session.ts): the Rust command line run inside the compiler's module, its streams
// given here in memory. What the command prints is the native command line's (test/cli-replay.test.ts and
// test/mcp-replay.test.ts hold it to the recorded bytes); here, what only the host decides: that a door which fails
// while `mandate mcp` handles a request is that request's failure, and the server, restarted with the session it had
// open, serves the next request; that a module which traps outside a request is the command's failure; that a frame
// which is not a whole, well-formed request is the command's failure with nothing done for it; and that paths are
// joined and cut as Rust's std::path does it on each platform.

import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { processModule } from "../src/wasm/module.js";
import { FAILED_STATUS, frame, MAX_FRAME_BYTES, runSession, rustJoin, rustParent, type SessionStreams } from "../src/wasm/session.js";
import { repoRoot } from "./tree.js";
import { FN, MODULES, op, writing } from "./wasm-bytes.js";

interface Ran {
  status: number;
  out: string;
  err: string;
}

/** `mandate <args>` in a session of `module`, given `input` on standard input. */
function session(args: string[], input = "", onDoor?: (door: string) => void, module = processModule()): Ran {
  const bytes = Buffer.from(input, "utf8");
  let at = 0;
  const out: Buffer[] = [];
  const err: Buffer[] = [];
  const streams: SessionStreams = {
    readIn(into) {
      const n = Math.min(into.length, bytes.length - at);
      into.set(bytes.subarray(at, at + n));
      at += n;
      return n;
    },
    writeOut: (b) => void out.push(Buffer.from(b)),
    writeErr: (b) => void err.push(Buffer.from(b)),
  };
  const status = runSession(module, args, streams, { onDoor });
  return { status, out: Buffer.concat(out).toString("utf8"), err: Buffer.concat(err).toString("utf8") };
}

const line = (m: unknown): string => `${JSON.stringify(m)}\n`;
const FIXBUG = readFileSync(join(repoRoot, "fixtures/fixbug/fixbug.mdt"), "utf8");

/** A legacy session (initialize), a check, a tools/list that only an open legacy session answers, a ping. */
const CONVERSATION = [
  line({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "test", version: "1" } } }),
  line({ jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: "mandate.check", arguments: { source: FIXBUG } } }),
  line({ jsonrpc: "2.0", id: 3, method: "tools/list" }),
  line({ jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "mandate.check", arguments: { source: FIXBUG } } }),
  line({ jsonrpc: "2.0", id: 5, method: "ping" }),
].join("");

describe("a door that fails while mandate mcp handles a request", () => {
  const unbroken = session(["mcp"], CONVERSATION);
  const answers = unbroken.out.trimEnd().split("\n");

  it("is answered, without it, by the server as it is", () => {
    expect(unbroken.status).toBe(0);
    expect(unbroken.err).toBe("");
    expect(answers).toHaveLength(5);
    // Without the session initialize opened, tools/list without _meta is refused (vectors/mcp/legacy-sessions.json).
    expect(JSON.parse(answers[2]!)).toHaveProperty("result.tools");
    expect(JSON.parse(answers[1]!)).toHaveProperty("result.structuredContent.ok", true);
  });

  it("is that request's failure: an internal error naming the door, and every other request is answered as before", () => {
    let calls = 0;
    const failing = session(["mcp"], CONVERSATION, (door) => {
      // The second request's first door: a trap, as a module that runs out of memory or panics ends.
      if (++calls === 1) throw new WebAssembly.RuntimeError("unreachable");
      expect(door).not.toBe("");
    });
    expect(failing.status).toBe(0);
    expect(failing.err).toBe("");
    const got = failing.out.trimEnd().split("\n");
    expect(got).toHaveLength(5);
    const failed = JSON.parse(got[1]!) as { id: number; error: { code: number; message: string } };
    expect(failed.id).toBe(2);
    expect(failed.error.code).toBe(-32603);
    expect(failed.error.message).toMatch(/^Internal error: the Rust compiler failed on \S+ \(trap\): the module trapped \(unreachable\)$/);
    // In the server's own words for a failure (crates/mandate-cli/src/mcp/mod.rs, `failure`), the bridge's for the door.
    expect(got[1]).toBe(`{"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":${JSON.stringify(failed.error.message)}}}`);
    // The legacy session initialize opened was given to the server that took the failed one's place.
    expect([got[0], got[2], got[3], got[4]]).toEqual([answers[0], answers[2], answers[3], answers[4]]);
  });

  it("is each request's own: two failures in a conversation are two answers, and the input is read on from the next line", () => {
    const failing = session(["mcp"], CONVERSATION, () => {
      throw new WebAssembly.RuntimeError("unreachable");
    });
    const got = failing.out.trimEnd().split("\n");
    expect(failing.status).toBe(0);
    expect(got).toHaveLength(5);
    for (const i of [1, 3]) expect(JSON.parse(got[i]!)).toHaveProperty("error.code", -32603);
    expect([got[0], got[2], got[4]]).toEqual([answers[0], answers[2], answers[4]]);
  });

  it("is answered with the request's id whole, when the id writes what marks the failure's place (\\u0001)", () => {
    // A U+0001 of the id's own, and the six characters `\u0001` as text (a backslash in the id): both are written
    // before the message in the answer, as JSON writes the mark.
    for (const id of ["a\u0001b", "a\\u0001b"]) {
      const input = CONVERSATION.split("\n")[0] + "\n" + line({ jsonrpc: "2.0", id, method: "tools/call", params: { name: "mandate.check", arguments: { source: FIXBUG } } });
      let door = "";
      const failing = session(["mcp"], input, (d) => {
        door = d;
        throw new WebAssembly.RuntimeError("unreachable");
      });
      expect(failing.status).toBe(0);
      const got = failing.out.trimEnd().split("\n");
      expect(got).toHaveLength(2);
      const message = `Internal error: the Rust compiler failed on ${door} (trap): the module trapped (unreachable)`;
      expect(got[1]).toBe(`{"jsonrpc":"2.0","id":${JSON.stringify(id)},"error":{"code":-32603,"message":${JSON.stringify(message)}}}`);
    }
  });
});

describe("an instance that ends without exiting outside a request", () => {
  it("is the command's failure: exit status 2, what failed on standard error, nothing on standard output", () => {
    const r = session(["check", "-"], FIXBUG, undefined, new WebAssembly.Module(MODULES.trap() as BufferSource));
    expect(FAILED_STATUS).toBe(2);
    expect(r.status).toBe(2);
    expect(r.out).toBe("");
    expect(r.err).toBe("mandate: the Rust compiler failed running `mandate check` (trap): the module trapped (unreachable)\n");
  });

  it("is not a failure when the module exits: its status is the command's", () => {
    expect(session([], "", undefined, new WebAssembly.Module(MODULES.exit3() as BufferSource)).status).toBe(3);
  });
});

describe("a frame from the module that is not a whole, well-formed request", () => {
  const dir = mkdtempSync(join(tmpdir(), "mandate-session-"));
  afterAll(() => rmSync(dir, { recursive: true, force: true }));
  const run = (text: string, after: number[] = []): Ran => session(["check"], "", undefined, new WebAssembly.Module(writing([[1, text]], after) as BufferSource));
  const stopped = (reason: string): string => `mandate: the Rust compiler failed running \`mandate check\` (host_error): the host stopped the session: ${reason}\n`;

  it("is served when it is one: a write with its path and its bytes writes the file", () => {
    const path = join(dir, "written.txt");
    expect(run(`write ${Buffer.byteLength(path)} 2\n${path}ok`)).toEqual({ status: 0, out: "", err: "" });
    expect(readFileSync(path, "utf8")).toBe("ok");
  });

  it("is served with a path that begins with U+FEFF as that exact name, not the name without it", () => {
    // A relative path, so that the field itself begins with the character; the test's process works in `own`.
    const own = mkdtempSync(join(dir, "bom-"));
    const path = "﻿a.txt";
    const was = process.cwd();
    process.chdir(own);
    try {
      expect(run(`write ${Buffer.byteLength(path)} 2\n${path}ok`)).toEqual({ status: 0, out: "", err: "" });
    } finally {
      process.chdir(was);
    }
    expect(readdirSync(own, { encoding: "buffer" })).toEqual([Buffer.from(path, "utf8")]);
  });

  it("is the command's failure, with nothing written, when a write has no bytes", () => {
    const path = join(dir, "lost.txt");
    const r = run(`write ${Buffer.byteLength(path)}\n${path}`);
    expect(r).toEqual({ status: 2, out: "", err: stopped("the module sent the request write, which has 2 fields, with 1") });
    expect(existsSync(path)).toBe(false);
  });

  it("is the command's failure when the module ends, by returning or by exiting, with part of a frame written", () => {
    const path = join(dir, "cut.txt");
    for (const after of [[], [...op.i32(0), ...op.call(FN.proc_exit)]]) {
      const r = run(`write ${Buffer.byteLength(path)} 5\n${path}ab`, after);
      expect(r).toEqual({ status: 2, out: "", err: stopped("the module ended with part of a frame written") });
    }
    expect(existsSync(path)).toBe(false);
  });

  it(`is the command's failure when its header declares more than ${MAX_FRAME_BYTES} bytes`, () => {
    expect(MAX_FRAME_BYTES).toBe(256 * 1024 * 1024);
    const r = run(`out ${MAX_FRAME_BYTES}\n`);
    expect(r).toEqual({ status: 2, out: "", err: stopped(`the module wrote a frame of ${MAX_FRAME_BYTES + 14} bytes; the host takes at most ${MAX_FRAME_BYTES}`) });
  });
});

describe("the command line in a session", () => {
  it("reads standard input for the file -", () => {
    const viaStdin = session(["check", "-"], FIXBUG);
    expect(viaStdin.status, viaStdin.err).toBe(0);
    expect(viaStdin.out).toMatch(/^ok sha256:[0-9a-f]{64}\n$/);
  });

  it("prints the version of the Cargo package for --version", () => {
    const version = /^\[workspace\.package\]\nversion = "([^"]+)"$/m.exec(readFileSync(join(repoRoot, "Cargo.toml"), "utf8"))![1]!;
    expect(session(["--version"])).toEqual({ status: 0, out: `mandate ${version}\n`, err: "" });
  });

  it("gives its own usage, with exit status 2, for nothing at all and for --version with more after it", () => {
    for (const args of [["--version", "x"], []]) {
      const r = session(args);
      expect(r.status, args.join(" ")).toBe(2);
      expect(r.out).toBe("");
      expect(r.err.startsWith("usage: mandate <command> [options]\n"), args.join(" ")).toBe(true);
    }
  });
});

describe("a frame", () => {
  it("is a header of ASCII, the tag and each field's length in bytes, then the fields", () => {
    expect(Buffer.from(frame("ok", ["a", "", "é"])).toString("utf8")).toBe("ok 1 0 2\naé");
    expect(Buffer.from(frame("done", [])).toString("utf8")).toBe("done\n");
  });
});

describe("paths, as Rust's std::path takes them", () => {
  it("cuts the last component off, on POSIX", () => {
    const cases: Array<[string, string]> = [
      ["a/b/c.mdt", "a/b"],
      ["c.mdt", ""],
      ["/c.mdt", "/"],
      ["/", ""],
      ["", ""],
      ["a//b/", "a"],
      ["a/./b", "a"],
      ["../x", ".."],
    ];
    for (const [p, parent] of cases) expect(rustParent(p, false), p).toBe(parent);
  });

  it("cuts the last component off, on Windows, a prefix and a root kept", () => {
    const cases: Array<[string, string]> = [
      ["a\\b\\c.mdt", "a\\b"],
      ["a/b/c.mdt", "a/b"],
      ["C:\\x\\y.mdt", "C:\\x"],
      ["C:\\y.mdt", "C:\\"],
      ["C:\\", ""],
      ["c.mdt", ""],
    ];
    for (const [p, parent] of cases) expect(rustParent(p, true), p).toBe(parent);
  });

  it("joins a name to a directory with the platform's separator, and an absolute name replaces the directory", () => {
    expect(rustJoin("a/b", "c.mdt", false)).toBe("a/b/c.mdt");
    expect(rustJoin("a/b/", "c.mdt", false)).toBe("a/b/c.mdt");
    expect(rustJoin("", "c.mdt", false)).toBe("c.mdt");
    expect(rustJoin("a", "/c.mdt", false)).toBe("/c.mdt");
    expect(rustJoin("a\\b", "c.mdt", true)).toBe("a\\b\\c.mdt");
    expect(rustJoin("a/b", "c.mdt", true)).toBe("a/b\\c.mdt");
    expect(rustJoin("a\\", "c.mdt", true)).toBe("a\\c.mdt");
    expect(rustJoin("a", "C:\\c.mdt", true)).toBe("C:\\c.mdt");
  });
});
