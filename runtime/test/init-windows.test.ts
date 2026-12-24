// `mandate init` on Windows (spec 0.8, G4): a junction where .mandate, .mandate/keys or .mandate/decision-keys should be
// is refused as a symbolic link is, since the key would be written where it points, and the cd line init prints carries
// a --dir as it was given, backslashes and all. Elsewhere the links are symbolic links, in cli.test.ts. The key is the
// user's alone by its access control list, which stands before its bytes do. The sandbox-windows job of ci.yml runs
// this file.

import { execFileSync } from "node:child_process";
import { lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { initProject, main } from "../src/cli.js";
import { newDecisionKey, readDecisionKey } from "../src/decisions.js";
import { aclOf, ownerOnly } from "../src/owner-only.js";

const root = mkdtempSync(join(tmpdir(), "mandate-init-windows-"));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const fresh = (): string => mkdtempSync(join(root, "init-"));

/** Every path under `dir`, `/` between names; links are listed, never followed. */
function paths(dir: string, rel = ""): string[] {
  const found: string[] = [];
  for (const name of readdirSync(join(dir, rel)).sort()) {
    const sub = rel === "" ? name : `${rel}/${name}`;
    found.push(sub);
    const entry = lstatSync(join(dir, sub));
    if (entry.isDirectory() && !entry.isSymbolicLink()) found.push(...paths(dir, sub));
  }
  return found;
}

/** `mandate init` with `args`; returns its exit status and output. */
async function init(...args: string[]): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const write = process.stderr.write.bind(process.stderr);
  process.stderr.write = ((s: string) => ((err += s), true)) as typeof process.stderr.write;
  try {
    const code = await main(["init", ...args], (s) => (out += s), {});
    return { code, out, err };
  } finally {
    process.stderr.write = write;
  }
}

