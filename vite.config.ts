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
  skins?: { hexcode: string; unicode: string }[];
}

interface EmojiMessages {
  groups: { message: string; order: number }[];
}

const COMPONENT_GROUP = 2;
const SKIN_TONES = ["1F3FB", "1F3FC", "1F3FD", "1F3FE", "1F3FF"];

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

const emojiData = <T>(file: string): T => {
  const path = new URL(`node_modules/emojibase-data/${file}`, import.meta.url);

  return JSON.parse(readFileSync(path, "utf8")) as T;
};

const uniformSkins = ({ skins = [] }: CompactEmoji): string[] =>
  SKIN_TONES.flatMap((tone) =>
    skins
      .filter(({ hexcode }) => {
        const tones = hexcode.split("-").filter((part) => SKIN_TONES.includes(part));
        return tones.every((part) => part === tone);
      })
      .map(({ unicode }) => unicode),
  );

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

      const english = new Map(
        emojiData<CompactEmoji[]>("en/compact.json").map((entry) => [entry.hexcode, entry]),
      );
      const emojis = emojiData<CompactEmoji[]>("de/compact.json")
        .filter((entry) => entry.group !== undefined && entry.group !== COMPONENT_GROUP)
        .map((entry) => {
          const translation = english.get(entry.hexcode);
          const tags = new Set([...(entry.tags ?? []), ...(translation?.tags ?? [])]);

          return [
            entry.unicode,
            entry.label,
            translation?.label ?? entry.label,
            [...tags].join("\u0000"),
            entry.group,
            uniformSkins(entry),
          ];
        });
      const groups = emojiData<EmojiMessages>("de/messages.json")
        .groups.filter(({ order }) => order !== COMPONENT_GROUP)
        .map(({ order, message }) => ({ id: order, label: message }));

      return `export const emojis = ${JSON.stringify(emojis)};\nexport const groups = ${JSON.stringify(groups)};\n`;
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
