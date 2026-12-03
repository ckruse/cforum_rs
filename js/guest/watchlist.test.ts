// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setWatched } from "./store";
import { setupWatchlist } from "./watchlist";

const entry = (id: number, date: string): string =>
  `<article class="cf-thread" id="t${id}"><time datetime="${date}"></time></article>`;

const list = (): HTMLElement => document.querySelector(".cf-thread-list") as HTMLElement;

describe("setupWatchlist", () => {
  beforeEach(() => {
    localStorage.clear();
    document.body.innerHTML = `<div class="cf-thread-list" data-entry="/all/threads/:id/entry"><p class="empty">JS</p></div>`;
  });

  afterEach(() => vi.restoreAllMocks());

  it("loads watched threads, newest first, and keeps gone ones as links", async () => {
    for (const id of ["1", "2", "3"]) {
      setWatched(localStorage, id, {
        url: `/t${id}`,
        subject: `Thread ${id}`,
        added: 0,
      });
    }

    vi.spyOn(globalThis, "fetch").mockImplementation((url) => {
      const body: Record<string, string | null> = {
        "/all/threads/1/entry": entry(1, "2026-01-01T00:00:00Z"),
        "/all/threads/2/entry": entry(2, "2026-02-01T00:00:00Z"),
        "/all/threads/3/entry": null,
      };
      const html = body[String(url)] ?? null;
      return Promise.resolve(new Response(html, { status: html ? 200 : 204 }));
    });

    await setupWatchlist(list(), localStorage);

    expect([...list().children].map((child) => child.id || child.className)).toEqual([
      "t2",
      "t1",
      "cf-watch-gone",
    ]);

    list().querySelector<HTMLButtonElement>(".cf-watch-gone button")?.click();
    expect(list().querySelector(".cf-watch-gone")).toBeNull();
  });

  it("keeps threads that failed to load without offering to forget them", async () => {
    setWatched(localStorage, "1", { url: "/t1", subject: "Thread 1", added: 0 });
    vi.spyOn(globalThis, "fetch").mockRejectedValue(new TypeError("offline"));

    await setupWatchlist(list(), localStorage);

    expect(list().textContent).toContain("konnte nicht geladen werden");
    expect(list().querySelector("button")).toBeNull();
  });

  it("marks the list as busy while loading", async () => {
    setWatched(localStorage, "1", {
      url: "/t1",
      subject: "Thread 1",
      added: 0,
    });

    const response = new Response(entry(1, "2026-01-01T00:00:00Z"), { status: 200 });
    const resolvers: ((value: Response) => void)[] = [];
    vi.spyOn(globalThis, "fetch").mockReturnValue(
      new Promise<Response>((resolve) => resolvers.push(resolve)),
    );

    const loading = setupWatchlist(list(), localStorage);

    expect(list().getAttribute("aria-busy")).toBe("true");
    expect(list().querySelector("p.empty")?.textContent).toBe("Merkliste wird geladen …");

    for (const resolve of resolvers) resolve(response);
    await loading;

    expect(list().hasAttribute("aria-busy")).toBe(false);
    expect(list().querySelector("p.empty")).toBeNull();
  });

  it("names gone threads in their buttons and keeps focus in the list", async () => {
    for (const id of ["3", "4"]) {
      setWatched(localStorage, id, {
        url: `/t${id}`,
        subject: `Thread ${id}`,
        added: 0,
      });
    }

    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(null, { status: 204 }));

    await setupWatchlist(list(), localStorage);

    const buttons = [...list().querySelectorAll<HTMLButtonElement>(".cf-watch-gone button")];

    expect(buttons.map((button) => button.textContent)).toEqual([
      "nicht mehr merken: Thread 3",
      "nicht mehr merken: Thread 4",
    ]);

    buttons[0]?.click();
    expect(document.activeElement?.textContent).toBe("Thread 4");

    buttons[1]?.click();
    expect(document.activeElement?.matches("p.empty")).toBe(true);
    expect(document.activeElement?.textContent).toBe("Sie haben sich noch keine Threads gemerkt.");
  });
});
