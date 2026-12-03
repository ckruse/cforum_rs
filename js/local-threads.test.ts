// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setupLocalThreads } from "./local-threads";

const thread = (id: number, answers = true): string => `
  <article class="cf-thread threadlist" id="t${id}">
    <header class="cf-message-header" id="m${id}">
      <a class="message-link" href="/m${id}"><h2 class="subject-heading"><span class="subject" id="m${id}-subject">Thread ${id}</span></h2></a>
    </header>
    ${answers ? `<ol><li class="cf-message-answers"><div class="cf-message-header" id="m${id}0"></div></li></ol>` : ""}
  </article>`;

const render = (): void => {
  document.body.setAttribute("data-guest", "");
  document.body.innerHTML = `
    <div class="cf-thread-list" data-threadlist data-icons="/images/icons.svg">
      ${thread(1)}${thread(2)}${thread(3, false)}
    </div>`;
};

const list = (): HTMLElement => document.querySelector(".cf-thread-list") as HTMLElement;
const article = (id: number): HTMLElement | null => document.getElementById(`t${id}`);
const button = (id: number, action: string): HTMLButtonElement =>
  article(id)?.querySelector(`button[data-local-action="${action}"]`) as HTMLButtonElement;
const notice = (): HTMLElement | null => document.querySelector(".cf-hidden-notice");
const flush = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));

describe("setupLocalThreads", () => {
  beforeEach(() => {
    localStorage.clear();
    render();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("adds toggle and hide buttons to the root header", () => {
    setupLocalThreads();

    expect(button(1, "toggle").getAttribute("aria-expanded")).toBe("true");
    expect(button(1, "toggle").getAttribute("aria-controls")).toBe("t1-answers");
    expect(button(1, "hide")).not.toBeNull();
    expect(button(3, "toggle")).toBeNull();
    expect(button(3, "hide")).not.toBeNull();
  });

  it("closes and opens a thread and remembers the state", () => {
    setupLocalThreads();

    button(1, "toggle").click();
    expect(article(1)?.classList.contains("closed")).toBe(true);
    expect(button(1, "toggle").getAttribute("aria-expanded")).toBe("false");
    expect(article(1)?.querySelector(".message-link")?.textContent).toContain(
      "(Thread zugeklappt, Antworten ausgeblendet)",
    );
    expect(localStorage.getItem("t1_oc_state")).toBe("closed");

    render();
    setupLocalThreads();
    expect(article(1)?.classList.contains("closed")).toBe(true);

    button(1, "toggle").click();
    expect(article(1)?.classList.contains("closed")).toBe(false);
    expect(article(1)?.querySelector(".message-link")?.textContent).not.toContain("zugeklappt");
    expect(localStorage.getItem("t1_oc_state")).toBe("open");
  });

  it("hides a thread, shows the notice and moves focus", () => {
    setupLocalThreads();

    button(1, "hide").click();
    expect(article(1)).toBeNull();
    expect(localStorage.getItem("t1_hidden_state")).toBe("hidden");
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");
    expect(document.activeElement).toBe(article(2)?.querySelector(".message-link"));
  });

  it("removes threads hidden earlier", () => {
    localStorage.setItem("t2_hidden_state", "hidden");
    setupLocalThreads();

    expect(article(2)).toBeNull();
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");
  });

  it("applies state to live inserted and replaced threads", async () => {
    localStorage.setItem("t4_oc_state", "closed");
    localStorage.setItem("t5_hidden_state", "hidden");
    setupLocalThreads();

    const template = document.createElement("template");
    template.innerHTML = `${thread(4)}${thread(5)}${thread(1)}`.trim();
    const [fresh4, fresh5, fresh1] = [...template.content.children];

    list().prepend(fresh4 as Element, fresh5 as Element);
    article(1)?.replaceWith(fresh1 as Element);
    await flush();

    expect(article(4)?.classList.contains("closed")).toBe(true);
    expect(button(4, "toggle")).not.toBeNull();
    expect(article(5)).toBeNull();
    expect(button(1, "toggle")).not.toBeNull();
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");

    const again = document.createElement("template");
    again.innerHTML = thread(5).trim();
    list().prepend(again.content.firstElementChild as Element);
    await flush();
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");
  });

  it("shows all hidden threads again", () => {
    const reload = vi.fn();
    vi.spyOn(window, "location", "get").mockReturnValue({ ...location, reload } as Location);
    localStorage.setItem("t1_hidden_state", "hidden");
    localStorage.setItem("t2_oc_state", "closed");
    setupLocalThreads();

    notice()?.querySelector("button")?.click();

    expect(localStorage.getItem("t1_hidden_state")).toBeNull();
    expect(localStorage.getItem("t2_oc_state")).toBe("closed");
    expect(reload).toHaveBeenCalled();
  });

  it("does nothing for signed in users", () => {
    document.body.removeAttribute("data-guest");
    setupLocalThreads();

    expect(list().querySelector(".thread-icons")).toBeNull();
  });

  it("does nothing without local storage", () => {
    vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
      throw new Error("denied");
    });
    setupLocalThreads();

    expect(list().querySelector(".thread-icons")).toBeNull();
  });
});
