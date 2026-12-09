import { sorted } from "../utils";

export interface Emoji {
  emoji: string;
  label: string;
  words: string[];
}

let index: Promise<Emoji[]> | undefined;

const load = (): Promise<Emoji[]> => {
  index ??= import("virtual:emoji").then(({ default: data }) =>
    data.map(([emoji, label, tags]) => ({
      emoji,
      label,
      words: [label, ...tags.split("\u0000").filter(Boolean)].map((word) => word.toLowerCase()),
    })),
  );

  return index;
};

const score = (entry: Emoji, needle: string): number => {
  const label = entry.words[0] ?? "";

  if (label.startsWith(needle)) {
    return 3;
  }

  if (entry.words.some((word) => word.startsWith(needle))) {
    return 2;
  }

  if (label.includes(needle)) {
    return 1;
  }

  return 0;
};

export const rank = (emojis: Emoji[], term: string, limit = 8): Emoji[] => {
  const needle = term.toLowerCase().replace(/_/g, " ");

  return sorted(
    emojis.map((entry) => [score(entry, needle), entry] as const).filter(([points]) => points > 0),
    (a, b) => b[0] - a[0],
  )
    .slice(0, limit)
    .map(([, entry]) => entry);
};

export const searchEmoji = async (term: string): Promise<Emoji[]> => rank(await load(), term);
