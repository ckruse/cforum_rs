/// <reference types="vitest/config" />
import browserslist from "browserslist";
import { browserslistToTargets } from "lightningcss";
import { defineConfig } from "vite";

// Only `vite build` is used (see the justfile): the pages come from the server, so there is no
// dev server. The bundles land in static/js and static/css (both git-ignored) and are served
// below /assets/ by the server; it finds the hashed file names via static/js/manifest.json.
//
// emptyOutDir must stay off, static/ also holds fonts and images. `just assets` removes stale
// bundles before building.
export default defineConfig({
  base: "/assets/",
  publicDir: false,
  css: {
    transformer: "lightningcss",
    lightningcss: {
      targets: browserslistToTargets(browserslist("defaults")),
    },
  },
  build: {
    outDir: "static",
    emptyOutDir: false,
    manifest: "js/manifest.json",
    target: "es2022",
    cssMinify: "lightningcss",
    modulePreload: false,
    rolldownOptions: {
      input: { app: "js/app.ts", style: "css/app.css" },
      output: {
        entryFileNames: "js/[name]-[hash].js",
        chunkFileNames: "js/[name]-[hash].js",
        assetFileNames: "css/[name]-[hash][extname]",
      },
    },
  },
  test: {
    include: ["js/**/*.test.ts"],
  },
});
