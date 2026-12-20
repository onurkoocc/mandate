// A path that only the user who runs the runtime may read, on Windows, where a file's mode says nothing about who
// reads it: its access control list is replaced by one entry, the user's, and read back. The two programs it runs are
// Windows' own, by their full path, with the environment of any process the runtime starts (env.ts).

import { spawnSync } from "node:child_process";
import { closeSync, constants, mkdtempSync, openSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { childEnv } from "./env.js";
import { Violation } from "./signals.js";

/** Opens a new file for writing that no one else can open while it is open: libuv's flag, which `node:fs` has no name for. */
export const CREATE_ALONE = constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | 0x10000000;

/** SDDL's names for the users it does not write as a SID, and for SYSTEM and the Administrators group. */
const ALIASES: Readonly<Record<string, string>> = { SY: "S-1-5-18", LS: "S-1-5-19", NS: "S-1-5-20", BA: "S-1-5-32-544" };
/** Who can take any file of the machine whatever its list says: an entry of theirs that could not be removed is no refusal. */
const MACHINE: ReadonlySet<string> = new Set([ALIASES["SY"]!, ALIASES["BA"]!]);

function system32(program: string, args: string[]): string {
  const r = spawnSync(join(process.env["SystemRoot"] ?? "C:\\Windows", "System32", program), args, { env: childEnv(), windowsHide: true, timeout: 30_000, encoding: "latin1" });
  if (r.error) throw new Error(`${program} did not run: ${r.error.message}`);
  if (r.status !== 0) throw new Error(`${program} ended with ${r.status ?? r.signal}`);
  return r.stdout;
}

/** An access control list in SDDL: whether it inherits nothing, and each entry's type and SID. None when it is not one this reads. */
export function aclOf(sddl: string, user: string): { alone: boolean; entries: Array<{ type: string; sid: string }> } | undefined {
  const m = /D:([A-Z_]*)((?:\([^()]*\))*)\s*(?:S:.*)?$/.exec(sddl.trimEnd());
  if (!m) return undefined;
  const entries = [...m[2]!.matchAll(/\(([^()]*)\)/g)].map((e) => {
    const part = e[1]!.split(";");
    const sid = part[5] ?? "";
    // The machine's built-in administrator is written LA.
    return { type: part[0]!, sid: sid === "LA" && user.endsWith("-500") ? user : (ALIASES[sid] ?? sid) };
  });
  return { alone: m[1]!.includes("P"), entries };
}

/**
 * Makes `path`, a file or a folder of the user who runs this process, accessible to that user alone (Windows): what is
 * made in the folder later is too. It throws when the list that stands at the end is not that.
 */
export function ownerOnly(path: string, folder: boolean): void {
  const user = /"(S-1-[0-9-]+)"\s*$/.exec(system32("whoami.exe", ["/user", "/fo", "csv", "/nh"]))?.[1];
  if (user === undefined) throw new Error("whoami.exe did not say which user this is");
  const scratch = mkdtempSync(join(tmpdir(), "mandate-acl-"));
  const read = (): NonNullable<ReturnType<typeof aclOf>> => {
    const saved = join(scratch, "acl");
    rmSync(saved, { force: true });
    system32("icacls.exe", [path, "/save", saved]);
    const acl = aclOf(readFileSync(saved, "utf16le"), user);
    if (!acl) throw new Error(`the access control list of ${path} could not be read`);
    return acl;
  };
  try {
    system32("icacls.exe", [path, "/inheritance:r", "/grant:r", `*${user}:${folder ? "(OI)(CI)F" : "F"}`]);
    // Entries that were not inherited are left by that: the ones Windows gives a new file whose folder hands none down.
    const others = new Set(read().entries.map((e) => e.sid).filter((sid) => sid !== user && /^S-1-[0-9-]+$/.test(sid)));
    for (const sid of others) system32("icacls.exe", [path, "/remove", `*${sid}`]);
    const { alone, entries } = read();
    if (!alone || !entries.some((e) => e.sid === user) || entries.some((e) => e.type !== "A" || (e.sid !== user && !MACHINE.has(e.sid)))) {
      throw new Error(`others than you may still read ${path}`);
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

/**
 * Creates `file` with `text` in it, the user's alone while it is still empty (Windows). When it cannot be made so, or
 * the text cannot be written, the file is removed and the error thrown. An existing file is never replaced.
 */
export function writeAlone(file: string, text: string, restrict: (path: string, folder: boolean) => void = ownerOnly): void {
  const fd = openSync(file, CREATE_ALONE, 0o600);
  let written = false;
  try {
    try {
      restrict(file, false);
    } catch (e) {
      throw new Violation("key_not_private", `${file} is not written: it could not be made readable by you alone: ${(e as Error).message}`);
    }
    writeFileSync(fd, text);
    written = true;
  } finally {
    closeSync(fd);
    if (!written) unlinkSync(file);
  }
}
