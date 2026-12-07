// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupPostingActions } from "./posting-actions";

const MESSAGE = "https://forum.example.org/self/2025/nov/24/thema/7";

const control = (action: string, label: string): string => `
  <form method="post" action="${MESSAGE}/${action}" class="cf-inline-form">
    <input type="hidden" name="return_to" value="${MESSAGE}">
    <button type="submit" class="cf-btn">${label}</button>
  </form>`;

const page = (classes: string, tree: string, actions: string, flash = ""): string => `
  <div id="alerts-container">${flash ? `<div class="cf-success cf-alert">${flash}</div>` : ""}</div>
  <nav id="thread-tree"><div class="cf-message-header ${tree}" id="tree-m7"></div></nav>
  <article class="cf-thread-message ${classes}" id="m7">
    <footer class="posting-footer">
      <div class="controls"><a class="cf-btn" href="${MESSAGE}/new">Antwort verfassen</a></div>
      <div class="controls">${actions}</div>
    </footer>
  </article>`;

const plain =
  control("unread", "markiere Beitrag als ungelesen") +
  control("interesting", "Beitrag als interessant markieren") +
  control("subscribe", "Baum abonnieren");

const marked =
  control("unread", "markiere Beitrag als ungelesen") +
  control("boring", "Interessant-Markierung entfernen") +
  control("subscribe", "Baum abonnieren");

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

const announced = async (): Promise<string | null | undefined> => {
  await new Promise((resolve) => setTimeout(resolve, 60));
  return document.getElementById("live-region")?.textContent;
};

const button = (label: string): HTMLButtonElement =>
  [...document.querySelectorAll<HTMLButtonElement>("#m7 button")].find(
    (candidate) => candidate.textContent === label,
  )!;

const click = async (label: string): Promise<void> => {
  button(label).click();
  await settle();
};

describe("posting actions", () => {
  beforeAll(() => setupPostingActions());

  afterEach(() => vi.restoreAllMocks());

  it("takes footer and tree from the rendered page and keeps the focus position", async () => {
    document.body.innerHTML = page("", "", plain);
    const fetch = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValue(
        new Response(
          page(
            "interesting",
            "interesting",
            marked,
            "Die Nachricht wurde erfolgreich als interessant markiert.",
          ),
        ),
      );

    await click("Beitrag als interessant markieren");

    expect(fetch).toHaveBeenCalledWith(
      `${MESSAGE}/interesting`,
      expect.objectContaining({ method: "POST" }),
    );
    expect(document.getElementById("m7")!.classList.contains("interesting")).toBe(true);
    expect(document.getElementById("tree-m7")!.classList.contains("interesting")).toBe(true);
    expect(document.activeElement?.textContent).toBe("Interessant-Markierung entfernen");
    expect(document.querySelector("#alerts-container .cf-alert")).toBeNull();
    expect(await announced()).toBe("Die Nachricht wurde erfolgreich als interessant markiert.");
  });

  it("falls back to a plain submit on errors", async () => {
    document.body.innerHTML = page("", "", plain);
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response("", { status: 403 }));
    const submit = vi.spyOn(button("Baum abonnieren").form!, "submit").mockImplementation(() => {});

    await click("Baum abonnieren");

    expect(submit).toHaveBeenCalled();
  });

  it("ignores clicks while a request is pending", async () => {
    document.body.innerHTML = page("", "", plain);
    const fetch = vi.spyOn(globalThis, "fetch").mockReturnValue(new Promise(() => {}));

    await click("Baum abonnieren");
    await click("Baum abonnieren");

    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("leaves unread forms to their own handler", async () => {
    document.body.innerHTML = page("", "", plain);
    const fetch = vi.spyOn(globalThis, "fetch");
    const form = button("markiere Beitrag als ungelesen").form!;
    vi.spyOn(form, "submit").mockImplementation(() => {});
    form.addEventListener("submit", (event) => event.preventDefault());

    await click("markiere Beitrag als ungelesen");

    expect(fetch).not.toHaveBeenCalled();
  });
});
