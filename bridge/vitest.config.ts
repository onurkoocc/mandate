import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["test/**/*.test.ts"],
    // The compiler behind the bridge: the module it needs (test/compiler-setup.ts).
    globalSetup: ["test/global-setup.ts"],
  },
});
