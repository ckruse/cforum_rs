// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { GroupMembers } from "./group-members";
import type { FoundUser } from "./user-selector";

const alice: FoundUser = { user_id: 1, username: "Alice", avatar: "/a.png" };
const bert: FoundUser = { user_id: 2, username: "Bert", avatar: null };
const carla: FoundUser = { user_id: 3, username: "Carla", avatar: "/c.png" };

const row = (user_id: string, username: string) =>
  `<li data-username="${username}"><img class="avatar" src="" alt=""><span class="cf-admin-group-member-name">${username}</span><input type="hidden" name="user_ids" value="${user_id}"><button type="button" data-group-remove-row="members">Benutzer<span class="visually-hidden"> „<span data-group-member-label>${username}</span>“</span> löschen</button></li>`;

const setup = (rows = row("3", "Carla")) => {
  document.body.innerHTML = `
    <fieldset>
      <ul data-group-rows="members">${rows}</ul>
      <p data-group-rows-empty${rows ? " hidden" : ""}>Keine Mitglieder.</p>
      <template data-group-row-template="members">${row("", "")}</template>
      <div><label for="search">Benutzer hinzufügen</label><input id="search" data-group-member-search></div>
    </fieldset>`;

  const input = document.querySelector<HTMLInputElement>("#search")!;
  const find = vi.fn(async () => [alice, bert, carla]);
  const members = new GroupMembers(input, find);

  return { input, find, members };
};

const names = () =>
  [...document.querySelectorAll<HTMLElement>("[data-group-rows] > li")].map(
    (item) => item.dataset.username,
  );

describe("GroupMembers", () => {
  it("adds a chosen user sorted by name with id, name and avatar", () => {
    const { input, members } = setup();

    members.add(alice);

    const added = document.querySelector<HTMLLIElement>(
      '[data-group-rows] > li[data-username="Alice"]',
    )!;

    expect(names()).toEqual(["Alice", "Carla"]);
    expect(added.querySelector<HTMLInputElement>('input[name="user_ids"]')!.value).toBe("1");
    expect(added.querySelector("img")!.getAttribute("src")).toBe("/a.png");
    expect(added.querySelector("[data-group-member-label]")!.textContent).toBe("Alice");
    expect(document.activeElement).toBe(input);
  });

  it("drops the avatar when the user has none and hides the empty hint", () => {
    const { members } = setup("");

    members.add(bert);

    expect(names()).toEqual(["Bert"]);
    expect(document.querySelector("[data-group-rows] img")).toBeNull();
    expect(document.querySelector<HTMLElement>("[data-group-rows-empty]")!.hidden).toBe(true);
  });

  it("does not add a member twice", () => {
    const { members } = setup();

    expect(members.add(carla)).toBeNull();
    expect(names()).toEqual(["Carla"]);
  });

  it("only suggests users who are not members yet", async () => {
    const { input, members } = setup();

    input.focus();
    await members.lookup("a");

    const options = [...document.querySelectorAll("[role=option]")].map((item) => item.textContent);

    expect(options).toEqual(["Alice", "Bert"]);
  });
});
