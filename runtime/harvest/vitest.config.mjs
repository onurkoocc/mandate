import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, mergeConfig } from "vitest/config";
import base from "../vitest.config.ts";
import { ENTRY_MODULES, HELPER_FUNCTIONS, MOCKED_BY, WRAPPED_HELPERS } from "./entries.mjs";

const at = (p) => fileURLToPath(new URL(p, import.meta.url)).replaceAll("\\", "/");
const recorder = at("./recorder.mjs");
const PREFIX = "\0harvest:";

const entries = {
  name: "harvest-entries",
  enforce: "pre",
  resolveId(source, importer) {
    const from = importer?.replaceAll("\\", "/");
    if (!from || !/\/runtime\/test\//.test(from) || from.endsWith("asks-hook.ts")) return undefined;
    if (source === "@mandate/bridge/mode" || /\/bridge\/src\/mode\.ts$/.test(source.replaceAll("\\", "/"))) return `${PREFIX}mode`;
    const helper = /^\.\/([\w-]+)\.js$/.exec(source)?.[1];
    if (helper && WRAPPED_HELPERS.includes(helper)) return `${PREFIX}test/${helper}`;
    const module = /^\.\.?\/(?:\.\.\/)?src\/([\w-]+)\.js$/.exec(source)?.[1];
    if (!module || !ENTRY_MODULES.includes(module) || MOCKED_BY[module]?.some((f) => from.endsWith(f))) return undefined;
    return `${PREFIX}src/${module}`;
  },
  load(id) {
    if (!id.startsWith(PREFIX)) return undefined;
    if (id === `${PREFIX}mode`) {
      return [
        `import { withCompiler as real } from "@mandate/bridge/mode";`,
        `import { otherCompiler } from ${JSON.stringify(recorder)};`,
        `export * from "@mandate/bridge/mode";`,
        `export const withCompiler = otherCompiler(real);`,
      ].join("\n");
    }
    const [side, module] = id.slice(PREFIX.length).split("/");
    const file = at(`../${side}/${module}.ts`);
    const skip = HELPER_FUNCTIONS[module] ?? [];
    const text = readFileSync(file, "utf8");
    const declared = [...text.matchAll(/^export (?:async )?function (\w+)/gm)].map((m) => m[1]);
    const passed = [...text.matchAll(/^export \{([^}]*)\} from/gm)].flatMap((m) => m[1].split(",").map((n) => n.trim()).filter((n) => n && !n.startsWith("type ")).map((n) => n.split(" as ").at(-1)));
    const names = [...new Set([...declared, ...passed])].filter((n) => !skip.includes(n));
    return [
      `import * as real from ${JSON.stringify(file)};`,
      `import { wrapFunction } from ${JSON.stringify(recorder)};`,
      `export * from ${JSON.stringify(file)};`,
      ...names.map((n) => `const w_${n} = wrapFunction(${JSON.stringify(`${module}.${n}`)}, real.${n});\nexport { w_${n} as ${n} };`),
    ].join("\n");
  },
};

export default mergeConfig(
  base,
  defineConfig({
    root: at(".."),
    plugins: [entries],
    test: { setupFiles: [at("./setup.mjs")] },
  }),
);
