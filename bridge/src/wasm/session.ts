// The host of a session (crates/mandate-wasm/src/session.rs): the Rust command line, `mandate <args>`, run inside the
// compiler's WebAssembly module, every file, stream and clock it touches answered here, synchronously.
//
// The module imports only the seven functions of `wasi_snapshot_preview1` the door host serves (host.ts), so the
// session speaks over its standard streams: it writes a request as a frame on descriptor 1 and reads the answer as a
// frame on descriptor 0. A frame is a header line of ASCII, a tag and the length in bytes of each field, separated by
// one space, then the fields' bytes. What each request asks and how it is answered is session.rs's to say; here it is
// done with Node's synchronous file system calls and the process's own descriptors 0, 1 and 2. Descriptor 2 of the
// module is the process's standard error.
//
// `mandate mcp` reads its input a part at a time; a part given here never goes past a line feed, so that the server
// holds at most the line it handles. While it handles a request, the session tells each door it calls (`door`, with
// the request's answer for a failing door, cut where the failure goes) and its end (`done`), and a door's panic
// (`panic`). A door that fails ends the instance (a panic aborts in WebAssembly; running out of memory or stack traps):
// the host then answers that request as the server answers a door that fails, in the bridge's words of the failure
// (errors.ts), and starts a session in the failed one's place, with the legacy session the server had open, which
// reads the input on from the next line. Any other end of an instance that is not an exit is a failure of the
// compiler behind the bridge, and the command's: said on standard error, exit status 2, as a module that is missing or
// refused is.
//
// Paths are text, as the command line gave them; `parent` and `join` are answered as Rust's std::path answers them
// on this platform, so that the command names a file as the native command line would.
//
// A request is checked before the host does anything for it: its tag, its number of fields, a path that is UTF-8
// and a number that is digits. A request that is not well formed, a frame longer than MAX_FRAME_BYTES, and an end of
// the instance with part of a frame written are each a failure of the compiler, with nothing done for that frame.

import { mkdirSync, readdirSync, readFileSync, readSync, statSync, writeFileSync, writeSync } from "node:fs";
import { CompilerFailure } from "./errors.js";
import { randomBytes, stoppedFailure, validateModule, WASI_IMPORTS, WASI_MODULE, MAX_IOVECS, MAX_MEMORY_PAGES, MAX_STDERR_BYTES } from "./host.js";

/** The tag of the frame that starts a session. */
export const SESSION_TAG = "mandate-session/1";

/** The exit status of a command whose instance ended without exiting (a trap): a failure of the compiler behind the bridge. */
export const FAILED_STATUS = 2;

/** What a session reads and writes: the process's descriptors by default, other functions for a test. */
export interface SessionStreams {
  /** Reads into `into` from standard input; the number of bytes, 0 at its end. Blocks until some arrive. */
  readIn(into: Uint8Array): number;
  /** Writes all of `bytes` to standard output; throws when it cannot. */
  writeOut(bytes: Uint8Array): void;
  /** Writes `bytes` to standard error; never throws. */
  writeErr(bytes: Uint8Array): void;
}

const sleeper = new Int32Array(new SharedArrayBuffer(4));
/** Waits a millisecond: for a descriptor that answered EAGAIN. */
const pause = (): void => void Atomics.wait(sleeper, 0, 0, 1);

/** The process's own descriptors, read and written synchronously. */
export const processStreams: SessionStreams = {
  readIn(into) {
    for (;;) {
      try {
        return readSync(0, into, 0, into.length, null);
      } catch (e) {
        const code = (e as NodeJS.ErrnoException).code;
        if (code === "EAGAIN") pause();
        // The end of a pipe on Windows; a closed standard input, which Rust's std reads as its end.
        else if (code === "EOF" || code === "EBADF") return 0;
        else throw e;
      }
    }
  },
  writeOut(bytes) {
    let at = 0;
    while (at < bytes.length) {
      try {
        at += writeSync(1, bytes, at, bytes.length - at);
      } catch (e) {
        if ((e as NodeJS.ErrnoException).code === "EAGAIN") pause();
        else throw e;
      }
    }
  },
  writeErr(bytes) {
    let at = 0;
    while (at < bytes.length) {
      try {
        at += writeSync(2, bytes, at, bytes.length - at);
      } catch (e) {
        if ((e as NodeJS.ErrnoException).code === "EAGAIN") pause();
        else return;
      }
    }
  },
};

// ── frames ──────────────────────────────────────────────────────────────

const utf8 = new TextEncoder();
const bytesOf = (f: string | Uint8Array): Uint8Array => (typeof f === "string" ? utf8.encode(f) : f);

