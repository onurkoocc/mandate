// The operator's directory of libraries, read from the file system (language 0.6, spec/library.md "The local
// directory"): `<dir>/<name>/<version>/` holds a library's `mandate.library.json`, the module files it lists, and
// the `index.json` that `mandate publish` writes last. The compiler reads no file: a caller reads the directory here
// and hands the texts to its doors (library.ts), which decide everything. The runtime's `run` reads the libraries a
// lock pins by it (`pinnedLibraries`, which index.ts exports); the command line's own commands are the Rust's
// (crates/mandate-cli), which reads the directory by the same rules.
//
// What is read here is chosen by three texts that come from files a person did not write on the command line: a
// library's name and version, from a lock, and the paths of a library's module files, from its manifest. None may
// lead out of the directory it is read under, so each is held, before any file is touched, to the very rule the
// compiler holds it to (crates/mandate-lib: `check_name`, `Version::parse`, `check_module_path`, each an allow-list):
// lower-case dotted names, `MAJOR.MINOR.PATCH`, and relative paths of plain segments ending in `.mdt` or `.json`.
// So no `..`, no absolute path, no `\`, no `:`, no NUL and no device name is ever joined to a directory. A text the
// rule refuses is not read; the compiler, given what was read, then reports the lock or the manifest as it is.
//
// Paths are joined as the native command line joins them (Rust's `Path::join`): the directory, the platform's
// separator, the name, nothing normalized.

import { readFileSync } from "node:fs";
import { isAbsolute, resolve, sep } from "node:path";
import type { LibrarySource } from "./index.js";

/** The manifest's file name in a library's directory. */
const MANIFEST = "mandate.library.json";
/** The file `mandate publish` writes last into a version's directory. */
const INDEX = "index.json";
/** The library built into the compiler, which no directory holds and no package carries. */
const STD_PATTERNS = "std.patterns";

// ── the rules a name, a version and a module path are held to ───────────

