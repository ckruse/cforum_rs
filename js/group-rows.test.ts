// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { setupGroupRows } from "./group-rows";

const setup = () => {
  document.body.innerHTML = `
    <fieldset>
      <ul data-group-rows="permissions">
        <li><label for="group_permission_1">Recht</label><select id="group_permission_1" name="permission"></select><button type="button" data-group-remove-row="permissions">Recht löschen</button></li>
      </ul>
      <p data-group-rows-empty hidden>Keine Rechte.</p>
      <template data-group-row-template="permissions"><li><label for="group_permission___index__">Recht</label><select id="group_permission___index__" name="permission"></select><button type="button" data-group-remove-row="permissions">Recht löschen</button></li></template>
      <button type="button" data-group-add-row="permissions">Forenrecht hinzufügen</button>
    </fieldset>`;

  setupGroupRows();

  return document.querySelector<HTMLButtonElement>("[data-group-add-row]")!;
};

const removeButtons = () => [
  ...document.querySelectorAll<HTMLButtonElement>("[data-group-rows] [data-group-remove-row]"),
];

describe("group rows", () => {
  it("appends a numbered, focused row", () => {
    const button = setup();

    button.click();

    const select = document.querySelector<HTMLSelectElement>("#group_permission_2");
    expect(select).not.toBeNull();
    expect(document.querySelector('label[for="group_permission_2"]')).not.toBeNull();
    expect(document.activeElement).toBe(select);
    expect(document.querySelectorAll("[data-group-rows] li")).toHaveLength(2);
  });

  it("removes a row and keeps indices unique afterwards", () => {
    const button = setup();

    button.click();
    removeButtons()[0]!.click();

    expect(document.querySelector("#group_permission_1")).toBeNull();
    expect(document.activeElement).toBe(removeButtons()[0]);

    button.click();

    expect(document.querySelector("#group_permission_3")).not.toBeNull();
    expect(document.querySelectorAll("[data-group-rows] li")).toHaveLength(2);
  });

  it("focuses the add button and shows the empty hint when the last row is removed", () => {
    const button = setup();

    removeButtons()[0]!.click();

    expect(document.querySelectorAll("[data-group-rows] li")).toHaveLength(0);
    expect(document.activeElement).toBe(button);
    expect(document.querySelector<HTMLElement>("[data-group-rows-empty]")!.hidden).toBe(false);
  });
});
