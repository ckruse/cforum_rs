import { sorted } from "../utils";

export interface Emoji {
  emoji: string;
  label: string;
  hint?: string;
  names: string[];
  tags: string[];
  group: number;
  skins: string[];
}

export interface EmojiGroup {
  id: number;
  label: string;
}

interface EmojiIndex {
  emojis: Emoji[];
  groups: EmojiGroup[];
}

let index: Promise<EmojiIndex> | undefined;

export const loadEmoji = (): Promise<EmojiIndex> => {
  index ??= import("virtual:emoji").then((data) => ({
    groups: data.groups,
    emojis: data.emojis.map(([emoji, label, english, tags, group, skins]) => {
      const names = [label.toLowerCase(), english.toLowerCase()];

      return {
        emoji,
        label,
        hint: names[0] === names[1] ? undefined : `(${english})`,
        names,
        tags: tags.toLowerCase().split("\u0000").filter(Boolean),
        group,
        skins,
      };
    }),
  }));

  return index;
};

const score = (entry: Emoji, needle: string): number => {
  if (entry.names.some((name) => name.startsWith(needle))) {
    return 3;
  }

  if (entry.tags.some((tag) => tag.startsWith(needle))) {
    return 2;
  }

  if (entry.names.some((name) => name.includes(needle))) {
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

export const searchEmoji = async (term: string): Promise<Emoji[]> => {
  const { emojis } = await loadEmoji();

  return rank(emojis, term);
};
