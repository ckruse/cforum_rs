import { describe, expect, it } from "vitest";

import { rank, type Emoji } from "./emoji";
import { findTrigger, matchingSmileys, matchingTypography } from "./triggers";

const all = { mentions: true, typography: true };

const replacements = (before: string): string[] | undefined => {
  const match = findTrigger(before, all);

  if (match?.kind !== "typography") {
    return undefined;
  }

  return match.replacements.map((entry) => entry.replacement);
};

describe("triggers", () => {
  it("finds mentions only after whitespace", () => {
    expect(findTrigger("Hallo @Rol", all)).toEqual({
      kind: "mention",
      start: 6,
      term: "Rol",
    });
    expect(findTrigger("mail@example", all)).toBeNull();
    expect(findTrigger("Hallo @Rol", { mentions: false, typography: true })).toBeNull();
  });

  it("finds emoji after two characters, not inside words or times", () => {
    expect(findTrigger("super :la", all)).toEqual({
      kind: "emoji",
      start: 6,
      term: "la",
    });
    expect(findTrigger("Hinweis:", all)).toBeNull();
    expect(findTrigger("um 12:30", all)).toBeNull();
  });

  it("offers smileys from the first character on, a lone < is typography", () => {
    expect(findTrigger("toll :", all)).toEqual({ kind: "smiley", start: 5, term: ":" });
    expect(findTrigger("toll ;", all)).toEqual({ kind: "smiley", start: 5, term: ";" });
    expect(findTrigger("toll <", all)?.kind).toBe("typography");
    expect(findTrigger("toll <3", all)).toEqual({ kind: "smiley", start: 5, term: "<3" });
    expect(matchingSmileys(":-").map(([, emoji]) => emoji)).toEqual([
      "🙂",
      "😀",
      "😛",
      "🙁",
      "😮",
      "😐",
    ]);
  });

  it("offers smileys, and typography only if wanted", () => {
    expect(findTrigger("toll :-)", all)).toEqual({
      kind: "smiley",
      start: 5,
      term: ":-)",
    });
    expect(findTrigger("und dann...", all)).toMatchObject({
      kind: "typography",
      start: 8,
      term: "...",
    });
    expect(findTrigger("und dann...", { mentions: true, typography: false })).toBeNull();
  });
});

describe("typography", () => {
  it("offers quotes after a boundary and an apostrophe after a letter", () => {
    expect(replacements('er sagte "')).toEqual(["„“", "»«", "“”"]);
    expect(replacements('<a class="')).toBeUndefined();
    expect(replacements("geht'")).toEqual(["’"]);
  });

  it("offers dashes mid-line only, not for lists or compounds", () => {
    expect(replacements("Das ist -")).toEqual(["–", "−", "—", "→"]);
    expect(replacements("- ")).toBeUndefined();
    expect(replacements("-")).toBeUndefined();
    expect(replacements("E-")).toBeUndefined();
  });

  it("puts exact matches first and needs context for ×", () => {
    expect(matchingTypography("a <=")?.replacements.map((entry) => entry.replacement)).toEqual([
      "≤",
      "⇔",
    ]);
    expect(replacements("3x")).toEqual(["×"]);
    expect(replacements("Box")).toBeUndefined();
  });

  it("stays quiet in code and math", () => {
    expect(replacements('`a "')).toBeUndefined();
    expect(replacements('```\nfoo "')).toBeUndefined();
    expect(replacements("$$a -")).toBeUndefined();
    expect(replacements('`x` und "')).toEqual(["„“", "»«", "“”"]);
    expect(replacements('```\nfoo\n```\nund "')).toEqual(["„“", "»«", "“”"]);
  });
});

describe("emoji", () => {
  const emojis: Emoji[] = [
    {
      emoji: "😂",
      label: "gesicht mit freudentränen",
      names: ["gesicht mit freudentränen", "face with tears of joy"],
      tags: ["lachen", "lol"],
      group: 0,
      skins: [],
    },
    {
      emoji: "😀",
      label: "grinsendes gesicht",
      names: ["grinsendes gesicht", "grinning face"],
      tags: ["gesicht", "lachen"],
      group: 0,
      skins: [],
    },
    {
      emoji: "❤️",
      label: "rotes herz",
      names: ["rotes herz", "red heart"],
      tags: ["herz", "liebe", "heart", "love"],
      group: 0,
      skins: [],
    },
  ];

  it("ranks name prefixes before keywords before substrings", () => {
    expect(rank(emojis, "gesicht").map((entry) => entry.emoji)).toEqual(["😂", "😀"]);
    expect(rank(emojis, "herz").map((entry) => entry.emoji)).toEqual(["❤️"]);
  });

  it("finds emoji by their English names and keywords", () => {
    expect(rank(emojis, "face").map((entry) => entry.emoji)).toEqual(["😂", "😀"]);
    expect(rank(emojis, "heart").map((entry) => entry.emoji)).toEqual(["❤️"]);
  });
});
