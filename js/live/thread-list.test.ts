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
        <span class="message-icons"><form method="post" action="/m${mid}/interesting"><input type="hidden" name="return_to" value="/"><button type="submit">Interessant markieren</button></form></span>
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

const topicList = (threads: string): string => `
  <div class="cf-thread-list" data-live-topic="forum:9" data-live-entry="/nine/threads/:id/entry" data-live-insert="top">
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
    FakeSocket.latest().receive({ type: "subscribed", topic: "forum:all" });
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

  it("drops entries that were fetched before a newer resync", async () => {
    document.body.innerHTML = topicList(thread(9, [90]));

    let answerEntry: ((response: Response) => void) | undefined;
    vi.spyOn(globalThis, "fetch").mockImplementation((input) => {
      if (String(input).startsWith("/nine/threads/")) {
        return new Promise<Response>((resolve) => {
          answerEntry = resolve;
        });
      }

      return Promise.resolve(
        new Response(`<html><body>${topicList(thread(9, [90, 91, 92]))}</body></html>`),
      );
    });
    vi.spyOn(Math, "random").mockReturnValue(0);
    setupLiveList(document.querySelector<HTMLElement>(".cf-thread-list")!);

    const socket = FakeSocket.latest();
    socket.receive({ type: "thread:changed", topic: "forum:9", thread_id: 9 });
    await new Promise((resolve) => setTimeout(resolve, 10));

    socket.receive({ type: "resync" });
    await settle();
    await settle();

    answerEntry?.(new Response(thread(9, [90, 91])));
    await settle();
    await settle();

    const messages = [...document.querySelectorAll("#t9 .cf-message-header")].map(
      (element) => element.id,
    );
    expect(messages).toEqual(["m90", "m91", "m92"]);
  });

  it("moves focus to the next thread when the focused one is removed", async () => {
    document.body.innerHTML = topicList(thread(8, [80]) + thread(9, [90]));

    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(null, { status: 204 }));
    vi.spyOn(Math, "random").mockReturnValue(0);
    document.querySelector<HTMLElement>("#m80 a")?.focus();
    setupLiveList(document.querySelector<HTMLElement>(".cf-thread-list")!);

    FakeSocket.latest().receive({ type: "thread:changed", topic: "forum:9", thread_id: 8 });
    await new Promise((resolve) => setTimeout(resolve, 10));
    await settle();

    expect(document.querySelector("#t8")).toBeNull();
    expect(document.activeElement).toBe(document.querySelector("#m90 button"));
  });

  it("refreshes a thread in place after it was read", async () => {
    document.body.innerHTML = topicList(thread(8, [80]) + thread(9, [90, 91]));

    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(thread(9, [90, 91], [90, 91])));
    vi.spyOn(Math, "random").mockReturnValue(0);
    setupLiveList(document.querySelector<HTMLElement>(".cf-thread-list")!);

    FakeSocket.latest().receive({ type: "thread:read", topic: "forum:9", thread_id: 9 });
    await new Promise((resolve) => setTimeout(resolve, 10));
    await settle();

    const ids = [...document.querySelectorAll(".cf-thread")].map((element) => element.id);
    expect(ids).toEqual(["t8", "t9"]);
    expect(document.querySelectorAll("#t9 .cf-message-header.visited")).toHaveLength(2);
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