/** The frame `tag` with `fields`. */
export function frame(tag: string, fields: Array<string | Uint8Array>): Uint8Array {
  const parts = fields.map(bytesOf);
  const header = utf8.encode(`${[tag, ...parts.map((p) => String(p.length))].join(" ")}\n`);
  const out = new Uint8Array(header.length + parts.reduce((n, p) => n + p.length, 0));
  out.set(header, 0);
  let at = header.length;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

// ignoreBOM keeps a U+FEFF that begins a field: a path that starts with it names another file than one without it.
const strictUtf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/**
 * The most bytes one frame from the module may have, its header with it. The module builds a frame whole in its own
 * memory before it writes it, and that memory cannot grow past MAX_MEMORY_PAGES (256 MiB), so no real request is
 * longer.
 */
export const MAX_FRAME_BYTES = MAX_MEMORY_PAGES * 64 * 1024;

/**
 * The fields of each request, one letter a field: `t` text (UTF-8), `n` a number (decimal digits), `b` bytes.
 * session.rs sends each request with exactly these.
 */
const REQUESTS = new Map<string, string>([
  ["read", "t"],
  ["write", "tb"],
  ["mkdir", "t"],
  ["list", "t"],
  ["input", ""],
  ["part", "n"],
  ["out", "b"],
  ["now", ""],
  ["parent", "t"],
  ["join", "tt"],
  ["usage", ""],
  ["door", "tttt"],
  ["done", ""],
  ["panic", ""],
]);

// ── paths, as Rust's std::path takes them ───────────────────────────────

const WINDOWS = process.platform === "win32";

/** Whether `c` separates the names of a path. */
const isSep = (c: string | undefined, windows = WINDOWS): boolean => c === "/" || (windows && c === "\\");

/** The length of a Windows path's prefix: a drive (`C:`), or a UNC share (`\\server\share`); 0 for none. */
function prefixLength(p: string): number {
  if (/^[A-Za-z]:/.test(p)) return 2;
  const unc = /^[\\/]{2}[^\\/]+[\\/][^\\/]*/.exec(p);
  return unc ? unc[0].length : 0;
}

/** The length of what comes before a path's first name: its prefix and root, or a `.` it begins with. */
function headLength(p: string, windows: boolean): number {
  const prefix = windows ? prefixLength(p) : 0;
  if (isSep(p[prefix], windows)) return prefix + 1;
  if (prefix === 0 && p[0] === "." && (p.length === 1 || isSep(p[1], windows))) return 1;
  return prefix;
}

/** `p` without the separators and `.` names at its end, never shorter than `head`. */
function trimBack(p: string, head: number, windows: boolean): string {
  let s = p;
  for (;;) {
    if (s.length > head && isSep(s[s.length - 1], windows)) s = s.slice(0, -1);
    else if (s.length > head && s.endsWith(".") && (s.length - 1 === head || isSep(s[s.length - 2], windows))) s = s.slice(0, -1);
    else return s;
  }
}

/** `Path::new(p).parent()`, or "" when it has none, as main.rs of mandate-cli gives it. */
export function rustParent(p: string, windows = WINDOWS): string {
  const head = headLength(p, windows);
  const s = trimBack(p, head, windows);
  if (s.length <= head) return "";
  let cut = s.length - 1;
  while (cut >= head && !isSep(s[cut], windows)) cut--;
  return trimBack(s.slice(0, Math.max(cut, head)), head, windows);
}

/** `Path::new(dir).join(name)`, as main.rs of mandate-cli gives it. */
export function rustJoin(dir: string, name: string, windows = WINDOWS): string {
  if (!windows) {
    if (name.startsWith("/")) return name;
    return dir === "" || dir.endsWith("/") ? dir + name : `${dir}/${name}`;
  }
  if (prefixLength(name) > 0) return name;
  if (isSep(name[0], true)) return dir.slice(0, prefixLength(dir)) + name;
  const driveOnly = /^[A-Za-z]:$/.test(dir);
  return dir === "" || isSep(dir[dir.length - 1], true) || driveOnly ? dir + name : `${dir}\\${name}`;
}

// ── the host ────────────────────────────────────────────────────────────

/** How one instance ended. */
type Ended = { exit: number } | { failure: CompilerFailure; door?: DoorCall; panicked: boolean };

/** A door the module is in the call of, as the session told it. */
interface DoorCall {
  door: string;
  before: string;
  after: string;
  session: string;
}

class Exit {
  constructor(readonly status: number) {}
}
/** The module asked the host for what it does not do. */
class HostRefusal {
  constructor(readonly reason: string) {}
}

/** The kind and the message of a failed file call, as a request's `err` answer carries them. */
function errOf(e: unknown): Uint8Array {
  const code = (e as NodeJS.ErrnoException).code;
  return frame("err", [code === "ENOENT" ? "not_found" : "other", e instanceof Error ? e.message : String(e)]);
}

/** What a launcher gives a session besides the command and the streams. */
export interface SessionOptions {
  /**
   * What the command line's usage ends with in place of its last line (the request `usage`): the lines of the
   * commands the launcher handles itself.
   */
  usageTail?: string;
  /**
   * Told the name of each door the module calls while the server handles a request, as the call starts; what it
   * throws ends the instance as a failure inside that door would (a test's way to make a door fail).
   */
  onDoor?: (door: string) => void;
}

/**
 * Runs `mandate <args>` in sessions of `module` until the command ends, and gives its exit status. A door that fails
 * while `mandate mcp` handles a request is answered and a session started in the failed one's place.
 */
export function runSession(module: WebAssembly.Module, args: readonly string[], streams: SessionStreams = processStreams, options: SessionOptions = {}): number {
  validateModule(module);
  const input = new StdinReader(streams);
  let resume = "";
  for (;;) {
    const ended = runInstance(module, [resume, ...args], input, streams, options);
    if ("exit" in ended) return ended.exit;
    if (ended.door) {
      const line = ended.door.before + JSON.stringify(ended.failure.message).slice(1, -1) + ended.door.after;
      try {
        streams.writeOut(utf8.encode(line));
      } catch (e) {
        streams.writeErr(utf8.encode(`mandate: cannot write standard output: ${e instanceof Error ? e.message : String(e)}\n`));
        return 1;
      }
      resume = ended.door.session;
      continue;
    }
    // Outside a door the failure names the command that was running instead.
    const command = `running \`mandate${args.length > 0 ? ` ${args[0]}` : ""}\``;
    const said = ended.failure.door ? ended.failure.message : ended.failure.message.replace(/^the Rust compiler failed /, `the Rust compiler failed ${command} `);
    streams.writeErr(utf8.encode(`mandate: ${said}\n`));
    return FAILED_STATUS;
  }
}

/** Standard input as the sessions read it, kept across them: what was read and not yet given. */
class StdinReader {
  private pending = new Uint8Array(0);
  private ended = false;
  constructor(private readonly streams: SessionStreams) {}

  /** At most `most` bytes, up to and with the first line feed; none at the end. */
  part(most: number): Uint8Array {
    if (most <= 0) return new Uint8Array(0);
    if (this.pending.length === 0 && !this.ended) {
      const into = new Uint8Array(64 * 1024);
      const n = this.streams.readIn(into);
      if (n === 0) this.ended = true;
      this.pending = into.subarray(0, n);
    }
    const feed = this.pending.indexOf(10);
    const take = Math.min(most, feed === -1 ? this.pending.length : feed + 1);
    const out = this.pending.slice(0, take);
    this.pending = this.pending.subarray(take);
    return out;
  }

  /** The rest of the input, to its end. */
  rest(): Uint8Array {
    const chunks: Uint8Array[] = [this.pending];
    let total = this.pending.length;
    this.pending = new Uint8Array(0);
    while (!this.ended) {
      const into = new Uint8Array(Math.max(64 * 1024, Math.min(total, 16 * 1024 * 1024)));
      const n = this.streams.readIn(into);
      if (n === 0) this.ended = true;
      else {
        chunks.push(into.subarray(0, n));
        total += n;
      }
    }
    return Buffer.concat(chunks, total);
  }
}

/** One instance of the module, run with the start frame of `fields` (the session to resume, then the arguments). */
function runInstance(module: WebAssembly.Module, fields: string[], input: StdinReader, streams: SessionStreams, { onDoor, usageTail }: SessionOptions): Ended {
  // What the module is given on descriptor 0: the start frame, then each answer.
  let toModule: Uint8Array = frame(SESSION_TAG, fields);
  // What the module wrote on descriptor 1 and is not yet a whole frame.
  let fromModule = new Uint8Array(64 * 1024);
  let fromLength = 0;
  let door: DoorCall | undefined;
  let panicked = false;
  // What standard error said during a door's call: kept to read a failure, never shown.
  const said = new Uint8Array(MAX_STDERR_BYTES);
  let saidBytes = 0;
  let memory: WebAssembly.Memory | undefined;

  const unsigned = (x: number): number => (x < 0 ? x >>> 0 : x);
  const view = (at: number, length: number): Uint8Array => {
    const buffer = memory!.buffer;
    const from = unsigned(at);
    const n = unsigned(length);
    if (from > buffer.byteLength || n > buffer.byteLength - from) throw new HostRefusal("the module named memory past the end of its own");
    return new Uint8Array(buffer, from, n);
  };
  const put32 = (at: number, v: number): void => {
    const b = view(at, 4);
    new DataView(b.buffer, b.byteOffset, 4).setUint32(0, v, true);
  };
  const eachIovec = (iovs: number, n: number, f: (at: number, length: number) => boolean | void): void => {
    const count = unsigned(n);
    if (count > MAX_IOVECS) throw new HostRefusal(`the module named ${count} buffers in one call; the host takes at most ${MAX_IOVECS}`);
    for (let i = 0; i < count; i++) {
      const entry = view(unsigned(iovs) + i * 8, 8);
      const v = new DataView(entry.buffer, entry.byteOffset, 8);
      const length = v.getUint32(4, true);
      if (length === 0) continue;
      if (f(v.getUint32(0, true), length) === false) return;
    }
  };
  const answer = (bytes: Uint8Array): void => {
    if (toModule.length === 0) toModule = bytes;
    else toModule = Buffer.concat([toModule, bytes]);
  };
  const ok = (...f: Array<string | Uint8Array>): void => answer(frame("ok", f));

  /** The fields of the request `tag` as text (empty for a field of bytes), once it is checked to be one. */
  const checked = (tag: string, f: Uint8Array[]): string[] => {
    const kinds = REQUESTS.get(tag);
    if (kinds === undefined) throw new HostRefusal(`the module asked for ${JSON.stringify(tag.slice(0, 40))}, which is not a request of a session`);
    if (f.length !== kinds.length) throw new HostRefusal(`the module sent the request ${tag}, which has ${kinds.length} fields, with ${f.length}`);
    return f.map((b, i) => {
      if (kinds[i] === "b") return "";
      let s: string;
      try {
        s = strictUtf8.decode(b);
      } catch {
        throw new HostRefusal(`the module sent the request ${tag} with a field that is not UTF-8`);
      }
      if (kinds[i] === "n" && !/^\d{1,10}$/.test(s)) throw new HostRefusal(`the module sent the request ${tag} with a field that is not a number`);
      return s;
    });
  };

  /** Answers the request `tag` with `f`, its fields. */
  const serve = (tag: string, f: Uint8Array[]): void => {
    const t = checked(tag, f);
    const p = (i: number): string => t[i]!;
    switch (tag) {
      case "read":
        try {
          return ok(readFileSync(p(0)));
        } catch (e) {
          return answer(errOf(e));
        }
      case "write":
        try {
          writeFileSync(p(0), f[1]!);
          return ok();
        } catch (e) {
          return answer(errOf(e));
        }
      case "mkdir":
        try {
          // Rust's create_dir_all makes nothing of an empty path, and says it is there.
          if (p(0) !== "") mkdirSync(p(0), { recursive: true });
          return ok();
        } catch (e) {
          return answer(errOf(e));
        }
      case "list":
        try {
          const dir = p(0);
          const out: string[] = [];
          for (const d of readdirSync(dir, { withFileTypes: true })) {
            // As Rust's Path::is_dir, through a symbolic link.
            const isDir = d.isDirectory() || (d.isSymbolicLink() && statSync(rustJoin(dir, d.name), { throwIfNoEntry: false })?.isDirectory() === true);
            out.push(isDir ? "d" : "f", d.name);
          }
          return ok(...out);
        } catch (e) {
          return answer(errOf(e));
        }
      case "input":
        try {
          return ok(input.rest());
        } catch (e) {
          return answer(errOf(e));
        }
      case "part":
        try {
          return ok(input.part(Number(p(0))));
        } catch (e) {
          return answer(errOf(e));
        }
      case "out":
        try {
          streams.writeOut(f[0]!);
          return ok();
        } catch (e) {
          return answer(errOf(e));
        }
      case "now":
        return ok(String(Math.floor(Date.now() / 1000)));
      case "parent":
        return ok(rustParent(p(0)));
      case "join":
        return ok(rustJoin(p(0), p(1)));
      case "usage":
        return ok(usageTail ?? "");
      case "door":
        door = { door: p(0), before: p(1), after: p(2), session: p(3) };
        saidBytes = 0;
        onDoor?.(door.door);
        return;
      case "done":
        door = undefined;
        return;
      case "panic":
        panicked = true;
        return;
    }
  };

  /** Serves every whole frame the module has written. */
  const drain = (): void => {
    let at = 0;
    for (;;) {
      const feed = fromModule.subarray(at, fromLength).indexOf(10);
      if (feed === -1) break;
      const words = Buffer.from(fromModule.buffer, fromModule.byteOffset + at, feed).toString("latin1").split(" ");
      const lengths = words.slice(1).map((w) => (/^\d{1,10}$/.test(w) ? Number(w) : NaN));
      if (lengths.some((n) => !Number.isSafeInteger(n))) throw new HostRefusal("the module wrote a frame whose header is not one");
      const total = lengths.reduce((n, l) => n + l, 0);
      if (feed + 1 + total > MAX_FRAME_BYTES) throw new HostRefusal(`the module wrote a frame of ${feed + 1 + total} bytes; the host takes at most ${MAX_FRAME_BYTES}`);
      const start = at + feed + 1;
      if (fromLength - start < total) break;
      const fields: Uint8Array[] = [];
      let from = start;
      for (const l of lengths) {
        fields.push(fromModule.slice(from, from + l));
        from += l;
      }
      at = from;
      serve(words[0]!, fields);
    }
    if (at > 0) {
      fromModule.copyWithin(0, at, fromLength);
      fromLength -= at;
    }
  };

  const wasi: Record<(typeof WASI_IMPORTS)[number], (...a: number[]) => number> = {
    random_get: (at, length) => {
      randomBytes(view(at!, length!));
      return 0;
    },
    environ_sizes_get: (countAt, sizeAt) => {
      put32(countAt!, 0);
      put32(sizeAt!, 0);
      return 0;
    },
    environ_get: () => 0,
    clock_time_get: () => 52,
    fd_read: (fd, iovs, n, readAt) => {
      if (fd !== 0) return 8;
      let total = 0;
      eachIovec(iovs!, n!, (at, length) => {
        const take = Math.min(length, toModule.length);
        if (take > 0) view(at, take).set(toModule.subarray(0, take));
        toModule = toModule.subarray(take);
        total += take;
        return take === length;
      });
      put32(readAt!, total);
      return 0;
    },
    fd_write: (fd, iovs, n, writtenAt) => {
      if (fd !== 1 && fd !== 2) return 8;
      let total = 0;
      eachIovec(iovs!, n!, (at, length) => {
        const chunk = view(at, length);
        if (fd === 1) {
          if (fromLength + length > MAX_FRAME_BYTES) throw new HostRefusal(`the module wrote a frame of more than ${MAX_FRAME_BYTES} bytes`);
          if (fromLength + length > fromModule.length) {
            const grown = new Uint8Array(Math.min(MAX_FRAME_BYTES, Math.max(fromLength + length, fromModule.length * 2)));
            grown.set(fromModule.subarray(0, fromLength));
            fromModule = grown;
          }
          fromModule.set(chunk, fromLength);
          fromLength += length;
        } else if (door) {
          const keep = Math.min(length, MAX_STDERR_BYTES - Math.min(saidBytes, MAX_STDERR_BYTES));
          if (keep > 0) said.set(chunk.subarray(0, keep), saidBytes);
          saidBytes += length;
        } else {
          streams.writeErr(chunk.slice());
        }
        total += length;
      });
      put32(writtenAt!, total);
      if (fd === 1) drain();
      return 0;
    },
    proc_exit: (status) => {
      throw new Exit(status!);
    },
  };

  const refused = (reason: string): CompilerFailure => new CompilerFailure("host_error", door?.door, `the host stopped the session: ${reason}`);
  /** The instance's end by exit with `status`: a failure when the module wrote part of a frame and not the rest. */
  const exited = (status: number): Ended => (fromLength > 0 ? { failure: refused("the module ended with part of a frame written"), panicked } : { exit: status });

  try {
    const instance = new WebAssembly.Instance(module, { [WASI_MODULE]: wasi });
    memory = instance.exports["memory"] as WebAssembly.Memory;
    (instance.exports["_start"] as () => void)();
    return exited(0);
  } catch (e) {
    if (e instanceof Exit) return exited(e.status);
    const stopped = e instanceof HostRefusal ? refused(e.reason) : undefined;
    const failure =
      stopped ??
      (panicked && door
        ? new CompilerFailure("trap", door.door, "the module panicked")
        : stoppedFailure(door?.door || "", { stdout: new Uint8Array(0), stderr: said.slice(0, Math.min(saidBytes, MAX_STDERR_BYTES)), stderrBytes: saidBytes, stopped: e, memoryBytes: memory ? memory.buffer.byteLength : 0 }));
    return { failure, ...(door && !stopped ? { door } : {}), panicked };
  }
}
