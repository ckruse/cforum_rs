// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupMarkUnread } from "./mark-unread";

const MESSAGE = "https://forum.example.org/self/2024/nov/24/thema/7";

const page = (status: string): string => `
  <div id="alerts-container"></div>
  <ol class="cf-message-list"><li>
    <div class="cf-message-header visited" id="tree-m7">
      <a class="message-link" href="${MESSAGE}"><span class="subject">Thema</span><span class="visually-hidden"> (${status})</span></a>
    </div>
  </li></ol>
  <article class="cf-thread-message" id="m7">
    <div class="controls">
      <form method="post" action="${MESSAGE}/unread" class="cf-inline-form">
        <input type="hidden" name="return_to" value="${MESSAGE}">
        <button type="submit" class="cf-btn">markiere Beitrag als ungelesen</button>
      </form>
    </div>
  </article>`;

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

const announced = async (): Promise<string | null | undefined> => {
  await new Promise((resolve) => setTimeout(resolve, 60));
  return document.getElementById("live-region")?.textContent;
};

const click = async (): Promise<HTMLButtonElement> => {
  const button = document.querySelector<HTMLButtonElement>("#m7 button")!;
  button.click();
  await settle();
  return button;
};

describe("mark unread", () => {
  beforeAll(() => setupMarkUnread());

  afterEach(() => vi.restoreAllMocks());

  it("marks the tree entry unread and keeps the button focusable", async () => {
    document.body.innerHTML = page("gelesen, abonniert");
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      Response.json({ message: "Der Beitrag wurde als ungelesen markiert." }),
    );

    const button = await click();

    const tree = document.getElementById("tree-m7")!;
    expect(tree.classList.contains("visited")).toBe(false);
    expect(tree.querySelector(".visually-hidden")!.textContent).toBe(" (abonniert)");
    expect(button.textContent).toBe("als ungelesen markiert");
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(button.disabled).toBe(false);
    expect(document.querySelector("#alerts-container .cf-alert")).toBeNull();
    expect(await announced()).toBe("Der Beitrag wurde als ungelesen markiert.");
  });

  it("falls back to a plain submit on errors", async () => {
    document.body.innerHTML = page("gelesen");
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response("", { status: 403 }));
    const form = document.querySelector<HTMLFormElement>("#m7 form")!;
    const submit = vi.spyOn(form, "submit").mockImplementation(() => {});

    await click();

    expect(submit).toHaveBeenCalled();
  });
});
