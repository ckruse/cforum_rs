// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { onStatus, subscribe, type LiveFrame } from "./connection";
import { FakeSocket } from "./test-socket";

vi.stubGlobal("WebSocket", FakeSocket);

const restoreFromCache = (): void => {
  window.dispatchEvent(new Event("pagehide"));
  window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true }));
};

describe("live connection", () => {
  afterEach(() => vi.useRealTimers());

  it("does not connect when the page is not served over http", () => {
    const original = location;
    vi.stubGlobal("location", { protocol: "file:", host: "" });
    const stop = subscribe("forum:8", () => undefined);

    expect(FakeSocket.instances).toEqual([]);

    stop();
    vi.stubGlobal("location", original);
  });

  it("resets the backoff on resume and stays offline without subscriptions", () => {
    vi.useFakeTimers();
    vi.spyOn(Math, "random").mockReturnValue(1);
    const stop = subscribe("forum:9", () => undefined);

    for (let i = 0; i < 3; i++) {
      const current = FakeSocket.latest();
      current.open();
      current.close();
      while (FakeSocket.latest() === current) vi.advanceTimersByTime(100);
    }

    restoreFromCache();
    const resumed = FakeSocket.latest();
    resumed.close();

    const started = Date.now();
    while (FakeSocket.latest() === resumed) vi.advanceTimersByTime(100);
    expect(Date.now() - started).toBeLessThanOrEqual(1000);

    stop();
    const count = FakeSocket.instances.length;
    restoreFromCache();

    expect(FakeSocket.instances.length).toBe(count);
    vi.restoreAllMocks();
  });

  it("resubscribes and requests a resync after reconnecting", () => {
    vi.useFakeTimers();
    const frames: LiveFrame[] = [];

    subscribe("forum:1", (frame) => frames.push(frame));
    const first = FakeSocket.latest();
    first.open();

    expect(first.sent).toEqual([{ subscribe: "forum:1" }]);

    first.receive({ type: "message:new", topic: "forum:1", thread_id: 1 });
    first.close();
    vi.advanceTimersByTime(60_000);

    const second = FakeSocket.latest();
    expect(second).not.toBe(first);

    second.open();

    expect(second.sent).toEqual([{ subscribe: "forum:1" }]);
    expect(frames.map((frame) => frame.type)).toEqual(["message:new"]);

    second.receive({ type: "subscribed", topic: "forum:1" });

    expect(frames.map((frame) => frame.type)).toEqual(["message:new", "subscribed", "resync"]);
  });

  it("resyncs only topics the server confirmed after reconnecting", () => {
    vi.useFakeTimers();
    const allowed: LiveFrame[] = [];
    const denied: LiveFrame[] = [];

    const stopAllowed = subscribe("forum:5", (frame) => allowed.push(frame));
    const stopDenied = subscribe("forum:6", (frame) => denied.push(frame));
    const first = FakeSocket.latest();
    first.open();
    first.close();
    vi.advanceTimersByTime(60_000);

    const second = FakeSocket.latest();
    second.open();
    second.receive({ type: "error", topic: "forum:6", error: "forbidden" });
    second.receive({ type: "subscribed", topic: "forum:5" });
    second.receive({ type: "subscribed", topic: "forum:5" });

    expect(allowed.map((frame) => frame.type)).toEqual(["subscribed", "resync", "subscribed"]);
    expect(denied.map((frame) => frame.type)).toEqual(["error"]);

    stopAllowed();
    stopDenied();
  });

  it("hands a server resync to every handler", () => {
    vi.useFakeTimers();
    const forum: LiveFrame[] = [];
    const thread: LiveFrame[] = [];

    const stopForum = subscribe("forum:2", (frame) => forum.push(frame));
    const stopThread = subscribe("thread:3", (frame) => thread.push(frame));
    const current = FakeSocket.latest();
    current.open();
    forum.length = 0;
    thread.length = 0;

    current.receive({ type: "resync" });

    expect(forum.map((frame) => frame.type)).toEqual(["resync"]);
    expect(thread.map((frame) => frame.type)).toEqual(["resync"]);

    stopForum();
    stopThread();
  });

  it("unsubscribes a topic once its last handler is gone", () => {
    vi.useFakeTimers();
    const first: LiveFrame[] = [];
    const second: LiveFrame[] = [];

    const stopFirst = subscribe("thread:7", (frame) => first.push(frame));
    const stopSecond = subscribe("thread:7", (frame) => second.push(frame));
    const current = FakeSocket.latest();
    current.open();
    current.sent.length = 0;
    first.length = 0;
    second.length = 0;

    stopFirst();
    current.receive({ type: "message:new", topic: "thread:7" });

    expect(current.sent).toEqual([]);
    expect(first).toEqual([]);
    expect(second.map((frame) => frame.type)).toEqual(["message:new"]);

    stopSecond();

    expect(current.sent).toEqual([{ unsubscribe: "thread:7" }]);
  });

  it("keeps backing off while connections drop right after opening", () => {
    vi.useFakeTimers();
    vi.spyOn(Math, "random").mockReturnValue(1);
    const stop = subscribe("forum:4", () => undefined);
    const delays: number[] = [];

    for (let i = 0; i < 3; i++) {
      const current = FakeSocket.latest();
      current.open();
      current.close();

      const started = Date.now();
      while (FakeSocket.latest() === current) vi.advanceTimersByTime(100);
      delays.push(Date.now() - started);
    }

    const [first = 0, second = 0, third = 0] = delays;
    expect(second).toBeGreaterThan(first);
    expect(third).toBeGreaterThan(second);

    FakeSocket.latest().open();
    vi.advanceTimersByTime(30_000);
    FakeSocket.latest().close();

    const started = Date.now();
    const current = FakeSocket.latest();
    while (FakeSocket.latest() === current) vi.advanceTimersByTime(100);
    expect(Date.now() - started).toBeLessThanOrEqual(1000);

    FakeSocket.latest().open();
    stop();
    vi.restoreAllMocks();
  });

  it("reports the connection status", () => {
    vi.useFakeTimers();
    const states: boolean[] = [];

    onStatus((open) => states.push(open));
    const current = FakeSocket.latest();
    current.close();
    vi.advanceTimersByTime(60_000);
    FakeSocket.latest().open();

    expect(states).toEqual([true, false, true]);
  });
});
