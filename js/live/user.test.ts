// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { FakeSocket } from "./test-socket";
import { setupUserLive } from "./user";

vi.stubGlobal("WebSocket", FakeSocket);

describe("user live updates", () => {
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
});
