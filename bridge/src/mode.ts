// The bridge's second entry point, `@mandate/bridge/mode`: what is about the compiler behind the bridge rather than a
// function of it. There is one compiler behind the bridge: the Rust compiler's WebAssembly module (rust.ts). A
// process without the module fails by name (`CompilerFailure`, `module_missing`); it never falls back to another
// compiler.
//
// This entry gives the errors a caller tells apart (CompilerFailure and its kinds), a way for a test to run a block
// on another module, or on another module for some doors (`withCompiler`), the hand-over of the module to a worker
// process (`compilerForWorker`, `adoptCompiler`), and which module answers (`compilerIdentity`, for a run to
// record).

import { currentModule, place, placed } from "./wasm/call.js";
import { CompilerFailure } from "./wasm/errors.js";
import { compileModuleBytes, moduleBytes, moduleIdentity, type ModuleIdentity } from "./wasm/module.js";

export type { ModuleIdentity } from "./wasm/module.js";

export { CompilerFailure, FAILURE_KINDS, type FailureKind } from "./wasm/errors.js";

/** A module for a block: compiled already, or its bytes. */
export type ModuleLike = WebAssembly.Module | Uint8Array;

const compiled = (m: ModuleLike): WebAssembly.Module => (m instanceof WebAssembly.Module ? m : compileModuleBytes(m));

/** What a block may run on besides the process's module: another module, or another module for some doors (to make one fail). */
export interface CompilerBlock {
  module?: ModuleLike;
  doors?: Record<string, ModuleLike>;
}

/**
 * Runs `fn` with the facade answering on `o.module`, and on `o.doors` for the doors it names, when given, then puts
 * everything back, also when `fn` throws; a promise is waited for. Not for blocks that run at the same time as each
 * other.
 */
export function withCompiler<T>(fn: () => T, o: CompilerBlock = {}): T {
  const before = o.module || o.doors ? place({ ...(o.module ? { module: compiled(o.module) } : {}), ...(o.doors ? { doors: Object.fromEntries(Object.entries(o.doors).map(([d, x]) => [d, compiled(x)])) } : {}) }) : undefined;
  const restore = (): void => {
    if (before) place(before);
  };
  let r: T;
  try {
    r = fn();
  } catch (e) {
    restore();
    throw e;
  }
  if (r instanceof Promise) return r.finally(restore) as T;
  restore();
  return r;
}

// ── a worker process ────────────────────────────────────────────────────

export interface HandedModule {
  bytes: Uint8Array;
  identity: ModuleIdentity;
}

/**
 * What a process hands a worker process it starts, so that the worker answers as it does: the bytes of the module
 * (and of any placed on doors of their own), and which module each is.
 */
export interface WorkerCompiler {
  module: HandedModule;
  doors?: Record<string, HandedModule>;
}

function handed(module: WebAssembly.Module): HandedModule {
  const bytes = moduleBytes(module);
  const identity = moduleIdentity(module);
  if (!bytes || !identity) throw new CompilerFailure("module_refused", undefined, "a worker cannot be handed a module whose bytes the bridge has not read; compile it with compileModuleBytes");
  return { bytes, identity };
}

const eachDoor = <A, B>(doors: Record<string, A>, fn: (module: A) => B): Record<string, B> => Object.fromEntries(Object.entries(doors).map(([door, module]) => [door, fn(module)]));

/**
 * What to hand a worker process now: the bytes the module was compiled from (a WebAssembly.Module does not cross to
 * another process; the file is not read again). Throws the CompilerFailure of a module that is missing or refused.
 */
export function compilerForWorker(): WorkerCompiler {
  const { doors } = placed();
  return { module: handed(currentModule()), ...(doors ? { doors: eachDoor(doors, handed) } : {}) };
}

/**
 * In a worker: answers on the module the process that started it handed over (`compilerForWorker`). The worker
 * compiles the bytes itself, and checks them as any bytes are checked (wasm/module.ts, `compileModuleBytes`).
 */
export function adoptCompiler(c: WorkerCompiler): void {
  const compile = (m: HandedModule): WebAssembly.Module => compileModuleBytes(m.bytes, "the module handed over", m.identity.from, m.identity.sha256);
  place({ module: compile(c.module), ...(c.doors ? { doors: eachDoor(c.doors, compile) } : {}) });
}

/**
 * Which compiler answers now: the Rust compiler's module, by the SHA-256 and the length of its bytes and where it
 * came from (the bridge's own place, MANDATE_WASM, or bytes a test gave), for a run to record. Throws the
 * CompilerFailure of a module that is missing or refused.
 */
export function compilerIdentity(): { mode: "rust"; module?: ModuleIdentity } {
  const identity = moduleIdentity(currentModule());
  return { mode: "rust", ...(identity ? { module: identity } : {}) };
}
