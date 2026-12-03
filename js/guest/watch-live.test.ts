// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { LiveHandler } from "../live/connection";
import { setWatched } from "./store";
import { setupWatchLive } from "./watch-live";

const handlers = new Map<string, LiveHandler>();
const showNotice = vi.fn();

vi.mock("../live/connection", () => ({
  subscribe: (topic: string, handler: LiveHandler) => handlers.set(topic, handler),
}));
vi.mock("../live/favicon", () => ({ markFavicon: vi.fn() }));
vi.mock("../alerts", () => ({ showNotice: (...args: unknown[]) => showNotice(...args) }));

describe("setupWatchLive", () => {
  beforeEach(() => {
    localStorage.clear();
    handlers.clear();
    showNotice.mockClear();
    document.body.innerHTML = `<article class="cf-thread" id="t2"></article>`;
  });

  it("tells about answers in watched threads not shown on the page", async () => {
    setWatched(localStorage, "1", { url: "/t1", subject: "Eins", added: 1 });
    setWatched(localStorage, "2", { url: "/t2", subject: "Zwei", added: 2 });

    await setupWatchLive(localStorage);
    expect([...handlers.keys()]).toEqual(["thread:2", "thread:1"]);

    handlers.get("thread:1")?.({ type: "message:new" });
    handlers.get("thread:2")?.({ type: "message:new" });

    expect(showNotice).toHaveBeenCalledOnce();
    expect(showNotice).toHaveBeenCalledWith("Neue Antwort im gemerkten Thread „Eins“", "/t1");
  });
});
