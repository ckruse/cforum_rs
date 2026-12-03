// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { LiveHandler } from "../live/connection";
import { savePrefs, setWatched, DEFAULT_PREFS } from "./store";
import { setupWatchLive } from "./watch-live";

const handlers = new Map<string, LiveHandler>();
const showNotice = vi.fn();
const showSystemNotification = vi.fn(async (..._args: unknown[]) => undefined);

vi.mock("../live/connection", () => ({
  subscribe: (topic: string, handler: LiveHandler) => handlers.set(topic, handler),
}));
vi.mock("../live/favicon", () => ({ markFavicon: vi.fn() }));
vi.mock("../alerts", () => ({ showNotice: (...args: unknown[]) => showNotice(...args) }));
vi.mock("../live/system-notification", () => ({
  showSystemNotification: (...args: unknown[]) => showSystemNotification(...args),
}));

describe("setupWatchLive", () => {
  beforeEach(() => {
    localStorage.clear();
    handlers.clear();
    showNotice.mockClear();
    showSystemNotification.mockClear();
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

  it("leaves system notifications off unless the guest enabled them", async () => {
    setWatched(localStorage, "1", { url: "/t1", subject: "Eins", added: 1 });

    await setupWatchLive(localStorage);
    handlers.get("thread:1")?.({ type: "message:new", message_id: 7 });

    expect(showSystemNotification).not.toHaveBeenCalled();
  });

  it("raises system notifications for every watched thread when enabled", async () => {
    savePrefs(localStorage, { ...DEFAULT_PREFS, systemNotify: true });
    setWatched(localStorage, "1", { url: "/t1", subject: "Eins", added: 1 });
    setWatched(localStorage, "2", { url: "/t2", subject: "Zwei", added: 2 });

    await setupWatchLive(localStorage);
    handlers.get("thread:1")?.({ type: "message:new", message_id: 7 });
    handlers.get("thread:2")?.({ type: "message:new" });

    expect(showSystemNotification).toHaveBeenCalledWith(
      "Neue Antwort im gemerkten Thread „Eins“",
      "/t1#m7",
      "/t1",
    );
    expect(showSystemNotification).toHaveBeenCalledWith(
      "Neue Antwort im gemerkten Thread „Zwei“",
      "/t2",
      "/t2",
    );
    expect(showNotice).toHaveBeenCalledOnce();
  });
});
