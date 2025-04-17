// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { applyFilter, countText, sortItems } from "./tags-cloud";

const cloud = (tags: [string, number][]): { list: HTMLElement; items: HTMLElement[] } => {
  const list = document.createElement("ul");

  for (const [name, count] of tags) {
    const item = document.createElement("li");
    item.dataset.name = name;
    item.dataset.count = String(count);
    list.append(item);
  }

  return { list, items: [...list.querySelectorAll<HTMLElement>("li")] };
};

const names = (list: HTMLElement): (string | undefined)[] =>
  [...list.querySelectorAll<HTMLElement>("li")].map((item) => item.dataset.name);

describe("applyFilter", () => {
  it("hides non-matching tags and counts the rest", () => {
    const { items } = cloud([
      ["html", 3],
      ["css", 5],
      ["html5", 1],
    ]);

    expect(applyFilter(items, " HTML ")).toBe(2);
    expect(items.map((item) => item.hidden)).toEqual([false, true, false]);

    expect(applyFilter(items, "")).toBe(3);
    expect(items.every((item) => !item.hidden)).toBe(true);
  });
});

describe("sortItems", () => {
  it("sorts by count and falls back to the name", () => {
    const { list, items } = cloud([
      ["css", 5],
      ["äpfel", 1],
      ["html", 5],
    ]);

    sortItems(list, items, "count");
    expect(names(list)).toEqual(["css", "html", "äpfel"]);

    sortItems(list, items, "name");
    expect(names(list)).toEqual(["äpfel", "css", "html"]);
  });
});

describe("countText", () => {
  it("mentions the total only when filtered", () => {
    expect(countText(3, 3)).toBe("3 Tags");
    expect(countText(1, 3)).toBe("1 von 3 Tags");
  });
});
