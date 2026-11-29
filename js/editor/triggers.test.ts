import { describe, expect, it } from "vitest";

import { rank, type Emoji } from "./emoji";
import { findTrigger, matchingSmileys } from "./triggers";

const all = { mentions: true, typography: true };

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

  it("offers smileys from the first character on, but not for a lone <", () => {
    expect(findTrigger("toll :", all)).toEqual({ kind: "smiley", start: 5, term: ":" });
    expect(findTrigger("toll ;", all)).toEqual({ kind: "smiley", start: 5, term: ";" });
    expect(findTrigger("toll <", all)).toBeNull();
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
    expect(findTrigger("und dann...", all)).toEqual({
      kind: "typography",
      start: 8,
      term: "...",
    });
    expect(findTrigger("und dann...", { mentions: true, typography: false })).toBeNull();
  });
});

describe("emoji", () => {
  const emojis: Emoji[] = [
    {
      emoji: "😂",
      label: "gesicht mit freudentränen",
      words: ["gesicht mit freudentränen", "lachen", "lol"],
    },
    {
      emoji: "😀",
      label: "grinsendes gesicht",
      words: ["grinsendes gesicht", "gesicht", "lachen"],
    },
    {
      emoji: "❤️",
      label: "rotes herz",
      words: ["rotes herz", "herz", "liebe"],
    },
  ];

  it("ranks name prefixes before keywords before substrings", () => {
    expect(rank(emojis, "gesicht").map((entry) => entry.emoji)).toEqual(["😂", "😀"]);
    expect(rank(emojis, "herz").map((entry) => entry.emoji)).toEqual(["❤️"]);
  });
});
