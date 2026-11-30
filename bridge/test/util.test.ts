// The helpers the bridge keeps for itself (src/util.ts) because the compiler's entry point does not export them, held
// to what the reference compiler's own gave on a set of inputs, recorded here (the reference was retired at the tag
// `ts-reference-final`), but viewModules, the bridge's own.

import { describe, expect, it } from "vitest";
import type { Modules, Program } from "../src/index.js";
import { ptrToken, viewModules } from "../src/util.js";

describe("viewModules", () => {
  const program = (language: string): Program => ({ language, module: "m", version: "0.1", defs: {} }) as unknown as Program;
  const modules = { "m.pat": program("mandate/0.6") } as unknown as Modules;

  it("gives a view the caller's modules for a program of 0.6, and none for one of 0.1 to 0.5", () => {
    expect(viewModules(modules, program("mandate/0.6"))).toBe(modules);
    expect(viewModules(modules, program("mandate/0.5"), program("mandate/0.6"))).toBe(modules);
    for (const v of ["mandate/0.1", "mandate/0.4", "mandate/0.5"]) expect(viewModules(modules, program(v)), v).toBeUndefined();
    expect(viewModules(undefined, program("mandate/0.6"))).toBeUndefined();
  });
});

describe("ptrToken", () => {
  it("escapes a JSON Pointer reference token as the reference compiler's did", () => {
    const recorded: Array<[string | number, string]> = [
      ["", ""],
      ["a", "a"],
      ["a/b", "a~1b"],
      ["a~b", "a~0b"],
      ["~", "~0"],
      ["/", "~1"],
      ["~/", "~0~1"],
      ["/~", "~1~0"],
      ["~0", "~00"],
      ["~1", "~01"],
      ["a//b", "a~1~1b"],
      ["~~//", "~0~0~1~1"],
      ["defs", "defs"],
      ["caps/with~tilde/and/slashes", "caps~1with~0tilde~1and~1slashes"],
      ["ğ/ü~", "ğ~1ü~0"],
      [" ", " "],
      ["0", "0"],
      [0, "0"],
      [7, "7"],
      [-1, "-1"],
      [1.5, "1.5"],
      [1e21, "1e+21"],
    ];
    for (const [s, want] of recorded) expect(ptrToken(s), String(s)).toBe(want);
    expect(ptrToken("a/b~c")).toBe("a~1b~0c");
  });
});
