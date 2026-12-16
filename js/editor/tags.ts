import { sorted } from "../utils";

export interface TagChoice {
  tag_id: number;
  tag_name: string;
  num_messages: number;
  suggest: boolean;
  synonyms: string[];
}

interface TagMatch {
  tag: TagChoice;
  via?: string;
}

export const normalizeTag = (name: string): string => name.trim().toLowerCase();

const byUse = (a: TagChoice, b: TagChoice): number => b.num_messages - a.num_messages;

export const resolveTag = (tags: TagChoice[], name: string): TagChoice | undefined => {
  const needle = normalizeTag(name);

  return tags.find(
    (tag) =>
      tag.tag_name.toLowerCase() === needle ||
      tag.synonyms.some((synonym) => synonym.toLowerCase() === needle),
  );
};

export const matchingTags = (
  tags: TagChoice[],
  input: string,
  chosen: string[],
  limit = 10,
): TagMatch[] => {
  const needle = normalizeTag(input);
  const result: TagMatch[] = [];

  for (const tag of tags) {
    if (!tag.suggest || chosen.includes(tag.tag_name.toLowerCase())) {
      continue;
    }

    if (tag.tag_name.toLowerCase().startsWith(needle)) {
      result.push({ tag });
      continue;
    }

    const synonym = tag.synonyms.find((name) => name.toLowerCase().startsWith(needle));

    if (synonym) {
      result.push({ tag, via: synonym });
    }
  }

  return sorted(result, (a, b) => byUse(a.tag, b.tag)).slice(0, limit);
};

const cleanText = (text: string): string =>
  text
    .replace(/^>.*$/gm, "")
    .replace(/~~~[\s\S]*?~~~|```[\s\S]*?```|`[^`]*`/g, " ")
    .replace(/\]\([^)]*\)|https?:\/\/\S+/g, " ");

const escapeRegExp = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const mentions = (text: string, name: string): boolean =>
  new RegExp(`(?<![\\p{L}\\p{N}])${escapeRegExp(name)}(?![\\p{L}\\p{N}])`, "iu").test(text);

export const suggestFromText = (
  tags: TagChoice[],
  text: string,
  chosen: string[],
  limit = 3,
): TagChoice[] => {
  const cleaned = cleanText(text);

  return sorted(
    tags
      .filter((tag) => tag.suggest && !chosen.includes(tag.tag_name.toLowerCase()))
      .filter(
        (tag) =>
          mentions(cleaned, tag.tag_name) ||
          tag.synonyms.some((synonym) => mentions(cleaned, synonym)),
      ),
    byUse,
  ).slice(0, limit);
};
