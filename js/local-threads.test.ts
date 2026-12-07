// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createReadState } from "./guest/read";
import { DEFAULT_PREFS, recordRead, watchedThreads, type Prefs } from "./guest/store";
import { setupLocalThreads } from "./local-threads";

const header = (id: string, tag = "div"): string => `
  <${tag} class="cf-message-header" id="m${id}">
    <a class="message-link" href="/m${id}"><span class="subject" id="m${id}-subject">Thread ${id}</span> <time datetime="2026-12-01T10:00:00Z">heute</time></a><span class="num-infos"></span>
  </${tag}>`;

const thread = (id: number, answers = true): string => `
  <article class="cf-thread threadlist" id="t${id}">
    ${header(String(id), "header")}
    ${answers ? `<ol><li class="cf-message-answers">${header(`${id}0`)}</li></ol>` : ""}
  </article>`;

const render = (): void => {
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

const setup = (prefs: Partial<Prefs> = {}, previous = Date.now()): void => {
  const visit = { first: 0, start: 0, previous, last: 0 };

  setupLocalThreads(list(), {
    store: localStorage,
    read: createReadState(localStorage, visit),
    visit,
    prefs: { ...DEFAULT_PREFS, ...prefs },
  });
};

const icons = (b: HTMLElement): (string | null | undefined)[] =>
  ["state", "preview"].map((c) => b.querySelector(`use.${c}`)?.getAttribute("href"));

describe("setupLocalThreads", () => {
  beforeEach(() => {
    localStorage.clear();
    sessionStorage.clear();
    render();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("adds watch, toggle and hide buttons in that order", () => {
    setup();

    const actions = [...(article(1)?.querySelectorAll<HTMLElement>("[data-local-action]") ?? [])];
    expect(actions.map((b) => b.dataset.localAction)).toEqual(["watch", "toggle", "hide"]);
    expect(button(3, "toggle")).toBeNull();
  });

  it("closes and opens a thread and remembers the state", () => {
    setup();

    button(1, "toggle").click();
    expect(article(1)?.classList.contains("closed")).toBe(true);
    expect(button(1, "toggle").getAttribute("aria-expanded")).toBe("false");
    expect(article(1)?.querySelector(".message-link")?.textContent).toContain(
      "(Thread zugeklappt, Antworten ausgeblendet)",
    );

    render();
    setup();
    expect(article(1)?.classList.contains("closed")).toBe(true);

    button(1, "toggle").click();
    expect(article(1)?.classList.contains("closed")).toBe(false);
    expect(localStorage.getItem("t1_oc_state")).toBe("open");
  });

  it("watches and unwatches a thread", () => {
    setup();

    button(1, "watch").click();
    expect(button(1, "watch").getAttribute("aria-pressed")).toBe("true");
    expect(watchedThreads(localStorage).get("1")).toMatchObject({
      url: "/m1",
      subject: "Thread 1",
    });

    button(1, "watch").click();
    expect(watchedThreads(localStorage).has("1")).toBe(false);
  });

  it("shows the state, previews the other state and suppresses the preview after a click", () => {
    setup();

    const watch = button(1, "watch");
    expect(icons(watch)).toEqual([
      "/images/icons.svg#svg-unsubscribe",
      "/images/icons.svg#svg-subscribe",
    ]);
    expect(watch.title).toBe("Thread merken");

    watch.click();
    expect(icons(watch)).toEqual([
      "/images/icons.svg#svg-subscribe",
      "/images/icons.svg#svg-unsubscribe",
    ]);
    expect(watch.title).toBe("Nicht mehr merken");
    expect(watch.hasAttribute("data-no-preview")).toBe(true);

    watch.dispatchEvent(new Event("pointerleave"));
    expect(watch.hasAttribute("data-no-preview")).toBe(false);

    const toggle = button(1, "toggle");
    expect(icons(toggle)).toEqual([
      "/images/icons.svg#svg-folder-open",
      "/images/icons.svg#svg-folder-closed",
    ]);
    expect(toggle.title).toBe("Thread schließen");

    toggle.click();
    expect(icons(toggle)).toEqual([
      "/images/icons.svg#svg-folder-closed",
      "/images/icons.svg#svg-folder-open",
    ]);
    expect(toggle.title).toBe("Thread öffnen");
  });

  it("hides a thread, shows the notice and moves focus", () => {
    setup();

    button(1, "hide").click();
    expect(article(1)).toBeNull();
    expect(localStorage.getItem("t1_hidden_state")).toBe("hidden");
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");
    expect(document.activeElement).toBe(article(2)?.querySelector(".message-link"));
  });

  it("shows all hidden threads again", () => {
    const reload = vi.fn();
    vi.spyOn(window, "location", "get").mockReturnValue({ ...location, reload } as Location);
    localStorage.setItem("t1_hidden_state", "hidden");
    localStorage.setItem("t2_oc_state", "closed");
    setup();

    notice()?.querySelector("button")?.click();

    expect(localStorage.getItem("t1_hidden_state")).toBeNull();
    expect(localStorage.getItem("t2_oc_state")).toBe("closed");
    expect(reload).toHaveBeenCalled();
  });

  it("counts unread messages", () => {
    recordRead(localStorage, ["1"]);
    setup();

    expect(article(1)?.querySelector(".num-unread")?.textContent).toBe("1 ungelesen");
  });

  it("closes or hides threads read completely", () => {
    recordRead(localStorage, ["1", "10", "2", "20"]);
    localStorage.setItem("t1_oc_state", "open");
    setup({ closeRead: true });

    expect(article(1)?.classList.contains("closed")).toBe(false);
    expect(article(2)?.classList.contains("closed")).toBe(true);

    render();
    setup({ hideRead: true });

    expect(article(1)).toBeNull();
    expect(article(2)).toBeNull();
    expect(notice()?.textContent).toContain("2 gelesene Threads ausgeblendet");
  });

  it("marks unread messages newer than the previous visit", () => {
    recordRead(localStorage, ["1"]);
    setup({ markNew: true }, 0);

    expect(document.getElementById("m1")?.classList.contains("new")).toBe(false);
    expect(document.getElementById("m10")?.classList.contains("new")).toBe(true);
  });

  it("applies state to live inserted and replaced threads", async () => {
    localStorage.setItem("t4_oc_state", "closed");
    localStorage.setItem("t5_hidden_state", "hidden");
    setup();

    const template = document.createElement("template");
    template.innerHTML = `${thread(4)}${thread(5)}${thread(1)}`.trim();
    const [fresh4, fresh5, fresh1] = [...template.content.children];

    list().prepend(fresh4 as Element, fresh5 as Element);
    article(1)?.replaceWith(fresh1 as Element);
    await flush();

    expect(article(4)?.classList.contains("closed")).toBe(true);
    expect(article(5)).toBeNull();
    expect(button(1, "toggle")).not.toBeNull();
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");

    const again = document.createElement("template");
    again.innerHTML = thread(5).trim();
    list().prepend(again.content.firstElementChild as Element);
    await flush();
    expect(notice()?.textContent).toContain("1 Thread ausgeblendet");
  });
});
