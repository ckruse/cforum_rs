// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { FakeSocket } from "./test-socket";
import { setupLiveList } from "./thread-list";

vi.stubGlobal("WebSocket", FakeSocket);

const thread = (id: number, messages: number[], visited: number[] = []): string => `
  <article class="cf-thread threadlist" id="t${id}">
    ${messages
      .map(
        (mid) => `
      <div class="cf-message-header${visited.includes(mid) ? " visited" : ""}" id="m${mid}">
        <a class="message-link" href="/m${mid}"><span class="subject">Betreff ${mid}</span><span class="details"><span class="author">Autor</span></span></a>
      </div>`,
      )
      .join("")}
  </article>`;

const sticky = (id: number): string =>
  `<article class="cf-thread threadlist sticky" id="t${id}"><div class="cf-message-header" id="m${id}0"></div></article>`;

const list = (threads: string): string => `
  <div class="cf-thread-list" data-live-topic="forum:all" data-live-entry="/all/threads/:id/entry" data-live-insert="top" data-live-move>
    ${threads}
  </div>`;

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("live thread list", () => {
  afterEach(() => vi.restoreAllMocks());

  it("reconciles the list on resync and marks unseen messages as new", async () => {
    document.body.innerHTML = `
      ${list(thread(1, [10]) + thread(2, [20]))}
      <template id="new-marker"><svg class="new-svg"></svg><span class="visually-hidden"> neu</span></template>`;

    const fresh = `<html><body>${list(thread(3, [30]) + thread(1, [10, 11]))}</body></html>`;
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(fresh));

    document.querySelector<HTMLElement>("#m10 a")?.focus();
    setupLiveList(document.querySelector<HTMLElement>(".cf-thread-list")!);

    vi.useFakeTimers();
    const socket = FakeSocket.latest();
    socket.open();
    socket.close();
    vi.advanceTimersByTime(60_000);
    vi.useRealTimers();

    FakeSocket.latest().open();
    await settle();
    await settle();

    const ids = [...document.querySelectorAll(".cf-thread")].map((element) => element.id);
    expect(ids).toEqual(["t3", "t1"]);

    const marked = [...document.querySelectorAll(".cf-message-header.new")].map(
      (element) => element.id,
    );
    expect(marked).toEqual(["m30", "m11"]);
    expect(document.querySelector("#m11 .details .new-svg")).not.toBeNull();
    expect(document.activeElement).toBe(document.querySelector("#m10 a"));
  });

  it("moves answered sticky threads to the top of the list", async () => {
    document.body.innerHTML = `
      <div class="cf-thread-list" data-live-topic="forum:2" data-live-entry="/self/threads/:id/entry" data-live-insert="top" data-live-move>
        ${sticky(4) + sticky(5) + thread(6, [60])}
      </div>`;

    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(sticky(5)));
    vi.spyOn(Math, "random").mockReturnValue(0);
    setupLiveList(document.querySelector<HTMLElement>(".cf-thread-list")!);

    FakeSocket.latest().receive({ type: "message:new", topic: "forum:2", thread_id: 5 });
    await new Promise((resolve) => setTimeout(resolve, 10));
    await settle();

    const ids = [...document.querySelectorAll(".cf-thread")].map((element) => element.id);
    expect(ids).toEqual(["t5", "t4", "t6"]);
  });

  it("reloads after the refresh interval only while disconnected", () => {
    vi.useFakeTimers();
    const reload = vi.fn();
    vi.stubGlobal("location", { ...location, reload, href: location.href });

    document.body.innerHTML = `
      <div class="cf-thread-list" data-live-topic="forum:3" data-live-entry="/self/threads/:id/entry" data-live-insert="top" data-live-refresh="60"></div>`;
    setupLiveList(document.querySelector<HTMLElement>(".cf-thread-list")!);

    const socket = FakeSocket.latest();
    socket.close();
    vi.advanceTimersByTime(59_000);
    expect(reload).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1_000);
    expect(reload).toHaveBeenCalledOnce();

    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.stubGlobal("WebSocket", FakeSocket);
  });
});