const DEVICE_NAMES = new Set(["con", "prn", "aux", "nul", ...[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((n) => [`com${n}`, `lpt${n}`])]);
const NAME_SEGMENT = /^[a-z_][a-z0-9_]*$/;
const PATH_SEGMENT = /^[A-Za-z0-9_][A-Za-z0-9_.-]*$/;
const DIGEST = /^sha256:[0-9a-f]{64}$/;

/** Whether `name` is a library's (or a module's) name: segments of `[a-z_][a-z0-9_]*` joined by `.`, at most 128 bytes, none a Windows device name. */
function isLibraryName(name: unknown): name is string {
  if (typeof name !== "string" || name === "" || name.length > 128) return false;
  return name.split(".").every((s) => NAME_SEGMENT.test(s) && !DEVICE_NAMES.has(s));
}

/** Whether `text` is a version, `MAJOR.MINOR.PATCH`: three decimal numbers without a leading zero, each at most 999 999 999. */
function isVersion(text: unknown): text is string {
  if (typeof text !== "string") return false;
  const parts = text.split(".");
  return parts.length === 3 && parts.every((s) => /^(0|[1-9][0-9]{0,8})$/.test(s));
}

/**
 * Whether `path` is the path of a module file as a manifest may list one (crates/mandate-lib, `check_module_path`):
 * printable ASCII, at most 200 bytes, no `\` and no `:`, not absolute, its segments `[A-Za-z0-9_][A-Za-z0-9_.-]*` of
 * at most 64 bytes that are not `.` or `..`, do not end in a dot and are no Windows device name, ending in `.mdt`
 * or `.json`, and not the manifest or the index themselves.
 */
function isModulePath(path: unknown): path is string {
  if (typeof path !== "string" || path === "" || path.length > 200) return false;
  if (!/^[\x20-\x7e]*$/.test(path) || path.includes("\\") || path.includes(":") || path.startsWith("/")) return false;
  const segments = path.split("/");
  for (const s of segments) {
    if (s === "." || s === ".." || s.length > 64 || !PATH_SEGMENT.test(s) || s.endsWith(".")) return false;
    if (DEVICE_NAMES.has(s.split(".")[0]!.toLowerCase())) return false;
  }
  if (!(path.endsWith(".mdt") || path.endsWith(".json"))) return false;
  return ![MANIFEST, INDEX].includes(segments[0]!.toLowerCase());
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/**
 * The version each library a lock pins is pinned at, by name in the order of their names, as the compiler reads the
 * lock's `libraries` (crates/mandate-lib, `read_lock_libraries`): each `{ version, digest, modules }` and nothing
 * else, under a library's name, its version a version, its digest and its modules' hashes digests, each module named
 * as its library or under it. A lock whose `libraries` has any problem pins nothing here: no part of it is taken as a
 * path, and the compiler reports the lock (E0140).
 */
function lockPins(lock: unknown): Array<[name: string, version: string]> {
  const libraries = isObj(lock) ? lock["libraries"] : undefined;
  if (!isObj(libraries)) return [];
  const out: Array<[string, string]> = [];
  for (const name of Object.keys(libraries).sort()) {
    const pin = libraries[name];
    if (!isLibraryName(name) || !isObj(pin) || Object.keys(pin).sort().join() !== "digest,modules,version") return [];
    const { version, digest, modules } = pin;
    if (!isVersion(version) || typeof digest !== "string" || !DIGEST.test(digest) || !isObj(modules) || !Object.keys(modules).length) return [];
    for (const [module, hash] of Object.entries(modules)) {
      const belongs = module === name || module.startsWith(`${name}.`);
      if (!isLibraryName(module) || !belongs || typeof hash !== "string" || !DIGEST.test(hash)) return [];
    }
    out.push([name, version]);
  }
  return out;
}

/** The path of `name` in the directory `dir`; `name` itself when it is an absolute path. Nothing is normalized. */
function joinPath(dir: string, name: string): string {
  if (isAbsolute(name) || dir === "") return name;
  return dir.endsWith("/") || dir.endsWith(sep) ? dir + name : dir + sep + name;
}

/** The text of `file` (relative to the working directory, or absolute), decoded as UTF-8; undefined when it cannot be read. */
function textOf(file: string): string | undefined {
  try {
    return readFileSync(resolve(file), "utf8");
  } catch {
    return undefined;
  }
}

/**
 * The module files a manifest's text lists. A manifest the compiler does not read (it is not JSON, or lists a path
 * that is no module path) names no file here: it is handed to the compiler alone, which reports it (E1601).
 */
function modulesListed(text: string): string[] {
  let m: unknown;
  try {
    m = JSON.parse(text);
  } catch {
    return [];
  }
  const listed = isObj(m) && Array.isArray(m["modules"]) ? (m["modules"] as unknown[]) : [];
  return listed.every(isModulePath) ? (listed as string[]) : [];
}

/**
 * The library in the directory `dir`: its manifest, and each module file the manifest lists that is there (one that
 * is missing is left out, so that the compiler says so). Undefined when there is no manifest.
 */
function libraryIn(dir: string): LibrarySource | undefined {
  const manifest = textOf(joinPath(dir, MANIFEST));
  if (manifest === undefined) return undefined;
  const files: Record<string, string> = {};
  for (const path of modulesListed(manifest)) {
    const text = textOf(joinPath(dir, path));
    if (text !== undefined) files[path] = text;
  }
  return { manifest, files };
}

/**
 * The libraries `lock` pins, read from the directory `dir` (relative to the working directory, or absolute), each at
 * the version it is pinned at, but the built-in one: what a caller that builds a package hands the compiler and puts
 * in the package. One that is not in the directory is left out, so that the compiler says so. The bridge's entry
 * point exports it, so that the runtime reads a directory of libraries by the rules the command line reads it by,
 * and by no other.
 */
export function pinnedLibraries(lock: unknown, dir: string): LibrarySource[] {
  const out: LibrarySource[] = [];
  for (const [name, version] of lockPins(lock)) {
    if (name === STD_PATTERNS) continue;
    const source = libraryIn(joinPath(joinPath(dir, name), version));
    if (source) out.push(source);
  }
  return out;
}
