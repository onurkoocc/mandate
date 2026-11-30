// The command line is a launcher beside the bridge's entry point, not part of it: it knows no compile command and
// calls no function of the compiler. It hands a control command to the runtime's command line, and runs every other
// command as the Rust command line inside the compiler's module (wasm/module.ts, wasm/session.ts), so that what it
// prints is the native command line's and nothing of the TypeScript decides it. Every import is read from the parsed
// source (a comment or a string that mentions a package is not an import).

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { builtinModules } from "node:module";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { describe, expect, it } from "vitest";

const src = join(dirname(dirname(fileURLToPath(import.meta.url))), "src");
const BUILTINS = new Set([...builtinModules, ...builtinModules.map((m) => `node:${m}`)]);
/**
 * What each file may name besides Node's built-ins: the launcher, the module, the host of a session and the class of
 * the compiler's failures (wasm/errors.ts, which imports nothing: held below), by which it exits 2 when the compiler
 * fails; the host of a session, the door host's checks and the failure class; the reading of a directory of
 * libraries, the entry point's types.
 */
const ALLOWED: Record<string, Set<string>> = {
  "cli.ts": new Set(["./wasm/errors.js", "./wasm/module.js", "./wasm/session.js"]),
  "wasm/session.ts": new Set(["./errors.js", "./host.js"]),
  "libraries.ts": new Set(["./index.js"]),
};
const FILES = Object.keys(ALLOWED);
/** The one hand-off that is not the compiler: the runtime's command line, loaded when a control command is run. */
const RUNTIME = "@mandate/runtime/cli";

interface Found {
  specifier: string;
  how: string;
  line: number;
}

/** The .ts files under `dir`, recursively. */
function* walk(dir: string): Generator<string> {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (e.isDirectory()) yield* walk(join(dir, e.name));
    else if (e.name.endsWith(".ts")) yield join(dir, e.name);
  }
}

/** Every module a file names: static imports and re-exports, `import("…")`, `require("…")`, `import x = require("…")`. */
export function importsOf(file: string, text: string): Found[] {
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  const found: Found[] = [];
  const at = (n: ts.Node): number => source.getLineAndCharacterOfPosition(n.getStart(source)).line + 1;
  // Strings bound to a name, for `const specifier = "…"; import(specifier)`.
  const bound = new Map<string, string>();
  const visit = (node: ts.Node): void => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer && ts.isStringLiteralLike(node.initializer)) bound.set(node.name.text, node.initializer.text);
    if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier && ts.isStringLiteralLike(node.moduleSpecifier)) {
      found.push({ specifier: node.moduleSpecifier.text, how: ts.isImportDeclaration(node) ? "import" : "export from", line: at(node) });
    } else if (ts.isImportEqualsDeclaration(node) && ts.isExternalModuleReference(node.moduleReference) && ts.isStringLiteralLike(node.moduleReference.expression)) {
      found.push({ specifier: node.moduleReference.expression.text, how: "import =", line: at(node) });
    } else if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument) && ts.isStringLiteralLike(node.argument.literal)) {
      found.push({ specifier: node.argument.literal.text, how: "import type", line: at(node) });
    } else if (ts.isCallExpression(node) && (node.expression.kind === ts.SyntaxKind.ImportKeyword || (ts.isIdentifier(node.expression) && node.expression.text === "require"))) {
      const how = node.expression.kind === ts.SyntaxKind.ImportKeyword ? "import()" : "require()";
      const arg = node.arguments[0];
      if (arg && ts.isStringLiteralLike(arg)) found.push({ specifier: arg.text, how, line: at(node) });
      else if (arg && ts.isIdentifier(arg) && bound.has(arg.text)) found.push({ specifier: bound.get(arg.text)!, how: `${how} of ${arg.text}`, line: at(node) });
      else found.push({ specifier: "<computed>", how, line: at(node) });
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
}

/** What a file's imports break: the ones that are not a built-in, allowed for it, or (cli.ts only) the runtime hand-off. */
export function breaches(file: string, found: Found[]): string[] {
  const allowed = ALLOWED[file] ?? new Set<string>();
  return found
    .filter((f) => !BUILTINS.has(f.specifier) && !allowed.has(f.specifier) && !(file === "cli.ts" && f.how.startsWith("import()") && f.specifier === RUNTIME))
    .map((f) => `${file}:${f.line}: ${f.how} ${f.specifier}`);
}

