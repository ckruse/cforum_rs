// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupThreadActions } from "./thread-actions";

const THREAD = "https://forum.example.org/self/2025/nov/24/thema";

const icon = (action: string, label: string): string => `
  <form method="post" action="${THREAD}${action}" class="cf-inline-form">
    <input type="hidden" name="return_to" value="/self">
    <button type="submit" class="icon-button" title="${label}"><span class="visually-hidden">${label}</span></button>
  </form>`;

const thread = (id: number, classes: string, threadIcons: string): string => `
  <article class="cf-thread threadlist" id="t${id}">
    <header class="cf-message-header ${classes}" id="m${id}">
      <span class="message-icons">${icon(`/${id}/interesting`, "Interessant markieren")}</span>
      <a class="message-link" href="${THREAD}/${id}">Thema ${id}</a>
      <span class="thread-icons">${threadIcons}</span>
    </header>
  </article>`;

const threadIcons =
  icon("/hide", "Thread ausblenden") + icon("/mark-read", "Thread gelesen markieren");

const unread = (id: number): string => thread(id, "first", threadIcons);

const header = (classes: string): string => `
  <ol class="cf-message-list"><li class="cf-thread threadlist">
    <div class="cf-message-header ${classes}" id="m3">
      <span class="message-icons">${icon("/3/interesting", "Interessant markieren")}</span>
    </div>
  </li></ol>`;

const tree = (classes: string): string => `
  <ol class="cf-message-list"><li class="cf-thread threadlist">
    <div class="cf-message-header ${classes}" id="tree-m3">
      <span class="message-icons">${icon("/3/interesting", "Interessant markieren")}</span>
    </div>
  </li></ol>`;

const posting = (label: string): string => `
  <article class="cf-thread-message" id="m3">
    <footer class="posting-footer"><button type="button">${label}</button></footer>
  </article>`;

const page = (body: string, flash = ""): string => `
  <!doctype html><html><body>
    <div id="alerts-container">${flash ? `<div class="cf-success cf-alert" role="status">${flash}</div>` : ""}</div>
    ${body}
  </body></html>`;

const liveList = (threads: string): string =>
  `<div class="cf-thread-list" data-live-entry="/self/threads/:id/entry">${threads}</div>`;

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

const announced = async (): Promise<string | null | undefined> => {
  await new Promise((resolve) => setTimeout(resolve, 60));
  return document.getElementById("live-region")?.textContent;
};

const click = async (selector: string): Promise<HTMLButtonElement> => {
  const button = document.querySelector<HTMLButtonElement>(selector)!;
  button.click();
  await settle();
  return button;
};

