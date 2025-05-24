// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupConfirmButtons } from "./confirm-button";

const setup = () => {
  document.body.innerHTML = `
    <form method="post" action="/delete">
      <button type="submit" data-confirm="Wirklich löschen?"><span class="visually-hidden">„Betreff“ </span><span data-confirm-label>löschen</span></button>
    </form>`;

  const form = document.querySelector<HTMLFormElement>("form")!;
  const button = document.querySelector<HTMLButtonElement>("button")!;
  const submit = vi.fn((event: Event) => event.preventDefault());
  form.addEventListener("submit", submit);

  return { form, button, submit };
};

const click = (button: HTMLButtonElement): MouseEvent => {
  const event = new MouseEvent("click", { bubbles: true, cancelable: true });
  button.dispatchEvent(event);
  return event;
};

describe("confirm buttons", () => {
  beforeAll(() => setupConfirmButtons());

  afterEach(() => {
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    vi.restoreAllMocks();
  });

  it("asks first and confirms on the second activation", () => {
    const now = vi.spyOn(performance, "now").mockReturnValue(1000);
    const { form, button } = setup();

    expect(click(button).defaultPrevented).toBe(true);
    expect(button.hasAttribute("data-confirming")).toBe(true);
    expect(button.textContent).toBe("„Betreff“ Wirklich löschen?");

    now.mockReturnValue(1100);
    expect(click(button).defaultPrevented).toBe(true);
    expect(form.querySelector('input[name="confirmed"]')).toBeNull();

    now.mockReturnValue(2000);
    expect(click(button).defaultPrevented).toBe(false);
    expect(form.querySelector<HTMLInputElement>('input[name="confirmed"]')?.value).toBe("1");
  });

  it("restores the button on Escape", () => {
    const { button } = setup();

    click(button);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));

    expect(button.hasAttribute("data-confirming")).toBe(false);
    expect(button.textContent).toBe("„Betreff“ löschen");
  });
});
