#!/usr/bin/env node
// Packs the installable tarball of the `mandate` command from a built tree:
//
//   npm run build && npm run build:wasm
//   node scripts/pack.mjs [<out dir>]        # default dist/; writes <out dir>/mandate-<version>.tgz
//   node scripts/pack.mjs --installed <project>   # checks a project the tarball was installed in (below)
//
// The tarball is a package named `mandate` whose `bin` is the bridge's command line. The two workspace packages,
// @mandate/bridge and @mandate/runtime, are inside it as bundled dependencies (node_modules/@mandate/…, with only the
// files they run: the built JavaScript of dist/ and the bridge's WebAssembly module with its digest), so an install
// never asks a registry for them: the @mandate scope is not ours on npm. The third-party packages the runtime imports
// are its dependencies, at the versions of package-lock.json; @microsoft/mxc-sdk stays optional. Temporal is not in it:
// the command never loads @mandate/runtime/temporal, so neither that entry point nor @temporalio/* is packed.
// The package is `private`, so `npm publish` refuses it: it is installed from the file of a GitHub release.
//
// It fails when a file the command needs is missing, or when a file that must not be shipped is in the tarball (a test,
// a source map, a .env, a working note). It prints the tarball's path, its file count and its size.
// No dependency: Node's own modules and npm.

import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { productVersion } from "./version.mjs";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const fail = (message) => {
  process.stderr.write(`pack: ${message}\n`);
  process.exit(1);
};

// `node scripts/pack.mjs --installed <project>`: what the quickstart job checks after `npm install --omit=optional
// <tarball>` in <project>: its package-lock.json holds @mandate/bridge and @mandate/runtime only as the copies bundled
// in the tarball, with no address they were fetched from and none beside them, and no optional package is installed.
if (process.argv[2] === "--installed") {
  const project = resolve(process.argv[3] ?? fail("--installed needs the directory of the project"));
  const packages = JSON.parse(readFileSync(join(project, "package-lock.json"), "utf8")).packages ?? {};
  const problems = [];
  for (const [at, p] of Object.entries(packages)) {
    if (!at.includes("@mandate/")) continue;
    if (!/^node_modules\/mandate\/node_modules\/@mandate\/(bridge|runtime)$/.test(at)) problems.push(`${at} is not a bundled copy`);
    else if (!p.inBundle || p.resolved !== undefined) problems.push(`${at} is not marked as bundled, or names where it was fetched from (${JSON.stringify(p)})`);
  }
  for (const name of ["bridge", "runtime"]) if (!packages[`node_modules/mandate/node_modules/@mandate/${name}`]) problems.push(`@mandate/${name} is not installed`);
  for (const at of Object.keys(packages)) if (/(^|\/)(@temporalio\/|@microsoft\/mxc-sdk$)/.test(at) && existsSync(join(project, at))) problems.push(`${at} is installed: it is optional or not a dependency`);
  if (problems.length) fail(`${project}:\n  ${problems.join("\n  ")}`);
  process.stdout.write(`pack: ${project}: @mandate/bridge and @mandate/runtime are the bundled copies, fetched from nowhere; no optional package is installed\n`);
  process.exit(0);
}

const out = resolve(process.argv[2] ?? join(root, "dist"));
const json = (rel) => JSON.parse(readFileSync(join(root, rel), "utf8"));

let version;
try {
  version = productVersion();
} catch (e) {
  fail(e.message);
}

const README = `# mandate ${version}

Mandate is a language in which a person states what an AI agent may do: what it may touch, what it may spend, and
which results a person must approve. This package is the \`mandate\` command: the Rust compiler, run inside a
WebAssembly module, and the runtime that runs a program, asks people for their decisions and keeps a signed journal.

Install it from the file of a GitHub release, with Node 22.23.4 or later 22, 24.22.1 or later 24, or 26.12.1 or later:

    npm install -g ./mandate-${version}.tgz
    mandate --version

Then try \`examples/hello\`: a program with one step that waits for a person's approval. It needs no model, no API key
and no network:

    sh "$(npm root -g)/mandate/examples/hello/run.sh"

Its README.md explains each command. The language reference, the runtime's documents and what this release does not do
are in the repository the release comes from (CHANGELOG.md, docs/).

Licence: Apache-2.0 (LICENSE).
`;

