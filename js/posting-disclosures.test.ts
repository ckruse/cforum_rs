// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupPostingDisclosures } from "./posting-disclosures";

const footer = (id: number): string => `
  <article class="cf-thread-message" id="m${id}">
    <footer class="posting-footer">
      <div class="cf-posting-disclosure" data-disclosure-label="Weitere Aktionen" data-disclosure-compact>
        <div class="controls" id="m${id}-more-actions"><a class="cf-btn" href="/flag">Beitrag melden</a></div>
      </div>
    </footer>
  </article>`;

const wrapper = (id: number): HTMLElement =>
  document.querySelector(`#m${id} .cf-posting-disclosure`) as HTMLElement;
const toggles = (id: number): NodeListOf<HTMLButtonElement> =>
  document.querySelectorAll(`#m${id} .cf-posting-disclosure-toggle`);

const mutationsFlushed = (): Promise<void> => new Promise((resolve) => setTimeout(resolve));

describe("setupPostingDisclosures", () => {
  beforeEach(() => {
    document.body.innerHTML = footer(1);
    setupPostingDisclosures();
  });

  it("inserts a collapsed toggle described by the posting title", () => {
    const [button] = toggles(1);

    expect(button?.textContent).toBe("Weitere Aktionen");
    expect(button?.title).toBe("Weitere Aktionen");
    expect(button?.getAttribute("aria-describedby")).toBe("m1-title");
    expect(wrapper(1).hasAttribute("data-collapsed")).toBe(true);
  });

  it("enhances inserted footers once", async () => {
    document.body.insertAdjacentHTML("beforeend", footer(2));
    await mutationsFlushed();
    setupPostingDisclosures();

    expect(toggles(1)).toHaveLength(1);
    expect(toggles(2)).toHaveLength(1);
    expect(wrapper(2).hasAttribute("data-collapsed")).toBe(true);
  });

  it("keeps an inserted panel open when it holds the focus", async () => {
    document.body.insertAdjacentHTML("beforeend", footer(2));
    document.querySelector<HTMLAnchorElement>("#m2-more-actions a")?.focus();
    await mutationsFlushed();

    expect(toggles(2)[0]?.getAttribute("aria-expanded")).toBe("true");
    expect(wrapper(2).hasAttribute("data-collapsed")).toBe(false);
  });
});
