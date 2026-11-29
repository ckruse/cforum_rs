// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { setupAdventAuthorToggle } from "./advent-form";

const setup = (user: string, author: string) => {
  document.body.innerHTML = `
    <form data-advent-author>
      <div class="cf-cgroup" id="user-group"><input id="advent_day_user" value="${user}"></div>
      <div class="cf-cgroup" id="author-group"><input id="advent_day_author" value="${author}"></div>
    </form>`;

  setupAdventAuthorToggle();

  return {
    user: document.querySelector<HTMLInputElement>("#advent_day_user")!,
    author: document.querySelector<HTMLInputElement>("#advent_day_author")!,
    userGroup: document.querySelector<HTMLElement>("#user-group")!,
    authorGroup: document.querySelector<HTMLElement>("#author-group")!,
  };
};

const change = (input: HTMLInputElement, value: string): void => {
  input.value = value;
  input.dispatchEvent(new Event("change", { bubbles: true }));
};

describe("advent author toggle", () => {
  it("hides the name when a user is chosen", () => {
    const { userGroup, authorGroup } = setup("Rolf", "Rolf");

    expect(userGroup.hidden).toBe(false);
    expect(authorGroup.hidden).toBe(true);
  });

  it("hides the user field while a name is given and shows both when it is cleared", () => {
    const { author, userGroup, authorGroup } = setup("", "");

    expect(userGroup.hidden).toBe(false);
    expect(authorGroup.hidden).toBe(false);

    change(author, "Gast");
    expect(userGroup.hidden).toBe(true);

    change(author, "");
    expect(userGroup.hidden).toBe(false);
    expect(authorGroup.hidden).toBe(false);
  });
});