// What the command cannot run without, in the built tree and then in the tarball.
const REQUIRED = [
  "node_modules/@mandate/bridge/dist/cli.js",
  "node_modules/@mandate/bridge/dist/wasm/session.js",
  "node_modules/@mandate/bridge/wasm/mandate-wasm.wasm",
  "node_modules/@mandate/bridge/wasm/mandate-wasm.digest.json",
  "node_modules/@mandate/runtime/dist/cli.js",
  "examples/hello/hello.mdt",
  "examples/hello/run.sh",
  "examples/hello/README.md",
  "LICENSE",
  "README.md",
];
// What must never be shipped.
const FORBIDDEN = [/(^|\/)test\//, /\.test\.[cm]?[jt]s$/, /\.map$/, /\.d\.ts$/, /(^|\/)\.env/, /(^|\/)work\//, /(^|\/)src\//, /\.tsbuildinfo$/, /(^|\/)\.mandate\//];

/** The .js files under `dir`, as paths relative to it, except those under a directory named in `skip`. */
function jsFiles(dir, skip = []) {
  const found = [];
  const walk = (at) => {
    for (const e of readdirSync(join(dir, at), { withFileTypes: true })) {
      const rel = at ? `${at}/${e.name}` : e.name;
      if (e.isDirectory()) {
        if (!skip.includes(rel)) walk(rel);
      } else if (e.name.endsWith(".js")) found.push(rel);
    }
  };
  walk("");
  return found;
}

const runtimePkg = json("runtime/package.json");
const bridgePkg = json("bridge/package.json");
const lock = json("package-lock.json");
const exact = (name) => lock.packages[`node_modules/${name}`]?.version ?? fail(`package-lock.json has no ${name}`);
const thirdParty = (deps) => Object.fromEntries(Object.keys(deps ?? {}).filter((n) => !n.startsWith("@mandate/") && !n.startsWith("@temporalio/")).sort().map((n) => [n, exact(n)]));

for (const rel of ["bridge/dist/cli.js", "runtime/dist/cli.js"]) if (!existsSync(join(root, rel))) fail(`${rel} is missing: run npm run build first`);
for (const rel of ["bridge/wasm/mandate-wasm.wasm", "bridge/wasm/mandate-wasm.digest.json"]) if (!existsSync(join(root, rel))) fail(`${rel} is missing: run npm run build:wasm first`);

const stage = mkdtempSync(join(tmpdir(), "mandate-pack-"));
try {
  const pkg = join(stage, "mandate");
  const copy = (from, to) => {
    mkdirSync(dirname(join(pkg, to)), { recursive: true });
    cpSync(join(root, from), join(pkg, to), { recursive: true });
  };

  // The two workspace packages, bundled: their built JavaScript, the module, and a package.json that names what is there.
  // A built file is copied without its last line's pointer to a source map: neither the map nor the source is shipped.
  const copyJs = (from, to) => {
    mkdirSync(dirname(join(pkg, to)), { recursive: true });
    writeFileSync(join(pkg, to), readFileSync(join(root, from), "utf8").replace(/\n\/\/# sourceMappingURL=\S+\s*$/, "\n"));
  };
  const bridge = "node_modules/@mandate/bridge";
  for (const f of jsFiles(join(root, "bridge/dist"))) copyJs(`bridge/dist/${f}`, `${bridge}/dist/${f}`);
  copy("bridge/wasm/mandate-wasm.wasm", `${bridge}/wasm/mandate-wasm.wasm`);
  copy("bridge/wasm/mandate-wasm.digest.json", `${bridge}/wasm/mandate-wasm.digest.json`);
  const runtime = "node_modules/@mandate/runtime";
  for (const f of jsFiles(join(root, "runtime/dist"), ["temporal"])) copyJs(`runtime/dist/${f}`, `${runtime}/dist/${f}`);
  const bundled = (p, exports) => ({ name: p.name, version: p.version, private: true, description: p.description, license: p.license, type: "module", main: "dist/index.js", exports: Object.fromEntries(exports.map((e) => [e, `./dist/${e === "." ? "index" : e.slice(2)}.js`])) });
  writeFileSync(join(pkg, bridge, "package.json"), `${JSON.stringify(bundled(bridgePkg, [".", "./mode"]), null, 2)}\n`);
  writeFileSync(join(pkg, runtime, "package.json"), `${JSON.stringify(bundled(runtimePkg, [".", "./cli"]), null, 2)}\n`);

  copy("LICENSE", "LICENSE");
  copy("examples/hello", "examples/hello");
  writeFileSync(join(pkg, "README.md"), README);
  writeFileSync(
    join(pkg, "package.json"),
    `${JSON.stringify(
      {
        name: "mandate",
        version,
        // Installed from the file of a GitHub release, never published: npm publish refuses a private package.
        private: true,
        description: "Mandate: a language in which a person states what an AI agent may do, its compiler and its runtime",
        license: "Apache-2.0",
        type: "module",
        bin: { mandate: `${bridge}/dist/cli.js` },
        engines: json("package.json").engines,
        files: ["examples", "LICENSE", "README.md"],
        dependencies: { "@mandate/bridge": version, "@mandate/runtime": version, ...thirdParty(runtimePkg.dependencies) },
        optionalDependencies: thirdParty(runtimePkg.optionalDependencies),
        bundleDependencies: ["@mandate/bridge", "@mandate/runtime"],
      },
      null,
      2,
    )}\n`,
  );

  mkdirSync(out, { recursive: true });
  // npm is npm.cmd on Windows, which only a shell runs: there the command is one string, with the one path quoted.
  const packed =
    process.platform === "win32"
      ? spawnSync(`npm pack --json --ignore-scripts --pack-destination "${out}"`, { cwd: pkg, encoding: "utf8", shell: true })
      : spawnSync("npm", ["pack", "--json", "--ignore-scripts", "--pack-destination", out], { cwd: pkg, encoding: "utf8" });
  if (packed.status !== 0) fail(`npm pack failed:\n${packed.stderr}`);
  const [info] = JSON.parse(packed.stdout);
  const files = info.files.map((f) => f.path.replaceAll("\\", "/"));
  const missing = REQUIRED.filter((f) => !files.includes(f));
  if (missing.length) fail(`the tarball lacks ${missing.join(", ")}`);
  const shipped = files.filter((f) => FORBIDDEN.some((re) => re.test(f)));
  if (shipped.length) fail(`the tarball holds files that must not be shipped: ${shipped.join(", ")}`);
  const tarball = join(out, info.filename);
  process.stdout.write(`pack: ${relative(process.cwd(), tarball) || tarball}: ${info.entryCount} files, ${statSync(tarball).size} bytes (${info.unpackedSize} unpacked)\n`);
} finally {
  rmSync(stage, { recursive: true, force: true });
}
