// The example of `mandate new` with the real programs, on any system:
//
//   node scripts/hello.mjs target/debug
//
// It checks the example, tries it, computes the run again, exports it and has
// `verify-journal` accept the export and refuse it with one byte changed. The
// steps that need a person at a terminal are in signed.rs and whole.rs of
// crates/mandate-app/tests/.

import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const programs = resolve(process.argv[2] ?? "target/debug");
const folder = mkdtempSync(join(tmpdir(), "mandate-hello-"));
const env = { ...process.env, MANDATE_HOME: join(folder, "home") };

function run(program, args, code) {
  const { status, stdout, stderr, error } = spawnSync(join(programs, program), args, { cwd: folder, env, encoding: "utf8" });
  console.log(`$ ${program} ${args.join(" ")}\n${stdout ?? ""}${stderr ?? ""}`);
  if (error) throw error;
  if (status !== code) throw new Error(`${program} ended with ${status}, not ${code}`);
  return stdout;
}
const must = (holds, what) => {
  if (!holds) throw new Error(what);
};

try {
  run("mandate", ["version"], 0);
  run("mandate", ["ledger", "new", "--plain"], 0);
  run("mandate", ["new", "hello"], 0);
  const program = "hello/match-invoices.mdt";
  run("mandate", ["check", program], 0);
  const inputs = ["--in", "invoices=hello/invoices", "--in", "payments=hello/payments.xlsx"];
  const done = JSON.parse(run("mandate", ["run", program, "--set", "month=2026-07", ...inputs, "--json"], 0));
  must(done.state === "succeeded", `the run is ${done.state}`);
  must(done.would_write?.length === 1, "the run shows no file");
  must(readdirSync(join(folder, "hello/results")).length === 0, "a test wrote a file");
  run("mandate", ["replay", done.run], 0);
  run("mandate", ["export", done.run, "--out", "run.ndjson", "--trust", "trust.json"], 0);
  const report = JSON.parse(run("verify-journal", ["run.ndjson", "--trust", "trust.json"], 0));
  must(report.result === "verified", `the export is ${report.result}`);

  const bytes = readFileSync(join(folder, "run.ndjson"));
  const at = bytes.indexOf("ORN2026");
  must(at >= 0, "the export holds no invoice");
  bytes[at + 6] ^= 1;
  writeFileSync(join(folder, "changed.ndjson"), bytes);
  const changed = JSON.parse(run("verify-journal", ["changed.ndjson", "--trust", "trust.json"], 1));
  must(changed.result === "broken", `the changed export is ${changed.result}`);
  console.log("hello: all steps passed");
} finally {
  rmSync(folder, { recursive: true, force: true });
}
