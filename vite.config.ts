/// <reference types="node" />
/// <reference types="vitest/config" />
import { readFileSync } from "node:fs";

import browserslist from "browserslist";
import { browserslistToTargets } from "lightningcss";
import { defineConfig, type Plugin } from "vite";

interface PrismComponents {
  languages: Record<string, { require?: string | string[]; alias?: string | string[] }>;
}

interface CompactEmoji {
  hexcode: string;
  unicode: string;
  label: string;
  group?: number;
  tags?: string[];
}

const list = (value: string | string[] | undefined): string[] => [value ?? []].flat();

const prismLanguages = (): Plugin => {
  const id = "virtual:prism-languages";
  const resolved = `\0${id}`;

  return {
    name: "prism-languages",
    resolveId: (source) => (source === id ? resolved : undefined),
    load(source) {
      if (source !== resolved) {
        return undefined;
      }

      const path = new URL("node_modules/prismjs/components.json", import.meta.url);
      const { languages } = JSON.parse(readFileSync(path, "utf8")) as PrismComponents;
      const ids = Object.keys(languages).filter((language) => language !== "meta");

      const order = (language: string, seen: string[] = []): string[] => {
        if (seen.includes(language)) {
          return [];
        }
        seen.push(language);
        return [...list(languages[language]?.require).flatMap((dep) => order(dep, seen)), language];
      };

      const load = Object.fromEntries(ids.map((language) => [language, order(language)]));
      const aliases = Object.fromEntries(
        ids.flatMap((language) =>
          list(languages[language]?.alias).map((alias) => [alias, language]),
        ),
      );

      return `export const load = ${JSON.stringify(load)};\nexport const aliases = ${JSON.stringify(aliases)};\n`;
    },
  };
};

const emojiData = (locale: string): CompactEmoji[] => {
  const path = new URL(`node_modules/emojibase-data/${locale}/compact.json`, import.meta.url);

  return JSON.parse(readFileSync(path, "utf8")) as CompactEmoji[];
};

const emoji = (): Plugin => {
  const id = "virtual:emoji";
  const resolved = `\0${id}`;

  return {
    name: "emoji",
    resolveId: (source) => (source === id ? resolved : undefined),
    load(source) {
      if (source !== resolved) {
        return undefined;
      }

      const english = new Map(emojiData("en").map((entry) => [entry.hexcode, entry]));
      const slim = emojiData("de")
        .filter((entry) => entry.group !== undefined && entry.group !== 2)
        .map((entry) => {
          const translation = english.get(entry.hexcode);
          const tags = new Set([...(entry.tags ?? []), ...(translation?.tags ?? [])]);

          return [
            entry.unicode,
            entry.label,
            translation?.label ?? entry.label,
            [...tags].join("\u0000"),
          ];
        });

      return `export default ${JSON.stringify(slim)};\n`;
    },
  };
};

export default defineConfig({
  base: "/assets/",
  publicDir: false,
  plugins: [prismLanguages(), emoji()],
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
    assetsInlineLimit: 0,
    sourcemap: "hidden",
    rolldownOptions: {
      input: { app: "js/app.ts", style: "css/app.css" },
      output: {
        entryFileNames: "js/[name]-[hash].js",
        chunkFileNames: "js/[name]-[hash].js",
        assetFileNames: ({ names }) =>
          names.some((name) => name.endsWith(".css"))
            ? "css/[name]-[hash][extname]"
            : "media/[name]-[hash][extname]",
      },
    },
  },
  test: {
    include: ["js/**/*.test.ts"],
  },
});
