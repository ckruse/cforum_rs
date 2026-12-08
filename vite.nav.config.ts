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
      input: { nav: "js/nav.ts" },
      output: {
        format: "iife",
        entryFileNames: "nav.js",
      },
    },
  },
});