describe.skipIf(process.platform !== "win32")("mandate init on Windows (spec 0.8, G4)", () => {
  it("refuses a junction in place of .mandate, .mandate/keys or .mandate/decision-keys, and writes nothing where it points or in --dir", async () => {
    for (const rel of [".mandate", ".mandate/keys", ".mandate/decision-keys"]) {
      const d = fresh();
      const target = fresh();
      if (rel !== ".mandate") mkdirSync(join(d, ".mandate"));
      symlinkSync(target, join(d, ...rel.split("/")), "junction");
      expect(lstatSync(join(d, ...rel.split("/"))).isSymbolicLink(), `${rel} is a junction`).toBe(true);
      const before = paths(d);
      const r = await init("--dir", d);
      expect([r.code, rel]).toEqual([2, rel]);
      expect(r.err).toContain(`${rel} is a link (a symbolic link or a junction)`);
      expect(readdirSync(target), rel).toEqual([]);
      expect(paths(d), rel).toEqual(before);
    }
  });

  it("with a --dir that holds a space, prints a cd line that carries the path as it was given", async () => {
    const d = join(fresh(), "my project");
    expect(d).toContain("\\");
    const r = await init("--dir", d);
    expect(r.code, r.err).toBe(0);
    const lines = r.out.split("\n");
    expect(lines[lines.indexOf("next:") + 1]).toBe(`  cd -- '${d}'`);
    expect(paths(d)).toContain(".mandate/keys/me.key");
  });

  const system32 = (program: string): string => join(process.env["SystemRoot"] ?? "C:\\Windows", "System32", program);
  const EVERYONE = "S-1-1-0";
  const USER = process.platform === "win32" ? /"(S-1-[0-9-]+)"\s*$/.exec(execFileSync(system32("whoami.exe"), ["/user", "/fo", "csv", "/nh"], { encoding: "latin1" }))![1]! : "";

  /** The access control list of `path`, in SDDL, as Windows writes it, with the user's SID as `me`. */
  function sddl(path: string): string {
    const saved = join(fresh(), "acl");
    execFileSync(system32("icacls.exe"), [path, "/save", saved], { stdio: "ignore" });
    return readFileSync(saved, "utf16le").trimEnd().split("\r\n")[1]!.replaceAll(USER, "me").replaceAll(";LA)", ";me)");
  }
  const icacls = (path: string, ...args: string[]): void => void execFileSync(system32("icacls.exe"), [path, ...args], { stdio: "ignore" });

  const KEYS = [".mandate", "keys"];
  const KEY = [...KEYS, "me.key"];

  it("makes the key and the .mandate/keys it creates the user's alone in a folder whose files everyone may read", async () => {
    const d = fresh();
    icacls(d, "/grant", `*${EVERYONE}:(OI)(CI)RX`);
    const r = await init("--dir", d);
    expect(r.code, r.err).toBe(0);
    expect(sddl(join(d, "hello.mdt"))).toContain(";WD)");
    expect(sddl(join(d, ...KEYS))).toBe("D:PAI(A;OICI;FA;;;me)");
    expect(sddl(join(d, ...KEY))).toBe("D:PAI(A;;FA;;;me)");
    expect(readFileSync(join(d, ...KEY), "utf8")).toContain("PRIVATE KEY");
  });

  it("makes the key the user's alone in a .mandate/keys that was there, which it leaves as it was", async () => {
    const d = fresh();
    mkdirSync(join(d, ...KEYS), { recursive: true });
    icacls(join(d, ...KEYS), "/grant", `*${EVERYONE}:(OI)(CI)RX`);
    const before = sddl(join(d, ...KEYS));
    const r = await init("--dir", d);
    expect(r.code, r.err).toBe(0);
    expect(sddl(join(d, ...KEYS))).toBe(before);
    expect(sddl(join(d, ...KEY))).toBe("D:PAI(A;;FA;;;me)");
  });

  it("makes the key the user's alone where the folder hands nothing down and Windows gives a file entries of its own", async () => {
    const d = fresh();
    mkdirSync(join(d, ...KEYS), { recursive: true });
    icacls(join(d, ...KEYS), "/inheritance:r", "/grant:r", `*${USER}:F`, `*${EVERYONE}:R`);
    const r = await init("--dir", d);
    expect(r.code, r.err).toBe(0);
    expect(sddl(join(d, ...KEY))).toBe("D:PAI(A;;FA;;;me)");
  });

  it("writes the key's bytes only once the file is the user's alone, and lets no one open it before", async () => {
    const d = fresh();
    const key = join(d, ...KEY);
    const seen: string[] = [];
    const r = await initProject({ dir: d }, {
      ownerOnly: (path, folder) => {
        seen.push(path);
        if (path === key) {
          expect(statSync(key).size).toBe(0);
          expect(() => openSync(key, "r")).toThrow(/EBUSY|EPERM|EACCES/);
        }
        ownerOnly(path, folder);
        if (path === key) expect(statSync(key).size).toBe(0);
      },
    });
    expect(r.status, r.error).toBe(0);
    expect(seen).toEqual([join(d, ...KEYS), key]);
  });

  it("refuses and leaves no key behind when the folder or the file cannot be made the user's alone", async () => {
    for (const last of ["keys", "me.key"]) {
      const d = fresh();
      const r = await initProject({ dir: d }, {
        ownerOnly: (path, folder) => {
          if (path.endsWith(last)) throw new Error("no access control list here");
          ownerOnly(path, folder);
        },
      });
      expect([r.status, last]).toEqual([1, last]);
      expect(r.error).toContain("could not be made readable by you alone: no access control list here");
      expect(paths(d), last).toEqual([".gitignore"]);
    }
  });

  it("mandate key new makes the key the user's alone in a folder whose files everyone may read, and leaves that folder as it was", async () => {
    const d = fresh();
    icacls(d, "/grant", `*${EVERYONE}:(OI)(CI)RX`);
    const before = sddl(d);
    const file = join(d, "ana.key");
    let out = "";
    expect(await main(["key", "new", "--out", file], (s) => (out += s), {})).toBe(0);
    expect(sddl(file)).toBe("D:PAI(A;;FA;;;me)");
    expect(sddl(d)).toBe(before);
    expect(readDecisionKey(file).keyId).toBe(/^key (\S+)$/m.exec(out)![1]);
  });

  it("mandate key new writes the key's bytes only once the file is the user's alone, and leaves no key where it cannot be", () => {
    const d = fresh();
    const file = join(d, "ana.key");
    const empty = (): void => {
      expect(statSync(file).size).toBe(0);
      expect(() => openSync(file, "r")).toThrow(/EBUSY|EPERM|EACCES/);
    };
    expect(() =>
      newDecisionKey(file, () => {
        empty();
        throw new Error("no access control list here");
      }),
    ).toThrow(/key_not_private.*could not be made readable by you alone: no access control list here/);
    expect(paths(d)).toEqual([]);
    const key = newDecisionKey(file, (path, folder) => {
      empty();
      ownerOnly(path, folder);
      expect(statSync(file).size).toBe(0);
    });
    expect(readDecisionKey(file).keyId).toBe(key.keyId);
    expect(() => newDecisionKey(file)).toThrow(/key_exists/);
    expect(readDecisionKey(file).keyId).toBe(key.keyId);
  });

  it("holds the list that stands to the user, SYSTEM and Administrators, and reads no other as one", () => {
    const me = "S-1-5-21-1-2-3-500";
    expect(aclOf("me.key\r\nD:PAI(A;;FA;;;LA)(A;;FA;;;SY)\r\n", me)).toEqual({ alone: true, entries: [{ type: "A", sid: me }, { type: "A", sid: "S-1-5-18" }] });
    expect(aclOf("me.key\r\nD:AI(A;ID;FA;;;WD)\r\n", me)).toEqual({ alone: false, entries: [{ type: "A", sid: "WD" }] });
    for (const other of ["", "me.key\r\nD:NO_ACCESS_CONTROL(", "me.key\r\nD:P(XA;;FA;;;WD;(@User.x==1))"]) expect(aclOf(other, me)).toBeUndefined();
    expect(() => ownerOnly(join(root, "not there"), false)).toThrow("icacls.exe ended with");
  });
});
