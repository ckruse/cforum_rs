import { storage } from "../utils";

const RECENT_KEY = "cf_recent_emoji";
const SKIN_TONE_KEY = "cf_emoji_skin_tone";
const RECENT_LIMIT = 24;

export const recentEmoji = (): string[] => {
  try {
    const value: unknown = JSON.parse(storage()?.getItem(RECENT_KEY) ?? "[]");

    return Array.isArray(value) ? value.filter((entry) => typeof entry === "string") : [];
  } catch {
    return [];
  }
};

export const storeRecentEmoji = (emoji: string): void => {
  const recent = [...new Set([emoji, ...recentEmoji()])].slice(0, RECENT_LIMIT);
  storage()?.setItem(RECENT_KEY, JSON.stringify(recent));
};

export const skinTone = (): number => Number(storage()?.getItem(SKIN_TONE_KEY)) || 0;

export const storeSkinTone = (tone: number): void => {
  storage()?.setItem(SKIN_TONE_KEY, String(tone));
};