describe("thread actions", () => {
  beforeAll(() => setupThreadActions());

  afterEach(() => vi.restoreAllMocks());

  it("replaces the thread with the rendered one and keeps the focus", async () => {
    document.body.innerHTML = page(unread(1) + unread(2));
    const fetch = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValue(
        new Response(
          page(
            thread(1, "first visited", threadIcons) + unread(2),
            "Der Thread wurde erfolgreich als gelesen markiert.",
          ),
        ),
      );

    await click('#t1 [title="Thread gelesen markieren"]');

    expect(fetch).toHaveBeenCalledWith(
      `${THREAD}/mark-read`,
      expect.objectContaining({ method: "POST", cache: "no-store" }),
    );
    expect(document.getElementById("m1")!.classList.contains("visited")).toBe(true);
    expect(document.activeElement?.getAttribute("title")).toBe("Thread gelesen markieren");
    expect(document.activeElement?.hasAttribute("data-no-preview")).toBe(true);
    document.activeElement?.dispatchEvent(new Event("pointerleave"));
    expect(document.activeElement?.hasAttribute("data-no-preview")).toBe(false);
    expect(document.querySelector("#alerts-container .cf-alert")).toBeNull();
    expect(await announced()).toBe("Der Thread wurde erfolgreich als gelesen markiert.");
  });

  it("removes threads missing from the rendered page", async () => {
    document.body.innerHTML = page(unread(1) + unread(2));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(page(unread(2))));

    await click('#t1 [title="Thread ausblenden"]');

    expect(document.getElementById("t1")).toBeNull();
    expect(document.activeElement).toBe(document.querySelector("#t2 .message-link"));
  });

  it("finds single headers by their own id", async () => {
    document.body.innerHTML = page(header(""));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(page(header("interesting"))));

    await click("#m3 button");

    expect(document.querySelectorAll("li.cf-thread")).toHaveLength(1);
    expect(document.getElementById("m3")!.classList.contains("interesting")).toBe(true);
  });

  it("updates threads in live lists from the entry endpoint", async () => {
    document.body.innerHTML = page(liveList(unread(1) + unread(2)));
    const fetch = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(
        Response.json({ message: "Der Thread wurde erfolgreich als gelesen markiert." }),
      )
      .mockResolvedValueOnce(new Response(thread(1, "first visited", threadIcons)));

    await click('#t1 [title="Thread gelesen markieren"]');
    await settle();

    expect(fetch).toHaveBeenLastCalledWith("/self/threads/1/entry", expect.anything());
    expect(document.getElementById("m1")!.classList.contains("visited")).toBe(true);
    expect(document.activeElement?.getAttribute("title")).toBe("Thread gelesen markieren");
    expect(await announced()).toBe("Der Thread wurde erfolgreich als gelesen markiert.");
  });

  it("removes threads from live lists when the entry is gone", async () => {
    document.body.innerHTML = page(liveList(unread(1) + unread(2)));
    vi.spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(Response.json({ message: "Der Thread wurde ausgeblendet." }))
      .mockResolvedValueOnce(new Response(null, { status: 204 }));

    await click('#t1 [title="Thread ausblenden"]');
    await settle();

    expect(document.getElementById("t1")).toBeNull();
    expect(document.activeElement).toBe(document.querySelector("#t2 .message-link"));
  });

  it("reloads instead of posting again when only the entry fails to load", async () => {
    document.body.innerHTML = page(liveList(unread(1)));
    vi.spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(Response.json({ message: "Der Thread wurde ausgeblendet." }))
      .mockResolvedValueOnce(new Response("", { status: 500 }));
    const form = document.querySelector<HTMLButtonElement>(
      '#t1 [title="Thread ausblenden"]',
    )!.form!;
    const submit = vi.spyOn(form, "submit").mockImplementation(() => {});
    const reload = vi.spyOn(location, "reload").mockImplementation(() => {});

    await click('#t1 [title="Thread ausblenden"]');
    await settle();

    expect(reload).toHaveBeenCalled();
    expect(submit).not.toHaveBeenCalled();
  });

  it("ignores clicks while a request is pending", async () => {
    document.body.innerHTML = page(unread(1));
    const fetch = vi.spyOn(globalThis, "fetch").mockReturnValue(new Promise(() => {}));

    await click('[title="Thread ausblenden"]');
    await click('[title="Thread ausblenden"]');

    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("falls back to a plain submit on errors", async () => {
    document.body.innerHTML = page(unread(1));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response("", { status: 403 }));
    const form = document.querySelector<HTMLButtonElement>('[title="Thread ausblenden"]')!.form!;
    const submit = vi.spyOn(form, "submit").mockImplementation(() => {});

    await click('[title="Thread ausblenden"]');

    expect(submit).toHaveBeenCalled();
  });

  it("also updates the postings below the tree", async () => {
    document.body.innerHTML = page(tree("") + posting("Beitrag als interessant markieren"));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(page(tree("interesting") + posting("Interessant-Markierung entfernen"))),
    );

    await click("#tree-m3 button");

    expect(document.querySelector("#m3 .posting-footer button")!.textContent).toBe(
      "Interessant-Markierung entfernen",
    );
  });
});
