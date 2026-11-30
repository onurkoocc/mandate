import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

export const repoRoot = fileURLToPath(new URL("../../", import.meta.url));

export interface Tree {
  /** The bridge's command line (`mandate`), as a JavaScript file to run with node. */
  bridgeCli: string;
  dir: string;
  remove(): void;
}

/**
 * The command line as JavaScript without any `dist/` directory: the bridge's sources are compiled with the
 * TypeScript compiler (a devDependency of the bridge) into a temporary directory that keeps their layout, so that the
 * files it reads from beside itself (the schemas and the specification, which the bridge's MCP server finds by a path
 * from its own address) are found at the same relative places.
 */
export function buildTree(): Tree {
  const dir = mkdtempSync(join(tmpdir(), "mdt-bridge-"));
  const config = ts.readConfigFile(join(repoRoot, "bridge", "tsconfig.json"), ts.sys.readFile);
  const parsed = ts.parseJsonConfigFileContent(config.config, ts.sys, join(repoRoot, "bridge"));
  const program = ts.createProgram({
    rootNames: [join(repoRoot, "bridge", "src", "cli.ts")],
    options: { ...parsed.options, rootDir: repoRoot, outDir: dir, noEmit: false, declaration: false, sourceMap: false, composite: false, incremental: false },
  });
  const emitted = program.emit();
  if (emitted.emitSkipped) throw new Error("the sources did not compile into " + dir);
  copyFileSync(join(repoRoot, "bridge", "package.json"), join(dir, "bridge", "package.json"));
  // The Rust compiler's module and its digest, in the bridge's own place, when build:wasm has put them there.
  for (const f of ["mandate-wasm.wasm", "mandate-wasm.digest.json"]) {
    if (!existsSync(join(repoRoot, "bridge", "wasm", f))) continue;
    mkdirSync(join(dir, "bridge", "wasm"), { recursive: true });
    copyFileSync(join(repoRoot, "bridge", "wasm", f), join(dir, "bridge", "wasm", f));
  }
  mkdirSync(join(dir, "spec"));
  for (const f of ["ir.schema.json", "lock.schema.json", "core.md"]) copyFileSync(join(repoRoot, "spec", f), join(dir, "spec", f));
  symlinkSync(join(repoRoot, "node_modules"), join(dir, "node_modules"), "junction");
  return {
    bridgeCli: join(dir, "bridge", "src", "cli.js"),
    dir,
    remove: () => rmSync(dir, { recursive: true, force: true }),
  };
}
