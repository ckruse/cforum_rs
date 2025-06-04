import { describe, expect, it } from "vitest";

import { rank, type Emoji } from "./emoji";
import { findTrigger } from "./triggers";

describe("triggers", () => {
  it("finds mentions only after whitespace", () => {
    expect(findTrigger("Hallo @Rol", true)).toEqual({
      kind: "mention",
      start: 6,
      term: "Rol",
    });
    expect(findTrigger("mail@example", true)).toBeNull();
  });

  it("finds emoji after two characters, not inside words or times", () => {
    expect(findTrigger("super :la", true)).toEqual({
      kind: "emoji",
      start: 6,
      term: "la",
    });
    expect(findTrigger("Hinweis:", true)).toBeNull();
    expect(findTrigger("um 12:30", true)).toBeNull();
  });

  it("offers smileys, and typography only if wanted", () => {
    expect(findTrigger("toll :-)", true)).toEqual({
      kind: "smiley",
      start: 5,
      term: ":-)",
    });
    expect(findTrigger("und dann...", true)).toEqual({
      kind: "typography",
      start: 8,
      term: "...",
    });
    expect(findTrigger("und dann...", false)).toBeNull();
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