const read = (f: string): string => readFileSync(join(src, f), "utf8");

describe("the seam between the command line, the runtime and the compiler", () => {
  it("has the files it is about, and not the TypeScript command line and MCP server it replaced", () => {
    for (const f of FILES) expect(existsSync(join(src, f)), f).toBe(true);
    for (const f of ["cli-library.ts", "mcp.ts", "util.ts"]) expect(existsSync(join(src, f)), f).toBe(false);
  });

  it("is no part of the entry point: the launcher names only the module, the host of a session and the failure class", () => {
    const breached = FILES.flatMap((f) => breaches(f, importsOf(f, read(f))));
    expect(breached, breached.join("\n")).toEqual([]);
  });

  it("knows no compile command: the launcher imports neither the entry point nor a door", () => {
    const named = importsOf("cli.ts", read("cli.ts")).map((i) => i.specifier);
    expect(named).not.toContain("./index.js");
    expect(named).not.toContain("./rust.js");
    expect(named).not.toContain("./wasm/call.js");
    expect(named).toContain("./wasm/session.js");
  });

  it("lets them name the class of the compiler's failures, from a file that imports nothing", () => {
    expect(importsOf("wasm/errors.ts", read("wasm/errors.ts"))).toEqual([]);
  });

  it("names no reference entry: src/reference.ts went with the TypeScript reference compiler (tag ts-reference-final), and no file imports it or names it as a package", () => {
    const entry = ["@mandate", "bridge", "reference"].join("/");
    const found: string[] = [];
    for (const file of walk(src)) {
      const name = relative(src, file).replaceAll("\\", "/");
      for (const i of importsOf(name, readFileSync(file, "utf8"))) if (i.specifier === entry || /(^|\/)reference(\.js)?$/.test(i.specifier)) found.push(`${name}:${i.line}: ${i.how} ${i.specifier}`);
    }
    expect(found, "the reference entry is retired").toEqual([]);
    expect(existsSync(join(src, "reference.ts"))).toBe(false);
  });

  it("hands the control commands to the runtime by a dynamic import, and imports it no other way", () => {
    const found = importsOf("cli.ts", read("cli.ts"));
    expect(found.filter((f) => f.specifier === RUNTIME).map((f) => f.how)).toEqual(["import() of specifier"]);
  });

  describe("the check itself", () => {
    const run = (text: string, file = "cli.ts"): string[] => breaches(file, importsOf(file, text));

    it("refuses the compiler's package, a path into compiler/ and the entry point, by any kind of import", () => {
      expect(run('import { check } from "@mandate/compiler";')).toHaveLength(1);
      expect(run('export * from "@mandate/compiler";')).toHaveLength(1);
      expect(run('export { check } from "../../compiler/src/check.js";')).toHaveLength(1);
      expect(run('import type { Lock } from "../../compiler/src/lock.js";')).toHaveLength(1);
      expect(run('const x: import("@mandate/compiler").Lock = 1;')).toHaveLength(1);
      expect(run('const m = await import("@mandate/compiler");')).toHaveLength(1);
      expect(run('const m = require("@mandate/compiler");')).toHaveLength(1);
      expect(run('import m = require("@mandate/compiler");')).toHaveLength(1);
      expect(run('import { check } from "./index.js";')).toHaveLength(1);
      expect(run('import x from "./authority.js";')).toHaveLength(1);
      expect(run('const s = "x"; await import(s + "y");')).toHaveLength(1);
      expect(run('const s = "@mandate/compiler"; await import(s);')).toHaveLength(1);
    });

    it("refuses the runtime's hand-off anywhere but cli.ts, and any other way than a dynamic import", () => {
      expect(run('const s = "@mandate/runtime/cli"; await import(s);')).toEqual([]);
      expect(run('const s = "@mandate/runtime/cli"; await import(s);', "libraries.ts")).toHaveLength(1);
      expect(run('import { main } from "@mandate/runtime/cli";')).toHaveLength(1);
    });

    it("allows built-ins and what a file may name, and ignores a comment or a string that names the package", () => {
      expect(run('import { readFileSync } from "node:fs";\nimport { join } from "path";\nconst { runSession } = await import("./wasm/session.js");')).toEqual([]);
      expect(run('// import { check } from "@mandate/compiler";\nconst s = "from \\"@mandate/compiler\\"";\n/* require("../../compiler/src/check.js") */')).toEqual([]);
    });
  });
});
