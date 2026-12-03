// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { FakeSocket } from "./test-socket";
import { setupUserLive } from "./user";

vi.stubGlobal("WebSocket", FakeSocket);

describe("user live updates", () => {
  afterEach(() => vi.useRealTimers());

  it("updates counters, score and title prefix", () => {
    document.body.dataset.titleInfos = "(1) ";
    document.title = "(1) Forum – SELFHTML Forum";
    document.body.innerHTML = `
      <span id="user-score">10</span>
      <li id="user-notifications" class="new"><span id="notifications-display">(1<span class="visually-hidden"> ungelesen</span>)</span></li>
      <li id="post-link"><span id="mails">(0<span class="visually-hidden"> ungelesen</span>)</span></li>`;

    setupUserLive("7");
    const socket = FakeSocket.latest();
    socket.open();
    socket.receive({
      type: "counts",
      topic: "user:7",
      notifications: 0,
      mails: 1234,
      score: "11",
      title: "(0/1234) ",
    });

    expect(socket.sent).toEqual([{ subscribe: "user:7" }]);
    expect(document.getElementById("notifications-display")?.textContent).toBe("(0 ungelesen)");
    expect(document.getElementById("user-notifications")?.classList.contains("new")).toBe(false);
    expect(document.getElementById("mails")?.textContent).toBe("(1.234 ungelesen)");
    expect(document.getElementById("post-link")?.classList.contains("new")).toBe(true);
    expect(document.getElementById("user-score")?.textContent).toBe("11");
    expect(document.title).toBe("(0/1234) Forum – SELFHTML Forum");
  });

  it("keeps titles changed after the first update", () => {
    document.body.dataset.titleInfos = "";
    document.title = "Thema von A – SELFHTML Forum";
    document.body.innerHTML = "";

    setupUserLive("7");
    const socket = FakeSocket.latest();
    socket.open();
    const counts = { type: "counts", topic: "user:7", notifications: 1, mails: 0, score: "1" };
    socket.receive({ ...counts, title: "(1) " });

    document.title = "(1) Antwort von B – SELFHTML Forum";
    socket.receive({ ...counts, title: "(2) " });

    expect(document.title).toBe("(2) Antwort von B – SELFHTML Forum");
  });

  it("marks the user info while the socket is connected", () => {
    document.body.innerHTML = `<li id="user-info"><a id="username" href="#">user</a></li>`;
    const info = document.getElementById("user-info");

    vi.useFakeTimers();
    setupUserLive("8");

    FakeSocket.latest().close();
    expect(info?.classList.contains("connected")).toBe(false);

    vi.advanceTimersByTime(60_000);
    FakeSocket.latest().open();
    expect(info?.classList.contains("connected")).toBe(true);
  });
});
