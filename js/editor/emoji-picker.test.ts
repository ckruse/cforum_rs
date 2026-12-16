// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EmojiPicker } from "./emoji-picker";
import { recentEmoji, storeRecentEmoji } from "./emoji-storage";

vi.mock("virtual:emoji", () => ({
  groups: [
    { id: 0, label: "Smileys" },
    { id: 1, label: "Menschen" },
  ],
  emojis: [
    ["😀", "grinsendes Gesicht", "grinning face", "lachen", 0, []],
    ["😂", "Gesicht mit Freudentränen", "face with tears of joy", "lachen", 0, []],
    ["👍", "Daumen hoch", "thumbs up", "gut", 1, ["👍🏻", "👍🏼", "👍🏽", "👍🏾", "👍🏿"]],
  ],
}));

const open = async (onPick = vi.fn<(emoji: string) => void>()): Promise<HTMLElement> => {
  const picker = new EmojiPicker("content", onPick);
  document.body.replaceChildren(picker.element);
  await picker.load();

  return picker.element;
};

const buttons = (picker: HTMLElement): HTMLButtonElement[] => [
  ...picker.querySelectorAll<HTMLButtonElement>(".cf-emoji-grid button"),
];

const shown = (picker: HTMLElement): (string | null)[] =>
  buttons(picker).map((button) => button.textContent);

const search = (picker: HTMLElement, term: string): void => {
  const input = picker.querySelector<HTMLInputElement>("input[type=text]")!;
  input.value = term;
  input.dispatchEvent(new Event("input"));
  vi.runAllTimers();
};

const choose = (picker: HTMLElement, label: string): void =>
  picker.querySelector<HTMLInputElement>(`label[title="${label}"] input`)!.click();

describe("emoji picker", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
  });

  it("shows one category at a time with a single tab stop", async () => {
    const picker = await open();
    expect(shown(picker)).toEqual(["😀", "😂"]);

    choose(picker, "Menschen");
    expect(shown(picker)).toEqual(["👍"]);

    choose(picker, "Smileys");
    expect(buttons(picker).map((button) => button.tabIndex)).toEqual([0, -1]);
  });

  it("replaces the category with the search results until the search is cleared", async () => {
    const picker = await open();

    search(picker, "thumbs");
    expect(shown(picker)).toEqual(["👍"]);

    search(picker, "");
    expect(shown(picker)).toEqual(["😀", "😂"]);
  });

  it("picks the emoji in the chosen skin tone", async () => {
    const onPick = vi.fn<(emoji: string) => void>();
    const picker = await open(onPick);
    const tones = picker.querySelector("select")!;

    tones.value = "3";
    tones.dispatchEvent(new Event("change"));
    choose(picker, "Menschen");
    buttons(picker)[0]!.click();

    expect(onPick).toHaveBeenCalledWith("👍🏽");
    expect(recentEmoji()).toEqual(["👍"]);
  });

  it("starts with the recently used emoji, newest first", async () => {
    storeRecentEmoji("👍");
    storeRecentEmoji("😂");
    storeRecentEmoji("👍");

    expect(shown(await open())).toEqual(["👍", "😂"]);
  });
});
