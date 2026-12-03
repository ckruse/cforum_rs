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
      setWatched(localStorage, id, { url: `/t${id}`, subject: `Thread ${id}`, added: 0 });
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
});
