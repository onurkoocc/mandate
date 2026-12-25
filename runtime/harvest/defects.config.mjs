import { defineConfig, mergeConfig } from "vitest/config";
import base from "../vitest.config.ts";

const config = mergeConfig(base, defineConfig({}));
config.test.include = ["harvest/defects.test.ts"];
config.test.setupFiles = [];
export default config;
