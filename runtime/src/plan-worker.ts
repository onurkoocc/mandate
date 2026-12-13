// The worker a lead's writing is checked in (spec/envelope.md "Limits"): a
// sub-program, or an amendment of the envelope. It is a process of its own,
// which the runtime starts with the heap limit a check may have on its command
// line, so the runtime can stop a check that takes too long, and V8 ends one
// that needs more memory, without stopping anything else. It holds nothing:
// each message is one check, and its answer is the check's result.
//
// Its first message says what its heap is limited to, as V8 reports it: the
// runtime sends it nothing to check before it has held that to the limit it
// gave. It then answers with the compiler the process that started it answers
// with: the bytes of the Rust compiler's module come in a message of their own
// before the first check (`compilerForWorker`), so that the module is not
// read again. The Rust compiler's memory is its module's own, at most
// 256 MiB, not this process's heap: a check that reaches that ceiling is
// `check_limit` as one that reaches the heap's is. Any other failure of the
// compiler is the check's failure (`check_failed`), never a check that passed.

import { getHeapStatistics } from "node:v8";
import type { SubprogramInput } from "@mandate/bridge";
import { adoptCompiler, CompilerFailure, type WorkerCompiler } from "@mandate/bridge/mode";
import { checkedSubprogram } from "./attention.js";
import { checkAmended, type AmendedInput } from "./package.js";

/** The memory the Rust compiler's module may have, in MB: what a check that runs out of it needed more than. */
const MODULE_MB = 256;

process.on("message", (m: { compiler?: WorkerCompiler; id: number; input?: SubprogramInput; amendment?: AmendedInput }) => {
  if (m.compiler) return adoptCompiler(m.compiler);
  let answer: Record<string, unknown>;
  try {
    // 0.7: with the attention facts of a sub-program whose workflow runs a stage or a report (attention.ts).
    answer = { result: m.amendment ? checkAmended(m.amendment) : checkedSubprogram(m.input!) };
  } catch (e) {
    if (e instanceof CompilerFailure && e.kind === "out_of_memory") answer = { limit: { limit: "memory", max: MODULE_MB } };
    // What the lead is told: a failure of the compiler as it may be shown to a model.
    else answer = { error: e instanceof CompilerFailure ? e.shown : e instanceof Error ? e.message : String(e) };
  }
  process.send!({ id: m.id, ...answer });
});

process.send!({ heap: getHeapStatistics().heap_size_limit });
