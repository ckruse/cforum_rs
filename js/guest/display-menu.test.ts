// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setupDisplayMenu } from "./display-menu";
import { readPrefs } from "./store";

const form = (): HTMLFormElement => document.querySelector(".cf-display-menu") as HTMLFormElement;
const input = (name: string, value = "yes"): HTMLInputElement =>
  form().querySelector(`input[name="${name}"][value="${value}"]`) as HTMLInputElement;

describe("setupDisplayMenu", () => {
  beforeEach(() => {
    localStorage.clear();
    document.cookie = "cf_readmode=nested";
    document.body.innerHTML = `
      <ul id="main-nav-more" data-view-options="/view-options" data-watched="/watched">
        <li class="cites"><a href="/cites">Zitate</a></li>
      </ul>`;
    setupDisplayMenu(localStorage);
  });

  afterEach(() => vi.restoreAllMocks());

  it("preselects the current choices", () => {
    expect(input("readmode", "nested").checked).toBe(true);
    expect(input("markNew").checked).toBe(true);
  });

  it("only reloads when nothing the server keeps changed", () => {
    const reload = vi.fn();
    vi.spyOn(window, "location", "get").mockReturnValue({ ...location, reload } as Location);

    input("hideRead").checked = true;
    const event = new SubmitEvent("submit", { cancelable: true });
    form().dispatchEvent(event);

    expect(readPrefs(localStorage).hideRead).toBe(true);
    expect(event.defaultPrevented).toBe(true);
    expect(reload).toHaveBeenCalled();

    input("readmode", "thread").checked = true;
    const submit = new SubmitEvent("submit", { cancelable: true });
    form().dispatchEvent(submit);
    expect(submit.defaultPrevented).toBe(false);
  });
});
