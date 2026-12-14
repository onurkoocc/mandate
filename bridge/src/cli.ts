#!/usr/bin/env node
// mandate — the command line, as Node runs it.
//
// It is a launcher and knows no compile command. A command that controls a run (`run`, `status`, `approve`, `test`,
// … : CONTROL below, the runtime's CONTROL_COMMANDS) is handed to the runtime's command line, @mandate/runtime/cli,
// which is loaded only then. Every other word, `mandate mcp` among them, and no word at all, is the Rust command line
// itself (crates/mandate-cli), run inside the compiler's WebAssembly module as a session (wasm/session.ts,
// crates/mandate-wasm/src/session.rs): its arguments, standard output, standard error, exit status and the files it
// writes are the native command line's. One thing is the launcher's: the usage the Rust command line prints ends with
// the lines of the control commands (CONTROL_USAGE below) where the native one says they are not its own. The session
// runs on a thread of its own with a stack of 64 MiB, as the native command does, so that the deepest program that
// loads checks whatever stack Node's main thread has.
//
// A failure of the compiler behind the bridge is the command's failure: exit status 2, with what failed. A module that
// is missing or refused (wasm/module.ts) is one, and so is an instance that ends without exiting (a trap); but while
// `mandate mcp` handles a request, a door that fails is that request's failure, and the server serves the next one.

import { isMainThread, Worker, workerData } from "node:worker_threads";

const CONTROL = new Set(["init", "run", "status", "approve", "decline", "answer", "cancel", "reconcile", "shadow-diff", "raise-limits", "replay", "artifact", "show", "denials", "rotate-key", "test", "onboard", "drift", "deploy", "key", "decision", "verify-decision", "approve-envelope", "amend", "journal", "egress", "halt", "otel", "connector", "review", "tick", "promote", "waits", "watch", "decide"]);

/**
 * The usage's lines for the commands in CONTROL, each with its arguments (the runtime's own usage, runtime/src/cli.ts,
 * says more of each): what the Rust command line's usage ends with here, in place of its line that says they are not
 * its own. The lines of the other commands are the Rust's (USAGE of crates/mandate-cli/src/commands.rs).
 */
const CONTROL_USAGE = [
  "  init [--dir DIR] [--member NAME]",
  "  run | status | approve | decline | answer | cancel | raise-limits | replay | artifact | show | denials | rotate-key   (see `mandate status`)",
  "  reconcile <run> <operation> [--key FILE] | shadow-diff <run> <other run>",
  "  key new [--out FILE] | decision <run> <digest> | verify-decision <record.json> --key <public key.pem> [--lock FILE]",
  "  approve-envelope <file> --key FILE [--member NAME] [--workflow W] [--lock <lock.json>] [--module <file>]… [--libraries <dir>]",
  "  amend <run> --revision N --key FILE [--member NAME] (approve | decline)",
  "  journal export <run> [--out FILE] | journal key [--out FILE] | journal verify <export.json> --key <public key.pem>…",
  "  halt (--tenant T | --all) [--reason TEXT] [--by WHO] | halt --lift (--tenant T | --all) --by WHO | halt --list",
  "  otel export --endpoint <url> [--run R | --tenant T] [--follow] [--json]",
  "  egress serve --config <mandate.egress.json>   (the reference egress proxy)",
  "  connector pin <program> [--lock FILE] [--module FILE]… [--libraries DIR] [--config FILE]",
  "  review <run> --revision N --key FILE [--member NAME] [--waive I,J] [--decline K]",
  "  tick [--follow] [--interval 10s] [--no-notify]",
  "  promote <run> --to read_only|live --key FILE [--member NAME] [--yes]",
  "  waits (--role R | --member M) [--tenant T] [--json]",
  "  watch --member M --out DIR [--follow] [--interval 10s] [--refresh SECONDS]",
  "  watch <run> --role R --jsonl",
  "  decide --key FILE [--member NAME]",
  "  test <file> [--json] [--lock <lock.json>] [--libraries <dir>]",
  "  onboard --component NAME=DIR… [--host HOST=NAME]… [--repo NAME=OWNER/REPO]… [--name MODULE]",
  "  drift --module MODEL --component NAME=DIR… [--host HOST=NAME]… [--json]",
  "  deploy <program> --target managed-agents [--lock FILE] [--module FILE]… [--libraries DIR] [--agents A,B] [--name PREFIX] [--harness-tokens N]",
  "",
].join("\n");

/** The stack of the thread a session runs on, in MiB: the native command's (crates/mandate-cli/src/main.rs). */
const STACK_MB = 64;

/** Control commands belong to the runtime, which depends on the compiler; it is loaded only when asked for. */
async function control(argv: string[]): Promise<void> {
  const specifier: string = "@mandate/runtime/cli";
  let runtime: { main(argv: string[]): Promise<number> };
  try {
    runtime = (await import(specifier)) as typeof runtime;
  } catch (e) {
    process.stderr.write(`mandate: ${argv[0]} needs @mandate/runtime (built): ${(e as Error).message}\n`);
    process.exit(2);
  }
  process.exit(await runtime.main(argv));
}

/**
 * A failure of the compiler behind the bridge (its module missing, trapping, out of memory, or answering what is
 * not an answer) is the command's failure, never a program that checks: exit status 2, with what failed.
 */
async function failed(e: unknown): Promise<never> {
  const { CompilerFailure } = await import("./wasm/errors.js");
  if (!(e instanceof CompilerFailure)) throw e;
  process.stderr.write(`mandate: ${e.message}\n`);
  process.exit(2);
}

/** Runs the Rust command line on `argv` in a session on a thread of its own, and exits with its status. */
function compile(argv: string[]): void {
  const worker = new Worker(new URL(import.meta.url), { workerData: argv, resourceLimits: { stackSizeMb: STACK_MB }, stdin: false, stdout: false, stderr: false });
  worker.on("error", (e) => {
    process.stderr.write(`mandate: the command's thread failed: ${e instanceof Error ? e.message : String(e)}\n`);
    process.exitCode = 2;
  });
  worker.on("exit", (code) => {
    process.exitCode ??= code;
  });
}

/** The session's thread: the module, compiled and checked, runs the command. */
async function session(argv: string[]): Promise<void> {
  const { writeSync } = await import("node:fs");
  const { CompilerFailure } = await import("./wasm/errors.js");
  const { processModule } = await import("./wasm/module.js");
  const { runSession } = await import("./wasm/session.js");
  let status: number;
  try {
    status = runSession(processModule(), argv, undefined, { usageTail: CONTROL_USAGE });
  } catch (e) {
    if (!(e instanceof CompilerFailure)) throw e;
    writeSync(2, `mandate: ${e.message}\n`);
    status = 2;
  }
  process.exit(status);
}

if (!isMainThread) void session(workerData as string[]);
else {
  const argv = process.argv.slice(2);
  if (CONTROL.has(argv[0] ?? "")) void control(argv).catch(failed);
  else compile(argv);
}
