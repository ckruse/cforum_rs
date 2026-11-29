// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type FoundUser, UserSelector, setupUserSelectors } from "./user-selector";

const alice: FoundUser = { user_id: 1, username: "Alice", avatar: "/a.png" };
const alfred: FoundUser = { user_id: 2, username: "Alfred", avatar: null };

const setup = (attributes = "") => {
  document.body.innerHTML = `
    <form>
      <button type="submit" name="preview" value="yes">Vorschau</button>
      <div><label for="recipient">Empfänger</label><input id="recipient" name="recipient" ${attributes}></div>
    </form>`;

  const input = document.querySelector<HTMLInputElement>("#recipient")!;
  const form = document.querySelector<HTMLFormElement>("form")!;
  const find = vi.fn(async () => [alice, alfred]);
  const selector = new UserSelector(input, find);

  return { input, form, find, selector };
};

const press = (input: HTMLInputElement, key: string): KeyboardEvent => {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  input.dispatchEvent(event);
  return event;
};

const search = async (input: HTMLInputElement, selector: UserSelector, term: string) => {
  input.focus();
  input.value = term;
  await selector.lookup(term);
};

const chosen = (): HTMLElement => document.querySelector<HTMLElement>(".cf-user-selector")!;
const listbox = (): HTMLElement => document.querySelector<HTMLElement>("[role=listbox]")!;

describe("UserSelector", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("starts chosen with a name confirmed by the server", () => {
    const { input } = setup('value="Alice" data-avatar="/a.png"');

    expect(input.hidden).toBe(true);
    expect(chosen().hidden).toBe(false);
    expect(chosen().textContent).toContain("Alice");
  });

  it("chooses a suggestion with the arrow keys and Enter", async () => {
    const { input, selector } = setup();
    const changed = vi.fn();
    input.addEventListener("change", changed);

    await search(input, selector, "al");

    expect(input.getAttribute("aria-expanded")).toBe("true");

    press(input, "ArrowDown");
    press(input, "ArrowDown");

    expect(input.getAttribute("aria-activedescendant")).toBe(listbox().children[1]?.id);

    press(input, "Enter");

    expect(input.value).toBe("Alfred");
    expect(input.hidden).toBe(true);
    expect(document.activeElement?.textContent).toBe("Empfänger ändern");
    expect(changed).toHaveBeenCalledOnce();
  });

  it("chooses nothing on Escape and Tab", async () => {
    const { input, selector } = setup();

    for (const key of ["Escape", "Tab"]) {
      await search(input, selector, "al");
      press(input, "ArrowDown");
      press(input, key);

      expect(listbox().hidden).toBe(true);
      expect(input.value).toBe("al");
      expect(input.hidden).toBe(false);
    }
  });

  it("never submits on Enter but picks an exact match", async () => {
    const { input, selector } = setup();

    await search(input, selector, "al");
    expect(press(input, "Enter").defaultPrevented).toBe(true);
    expect(input.hidden).toBe(false);

    input.value = "alice";
    press(input, "Enter");

    expect(input.value).toBe("Alice");
    expect(input.hidden).toBe(true);
  });

  it("tells when nobody was found", async () => {
    const { input, selector, find } = setup();
    find.mockResolvedValueOnce([]);

    await search(input, selector, "zz");

    expect(listbox().hidden).toBe(true);
    expect(document.querySelector<HTMLElement>(".cf-user-selector-status")?.hidden).toBe(false);
  });

  it("resets the field on change", async () => {
    const { input, selector } = setup();

    await search(input, selector, "al");
    selector.choose(alice);
    chosen().querySelector("button")!.click();

    expect(input.value).toBe("");
    expect(input.hidden).toBe(false);
    expect(chosen().hidden).toBe(true);
    expect(document.activeElement).toBe(input);
  });

  it("includes the current user when asked to", async () => {
    document.body.innerHTML = `<input data-user-selector="single" data-user-selector-self>`;
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json([alice]));
    const [selector] = setupUserSelectors();

    await selector!.lookup("al");

    expect(String(fetch.mock.calls[0]![0])).toContain("self=true");
  });
});
