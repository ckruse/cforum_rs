/// <reference types="node" />
import { defineConfig } from "vite";

export default defineConfig({
  publicDir: false,
  build: {
    outDir: "static",
    emptyOutDir: false,
    target: "es2022",
    sourcemap: "hidden",
    rolldownOptions: {
      input: { sw: "js/sw/sw.ts" },
      output: {
        format: "iife",
        entryFileNames: "sw.js",
      },
    },
  },
});
